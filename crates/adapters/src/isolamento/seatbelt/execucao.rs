//! Execução sob o Seatbelt (só macOS): arquivo do perfil, validação de
//! carga, comando sob `sandbox-exec` e coleta de negações (TSR 7.4).
//!
//! # Arquivo
//!
//! `<dados>/sessoes/<id>/perfil.sb`, permissão 600, apagado ao encerrar
//! (e, por garantia, ao descartar o [`PerfilEmDisco`]). O diretório da
//! sessão fica dentro da pasta de dados do app, que o perfil nega por
//! inteiro: o arquivo não é alcançável pelo processo isolado.
//!
//! # Carga
//!
//! Antes de iniciar o harness, o app roda `sandbox-exec -f <perfil>
//! /usr/bin/true`. Se o `sandbox-exec` recusa o perfil (erro de sintaxe, IP
//! literal em regra de rede, porta inválida) o erro é
//! [`ErroDeExecucao::PerfilRecusado`], distinto de
//! [`ErroDeExecucao::ProvaDeCargaFalhou`] (o perfil carregou, mas o comando
//! de prova não rodou sob ele). Nos dois casos a sessão não abre.

use std::ffi::OsStr;
use std::fmt;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use std::sync::atomic::{AtomicBool, Ordering};

use super::gerador::PerfilGerado;
use super::medicao::{NegacaoMedida, PassoDaColeta, PoliticaDeMedicao, extrair_negacoes};

const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";
const COMANDO_LOG: &str = "/usr/bin/log";
const COMANDO_DE_PROVA: &str = "/usr/bin/true";
/// Código com que o `sandbox-exec` sai quando recusa o perfil (EX_DATAERR).
const CODIGO_DE_PERFIL_RECUSADO: i32 = 65;
const NOME_DO_ARQUIVO: &str = "perfil.sb";
const LIMITE_DA_MENSAGEM: usize = 2000;

/// Falhas da execução sob o Seatbelt. Cada uma nomeia o que falhou (CA1).
#[derive(Debug)]
pub enum ErroDeExecucao {
    /// Falha de disco ou de processo, com a ação que se tentava.
    Io {
        acao: &'static str,
        fonte: io::Error,
    },
    /// O `sandbox-exec` recusou o perfil na carga. A sessão não abre.
    PerfilRecusado { mensagem: String },
    /// O perfil carregou, mas o comando de prova não rodou sob ele.
    ProvaDeCargaFalhou {
        codigo: Option<i32>,
        mensagem: String,
    },
    /// Pedido de medição num perfil gerado sem o marcador de medição.
    PerfilSemMarcador,
    /// O `log stream` não respondeu ou morreu durante a coleta: não dá
    /// para afirmar nada sobre as negações (distinto de "nenhuma negação
    /// encontrada", que é um `log` saudável com coleta vazia).
    LogIndisponivel { mensagem: String },
}

impl fmt::Display for ErroDeExecucao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { acao, fonte } => write!(f, "falha ao {acao}: {fonte}"),
            Self::PerfilRecusado { mensagem } => {
                write!(f, "o sandbox-exec recusou o perfil na carga: {mensagem}")
            }
            Self::ProvaDeCargaFalhou { codigo, mensagem } => write!(
                f,
                "o perfil carregou, mas o comando de prova falhou (código {codigo:?}): {mensagem}"
            ),
            Self::PerfilSemMarcador => write!(
                f,
                "o perfil não foi gerado em modo de medição (falta o marcador)"
            ),
            Self::LogIndisponivel { mensagem } => write!(
                f,
                "o log do sistema não respondeu durante a coleta da medição: {mensagem}"
            ),
        }
    }
}

impl std::error::Error for ErroDeExecucao {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { fonte, .. } => Some(fonte),
            _ => None,
        }
    }
}

fn io_erro(acao: &'static str) -> impl FnOnce(io::Error) -> ErroDeExecucao {
    move |fonte| ErroDeExecucao::Io { acao, fonte }
}

fn limitar(texto: &str) -> String {
    let texto = texto.trim();
    if texto.chars().count() <= LIMITE_DA_MENSAGEM {
        texto.to_string()
    } else {
        let mut cortado: String = texto.chars().take(LIMITE_DA_MENSAGEM).collect();
        cortado.push_str("...");
        cortado
    }
}

/// Resultado de rodar um comando em modo de medição.
#[derive(Debug)]
pub struct ExecucaoMedida {
    pub saida: Output,
    /// Negações do perfil medido, na ordem do primeiro aparecimento.
    pub negacoes: Vec<NegacaoMedida>,
}

