//! Abstração do processo do harness para o cliente ACP.
//!
//! O cliente é portátil: ele fala com o filho por canais e pede o
//! encerramento a esta abstração. Quem decide **como** o processo nasce
//! (comando, `sandbox-exec`, ambiente fechado) é quem monta a sessão —
//! nesta tarefa, os testes; no produto, a fábrica `sessao_macos`.
//!
//! Duas implementações:
//!
//! - [`FilhoSimples`]: um `std::process::Child` comum. O encerramento é
//!   `kill` + `wait`, **sem** a ordem do TSR 7.5 nem o rastreio de
//!   descendentes — uso restrito aos testes de protocolo (roteiros do
//!   `acp_harness_falso` que não criam processos).
//! - `FilhoRastreado` (só macOS): `ProcessoDoHarness` mais
//!   `RastreadorDeDescendentes`, cujo encerramento aplica a ordem exata
//!   do TSR 7.5 (stdin, `SIGTERM`/`SIGKILL` ao grupo, descendentes
//!   registrados). É a implementação que a fábrica de sessão usa.

use std::io::{self, Read, Write};
use std::process::Child;

use squad_core::sessao::RelatorioDeEncerramento;

/// Os três canais do filho, retirados uma única vez para o transporte.
pub struct Canais {
    pub entrada: Box<dyn Write + Send>,
    pub saida: Box<dyn Read + Send>,
    pub erro: Box<dyn Read + Send>,
}

/// O processo do harness visto pelo cliente.
pub trait FilhoDoHarness: Send {
    /// Entrega os três canais. Chamado uma única vez, na abertura.
    fn canais(&mut self) -> io::Result<Canais>;

    /// Encerra o processo e o que ele deixou; relata o que restou (CA50).
    fn encerrar(&mut self) -> RelatorioDeEncerramento;
}

/// Um `std::process::Child` comum. Ver a documentação do módulo para a
/// restrição de uso.
pub struct FilhoSimples {
    filho: Child,
}

impl FilhoSimples {
    /// Cria a partir de um `Child` com os três pipes abertos.
    pub fn novo(filho: Child) -> Self {
        Self { filho }
    }
}

fn tirar<T>(opt: Option<T>, nome: &'static str) -> io::Result<T> {
    opt.ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, nome))
}

impl FilhoDoHarness for FilhoSimples {
    fn canais(&mut self) -> io::Result<Canais> {
        Ok(Canais {
            entrada: Box::new(tirar(self.filho.stdin.take(), "stdin do filho não aberto")?),
            saida: Box::new(tirar(
                self.filho.stdout.take(),
                "stdout do filho não aberto",
            )?),
            erro: Box::new(tirar(
                self.filho.stderr.take(),
                "stderr do filho não aberto",
            )?),
        })
    }

    fn encerrar(&mut self) -> RelatorioDeEncerramento {
        // Sem killpg nem rastreio: esta implementação é para os testes de
        // protocolo, cujos roteiros não criam processos filhos.
        let _ = self.filho.kill();
        let _ = self.filho.wait();
        RelatorioDeEncerramento::default()
    }
}

/// `ProcessoDoHarness` mais `RastreadorDeDescendentes` (TSR 7.5), só macOS.
#[cfg(target_os = "macos")]
pub struct FilhoRastreado {
    processo: crate::processo::lancamento::ProcessoDoHarness,
    rastreador: Option<crate::processo::rastreio::RastreadorDeDescendentes>,
}

#[cfg(target_os = "macos")]
impl FilhoRastreado {
    /// Começa a vigiar os descendentes já no lançamento (risco R5).
    pub fn novo(processo: crate::processo::lancamento::ProcessoDoHarness) -> Self {
        let rastreador =
            crate::processo::rastreio::RastreadorDeDescendentes::vigiar(processo.pid());
        Self {
            processo,
            rastreador: Some(rastreador),
        }
    }
}

#[cfg(target_os = "macos")]
impl FilhoDoHarness for FilhoRastreado {
    fn canais(&mut self) -> io::Result<Canais> {
        let filho = self.processo.filho();
        Ok(Canais {
            entrada: Box::new(tirar(filho.stdin.take(), "stdin do harness não aberto")?),
            saida: Box::new(tirar(filho.stdout.take(), "stdout do harness não aberto")?),
            erro: Box::new(tirar(filho.stderr.take(), "stderr do harness não aberto")?),
        })
    }

    fn encerrar(&mut self) -> RelatorioDeEncerramento {
        let conhecidos = self.rastreador.take().map_or_else(Vec::new, |r| r.parar());
        crate::processo::encerramento::encerrar(&mut self.processo, &conhecidos)
    }
}
