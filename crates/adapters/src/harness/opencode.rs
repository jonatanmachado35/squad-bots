//! Perfil medido do OpenCode (TSR 7.2), como dado.
//!
//! Origem: spike ACP de 2026-12-08 e a medição da SD-07.
//!
//! Pontos medidos:
//! - O Manual é o agente `build`, **sempre com `permission: ask`** na
//!   forma objeto medida no arquivo de configuração do projeto — sem
//!   ele, o `build` edita e executa sem perguntar (pergunta 3 da spec).
//!   É o único modo da tabela de estado inicial do TSR: o `plan` ficou
//!   fora por falta de bloqueio técnico medido. Por isso o
//!   `opencode.json` é [`ArquivoDePreparacao`] obrigatório: o app escreve,
//!   confere o hash antes de cada sessão (CA58) e o perfil do Seatbelt
//!   nega escrita dele ao harness.
//! - `opencode acp` abre um servidor HTTP próprio em loopback e conversa
//!   com ele por TCP (`127.0.0.1`, porta efêmera) — `loopback_amplo` é a
//!   exceção medida desta tarefa, declarada na pergunta 8 da spec.
//! - Login **não medido** nesta fatia: `comando_de_login` e
//!   `comando_de_estado_de_login` ficam `None`, a credencial fica
//!   `NaoMedido` e o harness só abre quando a SD-10 medir e registrar.

use sha2::{Digest, Sha256};

use squad_core::sessao::CategoriaDeModo;

use crate::credencial::MecanismoDeEntrega;

use super::perfil::{
    ArquivoDePreparacao, CandidatoDeBinario, ComandoDoPerfil, ConfirmacaoDeModo,
    CorrelacaoDePedido, ErroDoPerfilDeHarness, FonteDeVersao, HomeDoPerfil, PerfilDeHarness,
    ProgramaDoComando, RedeMedida,
};

/// Conteúdo fixo do `opencode.json` do projeto, **na forma exata que o
/// spike mediu** (`docs/spikes/20261208-acp`, pergunta 3): objeto
/// `permission` com `edit`, `bash` e `webfetch` em `ask` — é a condição
/// medida para o `build` perguntar em vez de agir sozinho. A forma
/// escalar `"permission": "ask"` **não** foi medida e nenhuma prova a
/// cobre nesta máquina: o CA58 confere hash do arquivo, então a forma
/// errada passaria na conferência e deixaria o `build` sem `ask` —
/// a forma medida é a única aceitável (BUG-03 do QA).
///
/// `"$schema"` medido na SD-10 (binário instalado 2.3.0): `opencode acp`
/// inicializa o protocolo sem erro com o arquivo fixo — a chave é dica
/// de JSON Schema para editor, não campo funcional; removê-la mudaria o
/// hash medido sem ganho. Fica.
pub const CONTEUDO_DO_OPENCODE_JSON: &str = concat!(
    "{\n",
    "  \"$schema\": \"https://opencode.ai/config.json\",\n",
    "  \"permission\": {\n",
    "    \"edit\": \"ask\",\n",
    "    \"bash\": \"ask\",\n",
    "    \"webfetch\": \"ask\"\n",
    "  }\n",
    "}\n"
);

fn sha256_hex(texto: &str) -> String {
    let mut h = Sha256::new();
    h.update(texto.as_bytes());
    format!("{:x}", h.finalize())
}

