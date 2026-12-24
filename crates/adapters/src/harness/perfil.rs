//! `PerfilDeHarness`: o dado que parametriza o cliente ACP e a montagem
//! da sessão (TSR 7.2, itens 1 a 16, mais os campos "Mais").
//!
//! Versão completa da SD-07: além dos itens de protocolo que a SD-06 já
//! usava, entram a localização candidata do binário, os comandos de
//! versão/estado de login/login, os destinos de rede por modo de
//! autenticação, os caminhos e serviços `mach-lookup` medidos, a
//! preparação obrigatória, o ambiente e as opções proibidas e as
//! versões medidas ligadas a `docs/conformidade/`.
//!
//! Identificadores de modo do harness (`plan`, `default`, `build`) vivem
//! **aqui**, como dado do perfil — nunca no núcleo (ADR 2.1, invariante
//! da seção 4 do TSR).
//!
//! ## Item 8 "por versão" num struct achatado — decisão da SD-07
//!
//! O TSR 7.2 descreve o item 8 como `[(identificador, CategoriaDeModo)]`
//! **por versão**, enquanto o struct que o cliente ACP consome é
//! achatado (`modos_permitidos`). A forma escolhida: a lista por versão
//! vive em [`VersaoMedida::modos`] dentro de [`PerfilDeHarness::versoes_medidas`]
//! (item 16 — cada versão medida carrega o que a medição daquela versão
//! provou); o campo achatado `modos_permitidos` continua sendo a lista
//! **vigente**, preenchida pela composição com
//! [`PerfilDeHarness::para_versao`] a partir da versão instalada. Assim o
//! cliente ACP não muda de forma e a informação por versão não se perde:
//! duas versões medidas podem declarar modos diferentes, e a sessão usa
//! exatamente os da versão conferida pelo CA61. Hoje os três perfis têm
//! no máximo uma entrada em `versoes_medidas` quando há registro — mas
//! como a SD-10 ainda não produziu `docs/conformidade/`, os três nascem
//! com a lista **vazia** (harness indisponível é o estado de segurança
//! declarado pelo TSR 5 e pelo risco R8).

use std::fmt;

use squad_core::projeto::ModoDeAutenticacao;
use squad_core::sessao::CategoriaDeModo;

use crate::credencial::MecanismoDeEntrega;
use crate::modelo::MecanismoDeModelo;
use crate::proxy::lista::RegraDeDestino;

/// Item 9 do TSR 7.2: como o harness confirma o modo fixado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmacaoDeModo {
    /// A resposta do `session/set_mode` já é a confirmação: o cliente
    /// emite `ModoInformado` logo após o resultado.
    RespostaDoSetMode,
    /// A confirmação chega depois, como notificação `current_mode_update`.
    RespostaMaisNotificacao,
}

/// Item 11 do TSR 7.2: como montar a descrição de um pedido que chega sem
/// texto (o caso do Devin).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorrelacaoDePedido {
    Nenhuma,
    /// A descrição é a do último aviso de ferramenta. A montagem é do
    /// controlador; aqui fica o registro do que o perfil mediu.
    PeloUltimoAviso,
}

/// Item 12 do TSR 7.2 (com o item 7): como reconhecer o pedido de saída
/// do Plano e qual opção leva **direto** ao Manual (T-9).
///
/// `None` no perfil significa aprovação de plano **indisponível**: todo
/// pedido de saída chega ao dev como `disponivel: false` e é recusado
/// automaticamente pelo controlador (T-10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AprovacaoDePlano {
    /// `kind`s do `toolCall` que identificam o pedido de saída do Plano
    /// (no falso e nas medidas da fase 2, `switch_mode`).
    pub kinds_do_pedido: Vec<String>,
    /// Opção que leva direto ao Manual, casada contra `optionId`, `kind`
    /// ou `name` das opções oferecidas pelo harness.
    pub opcao_para_o_manual: String,
    /// Item 7: chave dentro de `toolCall.rawInput` onde está o texto do
    /// plano. `None`: o plano é o título do `toolCall`.
    pub campo_do_plano: Option<String>,
}

