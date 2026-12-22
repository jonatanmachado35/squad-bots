//! Processo do harness (TSR 7.5): ambiente em lista fechada, grupo de
//! processos próprio, rastreio de descendentes, encerramento sem resíduo
//! e a conferência 4 (CA32).
//!
//! - [`ambiente`]: montagem do ambiente explícito (`env_clear` mais a
//!   lista do TSR 7.5; CA31, CA51). Puro, portátil.
//! - [`conferencia`]: conferência 4 — o app lê só os **nomes** do próprio
//!   ambiente e recusa abrir se houver nome da família de credencial do
//!   perfil sem provedor endereço e chave cadastrado (CA32). Portátil.
//! - `lancamento` (só macOS): `sandbox-exec` já montado por
//!   `PerfilEmDisco::comando`, `current_dir` na pasta, `env_clear()`,
//!   stdio em pipe e `process_group(0)`.
//! - `rastreio` (só macOS): descendentes via libproc (PID + instante de
//!   início, risco R5), amostrados a cada 1 s por uma thread.
//! - `encerramento` (só macOS): fecha stdin, `SIGTERM` ao grupo, espera
//!   3 s, `SIGKILL` ao grupo e aos descendentes registrados ainda vivos
//!   com o mesmo instante; devolve o `RelatorioDeEncerramento` (CA50).

pub mod ambiente;
pub mod conferencia;

#[cfg(target_os = "macos")]
pub mod encerramento;
#[cfg(target_os = "macos")]
pub mod lancamento;
#[cfg(target_os = "macos")]
pub mod rastreio;
