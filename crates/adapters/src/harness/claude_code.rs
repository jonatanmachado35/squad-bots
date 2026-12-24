//! Perfil medido do Claude Code (TSR 7.2), como dado.
//!
//! Origem das medidas: spike ACP de 2026-12-08 (`docs/spikes/20261208-acp/`)
//! e a medição da SD-07 na máquina do dev. O que nenhum dos dois provou
//! fica `NaoMedido`/vazio — nunca chute.
//!
//! Pontos medidos que valem nota:
//! - O binário do produto é o `claude-agent-acp` instalado pelo
//!   [`preparacao_acp`] (T-14), **não** o `claude` pessoal do dev.
//! - O `acp` é o padrão dele (vetor de argumentos vazio); o adaptador do
//!   spike passava `--claude` só porque o binário não era o do produto.
//! - A credencial endereço e chave vai pelo canal ACP (`authenticate`,
//!   `gateway`), medida na fase 2. Não existe fallback por variável: o
//!   mecanismo por variável não foi medido, e `NaoMedido` fecha a porta.
//! - O login oficial medido pede `HOME` real do dev + `CLAUDE_CONFIG_DIR`
//!   próprio do projeto (o login mora no Keychain, que só funciona com o
//!   `HOME` real — fase 2). O login em si só libera quando o registro de
//!   conformidade do CA59 existir (SD-10).
//! - `versoes_medidas` fica **vazia** até a SD-10 produzir o registro em
//!   `docs/conformidade/`: sem registro, o CA61 fecha e o harness não
//!   abre — o estado de segurança declarado no TSR 5 e no risco R8.

use squad_core::sessao::CategoriaDeModo;

use crate::acp::cliente::CabecalhoDaChave;
use crate::credencial::MecanismoDeEntrega;
use crate::proxy::lista::{RegraDeDestino, TipoDeRegra};

use super::perfil::{
    AprovacaoDePlano, CandidatoDeBinario, ComandoDoPerfil, ConfirmacaoDeModo, CorrelacaoDePedido,
    ErroDoPerfilDeHarness, FonteDeVersao, HomeDoPerfil, PerfilDeHarness, ProgramaDoComando,
    RedeMedida,
};
use super::preparacao_acp::VERSAO_DO_ADAPTADOR;

fn cli_do_adaptador() -> CandidatoDeBinario {
    // O CLI do Claude Code dentro da árvore instalada do adaptador — é
    // ele que roda `auth status`/`auth login`, não o `claude-agent-acp`.
    CandidatoDeBinario::NosDadosDoApp(format!(
        "harness/claude-code/{VERSAO_DO_ADAPTADOR}/node_modules/@anthropic-ai/claude-agent-sdk-darwin-arm64/claude"
    ))
}

