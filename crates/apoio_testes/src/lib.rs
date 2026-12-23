//! Apoio a testes de integração (TSR 6.3). Nunca é dependência do `app`.
//!
//! - [`sonda`]: as tentativas da `sonda_isolamento` e o formato de saída,
//!   legível por máquina, que os testes interpretam.
//! - [`harness_falso`]: as operações do `acp_harness_falso` (SD-05, parte
//!   de processo e ambiente).
//! - [`protocolo_falso`]: a parte de protocolo ACP do `acp_harness_falso`
//!   (SD-06): JSON-RPC 2.0 por linha sobre o próprio stdio.
//! - [`perfil_falso`]: o `PerfilDeHarness` do falso, usado pelos testes
//!   de protocolo.

pub mod harness_falso;
pub mod perfil_falso;
pub mod protocolo_falso;
pub mod sonda;
