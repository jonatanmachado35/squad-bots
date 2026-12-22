//! Lançamento do processo do harness (TSR 7.5), só macOS.
//!
//! `/usr/bin/sandbox-exec -f <perfil> <binário> <args do perfil>`, com
//! `current_dir` na pasta do projeto, `env_clear()` seguido da lista
//! fechada de [`crate::processo::ambiente`], stdin/stdout/stderr em pipe
//! e `process_group(0)`: o processo nasce líder de um grupo novo, o que
//! permite `killpg` no encerramento (CA50).
//!
//! O `Command` chega já montado por quem chama — normalmente por
//! `isolamento::seatbelt::execucao::PerfilEmDisco::comando` — porque este
//! módulo não escolhe programa nem argumentos: isso é do perfil do
//! harness e do isolamento.

use std::fmt;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use std::os::unix::process::CommandExt;

/// Falha ao lançar o processo. Nomeia a ação (CA1).
#[derive(Debug)]
pub enum ErroDeProcesso {
    Io {
        acao: &'static str,
        fonte: io::Error,
    },
}

impl fmt::Display for ErroDeProcesso {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { acao, fonte } => write!(f, "falha ao {acao}: {fonte}"),
        }
    }
}

impl std::error::Error for ErroDeProcesso {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { fonte, .. } => Some(fonte),
        }
    }
}

fn io_erro(acao: &'static str) -> impl FnOnce(io::Error) -> ErroDeProcesso {
    move |fonte| ErroDeProcesso::Io { acao, fonte }
}

/// O processo do harness, lançado num grupo de processos próprio.
///
/// O pid do filho é também o pgid do grupo (`process_group(0)`), que é
/// o que [`crate::processo::encerramento`] usa para o `killpg`.
pub struct ProcessoDoHarness {
    filho: Child,
}

impl ProcessoDoHarness {
    /// Aplica o ambiente fechado, o diretório de trabalho, os pipes e o
    /// grupo novo ao `comando` recebido, e lança.
    ///
    /// `ambiente` é a saída de
    /// [`crate::processo::ambiente::montar_ambiente`]; `diretorio` é a
    /// pasta canônica do projeto.
    pub fn iniciar(
        comando: &mut Command,
        ambiente: &[(String, String)],
        diretorio: &Path,
    ) -> Result<Self, ErroDeProcesso> {
        comando
            .env_clear()
            .envs(ambiente.iter().map(|(n, v)| (n.as_str(), v.as_str())))
            .current_dir(diretorio)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0);
        let filho = comando
            .spawn()
            .map_err(io_erro("lançar o processo do harness"))?;
        Ok(Self { filho })
    }

    /// Pid do processo (e pgid do grupo).
    ///
    /// `Child::id` nunca devolve 0 e o pid do sistema cabe em `i32`; o
    /// fallback `i32::MAX` é um pid impossível — se a conversão falhasse
    /// um dia, `killpg(i32::MAX)` daria `ESRCH` em vez de `killpg(0)`
    /// sinalizar o grupo do próprio app.
    #[must_use]
    pub fn pid(&self) -> i32 {
        i32::try_from(self.filho.id()).unwrap_or(i32::MAX)
    }

    #[must_use]
    pub fn filho(&mut self) -> &mut Child {
        &mut self.filho
    }

    pub fn stdin(&mut self) -> Option<&mut ChildStdin> {
        self.filho.stdin.as_mut()
    }

    pub fn stdout(&mut self) -> Option<&mut ChildStdout> {
        self.filho.stdout.as_mut()
    }

    /// Fecha o stdin do processo (primeiro passo do encerramento, TSR
    /// 7.5). Idempotente.
    pub fn fechar_entrada(&mut self) {
        drop(self.filho.stdin.take());
    }

    /// Escreve no stdin, se ainda aberto.
    pub fn escrever(&mut self, dados: &[u8]) -> io::Result<()> {
        match self.filho.stdin.as_mut() {
            Some(entrada) => entrada.write_all(dados),
            None => Err(io::Error::new(io::ErrorKind::BrokenPipe, "stdin fechado")),
        }
    }

    /// Lê do stdout até o fim. Chamador decide o que fazer com o texto.
    pub fn ler_saida(&mut self) -> io::Result<Vec<u8>> {
        let mut dados = Vec::new();
        if let Some(saida) = self.filho.stdout.as_mut() {
            saida.read_to_end(&mut dados)?;
        }
        Ok(dados)
    }

    /// Espera o processo terminar e devolve a saída capturada (stdout e
    /// stderr, como `Child::wait_with_output`).
    pub fn esperar_com_saida(self) -> io::Result<std::process::Output> {
        self.filho.wait_with_output()
    }
}