/// `perfil_de_opencode()`: o perfil medido do OpenCode, já validado —
/// `Err` num perfil embutido inválido (falha fechada).
pub fn perfil_de_opencode() -> Result<PerfilDeHarness, ErroDoPerfilDeHarness> {
    let perfil = PerfilDeHarness {
        // Item 1: medido — `opencode acp`.
        argumentos_acp: vec!["acp".to_string()],
        // Itens 2/15: `HOME` próprio do projeto nos dois modos.
        home_no_login_oficial: HomeDoPerfil::HomeProprio,
        home_no_endereco_e_chave: HomeDoPerfil::HomeProprio,
        // Item 3: login/endereço e chave não medidos (SD-10).
        entrega_da_credencial: MecanismoDeEntrega::NaoMedido,
        // Pino de modelo: nenhum mecanismo medido nos dois modos — um
        // `modelo` informado é silenciado com aviso.
        modelo_no_login_oficial: crate::modelo::MecanismoDeModelo::NaoMedido,
        modelo_no_endereco_e_chave: crate::modelo::MecanismoDeModelo::NaoMedido,
        // Item 5: o `acp` fala com o servidor próprio em loopback —
        // medido nesta tarefa (servidor HTTP do OpenCode em 127.0.0.1,
        // porta efêmera). Nenhum destino externo medido.
        rede_do_login_oficial: RedeMedida {
            loopback_amplo: true,
            ..RedeMedida::default()
        },
        rede_do_endereco_e_chave: RedeMedida {
            loopback_amplo: true,
            ..RedeMedida::default()
        },
        // Item 5: medido nesta tarefa — o Bun do OpenCode aborta com
        // `failed to initialize Segmenter` sem o banco ICU do sistema.
        leitura_de_sistema: vec!["/usr/share/icu/icudt78l.dat".to_string()],
        mach_lookup: Vec::new(),
        pseudoterminal: false,
        programas_do_path: Vec::new(),
        // Item 6: não medido — lista conservadora de erros de auth
        // comuns; a conformidade SD-10 confirma.
        textos_de_nao_autenticado: vec!["authentication".to_string(), "unauthorized".to_string()],
        // Item 8 vigente: só `build` (Manual) **com** o `ask` da
        // preparação obrigatória — é a lista da tabela de estado inicial
        // do TSR. O `plan` do OpenCode ficou de fora: no spike a recusa
        // veio do modelo, não de um bloqueio técnico medido, então a
        // evidência não basta para declará-lo Plano (T-9; observação do
        // QA, rodada 1).
        modos_permitidos: vec![("build".to_string(), CategoriaDeModo::Manual)],
        // Item 9: medido — a resposta do `set_mode` já confirma.
        confirmacao_do_modo: ConfirmacaoDeModo::RespostaDoSetMode,
        set_config_option_como_alternativa: false,
        // Item 10 (CA58): o `opencode.json` com `permission` objeto.
        preparacao_obrigatoria: vec![ArquivoDePreparacao {
            relativo: "opencode.json".to_string(),
            conteudo: CONTEUDO_DO_OPENCODE_JSON.to_string(),
            sha256: sha256_hex(CONTEUDO_DO_OPENCODE_JSON),
        }],
        // Item 11: nenhuma correlação medida.
        correlacao_de_pedido: CorrelacaoDePedido::Nenhuma,
        // Itens 12/7: o spike não registrou pedido de saída do plano no
        // OpenCode — sem opção medida que leve direto ao Manual, a
        // aprovação fica **indisponível** (T-9/T-10) até a conformidade
        // medir o caminho.
        aprovacao_de_plano: None,
        // Item 13: nenhuma variável proibida medida.
        ambiente_proibido: Vec::new(),
        // Item 14: trocar o agente/retomar sessão/compartilhar foge do
        // medido e pode tirar o `build`+`ask` do eixo — busca do CA51.
        opcoes_proibidas: vec![
            "--agent".to_string(),
            "--continue".to_string(),
            "--session".to_string(),
            "--share".to_string(),
        ],
        // Item 16: vazia até a SD-10 — ver nota em `claude_code.rs`.
        versoes_medidas: Vec::new(),
        versao_conferida: None,
        fonte_de_versao: FonteDeVersao::PorComando(ComandoDoPerfil {
            programa: ProgramaDoComando::BinarioDoPerfil,
            argumentos: vec!["--version".to_string()],
        }),
        confere_agent_info: true,
        comando_de_estado_de_login: None,
        comando_de_login: None,
        localizacao_do_binario: vec![
            CandidatoDeBinario::NoHomeDoDev(".opencode/bin/opencode".to_string()),
            CandidatoDeBinario::Absoluto("/opt/homebrew/bin/opencode".to_string()),
        ],
        familia_de_credencial: vec!["OPENCODE_API_KEY".to_string()],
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
    use squad_core::projeto::ModoDeAutenticacao;

    #[test]
    fn perfil_valido_e_manual_so_com_ask() {
        let p = perfil_de_opencode().expect("perfil válido");
        assert_eq!(p.validar(), Ok(()));
        assert_eq!(p.id_do_modo(CategoriaDeModo::Manual), Some("build"));
        // Só o Manual: o `plan` não tem bloqueio técnico medido (a
        // recusa do spike veio do modelo) e o TSR lista só `build`+`ask`.
        assert_eq!(p.id_do_modo(CategoriaDeModo::Plano), None);
        assert_eq!(p.modos_permitidos.len(), 1);
        // Sem opção medida que leve ao Manual: aprovação indisponível.
        assert!(p.aprovacao_de_plano.is_none());
        // O `build` é Manual só porque a preparação fixa `ask` na forma
        // objeto medida pelo spike:
        assert_eq!(p.preparacao_obrigatoria.len(), 1);
        let arq = &p.preparacao_obrigatoria[0];
        assert_eq!(arq.relativo, "opencode.json");
        for chave in ["edit", "bash", "webfetch"] {
            assert!(
                arq.conteudo.contains(&format!("\"{chave}\": \"ask\"")),
                "o opencode.json tem de ligar `ask` em {chave}"
            );
        }
        assert_eq!(arq.sha256, sha256_hex(&arq.conteudo));
        // Sem login medido nem versão registrada: indisponível.
        assert!(p.comando_de_login.is_none());
        assert!(p.versoes_medidas.is_empty());
        assert!(matches!(
            p.entrega_da_credencial,
            MecanismoDeEntrega::NaoMedido
        ));
        assert!(matches!(
            p.home_para(ModoDeAutenticacao::EnderecoEChave),
            HomeDoPerfil::HomeProprio
        ));
        // O loopback amplo é a exceção medida — a única deste perfil.
        assert!(p.rede_para(ModoDeAutenticacao::LoginOficial).loopback_amplo);
        assert!(p.rede_do_login_oficial.destinos.is_empty());
    }
}