/// Perfil escrito em disco. Apaga o arquivo ao ser descartado.
#[derive(Debug)]
pub struct PerfilEmDisco {
    caminho: PathBuf,
    marcador: Option<String>,
    apagado: bool,
}

impl PerfilEmDisco {
    /// Escreve `<dir_da_sessao>/perfil.sb` com permissão 600. Cria o
    /// diretório (permissão 700) se faltar e substitui um arquivo antigo
    /// de mesmo nome (sobra de uma sessão que caiu).
    pub fn escrever(dir_da_sessao: &Path, perfil: &PerfilGerado) -> Result<Self, ErroDeExecucao> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir_da_sessao)
            .map_err(io_erro("criar o diretório da sessão"))?;
        let caminho = dir_da_sessao.join(NOME_DO_ARQUIVO);
        // `remove_file` apaga o link, nunca o alvo: um link plantado no
        // lugar do arquivo não redireciona a escrita.
        match fs::remove_file(&caminho) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_erro("apagar o perfil antigo")(e)),
        }
        let mut arquivo = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&caminho)
            .map_err(io_erro("criar o arquivo do perfil"))?;
        arquivo
            .write_all(perfil.texto.as_bytes())
            .map_err(io_erro("escrever o perfil"))?;
        arquivo.flush().map_err(io_erro("gravar o perfil"))?;
        // Garante 600 mesmo que a máscara de criação do processo difira.
        fs::set_permissions(&caminho, fs::Permissions::from_mode(0o600))
            .map_err(io_erro("ajustar a permissão do perfil"))?;
        Ok(Self {
            caminho,
            marcador: perfil.marcador_de_medicao.clone(),
            apagado: false,
        })
    }

    #[must_use]
    pub fn caminho(&self) -> &Path {
        &self.caminho
    }

    /// Valida a carga: `sandbox-exec -f <perfil> /usr/bin/true`.
    ///
    /// Ambiente limpo, sem entrada. Devolve [`ErroDeExecucao::PerfilRecusado`]
    /// quando o `sandbox-exec` recusa o perfil.
    pub fn validar_carga(&self) -> Result<(), ErroDeExecucao> {
        let saida = Command::new(SANDBOX_EXEC)
            .arg("-f")
            .arg(&self.caminho)
            .arg(COMANDO_DE_PROVA)
            .env_clear()
            .stdin(Stdio::null())
            .output()
            .map_err(io_erro("executar o sandbox-exec"))?;
        if saida.status.success() {
            return Ok(());
        }
        let mensagem = limitar(&String::from_utf8_lossy(&saida.stderr));
        let codigo = saida.status.code();
        if codigo == Some(CODIGO_DE_PERFIL_RECUSADO) {
            return Err(ErroDeExecucao::PerfilRecusado { mensagem });
        }
        Err(ErroDeExecucao::ProvaDeCargaFalhou { codigo, mensagem })
    }

    /// Comando `sandbox-exec -f <perfil> <programa> <args...>`. Quem chama
    /// define ambiente, diretório de trabalho e `stdio` (o ambiente do
    /// harness é da SD-05).
    pub fn comando<I, S>(&self, programa: impl AsRef<OsStr>, argumentos: I) -> Command
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        let mut comando = Command::new(SANDBOX_EXEC);
        comando
            .arg("-f")
            .arg(&self.caminho)
            .arg(programa)
            .args(argumentos);
        comando
    }

    /// Roda o comando (montado com [`Self::comando`]) até o fim e coleta as
    /// negações do perfil no log do sistema. Só funciona com perfil gerado
    /// em modo de medição.
    ///
    /// A `politica` é do caller: ela diz o **máximo de execuções** do
    /// comando ([`PoliticaDeMedicao::tentativas`]) e como cada tentativa
    /// espera o log. A reexecução existe porque o relatório de violação
    /// do sandbox pode ser descartado na emissão — uma coleta vazia é
    /// ambígua entre "o comando não foi negado" e "o relatório se perdeu"
    /// (BUG-20261211). O ciclo coletor→comando→quietude fica aqui dentro:
    /// o caller informa o orçamento, não dirige o ciclo. Quem chama
    /// precisa que o comando seja reexecutável quando `tentativas > 1`;
    /// para comandos com efeito colateral use
    /// [`PoliticaDeMedicao::sem_repeticao`].
    ///
    /// A coleta é por `log stream`, não `log show`: o stream recebe cada
    /// relatório ao vivo, enquanto o `show` lê o armazenamento persistido,
    /// que o `logd` despeja com atraso — sob saturação esse atraso passa de
    /// minutos e nenhuma espera razoável o cobre. Um `log` que falha (não
    /// responde ou morre durante a coleta) vira
    /// [`ErroDeExecucao::LogIndisponivel`], nunca um `Ok` com coleta
    /// vazia — evidência ausente não é evidência de ausência.
    pub fn executar_medindo(
        &self,
        mut comando: Command,
        politica: &PoliticaDeMedicao,
    ) -> Result<ExecucaoMedida, ErroDeExecucao> {
        let marcador = self
            .marcador
            .as_deref()
            .ok_or(ErroDeExecucao::PerfilSemMarcador)?;
        let mut tentativa = 0;
        loop {
            tentativa += 1;
            let coletor = ColetorAoVivo::iniciar(marcador)?;
            // `spawn` em vez de `output`: o pid do processo medido atribui
            // as negações no log mesmo quando a linha do marcador se
            // perde (BUG-20261211). Mesma captura do `output()`: stdout e
            // stderr em pipe.
            comando.stdout(Stdio::piped()).stderr(Stdio::piped());
            let filho = comando
                .spawn()
                .map_err(io_erro("executar o comando medido"))?;
            let pid_medido = filho.id();
            let saida = filho
                .wait_with_output()
                .map_err(io_erro("executar o comando medido"))?;
            let negacoes = coletor.aguardar_quietude(pid_medido, &politica.coleta)?;
            let medida = ExecucaoMedida { saida, negacoes };
            if !medida.negacoes.is_empty() || tentativa >= politica.tentativas {
                return Ok(medida);
            }
            thread::sleep(politica.pausa_entre_tentativas);
        }
    }

    /// Apaga o arquivo do perfil (fim da sessão). Já apagado não é erro.
    pub fn encerrar(mut self) -> Result<(), ErroDeExecucao> {
        self.apagar()
    }

    fn apagar(&mut self) -> Result<(), ErroDeExecucao> {
        if self.apagado {
            return Ok(());
        }
        match fs::remove_file(&self.caminho) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_erro("apagar o perfil")(e)),
        }
        self.apagado = true;
        Ok(())
    }
}

