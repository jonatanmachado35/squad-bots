//! Entrega da credencial do modo endereço e chave pelo mecanismo do
//! perfil (TSR 7.2 item 3, 7.5 e 7.8; CA60, CA32).
//!
//! O perfil do harness declara, por modo, **como** a chave sai do cofre
//! e chega ao processo do harness: [`MecanismoDeEntrega`]. Esta peça é a
//! composição testável que a fábrica de sessão (SD-07+) chama: dados o
//! `Segredo` lido do cofre no instante da abertura
//! (`crate::cofre::Cofre::ler`), o modo do projeto e o mecanismo
//! declarado, ela produz o que a montagem precisa — variáveis para o
//! `EntradaDoAmbiente` (`crate::processo::ambiente`) ou a
//! `CredencialDoProtocolo` do cliente ACP (`crate::acp::cliente`).
//!
//! Falha fecha (TSR 4): **a ausência da credencial carregada é erro
//! antes de qualquer processo subir** — o mesmo padrão que o cliente
//! ACP já aplica ao canal (o `EstadoInvalido` de `ClienteAcp::abrir`),
//! aqui estendido ao mecanismo de variáveis: se o mecanismo precisa de
//! chave e nenhuma foi lida, não existe "montar assim mesmo" e nenhum
//! filho nasce. `NaoMedido` também é erro explícito: o modo fica
//! indisponível até a conformidade medir a entrega daquele harness.
//!
//! Os **nomes** das variáveis são dado do perfil (decisão 008, detalhe
//! 1 do CA32): nunca vêm do `projeto.toml` nem do ambiente do dev. O
//! valor só sai do `Segredo` no ponto de entrega — para `Variaveis`, no
//! par `(nome, valor)` que vai ao `env_clear().envs(...)` do processo;
//! para `CanalDoProtocolo`, no `Arc<Segredo>` único que o cliente usa
//! para montar o `authenticate` no buffer do escritor e para mascarar
//! o texto do harness (zero cópias, zerado no drop — padrão da SD-06).

use std::fmt;
use std::sync::Arc;

use squad_core::projeto::ModoDeAutenticacao;
use squad_core::segredo::Segredo;

use crate::acp::cliente::{CabecalhoDaChave, CredencialDoCliente, CredencialDoProtocolo};

/// Nomes das variáveis de credencial declarados pelo perfil (decisão
/// 008: a entrega por variável leva as **duas** variáveis do adaptador —
/// endereço e chave).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NomesDeVariaveis {
    /// Nome da variável que recebe o endereço cadastrado (não é
    /// segredo, mas também nunca vem do `projeto.toml` como nome).
    pub endereco: String,
    /// Nome da variável que recebe a chave lida do cofre.
    pub chave: String,
}

/// Item 3 do TSR 7.2: a forma medida de entregar a credencial no modo
/// endereço e chave, declarada pelo perfil do harness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MecanismoDeEntrega {
    /// A forma de entregar a chave ainda não foi medida neste harness:
    /// o modo endereço e chave fica **indisponível** — erro explícito,
    /// nunca tentativa.
    NaoMedido,
    /// A chave (e o endereço) entram como variáveis de ambiente do
    /// processo, com os nomes que o adaptador conhece — o contrato geral
    /// da decisão 008.
    Variaveis { nomes: NomesDeVariaveis },
    /// A chave vai pelo canal do protocolo de sessão, sem passar pelo
    /// ambiente — só no adaptador que declarou e provou as três
    /// condições da emenda da decisão 008 (CA60). O cabeçalho é a forma
    /// medida daquele harness.
    CanalDoProtocolo { cabecalho: CabecalhoDaChave },
}

/// O que a sessão precisa, depois de resolvida a entrega.
pub enum CredencialEntregue {
    /// Nenhuma credencial entra no processo (modo login oficial, ou
    /// endereço e chave por mecanismo que ainda não entrega nada aqui).
    Nenhuma,
    /// Entrega por variáveis de ambiente.
    PorAmbiente {
        /// Pares `(nome, valor)` prontos para
        /// `EntradaDoAmbiente.variaveis_do_perfil`.
        variaveis: Vec<(String, String)>,
        /// A **mesma instância** da chave que foi para as `variaveis`,
        /// destinada ao filtro de máscara do cliente (`CredencialDoCliente::Filtro`).
        /// O campo é obrigatório no tipo: não existe "entrega por
        /// variáveis" carregável sem o filtro correspondente — é o que
        /// impede montar a sessão com a chave no ambiente e sem
        /// mascaramento (BUG-01 do QA, CA60).
        filtro: Arc<Segredo>,
    },
    /// Pronta para `ClienteAcp::novo` (`CredencialDoCliente::Canal`).
    PorCanal(CredencialDoProtocolo),
}