/// `perfil_de_claude_code()`: o perfil medido do Claude Code, já
/// validado — `Err` num perfil embutido inválido (falha fechada).
pub fn perfil_de_claude_code() -> Result<PerfilDeHarness, ErroDoPerfilDeHarness> {
    let perfil = PerfilDeHarness {
        // Item 1: o `acp` é o padrão do `claude-agent-acp` (TSR 7.5).
        argumentos_acp: Vec::new(),
        // Itens 2/15: medido na fase 2 — `HOME` real + `CLAUDE_CONFIG_DIR`.
        home_no_login_oficial: HomeDoPerfil::HomeRealComVariavel {
            nome: "CLAUDE_CONFIG_DIR".to_string(),
        },
        home_no_endereco_e_chave: HomeDoPerfil::HomeProprio,
        // Item 3: medido na fase 2 — `authenticate`/`gateway` pelo canal.
        entrega_da_credencial: MecanismoDeEntrega::CanalDoProtocolo {
            cabecalho: CabecalhoDaChave::BearerToken,
        },
        // Pino de modelo (decisão ratificada pelo dono): medido só no
        // modo endereço e chave — a variável `ANTHROPIC_MODEL` carrega o
        // nome no `claude` através do `claude-agent-acp` (medido contra
        // ouvinte local; o `"model"` do `settings.json` é a volta se a
        // variável um dia não atravessar). O pino existe porque o harness
        // pede `claude-opus-5-5` por padrão, que o gateway do dono não
        // resolve. No login oficial nenhum mecanismo foi medido: o campo
        // é silenciado com aviso, nunca aplicado escondido.
        modelo_no_login_oficial: crate::modelo::MecanismoDeModelo::NaoMedido,
        modelo_no_endereco_e_chave: crate::modelo::MecanismoDeModelo::Variavel {
            nome: "ANTHROPIC_MODEL".to_string(),
        },
        // Item 5, login oficial: só `api.anthropic.com` — o único
        // destino com evidência para o produto.
        //
        // `statsig.anthropic.com` (telemetria) **saiu da lista** na
        // rodada 1 do QA (BUG-05): nunca foi medido como necessário e o
        // CA25 manda telemetria ficar bloqueada — o mesmo tratamento do
        // `unleash.codeium.com` do Devin, que ficou negado. Evidência de
        // que o `initialize` sobrevive sem ele: a medição da SD-07 rodou
        // o `initialize` do adaptador (0.115.1) sob um perfil que só
        // liberava `localhost` numa porta — todo destino externo já
        // estava bloqueado, inclusive o statsig — e respondeu
        // `agentInfo.version` normalmente. Se a conformidade da SD-10
        // medir que algo quebra sem ele, é decisão do dono reativar
        // (telemetria necessária × CA25), não do adaptador.
        rede_do_login_oficial: RedeMedida {
            destinos: vec![
                // Literal já normalizado (minúsculo, porta 443).
                RegraDeDestino {
                    tipo: TipoDeRegra::Exato,
                    host: "api.anthropic.com".to_string(),
                    porta: 443,
                },
            ],
            exclusoes: Vec::new(),
            loopback_amplo: false,
        },
        // Item 5, endereço e chave: o destino cadastrado entra como
        // `Exato` na montagem (TSR 7.3); nenhum outro destino medido.
        rede_do_endereco_e_chave: RedeMedida::default(),
        // Item 5: medido nesta tarefa — o `node` do adaptador aborta no
        // arranque sem a configuração OpenSSL do sistema
        // (`BIO_new_file ... openssl.cnf: Operation not permitted`).
        leitura_de_sistema: vec!["/System/Library/OpenSSL/openssl.cnf".to_string()],
        // Item 5: serviços `mach-lookup` medidos — nenhum necessário nos
        // dois modos; o login oficial fala com o Keychain pelo `HOME`
        // real, não por serviço adicionado aqui.
        mach_lookup: Vec::new(),
        pseudoterminal: false,
        // O `.bin` do npm é shim: precisa do `node` no PATH.
        programas_do_path: vec!["node".to_string()],
        // Item 6: trechos medidos no inventário + fase 2 (stderr do
        // `auth status` deslogado e erro de API sem credencial).
        textos_de_nao_autenticado: vec![
            "not logged in".to_string(),
            "authentication required".to_string(),
            "invalid x-api-key".to_string(),
        ],
        // Item 8 vigente: medido no spike — `plan` (Plano) e `default`
        // (Manual). `acceptEdits`, `auto` e `bypassPermissions` nunca
        // entram: podem alterar fora do que o dev autorizou.
        modos_permitidos: vec![
            ("plan".to_string(), CategoriaDeModo::Plano),
            ("default".to_string(), CategoriaDeModo::Manual),
        ],
        // Item 9: spike 1 — resposta do `set_mode` seguida de
        // `current_mode_update`.
        confirmacao_do_modo: ConfirmacaoDeModo::RespostaMaisNotificacao,
        set_config_option_como_alternativa: false,
        // Item 10: nenhum arquivo de preparação medido.
        preparacao_obrigatoria: Vec::new(),
        // Item 11: nenhuma correlação medida no Claude.
        correlacao_de_pedido: CorrelacaoDePedido::Nenhuma,
        // Itens 12/7: pedido de saída do Plano é `switch_mode`; a opção
        // que vai direto ao Manual é o `default`; o plano é o título.
        aprovacao_de_plano: Some(AprovacaoDePlano {
            kinds_do_pedido: vec!["switch_mode".to_string()],
            opcao_para_o_manual: "default".to_string(),
            campo_do_plano: None,
        }),
        // Item 13: nenhuma variável proibida medida.
        ambiente_proibido: Vec::new(),
        // Item 14: o que nunca pode aparecer no vetor ACP (busca do
        // CA51): o modo que pula toda permissão e a opção de CLI que o
        // liga. `acceptEdits`/`auto` não são opções de linha — já estão
        // fora pelo item 8 (modos não listados não selecionam).
        opcoes_proibidas: vec![
            "bypassPermissions".to_string(),
            "--dangerously-skip-permissions".to_string(),
        ],
        // Item 16: vazia até a SD-10 — ver a nota do módulo.
        versoes_medidas: Vec::new(),
        versao_conferida: None,
        // "Mais": a versão medida é a do adaptador instalado, lida do
        // `package.json` dele — sem executar nada (T-14 já confere a
        // árvore). A versão que a montagem confere é a embutida
        // `VERSAO_DO_CLAUDE`; o `agentInfo.version` do `initialize` fecha
        // o ciclo (`confere_agent_info`).
        fonte_de_versao: FonteDeVersao::PorPackageJson {
            relativo: format!(
                "harness/claude-code/{VERSAO_DO_ADAPTADOR}/node_modules/@agentclientprotocol/claude-agent-acp/package.json"
            ),
        },
        confere_agent_info: true,
        comando_de_estado_de_login: Some(ComandoDoPerfil {
            programa: ProgramaDoComando::Outro(cli_do_adaptador()),
            argumentos: vec!["auth".to_string(), "status".to_string()],
        }),
        comando_de_login: Some(ComandoDoPerfil {
            programa: ProgramaDoComando::Outro(cli_do_adaptador()),
            argumentos: vec!["auth".to_string(), "login".to_string()],
        }),
        localizacao_do_binario: vec![CandidatoDeBinario::NosDadosDoApp(format!(
            "harness/claude-code/{VERSAO_DO_ADAPTADOR}/node_modules/.bin/claude-agent-acp"
        ))],
        familia_de_credencial: vec![
            "ANTHROPIC_API_KEY".to_string(),
            "ANTHROPIC_AUTH_TOKEN".to_string(),
            "ANTHROPIC_BASE_URL".to_string(),
        ],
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
    fn perfil_valido_sem_versao_medida() {
        let p = perfil_de_claude_code().expect("perfil válido");
        assert_eq!(p.validar(), Ok(()));
        assert!(
            p.versoes_medidas.is_empty(),
            "SD-07 não declara conformidade"
        );
        assert!(p.credencial_pelo_canal());
        assert_eq!(
            p.id_do_modo(CategoriaDeModo::Plano),
            Some("plan"),
            "o Plano do Claude é o `plan` medido"
        );
        assert_eq!(
            p.id_do_modo(CategoriaDeModo::Manual),
            Some("default"),
            "o Manual do Claude é o `default` medido"
        );
        for proibido in ["bypassPermissions", "acceptEdits", "auto"] {
            assert_eq!(
                p.categoria_do_modo(proibido),
                None,
                "`{proibido}` não é selecionável"
            );
        }
        assert!(matches!(
            p.home_para(squad_core::projeto::ModoDeAutenticacao::LoginOficial),
            HomeDoPerfil::HomeRealComVariavel { .. }
        ));
    }
}
