//! `git` local: leituras e escritas na pasta do projeto feitas pelo app,
//! sempre com ambiente limpo (sem `HOME`, `GIT_CONFIG_NOSYSTEM=1`,
//! `GIT_CONFIG_GLOBAL` num arquivo vazio garantido pelo app e
//! `GIT_TERMINAL_PROMPT=0`).
//!
//! - [`quarentena`]: repositório nu de quarentena de push (TSR 7.6, CA57).
//! - [`credencial`]: detecção de presença de credencial na configuração
//!   local e por worktree (SD-08, TSR 7.7, CA42). Resultado só com
//!   presença e tipo — nunca o valor.

pub mod credencial;
pub mod quarentena;