impl CredencialEntregue {
    /// Desmonta a entrega nas duas metades da montagem da sessão:
    ///
    /// - os pares `(nome, valor)` que a montagem põe no `env` do
    ///   processo (`EntradaDoAmbiente.variaveis_do_perfil`) — vazios
    ///   nos mecanismos que não usam ambiente;
    /// - a [`CredencialDoCliente`] para `ClienteAcp::novo` — que,
    ///   sempre que a entrega envolveu uma chave, carrega o filtro de
    ///   máscara correspondente, qualquer que seja o mecanismo.
    ///
    /// As duas metades saem da mesma chamada: o caminho natural da
    /// composição não tem como levar a chave ao ambiente e esquecer o
    /// filtro (BUG-01 do QA).
    pub fn em_ambiente_e_cliente(self) -> (Vec<(String, String)>, CredencialDoCliente) {
        match self {
            Self::Nenhuma => (Vec::new(), CredencialDoCliente::Nenhuma),
            Self::PorAmbiente { variaveis, filtro } => {
                (variaveis, CredencialDoCliente::Filtro(filtro))
            }
            Self::PorCanal(credencial) => (Vec::new(), CredencialDoCliente::Canal(credencial)),
        }
    }
}

/// Falha ao resolver a entrega. Sempre com o motivo (CA1), nunca com o
/// valor da chave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDeCredencial {
    /// O mecanismo do perfil é `NaoMedido`: o modo endereço e chave é
    /// indisponível neste harness até a conformidade medir a entrega.
    ModoIndisponivel,
    /// O mecanismo precisa da chave e nenhum `Segredo` foi lido do
    /// cofre. Erro **antes** de subir o processo — sem filho órfão
    /// (mesma regra que o cliente já aplica ao canal).
    CredencialAusente,
    /// O mecanismo precisa do endereço cadastrado e ele não veio.
    EnderecoAusente,
}

impl fmt::Display for ErroDeCredencial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ModoIndisponivel => write!(
                f,
                "o modo endereço e chave está indisponível: a entrega da \
                 credencial ainda não foi medida neste harness"
            ),
            Self::CredencialAusente => write!(
                f,
                "o modo endereço e chave pede a chave do cofre, mas \
                 nenhuma credencial foi carregada"
            ),
            Self::EnderecoAusente => write!(
                f,
                "o modo endereço e chave pede o endereço cadastrado, \
                 mas nenhum foi entregue"
            ),
        }
    }
}

impl std::error::Error for ErroDeCredencial {}

