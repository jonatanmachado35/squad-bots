//! Perfis de harness (TSR 6.2, 7.2).
//!
//! O perfil é o **dado** que parametriza o cliente ACP genérico
//! (`crate::acp::cliente::ClienteAcp`) e, nas tarefas seguintes, a
//! localização do binário, a versão medida e a preparação obrigatória.
//! Nesta tarefa (SD-06) o perfil traz só o que o protocolo precisa: os
//! três perfis reais, como dado medido, entram na SD-07.
//!
//! - [`preparacao_acp`] (SD-08, T-14): instalação do adaptador ACP do
//!   Claude Code fixado pelo lock — manifestos em
//!   `<dados>/harness/claude-code/<versão>/`, script `npm ci
//!   --ignore-scripts` no Terminal com ambiente limpo, conferência das
//!   versões instaladas e a regra de licenças do lock (CA27).

pub mod perfil;
pub mod preparacao_acp;
