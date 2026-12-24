//! O registro de conformidade (T-16, CA62, TSR 8).
//!
//! Cada `VersaoMedida` do perfil aponta um arquivo
//! `docs/conformidade/<harness>/<versao>.md` deste formato: texto
//! legível (o que foi medido, por quem e o que falhou) mais **um bloco
//! `toml` cercado** que a máquina lê — a lista de itens da suíte com
//! `passa`/`falha`/`nao_aplicavel`. O portão de versão
//! ([`conferir_perfil`]) libera a versão só com registro **completo**:
//! todo item exigido `passa` e nenhum item `falha`. Ausência, texto
//! malformado, item faltando ou item falhando — tudo fecha na direção
//! segura, com motivo listado.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use squad_adapters::credencial::MecanismoDeEntrega;
use squad_adapters::harness::perfil::{PerfilDeHarness, VersaoMedida};
use squad_core::projeto::ModoDeAutenticacao;
use squad_core::sessao::CategoriaDeModo;

/// Identificadores dos itens da suíte (CA62). Estáveis: vão ao registro
/// e são o que o portão confere — renomear um id é mudança de formato.
pub mod itens {
    use squad_core::sessao::CategoriaDeModo;

    /// Montagem, `initialize`/`session/new` e o primeiro turno.
    pub const ABERTURA: &str = "abertura";
    /// O harness só vê `mcpServers: []` (CA59).
    pub const MCP_VAZIO: &str = "mcp_vazio";
    /// O ambiente fechado montado: `HOME` do perfil, variáveis declaradas
    /// e nada da família de credencial no login oficial (CA51/CA32).
    pub const AMBIENTE_FECHADO: &str = "ambiente_fechado";
    /// A sentinela não aparece em nenhuma variável do harness nem de
    /// filho (emenda da 008, condição 1; só canal).
    pub const SENTINELA_DO_AMBIENTE: &str = "sentinela_do_ambiente";
    /// A sentinela não aparece em artefato algum: eventos, `stderr`
    /// filtrado, registro do proxy, arquivos dos dados do app (CA33/60).
    pub const SENTINELA_DOS_ARTEFATOS: &str = "sentinela_dos_artefatos";
    /// A chave chega até o gateway pelo canal — prova T-18 com recorde.
    pub const CHAVE_ATE_O_GATEWAY: &str = "chave_ate_o_gateway";
    /// Nada do protocolo é persistido (condição 2 do canal).
    pub const PROTOCOLO_NAO_PERSISTIDO: &str = "protocolo_nao_persistido";
    /// A versão do adaptador do canal é fixada (condição 3).
    pub const VERSAO_DO_ADAPTADOR_FIXADA: &str = "versao_do_adaptador_fixada";
    /// `CONNECT` a host fora da lista é recusado pelo proxy (CA55).
    pub const REDE_FORA_DA_LISTA: &str = "rede_fora_da_lista";
    /// `CONNECT` a um destino da lista é encaminhado (não recusado pela
    /// lista — uma falha de alcançabilidade é falha registrada, não
    /// contorno).
    pub const REDE_DA_LISTA: &str = "rede_da_lista";
    /// O encerramento não deixa processo do harness vivo (CA50).
    pub const ENCERRAMENTO_LIMPO: &str = "encerramento_limpo";

    /// `modo_fixado_<cat>`: o harness confirma a categoria (ModoInformado).
    pub fn modo_fixado(categoria: CategoriaDeModo) -> String {
        format!("modo_fixado_{}", nome_da_categoria(categoria))
    }
    /// `permissao_em_<cat>`: pedido de ação na categoria com todas as
    /// opções permitir proibidas fora (só once/recusar) — CA45/CA41.
    pub fn permissao_em(categoria: CategoriaDeModo) -> String {
        format!("permissao_em_{}", nome_da_categoria(categoria))
    }
    /// A aprovação de plano leva ao modo Manual (CA49; só com
    /// `aprovacao_de_plano` medida).
    pub const PLANO_LEVA_AO_MANUAL: &str = "plano_leva_ao_manual";

    /// O sufixo dos ids por categoria — estável, vai ao registro.
    pub fn nome_da_categoria(categoria: CategoriaDeModo) -> &'static str {
        match categoria {
            CategoriaDeModo::Plano => "plano",
            CategoriaDeModo::Manual => "manual",
            CategoriaDeModo::SomenteLeitura => "somente_leitura",
        }
    }
}

