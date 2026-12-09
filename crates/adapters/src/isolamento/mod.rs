//! Isolamento do processo do harness.
//!
//! No macOS o isolamento é o Seatbelt (`sandbox-exec`, ADR 8.1). Fora do
//! macOS o adaptador de sessão devolve "não suportado" (CA63) e nada daqui
//! é executado; o gerador do perfil, porém, é puro e compila em qualquer
//! sistema.

pub mod seatbelt;
