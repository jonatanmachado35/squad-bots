//! Tipos mínimos de projeto que a sessão sob demanda precisa, mais o
//! cadastro completo e a validação da pasta (SD-02).
//!
//! - [`sob_demanda`]: campos do cadastro (spec seção 1) e validação (CA38,
//!   CA39, CA41, CA34, CA64 delegado);
//! - [`pasta`]: regras de recusa da pasta de trabalho sobre caminhos já
//!   canonizados pelo adaptador (CA37), mais o aviso de hardlink de
//!   segredo (TSR seção 12.1, decisão 1).
//!
//! Aqui no módulo raiz ficam só o identificador do projeto e o modo de
//! autenticação, de que o controlador da sessão e a regra de consumo (que
//! já existiam antes da SD-02) dependem.

use std::fmt;

pub mod pasta;
pub mod sob_demanda;

/// Identificador de um projeto. Texto opaco para o núcleo.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IdDeProjeto(String);

impl IdDeProjeto {
    pub fn novo(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn como_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for IdDeProjeto {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Como o projeto se autentica no provedor de IA (decisão 008).
///
/// Fechado em duas variantes: nenhuma configuração de provedor acrescenta uma
/// terceira (CA39).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ModoDeAutenticacao {
    /// Login oficial do programa, feito pelo dev no diretório do projeto.
    LoginOficial,
    /// Endereço e chave cadastrados pelo dev (a chave fica no cofre).
    EnderecoEChave,
}
