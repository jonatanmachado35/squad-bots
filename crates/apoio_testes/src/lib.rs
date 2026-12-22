//! Apoio a testes de integração (TSR 6.3). Nunca é dependência do `app`.
//!
//! - [`sonda`]: as tentativas da `sonda_isolamento` e o formato de saída,
//!   legível por máquina, que os testes interpretam.
//! - [`harness_falso`]: as operações do `acp_harness_falso` (SD-05, parte
//!   de processo e ambiente).

pub mod harness_falso;
pub mod sonda;
