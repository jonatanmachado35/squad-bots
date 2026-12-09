//! Seatbelt: perfil SBPL em negação por padrão (TSR 7.4).
//!
//! - [`gerador`]: texto do perfil a partir de uma struct de entrada. Puro,
//!   sem I/O, portátil (testado nos três sistemas).
//! - [`medicao`]: leitura das negações no log do sistema (parte pura, o
//!   analisador do texto do log; também portátil).
//! - `execucao` (só macOS): escreve o `perfil.sb`, valida a carga com o
//!   `sandbox-exec`, roda comandos sob o perfil e coleta negações.

pub mod gerador;
pub mod medicao;

#[cfg(target_os = "macos")]
pub mod execucao;