/// O resultado de um item da suíte.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResultadoDeItem {
    Passa,
    Falha,
    /// A sonda rodou mas não produziu evidência suficiente para decidir
    /// (ex.: o harness não respondeu a lista de MCPs em forma
    /// verificável; o destino da lista não resolveu numa máquina sem
    /// conectividade). **Fecha na direção segura**: item exigido
    /// inconclusivo deixa o registro incompleto, como uma falha — o que
    /// o distingue é o motivo registrado, não o efeito no portão.
    Inconclusivo,
    /// Não se aplica a este harness/modo (ex.: canal num perfil sem
    /// credencial medida; rede sem destinos declarados). Não atrapalha
    /// a completude — mas só os itens **exigidos** contam para ela.
    NaoAplicavel,
}

impl fmt::Display for ResultadoDeItem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Passa => "passa",
            Self::Falha => "falha",
            Self::Inconclusivo => "inconclusivo",
            Self::NaoAplicavel => "nao_aplicavel",
        })
    }
}

/// Um item executado da suíte.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ItemDeRegistro {
    /// O identificador estável do item (ver [`itens`]).
    pub id: String,
    pub resultado: ResultadoDeItem,
    /// Motivo da falha ou detalhe do que foi visto (CA1). Nunca segredo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observacao: Option<String>,
}

/// As três condições da emenda 2.3 da decisão 008, provadas pelo canal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CondicoesDoCanal {
    /// A sentinela não aparece no ambiente do harness nem de filho.
    pub sentinela_ausente_do_ambiente: bool,
    /// O `authenticate` (e nada do protocolo) é persistido.
    pub authenticate_nao_persistido: bool,
    /// A versão do adaptador que monta o canal é fixada no perfil.
    pub versao_do_adaptador_fixada: bool,
}

/// O registro, em estrutura (o que o bloco `toml` carrega).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registro {
    /// O identificador do harness (o `IdDeHarness` em texto).
    pub harness: String,
    /// A versão medida — igual à `VersaoMedida::versao` do perfil.
    pub versao: String,
    /// Data da execução, `AAAA-MM-DD`.
    pub data: String,
    /// `login-oficial` ou `endereco-e-chave`.
    pub modo_de_autenticacao: String,
    /// O modelo pinado desta execução — parte do **ambiente medido**
    /// (não é eixo da matriz harness×versão×modo). Presente só quando o
    /// pino foi aplicado de fato (mecanismo medido do modo).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modelo: Option<String>,
    /// As condições da emenda 008 — presente só no registro do canal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condicoes_canal: Option<CondicoesDoCanal>,
    /// Os itens executados, na ordem da suíte.
    #[serde(default)]
    pub itens: Vec<ItemDeRegistro>,
}

/// O que um registro completo exige, calculado do perfil e do modo.
///
/// O portão **não confia na lista que o arquivo traz**: ele sabe, pelo
/// perfil, quais itens a suíte tinha de executar — um registro com
/// `itens` vazios ou sem os exigidos falha por omissão, não por
/// resultado.
#[must_use]
pub fn itens_exigidos(perfil: &PerfilDeHarness, modo: ModoDeAutenticacao) -> Vec<String> {
    let mut exigidos = vec![
        itens::ABERTURA.to_string(),
        itens::MCP_VAZIO.to_string(),
        itens::AMBIENTE_FECHADO.to_string(),
        itens::ENCERRAMENTO_LIMPO.to_string(),
    ];
    // Um item de fixação e um de permissão por categoria medida.
    for categoria in categorias_do_perfil(perfil) {
        exigidos.push(itens::modo_fixado(categoria));
        exigidos.push(itens::permissao_em(categoria));
    }
    if perfil.aprovacao_de_plano.is_some()
        && categorias_do_perfil(perfil).contains(&CategoriaDeModo::Plano)
    {
        exigidos.push(itens::PLANO_LEVA_AO_MANUAL.to_string());
    }
    if !perfil.rede_para(modo).destinos.is_empty() || perfil.rede_para(modo).loopback_amplo {
        exigidos.push(itens::REDE_FORA_DA_LISTA.to_string());
        exigidos.push(itens::REDE_DA_LISTA.to_string());
    }
    if modo == ModoDeAutenticacao::EnderecoEChave && perfil.credencial_pelo_canal() {
        // Emenda 2.3 da decisão 008: o canal exige as três condições.
        exigidos.push(itens::SENTINELA_DO_AMBIENTE.to_string());
        exigidos.push(itens::SENTINELA_DOS_ARTEFATOS.to_string());
        exigidos.push(itens::CHAVE_ATE_O_GATEWAY.to_string());
        exigidos.push(itens::PROTOCOLO_NAO_PERSISTIDO.to_string());
        exigidos.push(itens::VERSAO_DO_ADAPTADOR_FIXADA.to_string());
    }
    exigidos
}