/// Itens 2 e 15 do TSR 7.2: de onde vem o `HOME` do processo do harness,
/// por modo de autenticação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HomeDoPerfil {
    /// `HOME` é o diretório de configuração próprio do projeto
    /// (`<dados>/projetos/<id>/harness/<perfil>/home`, TSR 7.9). Medido
    /// no spike para OpenCode e Devin, e para o Claude Code pelo canal.
    HomeProprio,
    /// `HOME` é o real do dev e o diretório de configuração vai por uma
    /// variável de ambiente que o perfil nomeia (o caso medido do Claude
    /// Code pelo login oficial: `CLAUDE_CONFIG_DIR`, porque o login mora
    /// no Keychain, que só funciona com o `HOME` real — fase 2).
    HomeRealComVariavel { nome: String },
}

impl HomeDoPerfil {
    /// O `HOME` para o `modo`. No [`ModoDeAutenticacao::LoginOficial`] é o
    /// `login_oficial`; no [`ModoDeAutenticacao::EnderecoEChave`], o
    /// `endereco_e_chave`.
    #[must_use]
    pub fn resolver<'a>(
        login_oficial: &'a Self,
        endereco_e_chave: &'a Self,
        modo: ModoDeAutenticacao,
    ) -> &'a Self {
        match modo {
            ModoDeAutenticacao::LoginOficial => login_oficial,
            ModoDeAutenticacao::EnderecoEChave => endereco_e_chave,
        }
    }
}

/// Candidato à localização do binário do harness ("Mais" do item 16).
/// Nunca é o binário pessoal do dev quando o produto usa outro caminho
/// (o Claude Code do produto é o do adaptador T-14, não o CLI pessoal).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CandidatoDeBinario {
    /// Relativo à pasta de dados do app (`<dados>/<relativo>`).
    NosDadosDoApp(String),
    /// Relativo ao `HOME` real do dev (ex.: `.opencode/bin/opencode`).
    NoHomeDoDev(String),
    /// Caminho absoluto da instalação medida (ex.: o `devin` dentro do
    /// bundle do Devin.app).
    Absoluto(String),
}

/// Qual programa um comando do perfil roda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgramaDoComando {
    /// O binário do próprio perfil (o que `localizacao` acha para `acp`).
    BinarioDoPerfil,
    /// Outro binário, localizado por candidato próprio (ex.: o CLI do
    /// Claude Code dentro do pacote do SDK, que não é o `claude-agent-acp`).
    Outro(CandidatoDeBinario),
}

/// Um comando declarativo do perfil (versão, estado de login, login):
/// programa e argumentos, nunca texto de shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComandoDoPerfil {
    pub programa: ProgramaDoComando,
    pub argumentos: Vec<String>,
}

/// "Mais" do item 16: como a versão instalada é lida antes de cada sessão
/// (CA61, TSR 7.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FonteDeVersao {
    /// Comando de versão, rodado sob perfil sem rede e ambiente limpo;
    /// a versão é o primeiro número `x.y[.z]` do stdout (ex.:
    /// `["--version"]`).
    PorComando(ComandoDoPerfil),
    /// Leitura do `package.json` instalado, **sem executar nada** — o
    /// caso do adaptador do Claude Code (T-14), em que a peça da SD-08 já
    /// confere a árvore instalada. `relativo` é o caminho dentro do
    /// diretório do adaptador.
    PorPackageJson { relativo: String },
}

