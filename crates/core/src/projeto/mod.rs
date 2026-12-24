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

/// Tamanho máximo de um segmento de id usado como componente de caminho
/// (BUG-05). Generoso para qualquer id real, curto o bastante para não
/// ser um vetor de ataque por caminho longo.
pub const TAMANHO_MAXIMO_DE_SEGMENTO_DE_ID: usize = 64;

/// Prefixo reservado dos ids de projeto do executor de conformidade
/// (`conformidade-<harness>`). Projetos de verdade nunca podem usá-lo —
/// a validação do cadastro recusa — então a referência de cofre
/// `chave:v1:conformidade-*` é **disjunta por construção** das
/// credenciais dos projetos reais: o executor da suíte só lê, grava e
/// apaga entradas dedicadas, nunca a chave de produção do dono (BUG-02
/// do QA da entrega exec-credencial-real).
pub const PREFIXO_RESERVADO_DE_CONFORMIDADE: &str = "conformidade-";

/// Falha de validação de um segmento de id (`IdDeProjeto`, `IdDeHarness`)
/// usado como componente de caminho (BUG-05, TSR 7.9: layout por projeto e
/// por harness). Cada variante nomeia o motivo (CA1).
///
/// Esta validação é feita **na fronteira** (ao montar o layout de
/// diretórios e ao ler o `projeto.toml`), nunca no construtor
/// `IdDeProjeto::novo`/`IdDeHarness::novo`: a SD-01, já mergeada, usa
/// esses construtores livremente para ids sintéticos de teste, e mudar a
/// assinatura deles quebraria aquele código. Um `IdDeProjeto` ou
/// `IdDeHarness` em memória pode conter qualquer texto; só quem o usa como
/// segmento de caminho (`squad_adapters::projeto::layout`) ou o lê de um
/// arquivo (`squad_adapters::projeto::config_toml`) precisa confiar que
/// ele passou por [`validar_segmento_de_id`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroDeSegmentoDeId {
    Vazio,
    /// Um caractere fora do conjunto fechado (letras ASCII minúsculas,
    /// dígitos, hífen e sublinhado). Cobre `/`, `\`, `..`, NUL e qualquer
    /// caractere de controle ou acentuado.
    CaractereInvalido {
        caractere: char,
    },
    /// Mais de [`TAMANHO_MAXIMO_DE_SEGMENTO_DE_ID`] caracteres.
    MuitoLongo,
}

impl fmt::Display for ErroDeSegmentoDeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vazio => f.write_str("o id não pode ficar vazio"),
            Self::CaractereInvalido { caractere } => write!(
                f,
                "o id só aceita letras ASCII minúsculas, dígitos, hífen e sublinhado \
                 (caractere inválido: {})",
                descrever_caractere(*caractere)
            ),
            Self::MuitoLongo => write!(
                f,
                "o id não pode ter mais de {TAMANHO_MAXIMO_DE_SEGMENTO_DE_ID} caracteres"
            ),
        }
    }
}

impl std::error::Error for ErroDeSegmentoDeId {}

fn descrever_caractere(c: char) -> String {
    if c.is_control() {
        format!("caractere de controle U+{:04X}", u32::from(c))
    } else {
        format!("'{c}'")
    }
}

/// Valida um segmento de id (`IdDeProjeto::como_str()` ou
/// `IdDeHarness::como_str()`) antes de usá-lo como componente de caminho
/// de arquivo (BUG-05). Conjunto fechado: letras ASCII minúsculas,
/// dígitos, hífen e sublinhado, não vazio, até
/// [`TAMANHO_MAXIMO_DE_SEGMENTO_DE_ID`] caracteres. Isso recusa `..`, `/`,
/// `\`, ponto inicial, NUL e qualquer caractere fora do ASCII.
pub fn validar_segmento_de_id(texto: &str) -> Result<(), ErroDeSegmentoDeId> {
    if texto.is_empty() {
        return Err(ErroDeSegmentoDeId::Vazio);
    }
    if texto.chars().count() > TAMANHO_MAXIMO_DE_SEGMENTO_DE_ID {
        return Err(ErroDeSegmentoDeId::MuitoLongo);
    }
    if let Some(c) = texto
        .chars()
        .find(|c| !matches!(c, 'a'..='z' | '0'..='9' | '-' | '_'))
    {
        return Err(ErroDeSegmentoDeId::CaractereInvalido { caractere: c });
    }
    Ok(())
}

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

#[cfg(test)]
mod testes {
    use super::*;

    // BUG-05: cada forma de escape de caminho é recusada, e um id válido
    // passa.
    #[test]
    fn segmentos_de_id_validos_sao_aceitos() {
        for valido in ["p1", "projeto-1", "harness_a", "a", "projeto-sob-demanda-1"] {
            assert_eq!(validar_segmento_de_id(valido), Ok(()), "{valido}");
        }
    }

    #[test]
    fn segmento_de_id_com_segmento_relativo_ou_barra_e_recusado() {
        for invalido in ["..", "a/b", "a\\b", "/etc/passwd", "../../etc"] {
            assert!(
                matches!(
                    validar_segmento_de_id(invalido),
                    Err(ErroDeSegmentoDeId::CaractereInvalido { .. })
                ),
                "{invalido}"
            );
        }
    }

    #[test]
    fn segmento_de_id_vazio_e_recusado() {
        assert_eq!(validar_segmento_de_id(""), Err(ErroDeSegmentoDeId::Vazio));
    }

    #[test]
    fn segmento_de_id_com_ponto_inicial_e_recusado() {
        assert!(matches!(
            validar_segmento_de_id(".oculto"),
            Err(ErroDeSegmentoDeId::CaractereInvalido { caractere: '.' })
        ));
    }

    #[test]
    fn segmento_de_id_com_nul_e_recusado() {
        assert!(matches!(
            validar_segmento_de_id("a\0b"),
            Err(ErroDeSegmentoDeId::CaractereInvalido { caractere: '\0' })
        ));
    }

    #[test]
    fn segmento_de_id_com_maiuscula_ou_acento_e_recusado() {
        for invalido in ["Projeto1", "projeto-é", "PROJETO"] {
            assert!(
                matches!(
                    validar_segmento_de_id(invalido),
                    Err(ErroDeSegmentoDeId::CaractereInvalido { .. })
                ),
                "{invalido}"
            );
        }
    }

    #[test]
    fn segmento_de_id_muito_longo_e_recusado() {
        let longo = "a".repeat(TAMANHO_MAXIMO_DE_SEGMENTO_DE_ID + 1);
        assert_eq!(
            validar_segmento_de_id(&longo),
            Err(ErroDeSegmentoDeId::MuitoLongo)
        );
        let no_limite = "a".repeat(TAMANHO_MAXIMO_DE_SEGMENTO_DE_ID);
        assert_eq!(validar_segmento_de_id(&no_limite), Ok(()));
    }
}