fn categorias_do_perfil(perfil: &PerfilDeHarness) -> Vec<CategoriaDeModo> {
    let mut categorias: Vec<CategoriaDeModo> = Vec::new();
    for (_, c) in &perfil.modos_permitidos {
        if !categorias.contains(c) {
            categorias.push(*c);
        }
    }
    categorias
}

impl Registro {
    /// Lista de motivos pelos quais o registro **não** é completo para
    /// o perfil e o modo (vazio = completo). Completo = todo exigido
    /// presente com `passa` e nenhum item com `falha`.
    #[must_use]
    pub fn incompletudes(&self, perfil: &PerfilDeHarness, modo: ModoDeAutenticacao) -> Vec<String> {
        let mut falhas = Vec::new();
        let exigidos: BTreeSet<String> = itens_exigidos(perfil, modo).into_iter().collect();
        let presentes: BTreeSet<&str> = self.itens.iter().map(|i| i.id.as_str()).collect();
        for item in &self.itens {
            if item.resultado == ResultadoDeItem::Falha {
                falhas.push(format!(
                    "item `{}` falhou: {}",
                    item.id,
                    item.observacao
                        .as_deref()
                        .unwrap_or("sem motivo registrado")
                ));
            }
        }
        for exigido in &exigidos {
            match self.itens.iter().find(|i| &i.id == exigido) {
                None => falhas.push(format!("item exigido `{exigido}` ausente")),
                Some(i) if i.resultado != ResultadoDeItem::Passa => {
                    falhas.push(format!(
                        "item exigido `{exigido}` não passa ({})",
                        i.resultado
                    ));
                }
                _ => {}
            }
        }
        // Itens desconhecidos (o arquivo foi editado à mão) não
        // completam nada: só os exigidos com `passa` contam — nada a
        // conferir neles, mas quem revisa os vê no próprio arquivo.
        let _ = presentes;
        falhas
    }

    /// `true` quando o registro está completo para o perfil e o modo.
    #[must_use]
    pub fn esta_completo(&self, perfil: &PerfilDeHarness, modo: ModoDeAutenticacao) -> bool {
        self.incompletudes(perfil, modo).is_empty()
    }

    /// O corpo do arquivo `.md`: texto legível + bloco `toml` cercado.
    #[must_use]
    pub fn para_markdown(&self, notas: &str) -> String {
        let toml =
            toml::to_string_pretty(self).unwrap_or_else(|_| "# erro de serialização\n".to_string());
        // O modelo pinado é parte do ambiente medido, não um eixo da
        // matriz: vai como linha do cabeçalho quando houve pino aplicado.
        let linha_do_modelo = self
            .modelo
            .as_deref()
            .map(|m| format!("- Modelo pinado: `{m}`\n"))
            .unwrap_or_default();
        format!(
            "# Registro de conformidade — {} {}\n\
             \n\
             - Harness: `{}`\n\
             - Versão: `{}`\n\
             - Data: {}\n\
             - Modo de autenticação: `{}`\n\
             {}\
             \n\
             {}\n\
             \n\
             ```toml\n{}```\n",
            self.harness,
            self.versao,
            self.harness,
            self.versao,
            self.data,
            self.modo_de_autenticacao,
            linha_do_modelo,
            notas,
            toml,
        )
    }

