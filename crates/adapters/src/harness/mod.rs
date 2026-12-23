//! Perfis de harness (TSR 6.2, 7.2) — a SD-07 completa o conjunto.
//!
//! O perfil é o **dado** que parametriza o cliente ACP genérico
//! (`crate::acp::cliente::ClienteAcp`) e a montagem da sessão:
//! localização do binário, conferência de versão (CA61), preparação
//! obrigatória (CA58) e o que sobe em cada sistema (CA63).
//!
//! - [`perfil`]: o `PerfilDeHarness` completo (16 itens + campos "Mais").
//! - [`claude_code`], [`opencode`], [`devin`]: os três perfis reais, como
//!   dado medido (spike ACP de 2026-12-08 + medição desta tarefa).
//! - [`localizacao`]: busca do binário pelos candidatos do perfil.
//! - [`versao`]: conferência da versão instalada contra a lista medida.
//! - [`preparacao`]: escrita e conferência dos arquivos fixos (CA58).
//! - [`sessao_nao_suportada`]: o adaptador fora do macOS — compila e
//!   nunca sobe processo.
//! - [`preparacao_acp`] (SD-08, T-14): instalação do adaptador ACP do
//!   Claude Code fixado pelo lock — manifestos em
//!   `<dados>/harness/claude-code/<versão>/`, script `npm ci
//!   --ignore-scripts` no Terminal com ambiente limpo, conferência das
//!   versões instaladas e a regra de licenças do lock (CA27).

pub mod claude_code;
pub mod devin;
pub mod localizacao;
pub mod opencode;
pub mod perfil;
pub mod preparacao;
pub mod preparacao_acp;
pub mod sessao_nao_suportada;
pub mod versao;
