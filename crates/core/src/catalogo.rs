//! Catálogo de harnesses visto pelo domínio.
//!
//! O núcleo não conhece nome de produto: cada harness chega como dado do
//! perfil mantido pelo adaptador (CA38). O rótulo mostrado ao dev vem desse
//! dado, nunca de texto fixo na interface.

use std::fmt;

use crate::projeto::ModoDeAutenticacao;
use crate::sessao::CategoriaDeModo;

/// Identificador de um harness. Texto opaco vindo do catálogo; o núcleo só o
/// compara e o repassa, nunca interpreta.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IdDeHarness(String);

impl IdDeHarness {
    pub fn novo(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn como_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for IdDeHarness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Se algo está disponível para escolha e, se não, por quê (CA1, CA38, CA39).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disponibilidade {
    Disponivel,
    Indisponivel { motivo: String },
}

impl Disponibilidade {
    pub fn esta_disponivel(&self) -> bool {
        matches!(self, Self::Disponivel)
    }
}

/// Um modo de autenticação e se o perfil o declara utilizável (CA39).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModoDeAutenticacaoOferecido {
    pub modo: ModoDeAutenticacao,
    pub disponibilidade: Disponibilidade,
}

/// Aviso factual que o dev precisa confirmar ao escolher certas combinações.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AvisoObrigatorio {
    /// Login oficial no harness que alcança o Keychain do usuário (CA41).
    AcessoAoKeychain,
    /// Endereço e chave: aviso do CA34, uma vez por provedor cadastrado.
    ProvedorDoEnderecoEChave,
    /// Perfil que libera `localhost` em qualquer porta.
    LocalhostAmplo,
}

/// Descrição de um harness, como o domínio a enxerga.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DescricaoDeHarness {
    pub id: IdDeHarness,
    pub rotulo: String,
    /// O harness está instalado e utilizável nesta máquina?
    pub disponibilidade: Disponibilidade,
    /// Categorias de modo medidas para este harness (lista de permitidos).
    pub categorias: Vec<CategoriaDeModo>,
    pub modos_de_autenticacao: Vec<ModoDeAutenticacaoOferecido>,
    pub avisos_obrigatorios: Vec<AvisoObrigatorio>,
}

impl DescricaoDeHarness {
    /// A categoria está na lista de permitidos?
    pub fn oferece_categoria(&self, categoria: CategoriaDeModo) -> bool {
        self.categorias.contains(&categoria)
    }

    /// O modo de autenticação é declarado e está utilizável?
    pub fn modo_utilizavel(&self, modo: ModoDeAutenticacao) -> bool {
        self.modos_de_autenticacao
            .iter()
            .any(|m| m.modo == modo && m.disponibilidade.esta_disponivel())
    }
}

/// Porta do catálogo: os harnesses que o produto oferece, como dado.
pub trait CatalogoDeHarness: Send + Sync {
    fn harnesses(&self) -> Vec<DescricaoDeHarness>;

    fn descricao(&self, id: &IdDeHarness) -> Option<DescricaoDeHarness> {
        self.harnesses().into_iter().find(|d| &d.id == id)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    struct CatalogoDeTeste;

    impl CatalogoDeHarness for CatalogoDeTeste {
        fn harnesses(&self) -> Vec<DescricaoDeHarness> {
            vec![DescricaoDeHarness {
                id: IdDeHarness::novo("harness-a"),
                rotulo: "Harness A".to_string(),
                disponibilidade: Disponibilidade::Disponivel,
                categorias: vec![CategoriaDeModo::Manual],
                modos_de_autenticacao: vec![
                    ModoDeAutenticacaoOferecido {
                        modo: ModoDeAutenticacao::LoginOficial,
                        disponibilidade: Disponibilidade::Disponivel,
                    },
                    ModoDeAutenticacaoOferecido {
                        modo: ModoDeAutenticacao::EnderecoEChave,
                        disponibilidade: Disponibilidade::Indisponivel {
                            motivo: "mecanismo de entrega não medido".to_string(),
                        },
                    },
                ],
                avisos_obrigatorios: vec![AvisoObrigatorio::AcessoAoKeychain],
            }]
        }
    }

    #[test]
    fn descricao_vem_do_dado_e_responde_sobre_modos() {
        let catalogo = CatalogoDeTeste;
        let d = catalogo
            .descricao(&IdDeHarness::novo("harness-a"))
            .expect("harness do catálogo");
        assert_eq!(d.rotulo, "Harness A");
        assert!(d.oferece_categoria(CategoriaDeModo::Manual));
        assert!(!d.oferece_categoria(CategoriaDeModo::Plano));
        assert!(d.modo_utilizavel(ModoDeAutenticacao::LoginOficial));
        assert!(!d.modo_utilizavel(ModoDeAutenticacao::EnderecoEChave));
        assert!(catalogo.descricao(&IdDeHarness::novo("outro")).is_none());
    }
}