/// Item 10 do TSR 7.2 (CA58): um arquivo que o app escreve no diretório
/// de configuração do projeto, com conteúdo fixo e hash esperado,
/// conferido antes de cada sessão e protegido pelo perfil contra escrita
/// do harness (gerador, camada 6).
///
/// O `sha256` é calculado do `conteudo` na construção — "esperado" aqui
/// significa "o hash exato do conteúdo declarado pelo perfil", não um
/// hash independente que pudesse divergir dele por erro de digitação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArquivoDePreparacao {
    /// Caminho relativo ao diretório de configuração do projeto (ex.:
    /// `opencode.json`). Nunca absoluto nem com `..`.
    pub relativo: String,
    /// Conteúdo fixo escrito pelo app.
    pub conteudo: String,
    /// `sha256` do `conteudo`, em hex minúsculo.
    pub sha256: String,
}

/// Destinos de rede medidos para um modo de autenticação (item 5).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RedeMedida {
    /// Regras de destino que o proxy libera (host + tipo + porta). Vazia
    /// quando o modo não fala com a internet pelo proxy (ex.: gateway
    /// loopback) ou quando nada foi medido.
    pub destinos: Vec<RegraDeDestino>,
    /// Exclusões que vencem as regras (TSR 7.3: tirar um host da conta).
    pub exclusoes: Vec<RegraDeDestino>,
    /// `true` só no OpenCode: o `acp` dele conversa com um servidor
    /// próprio por TCP local e precisa de `localhost` em qualquer porta
    /// (limite declarado, pergunta 8 da spec — spike ACP pergunta 3).
    pub loopback_amplo: bool,
}

/// Item 16 do TSR 7.2: uma versão medida do harness, ligada ao registro
/// de conformidade dela (T-16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersaoMedida {
    /// Texto exato da versão, como o método do perfil a lê.
    pub versao: String,
    /// Caminho do registro de conformidade no repositório, relativo à
    /// raiz (forma do T-16: `docs/conformidade/<harness>/<versão>.md`).
    /// O arquivo e o teste de existência dele são da SD-10 — o perfil só
    /// declara onde ele tem de estar.
    pub registro: String,
    /// Item 8 **desta versão**: `[(identificador opaco, categoria)]`.
    pub modos: Vec<(String, CategoriaDeModo)>,
}

/// Falhas de forma do perfil — validadas por [`PerfilDeHarness::validar`]
/// na carga do dado (falha fecha: perfil mal-formado não vira sessão).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDoPerfilDeHarness {
    /// Um argumento ACP é uma opção proibida do perfil (item 14 contra
    /// item 1 — a busca do CA51 começa aqui).
    ArgumentoProibido { argumento: String },
    /// `relativo` de [`ArquivoDePreparacao`] absoluto, vazio ou com `..`.
    PreparacaoComCaminhoInvalido { relativo: String },
    /// Duas `VersaoMedida` com o mesmo texto de versão.
    VersaoMedidaRepetida { versao: String },
    /// `VersaoMedida::registro` fora do formato `docs/conformidade/<h>/<v>.md`.
    RegistroDeConformidadeInvalido { versao: String },
}

impl fmt::Display for ErroDoPerfilDeHarness {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ArgumentoProibido { argumento } => write!(
                f,
                "o argumento ACP `{argumento}` é uma opção proibida do perfil"
            ),
            Self::PreparacaoComCaminhoInvalido { relativo } => write!(
                f,
                "o arquivo de preparação `{relativo}` não é um caminho relativo válido"
            ),
            Self::VersaoMedidaRepetida { versao } => {
                write!(f, "a versão medida `{versao}` aparece mais de uma vez")
            }
            Self::RegistroDeConformidadeInvalido { versao } => write!(
                f,
                "a versão `{versao}` não aponta para um registro em docs/conformidade/"
            ),
        }
    }
}

impl std::error::Error for ErroDoPerfilDeHarness {}