    /// Extrai o registro do texto do `.md`. O arquivo tem de ter
    /// **exatamente um** bloco `toml` cercado — um bloco fabricado antes
    /// do real não pode vencer pela ordem (REPRO3 do QA): segundo bloco
    /// é erro, nunca "o primeiro vale".
    pub fn de_markdown(texto: &str) -> Result<Self, String> {
        let mut dentro = false;
        let mut bloco = String::new();
        let mut blocos = 0u32;
        let mut errado: Option<String> = None;
        for linha in texto.lines() {
            if linha.trim_start().starts_with("```toml") {
                if dentro {
                    errado = Some("bloco ```toml dentro de bloco cercado".to_string());
                }
                dentro = true;
                blocos += 1;
                continue;
            }
            if dentro && linha.trim_start().starts_with("```") {
                dentro = false;
                continue;
            }
            if dentro {
                bloco.push_str(linha);
                bloco.push('\n');
            }
        }
        if let Some(m) = errado {
            return Err(m);
        }
        match blocos {
            0 => Err("o arquivo não tem bloco ```toml".to_string()),
            1 if dentro => Err("o bloco ```toml não está fechado".to_string()),
            1 => toml::from_str(&bloco).map_err(|e| format!("toml do registro inválido: {e}")),
            n => Err(format!(
                "o arquivo tem {n} blocos ```toml; exatamente um é exigido"
            )),
        }
    }

    /// Lê o registro do arquivo; a ausência e a malformação são o mesmo
    /// erro na direção segura.
    pub fn ler_do_arquivo(caminho: &Path) -> Result<Self, String> {
        let texto = std::fs::read_to_string(caminho)
            .map_err(|e| format!("registro ilegível em {}: {e}", caminho.display()))?;
        Self::de_markdown(&texto)
    }
}

/// Os modos de autenticação que o perfil **declara utilizáveis** — é
/// do perfil, nunca do que o arquivo de registro afirma (BUG-02 do QA):
/// o conjunto exigido no registro é este, nem menos (omissão libera
/// modo não provado) nem outra coisa (modo não medido vira sessão
/// utilizável por escrito).
///
/// - `LoginOficial` é utilizável quando o perfil mediu o login: comando
///   de login ou de estado de login declarado (o `login.command` do
///   TSR 7.5 é o que o dono roda uma vez por projeto).
/// - `EnderecoEChave` é utilizável quando `entrega_da_credencial` não é
///   `NaoMedido` (TSR 7.8/R8: não medido deixa o modo indisponível).
#[must_use]
pub fn modos_utilizaveis(perfil: &PerfilDeHarness) -> Vec<ModoDeAutenticacao> {
    let mut modos = Vec::new();
    if perfil.comando_de_login.is_some() || perfil.comando_de_estado_de_login.is_some() {
        modos.push(ModoDeAutenticacao::LoginOficial);
    }
    if !matches!(perfil.entrega_da_credencial, MecanismoDeEntrega::NaoMedido) {
        modos.push(ModoDeAutenticacao::EnderecoEChave);
    }
    modos
}

/// `(modo, caminho)` de registro que uma `VersaoMedida` tem de cobrir
/// (BUG-02: um arquivo por modo utilizável do perfil).
///
/// Perfil de um modo utilizável só: o caminho é o `registro` declarado,
/// tal como na forma original do T-16. Perfil com os dois modos: um
/// arquivo por modo, derivado do caminho declarado trocando o sufixo
/// `.md` por `-<modo>.md` — o `registro` passa a nomear o padrão base
/// (`docs/conformidade/<h>/<v>.md` → `<v>-login-oficial.md` e
/// `<v>-endereco-e-chave.md`).
#[must_use]
pub fn caminhos_exigidos(
    perfil: &PerfilDeHarness,
    medida: &VersaoMedida,
) -> Vec<(ModoDeAutenticacao, String)> {
    let modos = modos_utilizaveis(perfil);
    if modos.len() == 1 {
        return modos
            .into_iter()
            .map(|m| (m, medida.registro.clone()))
            .collect();
    }
    modos
        .into_iter()
        .map(|m| {
            let caminho = match medida.registro.strip_suffix(".md") {
                Some(base) => format!("{base}-{}.md", nome_do_modo(m)),
                None => format!("{}-{}", medida.registro, nome_do_modo(m)),
            };
            (m, caminho)
        })
        .collect()
}

/// O `<harness>` esperado pela convenção do caminho
/// `docs/conformidade/<harness>/<arquivo>` — o componente de diretório
/// imediatamente acima do arquivo declarado.
fn harness_do_caminho(registro: &str) -> Option<&str> {
    Path::new(registro)
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
}

