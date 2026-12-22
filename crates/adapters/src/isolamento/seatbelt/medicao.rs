//! Modo de medição: leitura das negações do Seatbelt no log do sistema.
//!
//! O `sandbox-exec` não imprime nada quando nega: o processo recebe `EPERM`
//! ou aborta, e a única fonte prática de diagnóstico é o log do kernel
//! (método do spike ACP: `log --predicate 'eventMessage contains
//! "deny"'` — capturado ao vivo por `log stream`, que recebe o relatório
//! na hora; o `log show` lê o armazenamento persistido, que o `logd`
//! despeja com atraso de até minutos sob saturação, BUG-20261211). O modo de medição liga, no gerador, um marcador único na
//! regra `(deny default ...)`: o kernel acrescenta esse texto a cada
//! negação do perfil, e o log filtrado pelo marcador traz só as negações
//! **daquele** perfil, inclusive de processos descendentes, sem o ruído de
//! outros processos da máquina.
//!
//! Este módulo é a parte pura (analisa o texto do log) e por isso roda em
//! qualquer sistema. Quem chama o `log stream` é o módulo `execucao`. A
//! medição só serve para preencher o item 5 de cada perfil de harness
//! (caminhos e serviços `mach-lookup` mínimos, risco R1) e só é exposta ao
//! `squad_conformidade`: o produto nunca roda em modo de medição.

use std::collections::BTreeMap;
use std::time::Duration;

/// Uma negação lida do log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NegacaoMedida {
    /// Nome do processo que tentou (como o kernel o reporta, truncado).
    pub processo: String,
    pub pid: u32,
    /// Operação do Seatbelt, como `file-read-data` ou `mach-lookup`.
    pub operacao: String,
    /// Caminho, nome de serviço ou outro alvo, como o kernel o reporta.
    pub alvo: String,
    /// Quantas vezes a mesma negação (mesmo processo, operação e alvo)
    /// apareceu.
    pub ocorrencias: u32,
}

fn comeca_com_data(linha: &str) -> bool {
    // `2026-12-09 16:30:51.623 ...`: quatro dígitos, traço, dois dígitos.
    let b = linha.as_bytes();
    b.len() > 7
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5].is_ascii_digit()
        && b[6].is_ascii_digit()
}

/// Lê `proc(pid) deny(N) operação alvo` depois de `Sandbox: `.
fn ler_negacao(linha: &str) -> Option<(String, u32, String, String)> {
    let depois = linha.split_once("Sandbox: ")?.1;
    let (cabeca, resto) = depois.split_once(" deny(")?;
    let (processo, pid) = cabeca.rsplit_once('(')?;
    let pid: u32 = pid.strip_suffix(')')?.parse().ok()?;
    let (_, resto) = resto.split_once(") ")?;
    let resto = resto.trim();
    let (operacao, alvo) = match resto.split_once(' ') {
        Some((operacao, alvo)) => (operacao, alvo.trim()),
        None => (resto, ""),
    };
    if operacao.is_empty() {
        return None;
    }
    Some((
        processo.to_string(),
        pid,
        operacao.to_string(),
        alvo.to_string(),
    ))
}

/// Extrai do texto do `log` (`show` ou `stream`, `--style compact`) as
/// negações atribuíveis à medição: registros que carregam o `marcador` (na
/// linha da negação ou nas linhas seguintes do mesmo registro) **ou** que
/// foram emitidos pelo `pid` do processo medido, na ordem do primeiro
/// aparecimento.
///
/// O `with message` do perfil vira uma linha de log própria, que o kernel
/// pode descartar mesmo quando o registro da negação chega (BUG-20261211):
/// o marcador sozinho não é atribuição confiável. O pid, ao contrário, está
/// dentro do próprio registro `Sandbox: proc(pid) deny(...)`. A janela de
/// coleta é de segundos, então a chance de um pid reutilizado com negações
/// de sandbox no intervalo é desprezível; descendentes do processo são
/// cobertos pelo marcador.
#[must_use]
pub fn extrair_negacoes(
    saida_do_log: &str,
    marcador: &str,
    pid_medido: Option<u32>,
) -> Vec<NegacaoMedida> {
    let linhas: Vec<&str> = saida_do_log.lines().collect();
    let mut ordem: Vec<(String, u32, String, String)> = Vec::new();
    let mut contagem: BTreeMap<(String, u32, String, String), u32> = BTreeMap::new();

    let mut i = 0;
    while i < linhas.len() {
        let linha = linhas[i];
        i += 1;
        let Some(negacao) = ler_negacao(linha) else {
            continue;
        };
        // O registro vai até a próxima linha que começa com data.
        let mut nosso = linha.contains(marcador) || Some(negacao.1) == pid_medido;
        let mut j = i;
        while j < linhas.len() && !comeca_com_data(linhas[j]) {
            nosso |= linhas[j].contains(marcador);
            j += 1;
        }
        if !nosso {
            continue;
        }
        let n = contagem.entry(negacao.clone()).or_insert(0);
        if *n == 0 {
            ordem.push(negacao);
        }
        *n += 1;
    }

    ordem
        .into_iter()
        .map(|chave| {
            let ocorrencias = contagem.get(&chave).copied().unwrap_or(1);
            let (processo, pid, operacao, alvo) = chave;
            NegacaoMedida {
                processo,
                pid,
                operacao,
                alvo,
                ocorrencias,
            }
        })
        .collect()
}

