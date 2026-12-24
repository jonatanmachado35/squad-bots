//! Perfil medido do Devin (TSR 7.2), como dado.
//!
//! Origem: spike ACP de 2026-12-08, ajuda do CLI instalado
//! (`devin --help`, `devin acp --help`, `devin auth --help`) e a medição
//! da SD-07.
//!
//! Pontos medidos:
//! - `devin acp` é o ACP local do Devin dentro do bundle do Devin.app
//!   (Windsurf). `--cloud` existe no CLI e **nunca** entra no vetor —
//!   a sessão do produto é local; está em `opcoes_proibidas`.
//! - O Plano é o modo `plan`. Não existe Manual medido no Devin: nenhum
//!   modo que altera sem permissão (`accept-edits`, `smart`) é aceitável.
//!   Consequência: `aprovacao_de_plano: None` — todo pedido de saída do
//!   Plano chega ao dev como indisponível e é recusado automaticamente
//!   pelo controlador (T-10). O teto do projeto vale.
//! - O ACP do Devin emite pedido de permissão **sem descrição**: a
//!   descrição é montada do último aviso de ferramenta
//!   (`CorrelacaoDePedido::PeloUltimoAviso`).
//! - Login oficial medido na fase 2 (`devin auth login`, shell), sujeito
//!   à conformidade SD-10; até lá `versoes_medidas` vazia e o harness
//!   fica indisponível.

use squad_core::sessao::CategoriaDeModo;

use crate::credencial::MecanismoDeEntrega;
use crate::proxy::lista::{RegraDeDestino, TipoDeRegra};

use super::perfil::{
    CandidatoDeBinario, ComandoDoPerfil, ConfirmacaoDeModo, CorrelacaoDePedido,
    ErroDoPerfilDeHarness, FonteDeVersao, HomeDoPerfil, PerfilDeHarness, ProgramaDoComando,
    RedeMedida,
};

/// O `devin` local dentro do bundle do Devin.app — medido nesta
/// máquina (`devin --version` → `3000.17.21`).
pub const CAMINHO_DO_DEVIN_NO_APP: &str =
    "/Applications/Devin.app/Contents/Resources/app/extensions/windsurf/devin/bin/devin";

