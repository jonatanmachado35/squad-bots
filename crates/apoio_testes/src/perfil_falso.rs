//! O `PerfilDeHarness` do `acp_harness_falso` (SD-06, forma da SD-07).
//!
//! É um perfil completo no formato que a SD-07 usa para os três reais:
//! os identificadores e comportamentos abaixo são os do falso — as
//! medidas de Claude Code, OpenCode e Devin vivem nos módulos deles
//! (`squad_adapters::harness::{claude_code, opencode, devin}`), como
//! dado medido, sem tocar neste arquivo.

use squad_adapters::acp::cliente::CabecalhoDaChave;
use squad_adapters::credencial::MecanismoDeEntrega;
use squad_adapters::harness::perfil::{
    AprovacaoDePlano, ArquivoDePreparacao, CandidatoDeBinario, ComandoDoPerfil, ConfirmacaoDeModo,
    CorrelacaoDePedido, FonteDeVersao, HomeDoPerfil, PerfilDeHarness, ProgramaDoComando,
    RedeMedida, VersaoMedida,
};
use squad_core::sessao::CategoriaDeModo;

/// Os identificadores de modo do falso (opacos para o núcleo).
pub const MODO_PLANO: &str = "falso_plan";
pub const MODO_MANUAL: &str = "falso_manual";
pub const MODO_LEITURA: &str = "falso_readonly";

/// O perfil do falso, com a credencial pelo canal do protocolo (o
/// roteiro `canal` exerce o `authenticate` com chave).
pub fn perfil_falso() -> PerfilDeHarness {
    PerfilDeHarness {
        argumentos_acp: vec!["acp".to_string()],
        home_no_login_oficial: HomeDoPerfil::HomeProprio,
        home_no_endereco_e_chave: HomeDoPerfil::HomeProprio,
        entrega_da_credencial: MecanismoDeEntrega::CanalDoProtocolo {
            cabecalho: CabecalhoDaChave::BearerToken,
        },
        // Sem mecanismo de modelo por padrão: os testes do pino declaram
        // o deles na cópia que mutam (o perfil é dado).
        modelo_no_login_oficial: squad_adapters::modelo::MecanismoDeModelo::NaoMedido,
        modelo_no_endereco_e_chave: squad_adapters::modelo::MecanismoDeModelo::NaoMedido,
        rede_do_login_oficial: RedeMedida::default(),
        rede_do_endereco_e_chave: RedeMedida::default(),
        leitura_de_sistema: Vec::new(),
        mach_lookup: Vec::new(),
        pseudoterminal: false,
        programas_do_path: Vec::new(),
        textos_de_nao_autenticado: vec![
            "não autenticado".to_string(),
            "authentication required".to_string(),
        ],
        modos_permitidos: vec![
            (MODO_PLANO.to_string(), CategoriaDeModo::Plano),
            (MODO_MANUAL.to_string(), CategoriaDeModo::Manual),
            (MODO_LEITURA.to_string(), CategoriaDeModo::SomenteLeitura),
        ],
        // O falso confirma com a resposta e depois anuncia
        // `current_mode_update` — o caso do spike 1 do TSR.
        confirmacao_do_modo: ConfirmacaoDeModo::RespostaMaisNotificacao,
        set_config_option_como_alternativa: false,
        preparacao_obrigatoria: vec![ArquivoDePreparacao {
            relativo: "preparo.json".to_string(),
            conteudo: "{\"permissao\":\"perguntar\"}".to_string(),
            // sha256 real do conteúdo (`echo -n '{"permissao":"perguntar"}' |
            // shasum -a 256`): um hash que não bate com o conteúdo faria o
            // `preparacao::escrever` falhar PerfilInconsistente se a
            // fábrica um dia usar o falso (armadilha apontada pelo QA).
            sha256: "9c2c2198fd9896b22cec7f39ee18e304cc1ea344380f652593ada1aa87bc2b3d".to_string(),
        }],
        correlacao_de_pedido: CorrelacaoDePedido::PeloUltimoAviso,
        aprovacao_de_plano: Some(AprovacaoDePlano {
            kinds_do_pedido: vec!["switch_mode".to_string()],
            opcao_para_o_manual: MODO_MANUAL.to_string(),
            campo_do_plano: Some("markdown".to_string()),
        }),
        ambiente_proibido: vec!["FALSO_PROIBIDO".to_string()],
        opcoes_proibidas: vec!["--proibida".to_string()],
        // A versão medida é a que a extração produz do `--version`
        // (`0.0.0-falso` → `0.0.0`), como nos perfis reais.
        versoes_medidas: vec![VersaoMedida {
            versao: "0.0.0".to_string(),
            registro: "docs/conformidade/falso/0.0.0.md".to_string(),
            modos: vec![
                (MODO_PLANO.to_string(), CategoriaDeModo::Plano),
                (MODO_MANUAL.to_string(), CategoriaDeModo::Manual),
                (MODO_LEITURA.to_string(), CategoriaDeModo::SomenteLeitura),
            ],
        }],
        // A versão conferida só existe depois de `para_versao`; testes
        // que exercem o agentInfo ajustam `confere_agent_info` e este
        // campo diretamente.
        versao_conferida: None,
        fonte_de_versao: FonteDeVersao::PorComando(ComandoDoPerfil {
            programa: ProgramaDoComando::BinarioDoPerfil,
            argumentos: vec!["--version".to_string()],
        }),
        confere_agent_info: false,
        comando_de_estado_de_login: None,
        comando_de_login: None,
        localizacao_do_binario: vec![CandidatoDeBinario::Absoluto("/bin/falso".to_string())],
        familia_de_credencial: vec!["FALSO_API_KEY".to_string()],
    }
}