impl Drop for PerfilEmDisco {
    fn drop(&mut self) {
        // Sem como reportar erro daqui: o arquivo é 600 e fora do que o
        // perfil libera, e `encerrar` é o caminho que reporta.
        let _ = self.apagar();
    }
}

/// Teto de espera pela linha de prontidão do `log stream`. Sem ela em
/// tempo curto, o consumidor está cego — relatório emitido antes da
/// assinatura ficar ativa não chega — ou o stream está morto.
const TETO_DA_PRONTIDAO: Duration = Duration::from_secs(5);

/// Passo do polling de prontidão e de morte do stream.
const PASSO_DA_OBSERVACAO: Duration = Duration::from_millis(50);

/// Linha que o `log stream` emite no stdout quando a assinatura está
/// ativa (`Filtering the log data using "..."`). É a única evidência de
/// que o consumidor passou a receber relatórios.
const LINHA_DE_PRONTIDAO: &str = "Filtering the log data";

/// Teto do buffer do stream: impede que uma rajada de negações de
/// terceiros (o predicado é amplo) cresça a memória sem limite numa
/// medição longa. Passado do teto, o leitor descarta o que chegar — uma
/// janela de coleta normal fica em dezenas de KB.
const TETO_DO_BUFFER: usize = 4 * 1024 * 1024;

/// Estado observável do `log stream`, atualizado pela thread leitora.
#[derive(Default)]
struct EstadoDoStream {
    /// A linha de prontidão chegou: a assinatura vale daqui em diante.
    pronto: AtomicBool,
    /// O stdout fechou: o processo saiu ou morreu.
    terminou: AtomicBool,
}

/// Coletor ao vivo: um `log stream` com predicado amplo, uma thread
/// drenando o stdout para um buffer compartilhado e outra drenando o
/// stderr (capturado para enriquecer o [`ErroDeExecucao::LogIndisponivel`]
/// e para não deadlockar o pipe quando o processo escreve muito nele).
struct ColetorAoVivo {
    filho: Child,
    buffer: Arc<Mutex<String>>,
    erro: Arc<Mutex<String>>,
    estado: Arc<EstadoDoStream>,
    leitor: thread::JoinHandle<()>,
    dreno_erro: thread::JoinHandle<()>,
    marcador: String,
}

