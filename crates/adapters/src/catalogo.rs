//! Catálogo de harnesses como dado (SD-02, TSR seção 6.2; CA38, CA39).
//!
//! Implementa a porta `squad_core::catalogo::CatalogoDeHarness` com os três
//! harnesses admitidos nesta fatia (spec 002 seção 2): Claude Code, OpenCode
//! e Devin. O rótulo, as categorias de modo e o estado inicial dos modos de
//! autenticação vêm **deste módulo**, como dado — nunca de texto fixo numa
//! tela (CA38), e os nomes de programa (`claude-code`, `opencode`, `devin`)
//! são dependência legítima deste adaptador (ADR seção 2.1, CA18), não um
//! destino de configuração.
//!
//! **Escopo desta tarefa (SD-02) e o que falta (SD-07).** O perfil completo
//! de cada harness — itens 1 a 16 de `PerfilDeHarness` (vetor de argumentos
//! ACP, diretório de configuração, rede, versões medidas etc.) — é trabalho
//! da SD-07 (TSR seção 6.2, `harness::perfil`, `harness::claude_code`,
//! `harness::opencode`, `harness::devin`). Construir esse tipo aqui
//! duplicaria aquele trabalho antes da hora. O que a SD-02 precisa, e o que
//! este módulo entrega, é a estrutura do catálogo em si — a lista de
//! harnesses, com rótulo, categorias e modos de autenticação vindos de
//! dado — mais a disponibilidade de cada harness **nesta máquina**,
//! decidida por um [`DetectorDeInstalacao`] injetável. A SD-07 substitui o
//! detector provisório por `harness::localizacao` (que mede candidatos de
//! binário por sistema); nenhum código desta tarefa precisa mudar quando
//! isso acontecer, porque o detector é uma porta, não uma implementação
//! fixa.

use squad_core::catalogo::{
    AvisoObrigatorio, CatalogoDeHarness, DescricaoDeHarness, Disponibilidade, IdDeHarness,
    ModoDeAutenticacaoOferecido,
};
use squad_core::projeto::ModoDeAutenticacao;
use squad_core::sessao::CategoriaDeModo;

/// Decide se um harness está instalado nesta máquina. Provisório: a SD-07
/// (`harness::localizacao`) mede candidatos de binário reais por sistema e
/// substitui este trait por uma implementação completa; o catálogo em si
/// não muda.
pub trait DetectorDeInstalacao: Send + Sync {
    fn instalado(&self, id: &IdDeHarness) -> bool;
}

/// Detector que considera todo harness instalado. Útil só em contexto onde
/// a disponibilidade real do binário ainda não importa (por exemplo, para
/// exercer o resto do cadastro sem depender de ter os três harnesses
/// instalados na máquina de quem roda o teste).
#[derive(Debug, Clone, Copy, Default)]
pub struct DetectorSempreInstalado;

impl DetectorDeInstalacao for DetectorSempreInstalado {
    fn instalado(&self, _id: &IdDeHarness) -> bool {
        true
    }
}

const MOTIVO_NAO_INSTALADO: &str = "o harness não está instalado nesta máquina";

fn com_disponibilidade_de_instalacao(
    mut descricao: DescricaoDeHarness,
    detector: &dyn DetectorDeInstalacao,
) -> DescricaoDeHarness {
    if !detector.instalado(&descricao.id) {
        descricao.disponibilidade = Disponibilidade::Indisponivel {
            motivo: MOTIVO_NAO_INSTALADO.to_string(),
        };
    }
    descricao
}

fn disponivel() -> Disponibilidade {
    Disponibilidade::Disponivel
}

fn indisponivel(motivo: &str) -> Disponibilidade {
    Disponibilidade::Indisponivel {
        motivo: motivo.to_string(),
    }
}

/// Estado inicial dos três harnesses, conforme a evidência da spec 002
/// seção 2 (tabelas de categorias e de modos de autenticação).
fn dados_de_fabrica() -> Vec<DescricaoDeHarness> {
    vec![claude_code(), opencode(), devin()]
}