/// Perfil de um harness (TSR 7.2, itens 1 a 16).
///
/// `Clone`: o cliente compartilha um resumo com a thread leitora.
#[derive(Debug, Clone)]
pub struct PerfilDeHarness {
    /// Item 1: vetor de argumentos ACP passados ao binário (ex.:
    /// `["acp"]`). Nunca contém opção proibida — [`Self::validar`] prova.
    pub argumentos_acp: Vec<String>,
    /// Itens 2 e 15: `HOME` do processo no modo login oficial.
    pub home_no_login_oficial: HomeDoPerfil,
    /// Itens 2 e 15: `HOME` do processo no modo endereço e chave.
    pub home_no_endereco_e_chave: HomeDoPerfil,
    /// Item 3: como a credencial é entregue no modo endereço e chave.
    /// `NaoMedido` deixa o modo indisponível (TSR 7.8, R8).
    pub entrega_da_credencial: MecanismoDeEntrega,
    /// Pino de modelo no modo login oficial: como o `modelo` do cadastro
    /// chega ao processo. `NaoMedido` silencia o campo com aviso (é
    /// preferência, não credencial — nunca aplicado escondido).
    pub modelo_no_login_oficial: MecanismoDeModelo,
    /// Pino de modelo no modo endereço e chave. Medido hoje: o Claude
    /// Code aceita `ANTHROPIC_MODEL` no ambiente, que atravessa o
    /// `claude-agent-acp` até o campo `model` da requisição.
    pub modelo_no_endereco_e_chave: MecanismoDeModelo,
    /// Item 5, rede do modo login oficial.
    pub rede_do_login_oficial: RedeMedida,
    /// Item 5, rede do modo endereço e chave (o destino cadastrado entra
    /// como regra `Exato` na montagem — TSR 7.3).
    pub rede_do_endereco_e_chave: RedeMedida,
    /// Item 5, leitura de sistema medida (caminhos que o perfil libera
    /// para leitura, fora os já emitidos pelo gerador).
    pub leitura_de_sistema: Vec<String>,
    /// Item 5, serviços `mach-lookup` medidos (nunca da lista proibida do
    /// gerador — a validação é dele).
    pub mach_lookup: Vec<String>,
    /// Item 5, pseudoterminal, só se medido.
    pub pseudoterminal: bool,
    /// Programas de runtime localizados no `PATH` cujo diretório entra no
    /// `PATH` do processo e nas leituras de binário (o `node` do
    /// adaptador do Claude Code — o `.bin` do npm é shim que precisa do
    /// runtime). Vazio em harness de binário único.
    pub programas_do_path: Vec<String>,
    /// Item 6: trechos que marcam "não autenticado" nas mensagens de erro
    /// do harness, para o aviso claro do CA12.
    pub textos_de_nao_autenticado: Vec<String>,
    /// Item 8 vigente (ver a decisão "por versão" no topo do módulo):
    /// `[(identificador opaco, categoria)]`. É também a lista de
    /// permitidos: modo fora dela não é selecionável e, informado pelo
    /// harness sem pedido, encerra a sessão (CA48).
    pub modos_permitidos: Vec<(String, CategoriaDeModo)>,
    /// Item 9.
    pub confirmacao_do_modo: ConfirmacaoDeModo,
    /// Se `session/set_mode` for recusado, pode-se tentar
    /// `session/set_config_option` (TSR 7.1). Só `true` quando o perfil
    /// mediu a alternativa.
    pub set_config_option_como_alternativa: bool,
    /// Item 10: arquivos de preparação obrigatória (CA58). Vazio em
    /// harness que não precisa de arquivo escrito pelo app.
    pub preparacao_obrigatoria: Vec<ArquivoDePreparacao>,
    /// Item 11.
    pub correlacao_de_pedido: CorrelacaoDePedido,
    /// Item 12 (+7). `None`: aprovação indisponível neste harness (T-10).
    pub aprovacao_de_plano: Option<AprovacaoDePlano>,
    /// Item 13: nomes de variável de ambiente que o harness nunca recebe,
    /// além da base (a lista fechada já herda nada; isto cobre nomes que
    /// a própria montagem poderia passar por acidente — ex.: `DEVIN_MODEL`
    /// mudaria o comportamento fora do medido).
    pub ambiente_proibido: Vec<String>,
    /// Item 14: opções de linha de comando proibidas para este harness
    /// (execução na nuvem, pular permissão, trocar o tipo de agent). A
    /// [`Self::validar`] recusa perfil cujo `argumentos_acp` as contenha;
    /// a busca do CA51 compara com o que o adaptador monta.
    pub opcoes_proibidas: Vec<String>,
    /// Item 16: versões medidas, cada uma ligada ao registro dela em
    /// `docs/conformidade/`. **Vazia nesta tarefa**: sem registro de
    /// conformidade (SD-10), nenhum harness está utilizável — é o estado
    /// de segurança que o TSR 5 e o risco R8 declaram. Só o formato do
    /// registro é conferido aqui.
    pub versoes_medidas: Vec<VersaoMedida>,
    /// A versão que passou na conferência do CA61 — preenchida por
    /// [`Self::para_versao`]. `None` num perfil não resolvido: quando
    /// `confere_agent_info` é `true`, o cliente falha fechado se a
    /// montagem não conferiu a versão antes do `initialize` (o
    /// `agentInfo.version` só é comparável contra uma versão conferida).
    pub versao_conferida: Option<String>,
    /// "Mais": comando de versão (CA61).
    pub fonte_de_versao: FonteDeVersao,
    /// "Mais": o `initialize` devolve `agentInfo.version`, que a sessão
    /// confere contra a versão medida (TSR 7.5: "quando o perfil declarar
    /// que ele existe").
    pub confere_agent_info: bool,
    /// "Mais": comando de estado de login (só o booleano é lido — TSR
    /// 7.5, pergunta P6). `None` quando o login não foi medido.
    pub comando_de_estado_de_login: Option<ComandoDoPerfil>,
    /// "Mais": comando de login oficial, rodado pelo `login.command` no
    /// Terminal com ambiente limpo. `None` quando o login não foi medido.
    pub comando_de_login: Option<ComandoDoPerfil>,
    /// "Mais": localizações candidatas do binário, na ordem de busca.
    pub localizacao_do_binario: Vec<CandidatoDeBinario>,
    /// "Mais": família de nomes de variável de credencial deste harness —
    /// para a conferência 4 (CA32) e para o filtro de segredos. Vazia
    /// quando nenhum nome foi medido.
    pub familia_de_credencial: Vec<String>,
}