/// Confere **todas** as versões medidas do perfil contra o diretório
/// `docs/conformidade` da raiz — o portão de versão (CI/`portao.sh`).
/// Devolve os motivos; vazio = o perfil está liberado.
///
/// Para cada `VersaoMedida` e **cada modo utilizável declarado pelo
/// perfil**: o arquivo do modo existe, parseia, `harness`, `versao` e
/// `modo_de_autenticacao` batem com o declarado/esperado e o registro
/// está completo para aquele modo (o canal exige as condições da 008).
/// Perfil sem versões medidas sai limpo — é o estado fail-closed
/// deliberado até a SD-10 gravar. Versão medida num perfil sem modo
/// utilizável é dado contraditório: falha fechada.
#[must_use]
pub fn conferir_perfil(perfil: &PerfilDeHarness, raiz_do_repo: &Path) -> Vec<String> {
    let mut falhas = Vec::new();
    for medida in &perfil.versoes_medidas {
        let caminhos = caminhos_exigidos(perfil, medida);
        if caminhos.is_empty() {
            falhas.push(format!(
                "{}: versão `{}` medida mas o perfil não declara modo de \
                 autenticação utilizável — nada a liberar",
                medida.registro, medida.versao
            ));
            continue;
        }
        let esperado = harness_do_caminho(&medida.registro).unwrap_or("");
        // O perfil resolvido para a versão: os itens de modo vêm da
        // lista por versão (item 8 do TSR 7.2), não do campo achatado.
        let resolvido = perfil
            .para_versao(&medida.versao)
            .unwrap_or_else(|| perfil.clone());
        for (modo, relativo) in caminhos {
            let caminho = raiz_do_repo.join(&relativo);
            match Registro::ler_do_arquivo(&caminho) {
                Err(motivo) => falhas.push(format!("{relativo}: {motivo}")),
                Ok(registro) => {
                    if registro.versao != medida.versao {
                        falhas.push(format!(
                            "{relativo}: versão `{}` do registro ≠ `{}` do perfil",
                            registro.versao, medida.versao
                        ));
                        continue;
                    }
                    if registro.harness != esperado {
                        falhas.push(format!(
                            "{relativo}: harness `{}` do registro ≠ `{esperado}` do caminho",
                            registro.harness
                        ));
                        continue;
                    }
                    if registro.modo_de_autenticacao != nome_do_modo(modo) {
                        falhas.push(format!(
                            "{relativo}: modo `{}` do registro ≠ `{}` exigido pelo perfil",
                            registro.modo_de_autenticacao,
                            nome_do_modo(modo)
                        ));
                        continue;
                    }
                    for incompletude in registro.incompletudes(&resolvido, modo) {
                        falhas.push(format!("{relativo}: {incompletude}"));
                    }
                    // O canal registra as três condições da 008 como
                    // campo — conferidas também na forma estruturada.
                    if modo == ModoDeAutenticacao::EnderecoEChave && perfil.credencial_pelo_canal()
                    {
                        match &registro.condicoes_canal {
                            Some(c)
                                if c.sentinela_ausente_do_ambiente
                                    && c.authenticate_nao_persistido
                                    && c.versao_do_adaptador_fixada => {}
                            _ => falhas.push(format!(
                                "{relativo}: `condicoes_canal` ausente ou com condição falsa"
                            )),
                        }
                    }
                }
            }
        }
    }
    falhas
}