fn claude_code() -> DescricaoDeHarness {
    DescricaoDeHarness {
        id: IdDeHarness::novo("claude-code"),
        rotulo: "Claude Code".to_string(),
        disponibilidade: disponivel(),
        categorias: vec![CategoriaDeModo::Plano, CategoriaDeModo::Manual],
        modos_de_autenticacao: vec![
            ModoDeAutenticacaoOferecido {
                modo: ModoDeAutenticacao::LoginOficial,
                // Spec 002 seção 2: medido na fase 2 do spike ACP, mas
                // indisponível até o CA59 provar que nenhum MCP da conta é
                // carregado (pergunta 6 da spec).
                disponibilidade: indisponivel(
                    "aguardando o CA59 provar que nenhum conector da conta é carregado na sessão",
                ),
            },
            ModoDeAutenticacaoOferecido {
                modo: ModoDeAutenticacao::EnderecoEChave,
                disponibilidade: indisponivel(
                    "as três condições da emenda da decisão 008 ainda não foram \
                     medidas pelo adaptador ACP (CA60)",
                ),
            },
        ],
        avisos_obrigatorios: vec![
            AvisoObrigatorio::AcessoAoKeychain,
            AvisoObrigatorio::ProvedorDoEnderecoEChave,
        ],
    }
}

fn opencode() -> DescricaoDeHarness {
    DescricaoDeHarness {
        id: IdDeHarness::novo("opencode"),
        rotulo: "OpenCode".to_string(),
        disponibilidade: disponivel(),
        // Spec 002 seção 2: só Manual (`build` com `ask`); `plan` ainda não
        // provado como pedido ao cliente.
        categorias: vec![CategoriaDeModo::Manual],
        modos_de_autenticacao: vec![
            ModoDeAutenticacaoOferecido {
                modo: ModoDeAutenticacao::LoginOficial,
                disponibilidade: indisponivel("método anunciado, ainda não medido"),
            },
            ModoDeAutenticacaoOferecido {
                modo: ModoDeAutenticacao::EnderecoEChave,
                disponibilidade: indisponivel("mecanismo de entrega ainda não medido"),
            },
        ],
        avisos_obrigatorios: vec![
            AvisoObrigatorio::ProvedorDoEnderecoEChave,
            // Spec 002 seção 4.5, pergunta 8: o perfil do OpenCode libera
            // `localhost` em qualquer porta.
            AvisoObrigatorio::LocalhostAmplo,
        ],
    }
}

fn devin() -> DescricaoDeHarness {
    DescricaoDeHarness {
        id: IdDeHarness::novo("devin"),
        rotulo: "Devin".to_string(),
        disponibilidade: disponivel(),
        // Spec 002 seção 2: Plano (`plan`); Devin não tem Manual.
        categorias: vec![CategoriaDeModo::Plano],
        modos_de_autenticacao: vec![
            ModoDeAutenticacaoOferecido {
                modo: ModoDeAutenticacao::LoginOficial,
                // Medido na fase 2 do spike ACP (`HOME` próprio), sujeito à
                // conformidade (SD-10).
                disponibilidade: indisponivel(
                    "aguardando a suíte de conformidade da SD-10 registrar a versão",
                ),
            },
            ModoDeAutenticacaoOferecido {
                modo: ModoDeAutenticacao::EnderecoEChave,
                disponibilidade: indisponivel("mecanismo de entrega ainda não medido"),
            },
        ],
        avisos_obrigatorios: vec![AvisoObrigatorio::ProvedorDoEnderecoEChave],
    }
}

/// Catálogo dos três harnesses admitidos nesta fatia, com disponibilidade
/// de instalação decidida pelo [`DetectorDeInstalacao`] injetado.
pub struct CatalogoEstatico {
    detector: Box<dyn DetectorDeInstalacao>,
}

impl CatalogoEstatico {
    pub fn novo(detector: Box<dyn DetectorDeInstalacao>) -> Self {
        Self { detector }
    }
}

impl Default for CatalogoEstatico {
    /// Usa [`DetectorSempreInstalado`]. A SD-07 substitui por um construtor
    /// que recebe o detector real (`harness::localizacao`).
    fn default() -> Self {
        Self::novo(Box::new(DetectorSempreInstalado))
    }
}