// --- Política de espera do log ------------------------------------------
//
// O kernel reporta cada negação ao `logd` de forma assíncrona: sem carga
// o relatório chega no mesmo segundo, mas sob concorrência (vários
// `sandbox-exec` ao mesmo tempo, ou uma rajada de negações de outro
// processo da máquina) relatórios diferentes do mesmo comando chegam em
// instantes diferentes. A coleta, então, não pode parar num tempo fixo
// nem na primeira resposta não vazia — uma resposta parcial cedo esconde
// uma negação que ainda vai chegar (foi o flake do BUG-20261211).

/// Decisão de uma rodada da coleta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassoDaColeta {
    /// Esperar este tempo e consultar o log de novo.
    Esperar(Duration),
    /// Parar: o conjunto ficou estável ou o teto venceu.
    Encerrar,
}

/// Política de espera do log do sistema, sem relógio: recebe o tempo
/// decorrido e o histórico de respostas e decide o próximo passo.
///
/// A coleta encerra por **quietude** — as últimas `quietas` amostras com
/// o mesmo conjunto de negações, contando amostra vazia — mas nunca antes
/// de `espera_minima`, que cobre o atraso normal de entrega. Passado o
/// `teto`, encerra de qualquer jeito: o que foi coletado até lá é
/// devolvido e, se for pouco, a falha é legítima — esperar mais não muda
/// o veredito, só demora.
#[derive(Debug, Clone)]
pub struct PoliticaDeColeta {
    /// Tempo mínimo decorrido desde o fim do comando antes de aceitar
    /// quietude. Um conjunto estável antes disso pode ainda estar
    /// incompleto.
    pub espera_minima: Duration,
    /// Teto total de espera depois do fim do comando medido.
    pub teto: Duration,
    /// Espera entre duas amostras do que o stream já entregou.
    pub intervalo: Duration,
    /// Quantas amostras seguidas com o mesmo conjunto encerram por
    /// quietude.
    pub quietas: usize,
}

impl PoliticaDeColeta {
    /// Valores do modo de medição sobre `log stream`: o relatório chega
    /// ao vivo, normalmente no mesmo segundo; a espera mínima cobre as
    /// negações emitidas no rabo do comando (ex.: o socket do
    /// mDNSResponder chega depois da do `/etc/hosts`). O teto limita o
    /// custo de uma medição que nunca estabiliza.
    #[must_use]
    pub fn padrao() -> Self {
        Self {
            espera_minima: Duration::from_secs(3),
            teto: Duration::from_secs(20),
            intervalo: Duration::from_millis(400),
            quietas: 3,
        }
    }

    /// Decide o próximo passo a partir do tempo decorrido desde o fim do
    /// comando e das amostras já recebidas, na ordem em que vieram.
    #[must_use]
    pub fn proximo_passo(
        &self,
        decorrido: Duration,
        historico: &[Vec<NegacaoMedida>],
    ) -> PassoDaColeta {
        if decorrido >= self.teto {
            return PassoDaColeta::Encerrar;
        }
        let n = historico.len();
        if n >= self.quietas
            && decorrido >= self.espera_minima
            && historico[n - self.quietas..]
                .windows(2)
                .all(|par| mesmo_conjunto(&par[0], &par[1]))
        {
            return PassoDaColeta::Encerrar;
        }
        PassoDaColeta::Esperar(self.intervalo)
    }
}

/// Mesmo conjunto de negações, ignorando a ordem (a ordem do log pode
/// variar entre amostras quando entradas novas se intercalam).
#[must_use]
pub fn mesmo_conjunto(a: &[NegacaoMedida], b: &[NegacaoMedida]) -> bool {
    fn contagem(n: &[NegacaoMedida]) -> BTreeMap<(&str, u32, &str, &str), u32> {
        let mut m = BTreeMap::new();
        for x in n {
            *m.entry((
                x.processo.as_str(),
                x.pid,
                x.operacao.as_str(),
                x.alvo.as_str(),
            ))
            .or_insert(0) += x.ocorrencias;
        }
        m
    }
    contagem(a) == contagem(b)
}

// --- Política da medição completa ---------------------------------------

