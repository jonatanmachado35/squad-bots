//! O `PerfilDeHarness` do `acp_harness_falso` (SD-06).
//!
//! É um perfil completo no formato que a SD-07 vai usar para os três
//! reais: os identificadores e comportamentos abaixo são os do falso —
//! as medidas de Claude Code, OpenCode e Devin entram lá, como dado
//! medido, sem tocar neste arquivo.

use squad_adapters::harness::perfil::{
    AprovacaoDePlano, ConfirmacaoDeModo, CorrelacaoDePedido, PerfilDeHarness,
};
use squad_core::sessao::CategoriaDeModo;

/// Os identificadores de modo do falso (opacos para o núcleo).
pub const MODO_PLANO: &str = "falso_plan";
pub const MODO_MANUAL: &str = "falso_manual";
pub const MODO_LEITURA: &str = "falso_readonly";

/// O perfil do falso, com o canal de credencial ligado (o roteiro
/// `canal` exerce o `authenticate` com chave).
pub fn perfil_falso() -> PerfilDeHarness {
    PerfilDeHarness {
        modos_permitidos: vec![
            (MODO_PLANO.to_string(), CategoriaDeModo::Plano),
            (MODO_MANUAL.to_string(), CategoriaDeModo::Manual),
            (MODO_LEITURA.to_string(), CategoriaDeModo::SomenteLeitura),
        ],
        // O falso confirma com a resposta e depois anuncia
        // `current_mode_update` — o caso do spike 1 do TSR.
        confirmacao_do_modo: ConfirmacaoDeModo::RespostaMaisNotificacao,
        set_config_option_como_alternativa: false,
        correlacao_de_pedido: CorrelacaoDePedido::PeloUltimoAviso,
        aprovacao_de_plano: Some(AprovacaoDePlano {
            kinds_do_pedido: vec!["switch_mode".to_string()],
            opcao_para_o_manual: MODO_MANUAL.to_string(),
            campo_do_plano: Some("markdown".to_string()),
        }),
        textos_de_nao_autenticado: vec![
            "não autenticado".to_string(),
            "authentication required".to_string(),
        ],
        credencial_pelo_canal: true,
    }
}
