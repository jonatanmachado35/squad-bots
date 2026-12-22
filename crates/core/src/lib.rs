//! Núcleo do produto: portas (traits), entidades e regras de domínio.
//!
//! Este crate não depende de nenhum adaptador concreto nem do Tauri. Não faz
//! I/O, não abre rede nem processo, não usa runtime assíncrono (só
//! `std::thread` e `std::sync::mpsc`) e não conhece biblioteca de JSON nem
//! tipo de protocolo de agent: quem fala o protocolo é um adaptador.
//!
//! Módulos da sessão sob demanda (TSR `tsr-20261209-sob-demanda`, seção 6.1):
//!
//! - [`sessao`]: porta [`sessao::SessaoDeAgent`] e tipos de domínio;
//!   [`sessao::controlador`] (máquina de estados da spec 3.6) e
//!   [`sessao::publicacao`] (aviso de comando de publicação);
//! - [`catalogo`]: descrição de harness vista pelo domínio;
//! - [`consumo`]: limite diário de turnos (CA64), portas de relógio e de
//!   armazenamento;
//! - [`segredo`]: texto sensível com `Debug` e `Display` mascarados;
//! - [`projeto`]: identificador e modo de autenticação (usados pela
//!   sessão e pelo consumo), mais o cadastro completo e a validação da
//!   pasta (SD-02): [`projeto::sob_demanda`] e [`projeto::pasta`];
//! - `falsos` (feature `falsos`): duplos de teste.

pub mod catalogo;
pub mod consumo;
pub mod projeto;
pub mod segredo;
pub mod sessao;

#[cfg(any(test, feature = "falsos"))]
pub mod falsos;