/// Política de uma medição: quantas vezes o comando pode ser reexecutado
/// quando a coleta volta vazia, e como cada tentativa espera o log.
///
/// A reexecução existe porque o relatório de violação do sandbox pode ser
/// descartado na emissão (BUG-20261211): uma coleta vazia é ambígua entre
/// "o comando não foi negado" e "o relatório se perdeu". Quem chama
/// `executar_medindo` decide o máximo de tentativas — um comando
/// idempotente tolera várias; um comando com efeito colateral deve pedir
/// [`Self::sem_repeticao`]. O ciclo coletor→comando→quietude fica dentro
/// da API: o caller informa o orçamento, não dirige o ciclo.
#[derive(Debug, Clone)]
pub struct PoliticaDeMedicao {
    /// Máximo de execuções do comando, incluindo a primeira. `1` = nunca
    /// reexecuta. (`0` degenera para uma execução só: o limite é
    /// conferido depois da primeira tentativa.)
    pub tentativas: u32,
    /// Pausa entre uma coleta vazia e a próxima execução. As perdas de
    /// emissão vêm em rajadas de saturação de dezenas de segundos, e
    /// tentativas coladas cairiam todas na mesma rajada.
    pub pausa_entre_tentativas: Duration,
    /// Política de espera do log de cada tentativa.
    pub coleta: PoliticaDeColeta,
}

impl PoliticaDeMedicao {
    /// Valores para sondas idempotentes: várias tentativas espaçadas para
    /// atravessar uma rajada de saturação do canal de relatórios.
    #[must_use]
    pub fn padrao() -> Self {
        Self {
            tentativas: 10,
            pausa_entre_tentativas: Duration::from_secs(2),
            coleta: PoliticaDeColeta::padrao(),
        }
    }

    /// Uma execução só — para comandos com efeito colateral, em que
    /// reexecutar mudaria o que está sendo medido. Uma coleta vazia aqui
    /// fica ambígua ("não foi negado" × "o relatório se perdeu"); é o
    /// preço declarado de não repetir.
    #[must_use]
    pub fn sem_repeticao() -> Self {
        Self {
            tentativas: 1,
            pausa_entre_tentativas: Duration::ZERO,
            coleta: PoliticaDeColeta::padrao(),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const LOG: &str = "\
Timestamp               Ty Process[PID:TID]
2026-12-09 16:30:51.623 E  kernel[0:b418a] [com.apple.sandbox.reporting:violation] Sandbox: cat(98052) deny(1) file-write-data /dev/dtracehelper
squad-med-123
2026-12-09 16:30:51.623 E  kernel[0:b418a] [com.apple.sandbox.reporting:violation] Sandbox: cat(98052) deny(1) file-read-data /sistema/etc/hosts
squad-med-123
2026-12-09 16:30:51.700 E  kernel[0:b418a] [com.apple.sandbox.reporting:violation] Sandbox: cat(98052) deny(1) file-read-data /sistema/etc/hosts
squad-med-123
2026-12-09 16:30:51.800 E  kernel[0:b418a] [com.apple.sandbox.reporting:violation] Sandbox: logd_helper(97986) deny(1) file-read-data /outro/processo
squad-outra-medida
2026-12-09 16:30:51.900 E  kernel[0:b418a] [com.apple.sandbox.reporting:violation] Sandbox: open(98060) deny(1) mach-lookup com.apple.coreservices.launchservicesd
squad-med-123
2026-12-09 16:30:52.000 Df log[98056:b41a6] [com.apple.log:] log run noninteractively
";

    #[test]
    fn extrai_so_as_negacoes_do_marcador() {
        let n = extrair_negacoes(LOG, "squad-med-123", None);
        let ops: Vec<(&str, &str, &str)> = n
            .iter()
            .map(|x| (x.processo.as_str(), x.operacao.as_str(), x.alvo.as_str()))
            .collect();
        assert_eq!(
            ops,
            vec![
                ("cat", "file-write-data", "/dev/dtracehelper"),
                ("cat", "file-read-data", "/sistema/etc/hosts"),
                (
                    "open",
                    "mach-lookup",
                    "com.apple.coreservices.launchservicesd"
                ),
            ]
        );
    }

    #[test]
    fn conta_repeticoes_e_guarda_o_pid() {
        let n = extrair_negacoes(LOG, "squad-med-123", None);
        assert_eq!(n[1].ocorrencias, 2);
        assert_eq!(n[1].pid, 98052);
        assert_eq!(n[0].ocorrencias, 1);
    }

    #[test]
    fn marcador_diferente_nao_pega_negacao_alheia() {
        assert_eq!(extrair_negacoes(LOG, "squad-outra-medida", None).len(), 1);
        assert!(extrair_negacoes(LOG, "nao-existe", None).is_empty());
    }

    #[test]
    fn pid_medido_atribui_mesmo_sem_o_marcador() {
        // O `with message` vira linha própria e pode se perder: o registro
        // do pid medido entra mesmo sem marcador nenhum (BUG-20261211).
        let n = extrair_negacoes(LOG, "marcador-ausente", Some(98052));
        assert_eq!(n.len(), 2);
        assert!(n.iter().all(|x| x.pid == 98052));
        // Outro pid não é atribuído.
        assert!(extrair_negacoes(LOG, "marcador-ausente", Some(1)).is_empty());
    }

    #[test]
    fn linha_de_log_sem_negacao_e_ignorada() {
        assert!(extrair_negacoes("lixo\nSandbox: sem formato\n", "x", None).is_empty());
        assert!(extrair_negacoes("", "x", None).is_empty());
    }

    #[test]
    fn alvo_com_espacos_e_preservado() {
        let log = "2026-12-09 16:30:51.623 E  kernel[0:1] [x] Sandbox: sh(1) deny(1) file-ioctl path:/dev/x ioctl-command:(_IO \"h\" 4)\nm1\n";
        let n = extrair_negacoes(log, "m1", None);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].operacao, "file-ioctl");
        assert_eq!(n[0].alvo, "path:/dev/x ioctl-command:(_IO \"h\" 4)");
    }