/// `perfil_de_devin()`: o perfil medido do Devin, já validado — `Err`
/// num perfil embutido inválido (falha fechada).
pub fn perfil_de_devin() -> Result<PerfilDeHarness, ErroDoPerfilDeHarness> {
    let perfil = PerfilDeHarness {
        // Item 1: medido — `devin acp`.
        argumentos_acp: vec!["acp".to_string()],
        // Itens 2/15: `HOME` próprio do projeto nos dois modos.
        home_no_login_oficial: HomeDoPerfil::HomeProprio,
        home_no_endereco_e_chave: HomeDoPerfil::HomeProprio,
        // Item 3: endereço e chave não medido no Devin.
        entrega_da_credencial: MecanismoDeEntrega::NaoMedido,
        // Pino de modelo: nenhum mecanismo medido — e `DEVIN_MODEL` está
        // no `ambiente_proibido`, então um mecanismo por variável deste
        // nome nunca pode ser declarado sem revisar o item 13.
        modelo_no_login_oficial: crate::modelo::MecanismoDeModelo::NaoMedido,
        modelo_no_endereco_e_chave: crate::modelo::MecanismoDeModelo::NaoMedido,
        // Item 5, login oficial: `api.devin.ai` é o destino que o CLI
        // declara para a API (ajuda do `--base-url`); a conformidade da
        // SD-10 confirma o que o login medido acessa.
        rede_do_login_oficial: RedeMedida {
            destinos: vec![
                // Literal já normalizado (minúsculo, porta 443).
                RegraDeDestino {
                    tipo: TipoDeRegra::Exato,
                    host: "api.devin.ai".to_string(),
                    porta: 443,
                },
            ],
            exclusoes: Vec::new(),
            loopback_amplo: false,
        },
        rede_do_endereco_e_chave: RedeMedida::default(),
        leitura_de_sistema: Vec::new(),
        mach_lookup: Vec::new(),
        pseudoterminal: false,
        programas_do_path: Vec::new(),
        // Item 6: ajuda do CLI + fase 2; a conformidade confirma.
        textos_de_nao_autenticado: vec![
            "not authenticated".to_string(),
            "authentication".to_string(),
            "unauthorized".to_string(),
        ],
        // Item 8 vigente: só o Plano — sem Manual medido, a saída do
        // Plano é sempre indisponível (T-10).
        modos_permitidos: vec![("plan".to_string(), CategoriaDeModo::Plano)],
        // Item 9: medido — resposta do `set_mode` já confirma.
        confirmacao_do_modo: ConfirmacaoDeModo::RespostaDoSetMode,
        set_config_option_como_alternativa: false,
        preparacao_obrigatoria: Vec::new(),
        // Item 11: medido — pedido de permissão sem descrição, a
        // descrição é a do último aviso de ferramenta.
        correlacao_de_pedido: CorrelacaoDePedido::PeloUltimoAviso,
        // Item 12: aprovação de plano indisponível → recusa automática.
        aprovacao_de_plano: None,
        // Item 13: credencial por variável nunca entra no ambiente.
        ambiente_proibido: vec!["DEVIN_API_TOKEN".to_string()],
        // Item 14: nuvem, TLS frouxo, token na linha de comando e troca
        // de endpoint/modelo fora do medido — busca do CA51.
        opcoes_proibidas: vec![
            "--cloud".to_string(),
            "--insecure".to_string(),
            "--api-token".to_string(),
            "--base-url".to_string(),
            "--model".to_string(),
        ],
        // Item 16: vazia até a SD-10 — ver nota em `claude_code.rs`.
        versoes_medidas: Vec::new(),
        versao_conferida: None,
        fonte_de_versao: FonteDeVersao::PorComando(ComandoDoPerfil {
            programa: ProgramaDoComando::BinarioDoPerfil,
            argumentos: vec!["--version".to_string()],
        }),
        confere_agent_info: true,
        comando_de_estado_de_login: Some(ComandoDoPerfil {
            programa: ProgramaDoComando::BinarioDoPerfil,
            argumentos: vec!["auth".to_string(), "status".to_string()],
        }),
        comando_de_login: Some(ComandoDoPerfil {
            programa: ProgramaDoComando::BinarioDoPerfil,
            argumentos: vec!["auth".to_string(), "login".to_string()],
        }),
        localizacao_do_binario: vec![
            CandidatoDeBinario::Absoluto(CAMINHO_DO_DEVIN_NO_APP.to_string()),
            CandidatoDeBinario::NoHomeDoDev(".devin/bin/devin".to_string()),
        ],
        familia_de_credencial: vec!["DEVIN_API_TOKEN".to_string()],
    };
    // Validação **sempre** (não só `debug_assert!`, observação do QA):
    // custo trivial e falha fechada — perfil embutido inválido não vira
    // perfil em uso. `Result` porque `panic!`/`expect` são vetados em
    // produção (`[workspace.lints.clippy]`).
    perfil.validar()?;
    Ok(perfil)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn perfil_valido_sem_manual_nem_aprovacao() {
        let p = perfil_de_devin().expect("perfil válido");
        assert_eq!(p.validar(), Ok(()));
        assert_eq!(p.id_do_modo(CategoriaDeModo::Plano), Some("plan"));
        assert_eq!(
            p.id_do_modo(CategoriaDeModo::Manual),
            None,
            "Devin não tem Manual medido — saída do Plano recusada (T-10)"
        );
        assert!(p.aprovacao_de_plano.is_none());
        assert_eq!(p.correlacao_de_pedido, CorrelacaoDePedido::PeloUltimoAviso);
        // `--cloud` nunca no vetor — e é opção proibida declarada.
        assert!(!p.argumentos_acp.contains(&"--cloud".to_string()));
        assert!(p.opcoes_proibidas.contains(&"--cloud".to_string()));
        // Indisponível até a SD-10: sem versão medida, CA61 fecha.
        assert!(p.versoes_medidas.is_empty());
    }
}