impl CatalogoDeHarness for CatalogoEstatico {
    fn harnesses(&self) -> Vec<DescricaoDeHarness> {
        dados_de_fabrica()
            .into_iter()
            .map(|d| com_disponibilidade_de_instalacao(d, self.detector.as_ref()))
            .collect()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    struct DetectorFixo {
        instalados: Vec<&'static str>,
    }

    impl DetectorDeInstalacao for DetectorFixo {
        fn instalado(&self, id: &IdDeHarness) -> bool {
            self.instalados.contains(&id.como_str())
        }
    }

    // CA38: catálogo com os três perfis, rótulo vindo do dado.
    #[test]
    fn catalogo_tem_os_tres_harnesses_com_rotulo_do_dado() {
        let catalogo = CatalogoEstatico::default();
        let harnesses = catalogo.harnesses();
        assert_eq!(harnesses.len(), 3);

        let ids: Vec<&str> = harnesses.iter().map(|h| h.id.como_str()).collect();
        assert!(ids.contains(&"claude-code"));
        assert!(ids.contains(&"opencode"));
        assert!(ids.contains(&"devin"));

        let claude = catalogo
            .descricao(&IdDeHarness::novo("claude-code"))
            .expect("claude-code no catálogo");
        assert_eq!(claude.rotulo, "Claude Code");
        let opencode = catalogo
            .descricao(&IdDeHarness::novo("opencode"))
            .expect("opencode no catálogo");
        assert_eq!(opencode.rotulo, "OpenCode");
        let devin = catalogo
            .descricao(&IdDeHarness::novo("devin"))
            .expect("devin no catálogo");
        assert_eq!(devin.rotulo, "Devin");
    }

    // CA38: harness não instalado aparece indisponível, com o motivo.
    #[test]
    fn harness_nao_instalado_fica_indisponivel_com_motivo() {
        let detector = DetectorFixo {
            instalados: vec!["claude-code"],
        };
        let catalogo = CatalogoEstatico::novo(Box::new(detector));
        let harnesses = catalogo.harnesses();

        let claude = harnesses
            .iter()
            .find(|h| h.id.como_str() == "claude-code")
            .expect("claude-code");
        assert_eq!(claude.disponibilidade, Disponibilidade::Disponivel);

        let opencode = harnesses
            .iter()
            .find(|h| h.id.como_str() == "opencode")
            .expect("opencode");
        assert!(matches!(
            &opencode.disponibilidade,
            Disponibilidade::Indisponivel { motivo } if !motivo.is_empty()
        ));

        let devin = harnesses
            .iter()
            .find(|h| h.id.como_str() == "devin")
            .expect("devin");
        assert!(matches!(
            &devin.disponibilidade,
            Disponibilidade::Indisponivel { motivo } if !motivo.is_empty()
        ));
    }

    // CA39: cada harness oferece só os modos de autenticação medidos; o
    // enum continua com duas variantes (a revisão confere no tipo).
    #[test]
    fn so_modos_medidos_aparecem_disponiveis() {
        let catalogo = CatalogoEstatico::default();
        let claude = catalogo
            .descricao(&IdDeHarness::novo("claude-code"))
            .expect("claude-code");
        // Nenhum modo de autenticação do Claude Code está disponível hoje
        // (login oficial aguarda CA59; endereço e chave aguarda CA60).
        assert!(!claude.modo_utilizavel(ModoDeAutenticacao::LoginOficial));
        assert!(!claude.modo_utilizavel(ModoDeAutenticacao::EnderecoEChave));

        let opencode = catalogo
            .descricao(&IdDeHarness::novo("opencode"))
            .expect("opencode");
        assert!(!opencode.modo_utilizavel(ModoDeAutenticacao::LoginOficial));
        assert!(!opencode.modo_utilizavel(ModoDeAutenticacao::EnderecoEChave));

        let devin = catalogo
            .descricao(&IdDeHarness::novo("devin"))
            .expect("devin");
        assert!(!devin.modo_utilizavel(ModoDeAutenticacao::LoginOficial));
        assert!(!devin.modo_utilizavel(ModoDeAutenticacao::EnderecoEChave));
    }

    #[test]
    fn categorias_seguem_a_tabela_da_spec() {
        let catalogo = CatalogoEstatico::default();
        let claude = catalogo
            .descricao(&IdDeHarness::novo("claude-code"))
            .expect("claude-code");
        assert!(claude.oferece_categoria(CategoriaDeModo::Plano));
        assert!(claude.oferece_categoria(CategoriaDeModo::Manual));

        let opencode = catalogo
            .descricao(&IdDeHarness::novo("opencode"))
            .expect("opencode");
        assert!(!opencode.oferece_categoria(CategoriaDeModo::Plano));
        assert!(opencode.oferece_categoria(CategoriaDeModo::Manual));

        let devin = catalogo
            .descricao(&IdDeHarness::novo("devin"))
            .expect("devin");
        assert!(devin.oferece_categoria(CategoriaDeModo::Plano));
        assert!(!devin.oferece_categoria(CategoriaDeModo::Manual));
    }

    #[test]
    fn detector_sempre_instalado_marca_todos_disponiveis() {
        let detector = DetectorSempreInstalado;
        for id in ["claude-code", "opencode", "devin", "qualquer-outro"] {
            assert!(detector.instalado(&IdDeHarness::novo(id)));
        }
    }
}
