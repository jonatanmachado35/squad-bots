//! `git` local: leituras e escritas na pasta do projeto feitas pelo app,
//! sempre com ambiente limpo (sem `HOME`, `GIT_CONFIG_NOSYSTEM=1`,
//! `GIT_CONFIG_GLOBAL` num arquivo vazio garantido pelo app e
//! `GIT_TERMINAL_PROMPT=0`).
//!
//! - [`quarentena`]: repositório nu de quarentena de push (TSR 7.6, CA57).
//! - `credencial` (SD-08): detecção de presença do CA42.

pub mod quarentena;
