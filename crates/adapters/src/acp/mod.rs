//! Cliente ACP próprio (TSR 7.1, T-3).
//!
//! JSON-RPC 2.0, uma mensagem por linha, sobre o stdin/stdout do processo
//! do harness. Sem crate de protocolo e sem runtime assíncrono: só
//! `std::thread` e canais (T-2).
//!
//! - [`mensagens`]: structs `serde` só dos métodos usados; campos
//!   desconhecidos e `_meta` são ignorados.
//! - [`transporte`]: enquadramento por linha, thread leitora e escritora,
//!   stderr em anel de memória.
//! - [`filho`]: a abstração do processo (`FilhoDoHarness`) que permite ao
//!   cliente ser portátil; a composição com `processo::lancamento` +
//!   rastreio + encerramento é macOS (`FilhoRastreado`).
//! - [`cliente`]: `ClienteAcp`, implementação genérica de
//!   `SessaoDeAgent` parametrizada por `harness::perfil::PerfilDeHarness`.

pub mod cliente;
pub mod filho;
pub mod mensagens;
pub mod transporte;
