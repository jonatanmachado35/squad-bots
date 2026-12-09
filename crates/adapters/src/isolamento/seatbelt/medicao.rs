//! Modo de medição: leitura das negações do Seatbelt no log do sistema.
//!
//! O `sandbox-exec` não imprime nada quando nega: o processo recebe `EPERM`
//! ou aborta, e a única fonte prática de diagnóstico é o log do kernel
//! (método do spike ACP: `log show --predicate 'eventMessage contains
//! "deny"'`). O modo de medição liga, no gerador, um marcador único na
//! regra `(deny default ...)`: o kernel acrescenta esse texto a cada
//! negação do perfil, e o log filtrado pelo marcador traz só as negações
//! **daquele** perfil, inclusive de processos descendentes, sem o ruído de
//! outros processos da máquina.
//!
//! Este módulo é a parte pura (analisa o texto do log) e por isso roda em
//! qualquer sistema. Quem chama o `log show` é o módulo `execucao`. A
//! medição só serve para preencher o item 5 de cada perfil de harness
//! (caminhos e serviços `mach-lookup` mínimos, risco R1) e só é exposta ao
//! `squad_conformidade`: o produto nunca roda em modo de medição.

use std::collections::BTreeMap;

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

/// Predicado do `log show` que seleciona só as negações do perfil medido.
#[must_use]
pub fn predicado_do_log(marcador: &str) -> String {
    format!("eventMessage contains \"{marcador}\"")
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

/// Extrai do texto do `log show --style compact` as negações cujo registro
/// carrega o `marcador` (na própria linha ou nas linhas seguintes do mesmo
/// registro), na ordem do primeiro aparecimento.
#[must_use]
pub fn extrair_negacoes(saida_do_log: &str, marcador: &str) -> Vec<NegacaoMedida> {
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
        let mut tem_marcador = linha.contains(marcador);
        let mut j = i;
        while j < linhas.len() && !comeca_com_data(linhas[j]) {
            tem_marcador |= linhas[j].contains(marcador);
            j += 1;
        }
        if !tem_marcador {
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
        let n = extrair_negacoes(LOG, "squad-med-123");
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
        let n = extrair_negacoes(LOG, "squad-med-123");
        assert_eq!(n[1].ocorrencias, 2);
        assert_eq!(n[1].pid, 98052);
        assert_eq!(n[0].ocorrencias, 1);
    }

    #[test]
    fn marcador_diferente_nao_pega_negacao_alheia() {
        assert_eq!(extrair_negacoes(LOG, "squad-outra-medida").len(), 1);
        assert!(extrair_negacoes(LOG, "nao-existe").is_empty());
    }

    #[test]
    fn linha_de_log_sem_negacao_e_ignorada() {
        assert!(extrair_negacoes("lixo\nSandbox: sem formato\n", "x").is_empty());
        assert!(extrair_negacoes("", "x").is_empty());
    }

    #[test]
    fn alvo_com_espacos_e_preservado() {
        let log = "2026-12-09 16:30:51.623 E  kernel[0:1] [x] Sandbox: sh(1) deny(1) file-ioctl path:/dev/x ioctl-command:(_IO \"h\" 4)\nm1\n";
        let n = extrair_negacoes(log, "m1");
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].operacao, "file-ioctl");
        assert_eq!(n[0].alvo, "path:/dev/x ioctl-command:(_IO \"h\" 4)");
    }

    #[test]
    fn predicado_filtra_pelo_marcador() {
        assert_eq!(
            predicado_do_log("squad-1"),
            "eventMessage contains \"squad-1\""
        );
    }
}