impl ColetorAoVivo {
    /// Sobe o `log stream` real e espera a assinatura ficar ativa antes
    /// de devolver — quem chama roda o comando medido em seguida.
    ///
    /// O predicado assina **todas** as negações, não só as do marcador: a
    /// linha do `with message` pode se perder e a negação do processo
    /// medido chegar sem ela (BUG-20261211). A atribuição pelo marcador e
    /// pelo pid acontece na extração, que filtra o ruído de negações
    /// alheias da máquina — e cobre os descendentes do processo medido,
    /// que têm pid próprio e só são reconhecidos pelo marcador.
    fn iniciar(marcador: &str) -> Result<Self, ErroDeExecucao> {
        let mut comando = Command::new(COMANDO_LOG);
        comando
            .args(["stream", "--style", "compact", "--predicate"])
            .arg("eventMessage contains \"deny\"");
        Self::iniciar_processo(comando, marcador)
    }

    /// Sobe `comando` como se fosse o stream e espera a prontidão.
    /// Separado de [`Self::iniciar`] para os testes subirem um processo
    /// que simula um stream saudável, mudo ou morto.
    fn iniciar_processo(mut comando: Command, marcador: &str) -> Result<Self, ErroDeExecucao> {
        comando
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut filho = comando.spawn().map_err(io_erro("iniciar o log stream"))?;
        let (Some(stdout), Some(stderr)) = (filho.stdout.take(), filho.stderr.take()) else {
            let _ = filho.kill();
            let _ = filho.wait();
            return Err(ErroDeExecucao::LogIndisponivel {
                mensagem: "o log stream subiu sem stdout ou stderr".to_string(),
            });
        };
        let buffer: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        let erro: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        let estado = Arc::new(EstadoDoStream::default());
        let leitor = {
            let destino = Arc::clone(&buffer);
            let estado = Arc::clone(&estado);
            thread::spawn(move || {
                let mut linhas = BufReader::new(stdout);
                let mut linha = String::new();
                while linhas.read_line(&mut linha).unwrap_or(0) > 0 {
                    if linha.contains(LINHA_DE_PRONTIDAO) {
                        estado.pronto.store(true, Ordering::Release);
                    }
                    if let Ok(mut guarda) = destino.lock()
                        && guarda.len() < TETO_DO_BUFFER
                    {
                        guarda.push_str(&linha);
                    }
                    linha.clear();
                }
                estado.terminou.store(true, Ordering::Release);
            })
        };
        let dreno_erro = {
            let destino = Arc::clone(&erro);
            thread::spawn(move || {
                let mut linhas = BufReader::new(stderr);
                let mut linha = String::new();
                while linhas.read_line(&mut linha).unwrap_or(0) > 0 {
                    if let Ok(mut guarda) = destino.lock()
                        && guarda.len() < TETO_DO_BUFFER
                    {
                        guarda.push_str(&linha);
                    }
                    linha.clear();
                }
            })
        };
        let coletor = Self {
            filho,
            buffer,
            erro,
            estado,
            leitor,
            dreno_erro,
            marcador: marcador.to_string(),
        };
        // Prontidão por evidência, não por espera cega: a linha inicial
        // do stream é o que garante que a assinatura está ativa.
        let inicio = Instant::now();
        loop {
            if coletor.estado.pronto.load(Ordering::Acquire) {
                return Ok(coletor);
            }
            if coletor.morto() {
                return Err(
                    coletor.encerrar_com_erro("o log stream morreu antes de assinar as negações")
                );
            }
            if inicio.elapsed() >= TETO_DA_PRONTIDAO {
                return Err(
                    coletor.encerrar_com_erro("o log stream não assinou as negações em tempo")
                );
            }
            thread::sleep(PASSO_DA_OBSERVACAO);
        }
    }

    /// O stream morreu sem o kill intencional do encerramento: o processo
    /// é o único dono da ponta de escrita do stdout, então o EOF (fim da
    /// leitura na thread leitora) marca que ele saiu ou caiu.
    fn morto(&self) -> bool {
        self.estado.terminou.load(Ordering::Acquire)
    }

    /// Encerra o processo e as threads devolvendo [`ErroDeExecucao::LogIndisponivel`].
    fn encerrar_com_erro(self, motivo: &str) -> ErroDeExecucao {
        let Self {
            mut filho,
            erro,
            leitor,
            dreno_erro,
            ..
        } = self;
        let _ = filho.kill();
        let _ = filho.wait();
        let _ = leitor.join();
        let _ = dreno_erro.join();
        let texto = match erro.lock() {
            Ok(guarda) => limitar(&guarda),
            Err(e) => limitar(&e.into_inner()),
        };
        let mensagem = if texto.is_empty() {
            motivo.to_string()
        } else {
            format!("{motivo}: {texto}")
        };
        ErroDeExecucao::LogIndisponivel { mensagem }
    }

