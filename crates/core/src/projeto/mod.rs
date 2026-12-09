//! Tipos mínimos de projeto que a sessão sob demanda precisa.
//!
//! O cadastro completo (`projeto::sob_demanda`) e a validação da pasta
//! (`projeto::pasta`) são da SD-02 e entram como submódulos deste. Aqui ficam
//! só o identificador do projeto e o modo de autenticação, de que o
//! controlador da sessão e a regra de consumo dependem.

use std::fmt;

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