/// Resolve a entrega da credencial. Chamada na montagem da sessão,
/// **antes** de qualquer processo ser lançado — um `Err` aqui aborta a
/// abertura sem filho órfão.
///
/// - [`ModoDeAutenticacao::LoginOficial`]: devolve [`CredencialEntregue::Nenhuma`]
///   (a credencial, se veio por engano, é descartada em silêncio —
///   ela nunca entra no processo do login oficial).
/// - [`ModoDeAutenticacao::EnderecoEChave`]: segue o `mecanismo`.
///   `NaoMedido` → `ModoIndisponivel`; `Variaveis` → exige `segredo` e
///   `endereco` e produz os pares de ambiente; `CanalDoProtocolo` →
///   exige `segredo` e `endereco` e produz a `CredencialDoProtocolo`.
///
/// O `segredo` é `Arc<Segredo>` porque **nos dois mecanismos** ele é
/// compartilhado com o filtro de máscara da sessão (SD-06): no canal o
/// mesmo `Arc` monta o `authenticate` e mascara; nas variáveis a cópia
/// em claro no ambiente do filho é o resíduo aceito e documentado da
/// decisão 008 (o ambiente é legível pelo próprio usuário, como em
/// qualquer uso manual de CLI), e o `Arc` original vira o
/// [`CredencialDoCliente::Filtro`] — o que o harness recebeu pelo `env`
/// nunca volta em claro ao dev (CA60).
pub fn preparar_entrega(
    mecanismo: &MecanismoDeEntrega,
    modo: ModoDeAutenticacao,
    segredo: Option<Arc<Segredo>>,
    endereco: Option<&str>,
) -> Result<CredencialEntregue, ErroDeCredencial> {
    if modo == ModoDeAutenticacao::LoginOficial {
        return Ok(CredencialEntregue::Nenhuma);
    }
    match mecanismo {
        MecanismoDeEntrega::NaoMedido => Err(ErroDeCredencial::ModoIndisponivel),
        MecanismoDeEntrega::Variaveis { nomes } => {
            let segredo = segredo.ok_or(ErroDeCredencial::CredencialAusente)?;
            let endereco = endereco.ok_or(ErroDeCredencial::EnderecoAusente)?;
            Ok(CredencialEntregue::PorAmbiente {
                variaveis: vec![
                    (nomes.endereco.clone(), endereco.to_string()),
                    (nomes.chave.clone(), segredo.expor().to_string()),
                ],
                // O mesmo Arc: zero cópias além da que o env exige; o
                // filtro viaja junto com a entrega (CA60).
                filtro: segredo,
            })
        }
        MecanismoDeEntrega::CanalDoProtocolo { cabecalho } => {
            let chave = segredo.ok_or(ErroDeCredencial::CredencialAusente)?;
            let base_url = endereco.ok_or(ErroDeCredencial::EnderecoAusente)?;
            Ok(CredencialEntregue::PorCanal(CredencialDoProtocolo {
                base_url: base_url.to_string(),
                cabecalho: *cabecalho,
                chave,
            }))
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn nomes() -> NomesDeVariaveis {
        NomesDeVariaveis {
            endereco: "PROVEDOR_BASE_URL".to_string(),
            chave: "PROVEDOR_API_KEY".to_string(),
        }
    }

    #[test]
    fn login_oficial_nunca_recebe_credencial() {
        // Mesmo que um Segredo chegue por engano, nada é entregue.
        let segredo = Arc::new(Segredo::novo("sentinela"));
        for mecanismo in [
            MecanismoDeEntrega::NaoMedido,
            MecanismoDeEntrega::Variaveis { nomes: nomes() },
            MecanismoDeEntrega::CanalDoProtocolo {
                cabecalho: CabecalhoDaChave::BearerToken,
            },
        ] {
            assert!(matches!(
                preparar_entrega(
                    &mecanismo,
                    ModoDeAutenticacao::LoginOficial,
                    Some(Arc::clone(&segredo)),
                    Some("https://exemplo.invalido"),
                ),
                Ok(CredencialEntregue::Nenhuma)
            ));
        }
    }

    #[test]
    fn nao_medido_e_modo_indisponivel_com_erro_explicito() {
        assert!(matches!(
            preparar_entrega(
                &MecanismoDeEntrega::NaoMedido,
                ModoDeAutenticacao::EnderecoEChave,
                Some(Arc::new(Segredo::novo("sentinela"))),
                Some("https://exemplo.invalido"),
            ),
            Err(ErroDeCredencial::ModoIndisponivel)
        ));
    }

    #[test]
    fn variaveis_produzem_o_par_endereco_e_chave() {
        let segredo = Arc::new(Segredo::novo("sentinela"));
        let entregue = preparar_entrega(
            &MecanismoDeEntrega::Variaveis { nomes: nomes() },
            ModoDeAutenticacao::EnderecoEChave,
            Some(Arc::clone(&segredo)),
            Some("https://exemplo.invalido"),
        )
        .expect("entrega por variáveis");
        let CredencialEntregue::PorAmbiente { variaveis, filtro } = entregue else {
            panic!("esperava PorAmbiente");
        };
        // O filtro é o mesmo Arc da chave entregue: zero cópias (BUG-01).
        assert!(Arc::ptr_eq(&filtro, &segredo));
        assert_eq!(
            variaveis,
            vec![
                (
                    "PROVEDOR_BASE_URL".to_string(),
                    "https://exemplo.invalido".to_string()
                ),
                ("PROVEDOR_API_KEY".to_string(), "sentinela".to_string()),
            ]
        );
    }

    #[test]
    fn canal_produz_a_credencial_do_protocolo_sem_copiar_a_chave() {
        let segredo = Arc::new(Segredo::novo("sentinela"));
        let entregue = preparar_entrega(
            &MecanismoDeEntrega::CanalDoProtocolo {
                cabecalho: CabecalhoDaChave::XApiKey,
            },
            ModoDeAutenticacao::EnderecoEChave,
            Some(Arc::clone(&segredo)),
            Some("https://exemplo.invalido"),
        )
        .expect("entrega pelo canal");
        let CredencialEntregue::PorCanal(credencial) = entregue else {
            panic!("esperava PorCanal");
        };
        // A mesma instância: zero cópias (padrão Escrita::ComSegredo).
        assert!(Arc::ptr_eq(&credencial.chave, &segredo));
        assert_eq!(credencial.base_url, "https://exemplo.invalido");
        assert_eq!(credencial.cabecalho, CabecalhoDaChave::XApiKey);
    }

    #[test]
    fn ausencia_de_credencial_falha_antes_da_montagem_nos_dois_mecanismos() {
        for mecanismo in [
            MecanismoDeEntrega::Variaveis { nomes: nomes() },
            MecanismoDeEntrega::CanalDoProtocolo {
                cabecalho: CabecalhoDaChave::BearerToken,
            },
        ] {
            assert!(matches!(
                preparar_entrega(
                    &mecanismo,
                    ModoDeAutenticacao::EnderecoEChave,
                    None,
                    Some("https://exemplo.invalido"),
                ),
                Err(ErroDeCredencial::CredencialAusente)
            ));
        }
    }

    #[test]
    fn ausencia_de_endereco_falha_nos_dois_mecanismos() {
        let segredo = Arc::new(Segredo::novo("sentinela"));
        for mecanismo in [
            MecanismoDeEntrega::Variaveis { nomes: nomes() },
            MecanismoDeEntrega::CanalDoProtocolo {
                cabecalho: CabecalhoDaChave::BearerToken,
            },
        ] {
            assert!(matches!(
                preparar_entrega(
                    &mecanismo,
                    ModoDeAutenticacao::EnderecoEChave,
                    Some(Arc::clone(&segredo)),
                    None
                ),
                Err(ErroDeCredencial::EnderecoAusente)
            ));
        }
    }

    #[test]
    fn em_ambiente_e_cliente_separa_env_e_filtro_sem_perder_a_chave() {
        // Variáveis: os pares vão ao env e o filtro vai ao cliente —
        // a mesma instância da chave (BUG-01: não existe metade "só env").
        let segredo = Arc::new(Segredo::novo("sentinela"));
        let entregue = preparar_entrega(
            &MecanismoDeEntrega::Variaveis { nomes: nomes() },
            ModoDeAutenticacao::EnderecoEChave,
            Some(Arc::clone(&segredo)),
            Some("https://exemplo.invalido"),
        )
        .expect("entrega por variáveis");
        let (variaveis, credencial) = entregue.em_ambiente_e_cliente();
        assert_eq!(variaveis.len(), 2);
        let CredencialDoCliente::Filtro(filtro) = credencial else {
            panic!("esperava Filtro");
        };
        assert!(Arc::ptr_eq(&filtro, &segredo));

        // Canal: nada vai ao ambiente; a credencial inteira vai ao cliente.
        let entregue = preparar_entrega(
            &MecanismoDeEntrega::CanalDoProtocolo {
                cabecalho: CabecalhoDaChave::BearerToken,
            },
            ModoDeAutenticacao::EnderecoEChave,
            Some(Arc::new(Segredo::novo("sentinela"))),
            Some("https://exemplo.invalido"),
        )
        .expect("entrega pelo canal");
        let (variaveis, credencial) = entregue.em_ambiente_e_cliente();
        assert!(variaveis.is_empty());
        assert!(matches!(credencial, CredencialDoCliente::Canal(_)));

        // Nenhuma.
        let (variaveis, credencial) = CredencialEntregue::Nenhuma.em_ambiente_e_cliente();
        assert!(variaveis.is_empty());
        assert!(matches!(credencial, CredencialDoCliente::Nenhuma));
    }

    #[test]
    fn erros_nao_carregam_o_valor_da_chave() {
        for erro in [
            ErroDeCredencial::ModoIndisponivel,
            ErroDeCredencial::CredencialAusente,
            ErroDeCredencial::EnderecoAusente,
        ] {
            assert!(!format!("{erro}").contains("sentinela"));
        }
    }
}