    /// Negações extraídas do que o stream já entregou, atribuídas pelo
    /// marcador ou pelo pid do processo medido.
    fn instantaneo(&self, pid_medido: u32) -> Vec<NegacaoMedida> {
        let texto = match self.buffer.lock() {
            Ok(guarda) => guarda.clone(),
            Err(e) => e.into_inner().clone(),
        };
        extrair_negacoes(&texto, &self.marcador, Some(pid_medido))
    }

    /// Espera o conjunto de negações ficar estável (quietude, pela
    /// `politica`), encerra o stream e devolve o resultado final. Um
    /// stream que morre no meio da coleta vira
    /// [`ErroDeExecucao::LogIndisponivel`] — o que ele capturou antes de
    /// morrer é parcial e não pode ser devolvido como se fosse completo.
    fn aguardar_quietude(
        self,
        pid_medido: u32,
        politica: &super::medicao::PoliticaDeColeta,
    ) -> Result<Vec<NegacaoMedida>, ErroDeExecucao> {
        let inicio = Instant::now();
        let mut historico: Vec<Vec<NegacaoMedida>> = Vec::new();
        loop {
            if self.morto() {
                return Err(self.encerrar_com_erro("o log stream morreu durante a coleta"));
            }
            historico.push(self.instantaneo(pid_medido));
            match politica.proximo_passo(inicio.elapsed(), &historico) {
                PassoDaColeta::Encerrar => break,
                PassoDaColeta::Esperar(espera) => thread::sleep(espera),
            }
        }
        let Self {
            mut filho,
            buffer,
            leitor,
            dreno_erro,
            marcador,
            ..
        } = self;
        let _ = filho.kill();
        let _ = filho.wait();
        let _ = leitor.join();
        let _ = dreno_erro.join();
        let texto = match buffer.lock() {
            Ok(guarda) => guarda.clone(),
            Err(e) => e.into_inner().clone(),
        };
        Ok(extrair_negacoes(&texto, &marcador, Some(pid_medido)))
    }
}

#[cfg(test)]
mod testes {
    use std::process::Command;
    use std::time::Duration;

    use super::{ColetorAoVivo, ErroDeExecucao};
    use crate::isolamento::seatbelt::medicao::PoliticaDeColeta;

    fn comando_shell(script: &str) -> Command {
        let mut c = Command::new("/bin/sh");
        c.arg("-c").arg(script);
        c
    }

    fn politica_rapida() -> PoliticaDeColeta {
        PoliticaDeColeta {
            espera_minima: Duration::from_secs(2),
            teto: Duration::from_secs(10),
            intervalo: Duration::from_millis(100),
            quietas: 2,
        }
    }

    #[test]
    fn stream_que_morre_sem_assinar_e_log_indisponivel() {
        // Processo que sai sem emitir a linha de prontidão: o EOF marca a
        // morte e o erro é LogIndisponivel, nunca um coletor "saudável".
        let r = ColetorAoVivo::iniciar_processo(comando_shell("exit 1"), "m1");
        assert!(matches!(
            r.map(|_| ()),
            Err(ErroDeExecucao::LogIndisponivel { .. })
        ));
    }

    #[test]
    fn stream_que_morre_durante_a_coleta_vira_erro_nao_vazio() {
        // Assina e morre logo depois: a coleta não pode devolver o
        // conjunto parcial como se fosse completo (F-01 do BUG-20261211).
        let coletor = ColetorAoVivo::iniciar_processo(
            comando_shell(
                "echo 'Filtering the log data'; sleep 0.2; echo 'logd falhou' >&2; exit 1",
            ),
            "m1",
        )
        .expect("assinou");
        let r = coletor.aguardar_quietude(1, &politica_rapida());
        match r {
            Err(ErroDeExecucao::LogIndisponivel { mensagem }) => {
                assert!(mensagem.contains("morreu durante a coleta"), "{mensagem}");
                assert!(mensagem.contains("logd falhou"), "{mensagem}");
            }
            _ => panic!("stream morto tinha que ser LogIndisponivel"),
        }
    }

    #[test]
    fn stream_saudavel_completa_a_coleta() {
        // `exec sleep` substitui o shell: o processo que segura o pipe é o
        // próprio `sleep`, então o kill intencional do encerramento fecha
        // o stdout na hora (sem `exec`, o `sleep` ficaria órfão segurando
        // o pipe e o join do leitor esperaria os 30 s).
        let coletor = ColetorAoVivo::iniciar_processo(
            comando_shell("echo 'Filtering the log data'; exec sleep 30"),
            "m1",
        )
        .expect("assinou");
        let negacoes = coletor
            .aguardar_quietude(1, &politica_rapida())
            .expect("coleta");
        assert!(negacoes.is_empty());
    }
}