impl PerfilDeHarness {
    /// Item 3, forma do protocolo: a credencial vai pelo canal ACP?
    /// Derivada de `entrega_da_credencial` — não existe "perfil de canal"
    /// que discorde do mecanismo declarado (R1: o `authenticate` é por
    /// perfil, não por modo).
    #[must_use]
    pub fn credencial_pelo_canal(&self) -> bool {
        matches!(
            self.entrega_da_credencial,
            MecanismoDeEntrega::CanalDoProtocolo { .. }
        )
    }

    /// O `HOME` para o `modo` de autenticação (itens 2/15).
    #[must_use]
    pub fn home_para(&self, modo: ModoDeAutenticacao) -> &HomeDoPerfil {
        HomeDoPerfil::resolver(
            &self.home_no_login_oficial,
            &self.home_no_endereco_e_chave,
            modo,
        )
    }

    /// O mecanismo de pino de modelo para o `modo` de autenticação.
    #[must_use]
    pub fn modelo_para(&self, modo: ModoDeAutenticacao) -> &MecanismoDeModelo {
        match modo {
            ModoDeAutenticacao::LoginOficial => &self.modelo_no_login_oficial,
            ModoDeAutenticacao::EnderecoEChave => &self.modelo_no_endereco_e_chave,
        }
    }