    // --- Política de coleta ------------------------------------------

    fn n(operacao: &str, alvo: &str) -> NegacaoMedida {
        NegacaoMedida {
            processo: "sonda".into(),
            pid: 1,
            operacao: operacao.into(),
            alvo: alvo.into(),
            ocorrencias: 1,
        }
    }

    fn politica() -> PoliticaDeColeta {
        PoliticaDeColeta {
            espera_minima: Duration::from_secs(5),
            teto: Duration::from_secs(30),
            intervalo: Duration::from_millis(1500),
            quietas: 2,
        }
    }

    #[test]
    fn nao_para_na_primeira_resposta_nao_vazia() {
        // Uma resposta não vazia cedo pode estar incompleta (a negação do
        // socket do mDNSResponder chega depois da do /etc/hosts): a
        // política continua até quietude.
        let p = politica();
        let h = vec![vec![n("file-read-data", "/etc/hosts")]];
        assert_eq!(
            p.proximo_passo(Duration::from_secs(2), &h),
            PassoDaColeta::Esperar(p.intervalo)
        );
    }

    #[test]
    fn conjunto_estavel_antes_da_espera_minima_nao_encerra() {
        let p = politica();
        let h = vec![
            vec![n("file-read-data", "/a")],
            vec![n("file-read-data", "/a")],
        ];
        assert_eq!(
            p.proximo_passo(Duration::from_secs(3), &h),
            PassoDaColeta::Esperar(p.intervalo)
        );
    }

    #[test]
    fn quietude_depois_da_espera_minima_encerra() {
        let p = politica();
        let h = vec![
            vec![n("file-read-data", "/a")],
            vec![n("file-read-data", "/a")],
        ];
        assert_eq!(
            p.proximo_passo(Duration::from_secs(6), &h),
            PassoDaColeta::Encerrar
        );
    }

    #[test]
    fn resposta_vazia_estavel_tambem_e_quietude() {
        // Um comando que não gerou negação nenhuma não espera o teto.
        let p = politica();
        let h = vec![Vec::new(), Vec::new()];
        assert_eq!(
            p.proximo_passo(Duration::from_secs(6), &h),
            PassoDaColeta::Encerrar
        );
    }

    #[test]
    fn conjunto_que_cresce_nao_e_quietude() {
        let p = politica();
        let h = vec![
            vec![n("file-read-data", "/etc/hosts")],
            vec![
                n("file-read-data", "/etc/hosts"),
                n("network-outbound", "mDNS"),
            ],
        ];
        assert_eq!(
            p.proximo_passo(Duration::from_secs(10), &h),
            PassoDaColeta::Esperar(p.intervalo)
        );
    }

    #[test]
    fn teto_encerra_mesmo_sem_quietude() {
        let p = politica();
        let h = vec![vec![], vec![n("file-read-data", "/a")]];
        assert_eq!(
            p.proximo_passo(Duration::from_secs(30), &h),
            PassoDaColeta::Encerrar
        );
        assert_eq!(
            p.proximo_passo(Duration::from_secs(60), &[]),
            PassoDaColeta::Encerrar
        );
    }

    #[test]
    fn mesmo_conjunto_ignora_ordem_e_soma_ocorrencias() {
        let a = vec![n("file-read-data", "/a"), n("mach-lookup", "x")];
        let mut b = vec![n("mach-lookup", "x"), n("file-read-data", "/a")];
        assert!(mesmo_conjunto(&a, &b));
        b[0].ocorrencias = 2;
        assert!(!mesmo_conjunto(&a, &b));
    }
}
