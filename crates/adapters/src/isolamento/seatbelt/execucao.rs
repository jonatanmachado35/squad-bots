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
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use super::gerador::PerfilGerado;
use super::medicao::{NegacaoMedida, extrair_negacoes, predicado_do_log};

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
    pub fn executar_medindo(&self, mut comando: Command) -> Result<ExecucaoMedida, ErroDeExecucao> {
        let marcador = self
            .marcador
            .as_deref()
            .ok_or(ErroDeExecucao::PerfilSemMarcador)?;
        let inicio = Instant::now();
        let saida = comando
            .output()
            .map_err(io_erro("executar o comando medido"))?;
        // O kernel grava no log de forma assíncrona: dá um instante e, se
        // não veio nada, tenta mais uma vez.
        let janela = inicio.elapsed().as_secs() + 5;
        let mut negacoes = Vec::new();
        for espera in [Duration::from_millis(1500), Duration::from_secs(3)] {
            thread::sleep(espera);
            negacoes = ler_negacoes_do_log(marcador, janela + espera.as_secs())?;
            if !negacoes.is_empty() {
                break;
            }
        }
        Ok(ExecucaoMedida { saida, negacoes })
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

/// `log show` dos últimos `segundos`, filtrado pelo marcador.
fn ler_negacoes_do_log(
    marcador: &str,
    segundos: u64,
) -> Result<Vec<NegacaoMedida>, ErroDeExecucao> {
    let saida = Command::new(COMANDO_LOG)
        .args(["show", "--style", "compact", "--last"])
        .arg(format!("{}s", segundos.max(1)))
        .arg("--predicate")
        .arg(predicado_do_log(marcador))
        .env_clear()
        .stdin(Stdio::null())
        .output()
        .map_err(io_erro("ler o log do sistema"))?;
    Ok(extrair_negacoes(
        &String::from_utf8_lossy(&saida.stdout),
        marcador,
    ))
}