    /// A rede para o `modo` de autenticação (item 5).
    #[must_use]
    pub fn rede_para(&self, modo: ModoDeAutenticacao) -> &RedeMedida {
        match modo {
            ModoDeAutenticacao::LoginOficial => &self.rede_do_login_oficial,
            ModoDeAutenticacao::EnderecoEChave => &self.rede_do_endereco_e_chave,
        }
    }

    /// Identificador do modo da `categoria`, se listado.
    pub fn id_do_modo(&self, categoria: CategoriaDeModo) -> Option<&str> {
        self.modos_permitidos
            .iter()
            .find(|(_, c)| *c == categoria)
            .map(|(id, _)| id.as_str())
    }

    /// Categoria do identificador `id`, ou `None` se fora da lista.
    pub fn categoria_do_modo(&self, id: &str) -> Option<CategoriaDeModo> {
        self.modos_permitidos
            .iter()
            .find(|(m, _)| m == id)
            .map(|(_, c)| *c)
    }

    /// O perfil resolvido para a `versao` instalada: os modos vigentes
    /// passam a ser os medidos daquela versão (item 8 "por versão") e
    /// `versao_conferida` registra a versão que a conferência aprovou —
    /// é ela que o cliente compara com o `agentInfo.version` do
    /// `initialize` quando `confere_agent_info` está ligado.
    /// `None` quando a versão não está na lista medida — o chamador
    /// transforma em `FalhaAoAbrir` (CA61).
    ///
    /// **Órfã até a fábrica de sessão (SD-10+):** hoje só a conferência
    /// de versão e os testes a chamam.
    #[must_use]
    pub fn para_versao(&self, versao: &str) -> Option<Self> {
        let medida = self.versoes_medidas.iter().find(|v| v.versao == versao)?;
        let mut resolvido = self.clone();
        resolvido.modos_permitidos = medida.modos.clone();
        resolvido.versao_conferida = Some(medida.versao.clone());
        Some(resolvido)
    }