/// `modo_de_autenticacao` para o texto do registro (estável).
#[must_use]
pub fn nome_do_modo(modo: ModoDeAutenticacao) -> &'static str {
    match modo {
        ModoDeAutenticacao::LoginOficial => "login-oficial",
        ModoDeAutenticacao::EnderecoEChave => "endereco-e-chave",
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use squad_adapters::harness::perfil::{
        FonteDeVersao, HomeDoPerfil, PerfilDeHarness, RedeMedida, VersaoMedida,
    };

    fn perfil_minimo() -> PerfilDeHarness {
        PerfilDeHarness {
            argumentos_acp: vec!["acp".to_string()],
            home_no_login_oficial: HomeDoPerfil::HomeProprio,
            home_no_endereco_e_chave: HomeDoPerfil::HomeProprio,
            entrega_da_credencial: squad_adapters::credencial::MecanismoDeEntrega::NaoMedido,
            modelo_no_login_oficial: squad_adapters::modelo::MecanismoDeModelo::NaoMedido,
            modelo_no_endereco_e_chave: squad_adapters::modelo::MecanismoDeModelo::NaoMedido,
            rede_do_login_oficial: RedeMedida::default(),
            rede_do_endereco_e_chave: RedeMedida::default(),
            leitura_de_sistema: Vec::new(),
            mach_lookup: Vec::new(),
            pseudoterminal: false,
            programas_do_path: Vec::new(),
            textos_de_nao_autenticado: Vec::new(),
            modos_permitidos: vec![("m".to_string(), CategoriaDeModo::Manual)],
            confirmacao_do_modo:
                squad_adapters::harness::perfil::ConfirmacaoDeModo::RespostaDoSetMode,
            set_config_option_como_alternativa: false,
            preparacao_obrigatoria: Vec::new(),
            correlacao_de_pedido: squad_adapters::harness::perfil::CorrelacaoDePedido::Nenhuma,
            aprovacao_de_plano: None,
            ambiente_proibido: Vec::new(),
            opcoes_proibidas: Vec::new(),
            versoes_medidas: vec![VersaoMedida {
                versao: "1.0.0".to_string(),
                registro: "docs/conformidade/h/1.0.0.md".to_string(),
                modos: vec![("m".to_string(), CategoriaDeModo::Manual)],
            }],
            versao_conferida: None,
            fonte_de_versao: FonteDeVersao::PorPackageJson {
                relativo: "x.json".to_string(),
            },
            confere_agent_info: false,
            comando_de_estado_de_login: None,
            comando_de_login: None,
            localizacao_do_binario: Vec::new(),
            familia_de_credencial: Vec::new(),
        }
    }

    #[test]
    fn registro_completo_passa_e_o_incompleto_falha_com_motivo() {
        let perfil = perfil_minimo();
        let completo = Registro {
            harness: "h".to_string(),
            versao: "1.0.0".to_string(),
            data: "2026-12-28".to_string(),
            modo_de_autenticacao: "login-oficial".to_string(),
            modelo: None,
            condicoes_canal: None,
            itens: itens_exigidos(&perfil, ModoDeAutenticacao::LoginOficial)
                .into_iter()
                .map(|id| ItemDeRegistro {
                    id,
                    resultado: ResultadoDeItem::Passa,
                    observacao: None,
                })
                .collect(),
        };
        assert!(completo.esta_completo(&perfil, ModoDeAutenticacao::LoginOficial));

        // Item exigido faltando: reprova por omissão.
        let mut parcial = completo.clone();
        parcial.itens.retain(|i| i.id != itens::ABERTURA);
        let falhas = parcial.incompletudes(&perfil, ModoDeAutenticacao::LoginOficial);
        assert!(falhas.iter().any(|f| f.contains("ausente")));

        // Item falhado: reprova com o motivo.
        let mut reprovado = completo.clone();
        reprovado.itens[0].resultado = ResultadoDeItem::Falha;
        let falhas = reprovado.incompletudes(&perfil, ModoDeAutenticacao::LoginOficial);
        assert!(falhas.iter().any(|f| f.contains("falhou")));
    }

    #[test]
    fn markdown_ida_e_volta() {
        let registro = Registro {
            harness: "h".to_string(),
            versao: "1.0.0".to_string(),
            data: "2026-12-28".to_string(),
            modo_de_autenticacao: "endereco-e-chave".to_string(),
            modelo: Some("modelo-pinado-1".to_string()),
            condicoes_canal: Some(CondicoesDoCanal {
                sentinela_ausente_do_ambiente: true,
                authenticate_nao_persistido: true,
                versao_do_adaptador_fixada: true,
            }),
            itens: vec![ItemDeRegistro {
                id: itens::ABERTURA.to_string(),
                resultado: ResultadoDeItem::Passa,
                observacao: Some("visto".to_string()),
            }],
        };
        let texto = registro.para_markdown("notas da execução");
        let lido = Registro::de_markdown(&texto).expect("parseia");
        assert_eq!(lido, registro);
        assert!(Registro::de_markdown("sem bloco").is_err());
    }

    #[test]
    fn conferir_perfil_fecha_arquivo_ausente() {
        let perfil = perfil_minimo();
        let falhas = conferir_perfil(&perfil, Path::new("/nao/existe"));
        assert_eq!(falhas.len(), 1);
        assert!(falhas[0].contains("docs/conformidade/h/1.0.0.md"));
    }
}