    /// Validação de forma do dado, sem I/O: chamada quando o perfil é
    /// construído/carregado. Um `Err` aqui é defeito do dado embutido —
    /// falha fechada, nunca sessão.
    pub fn validar(&self) -> Result<(), ErroDoPerfilDeHarness> {
        for argumento in &self.argumentos_acp {
            // Comparação pelo NOME da opção, não pelo token inteiro:
            // `--agent=evil` é a opção `--agent` com o valor colado —
            // igualdade exata o deixava passar (BUG-04 do QA). A forma
            // separada (`--agent evil`) já era pega pelo match exato do
            // próprio argumento.
            let nome_da_opcao = argumento.split('=').next().unwrap_or(argumento);
            if self.opcoes_proibidas.iter().any(|p| p == nome_da_opcao) {
                return Err(ErroDoPerfilDeHarness::ArgumentoProibido {
                    argumento: argumento.clone(),
                });
            }
        }
        for arquivo in &self.preparacao_obrigatoria {
            let r = &arquivo.relativo;
            if r.is_empty()
                || r.starts_with('/')
                || r.split('/').any(|s| s.is_empty() || s == "." || s == "..")
            {
                return Err(ErroDoPerfilDeHarness::PreparacaoComCaminhoInvalido {
                    relativo: r.clone(),
                });
            }
        }
        for versao in &self.versoes_medidas {
            if self
                .versoes_medidas
                .iter()
                .filter(|v| v.versao == versao.versao)
                .count()
                > 1
            {
                return Err(ErroDoPerfilDeHarness::VersaoMedidaRepetida {
                    versao: versao.versao.clone(),
                });
            }
            let valido = versao.registro.starts_with("docs/conformidade/")
                && versao.registro.ends_with(".md")
                && !versao.registro.contains("..");
            if !valido {
                return Err(ErroDoPerfilDeHarness::RegistroDeConformidadeInvalido {
                    versao: versao.versao.clone(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::acp::cliente::CabecalhoDaChave;
    use crate::credencial::NomesDeVariaveis;

    fn base() -> PerfilDeHarness {
        PerfilDeHarness {
            argumentos_acp: vec!["acp".to_string()],
            home_no_login_oficial: HomeDoPerfil::HomeProprio,
            home_no_endereco_e_chave: HomeDoPerfil::HomeProprio,
            entrega_da_credencial: MecanismoDeEntrega::NaoMedido,
            modelo_no_login_oficial: MecanismoDeModelo::NaoMedido,
            modelo_no_endereco_e_chave: MecanismoDeModelo::NaoMedido,
            rede_do_login_oficial: RedeMedida::default(),
            rede_do_endereco_e_chave: RedeMedida::default(),
            leitura_de_sistema: Vec::new(),
            mach_lookup: Vec::new(),
            pseudoterminal: false,
            programas_do_path: Vec::new(),
            textos_de_nao_autenticado: Vec::new(),
            modos_permitidos: vec![("plan".to_string(), CategoriaDeModo::Plano)],
            confirmacao_do_modo: ConfirmacaoDeModo::RespostaDoSetMode,
            set_config_option_como_alternativa: false,
            preparacao_obrigatoria: Vec::new(),
            correlacao_de_pedido: CorrelacaoDePedido::Nenhuma,
            aprovacao_de_plano: None,
            ambiente_proibido: Vec::new(),
            opcoes_proibidas: vec!["--cloud".to_string()],
            versoes_medidas: Vec::new(),
            versao_conferida: None,
            fonte_de_versao: FonteDeVersao::PorComando(ComandoDoPerfil {
                programa: ProgramaDoComando::BinarioDoPerfil,
                argumentos: vec!["--version".to_string()],
            }),
            confere_agent_info: false,
            comando_de_estado_de_login: None,
            comando_de_login: None,
            localizacao_do_binario: Vec::new(),
            familia_de_credencial: Vec::new(),
        }
    }

    #[test]
    fn credencial_pelo_canal_segue_o_mecanismo_declarado() {
        assert!(!base().credencial_pelo_canal());
        let mut p = base();
        p.entrega_da_credencial = MecanismoDeEntrega::CanalDoProtocolo {
            cabecalho: CabecalhoDaChave::BearerToken,
        };
        assert!(p.credencial_pelo_canal());
        p.entrega_da_credencial = MecanismoDeEntrega::Variaveis {
            nomes: NomesDeVariaveis {
                endereco: "X_URL".to_string(),
                chave: "X_KEY".to_string(),
            },
        };
        assert!(!p.credencial_pelo_canal());
    }

    #[test]
    fn home_e_rede_seguem_o_modo() {
        let mut p = base();
        p.home_no_login_oficial = HomeDoPerfil::HomeRealComVariavel {
            nome: "CFG_DIR".to_string(),
        };
        assert!(matches!(
            p.home_para(ModoDeAutenticacao::LoginOficial),
            HomeDoPerfil::HomeRealComVariavel { .. }
        ));
        assert!(matches!(
            p.home_para(ModoDeAutenticacao::EnderecoEChave),
            HomeDoPerfil::HomeProprio
        ));
        p.rede_do_endereco_e_chave.loopback_amplo = true;
        assert!(!p.rede_para(ModoDeAutenticacao::LoginOficial).loopback_amplo);
        assert!(
            p.rede_para(ModoDeAutenticacao::EnderecoEChave)
                .loopback_amplo
        );
    }

    #[test]
    fn para_versao_troca_os_modos_pelos_da_versao_medida() {
        let mut p = base();
        p.versoes_medidas = vec![VersaoMedida {
            versao: "1.0".to_string(),
            registro: "docs/conformidade/h/1.0.md".to_string(),
            modos: vec![("manual".to_string(), CategoriaDeModo::Manual)],
        }];
        let r = p.para_versao("1.0").expect("versão medida");
        assert_eq!(
            r.modos_permitidos,
            vec![("manual".to_string(), CategoriaDeModo::Manual)]
        );
        assert_eq!(
            r.versao_conferida.as_deref(),
            Some("1.0"),
            "a resolução registra a versão conferida para o agentInfo"
        );
        assert!(p.versao_conferida.is_none());
        assert!(p.para_versao("9.9").is_none());
    }

    #[test]
    fn validar_reprova_opcao_proibida_com_valor_colado() {
        // BUG-04 (QA rodada 1): `--agent=evil` evadia a comparação exata.
        // O casamento é pelo nome da opção — com `=` ou como argumento
        // próprio — sem falso positivo em texto que só contém o nome.
        let mut p = base();
        p.opcoes_proibidas = vec!["--agent".to_string(), "--cloud".to_string()];
        p.argumentos_acp = vec!["acp".to_string(), "--agent=evil".to_string()];
        assert_eq!(
            p.validar(),
            Err(ErroDoPerfilDeHarness::ArgumentoProibido {
                argumento: "--agent=evil".to_string()
            })
        );
        // Forma separada (o valor é o argumento seguinte).
        p.argumentos_acp = vec!["acp".to_string(), "--agent".to_string()];
        assert!(matches!(
            p.validar(),
            Err(ErroDoPerfilDeHarness::ArgumentoProibido { .. })
        ));
        // Sem falso positivo: opção diferente que só começa igual, e um
        // valor de outra opção que contém o texto, passam.
        p.argumentos_acp = vec![
            "acp".to_string(),
            "--agents-disponiveis".to_string(),
            "--outra=--agent".to_string(),
            "valor".to_string(),
        ];
        assert_eq!(p.validar(), Ok(()));
    }

    #[test]
    fn validar_reprova_argumento_proibido() {
        let mut p = base();
        p.argumentos_acp = vec!["acp".to_string(), "--cloud".to_string()];
        assert_eq!(
            p.validar(),
            Err(ErroDoPerfilDeHarness::ArgumentoProibido {
                argumento: "--cloud".to_string()
            })
        );
    }

    #[test]
    fn validar_reprova_preparacao_com_caminho_ruim() {
        for relativo in ["/absoluto", "../foge", "a//b", "", "a/../b"] {
            let mut p = base();
            p.preparacao_obrigatoria = vec![ArquivoDePreparacao {
                relativo: relativo.to_string(),
                conteudo: "x".to_string(),
                sha256: "0".repeat(64),
            }];
            assert!(matches!(
                p.validar(),
                Err(ErroDoPerfilDeHarness::PreparacaoComCaminhoInvalido { .. })
            ));
        }
        let mut p = base();
        p.preparacao_obrigatoria = vec![ArquivoDePreparacao {
            relativo: "cfg/opencode.json".to_string(),
            conteudo: "x".to_string(),
            sha256: "0".repeat(64),
        }];
        assert_eq!(p.validar(), Ok(()));
    }

    #[test]
    fn validar_reprova_versao_repetida_e_registro_ruim() {
        let mut p = base();
        p.versoes_medidas = vec![
            VersaoMedida {
                versao: "1".to_string(),
                registro: "docs/conformidade/h/1.md".to_string(),
                modos: Vec::new(),
            },
            VersaoMedida {
                versao: "1".to_string(),
                registro: "docs/conformidade/h/1.md".to_string(),
                modos: Vec::new(),
            },
        ];
        assert!(matches!(
            p.validar(),
            Err(ErroDoPerfilDeHarness::VersaoMedidaRepetida { .. })
        ));
        p.versoes_medidas = vec![VersaoMedida {
            versao: "1".to_string(),
            registro: "outro/lugar/1.md".to_string(),
            modos: Vec::new(),
        }];
        assert!(matches!(
            p.validar(),
            Err(ErroDoPerfilDeHarness::RegistroDeConformidadeInvalido { .. })
        ));
    }
}
