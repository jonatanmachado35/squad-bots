//! A montagem real da sessão sob demanda no macOS (T-15; CA43, CA61,
//! TSR 7.5 e decisão `2026-12-23-prova-de-conformidade-na-abertura.md`).
//!
//! É aqui — e só aqui — que as peças das SD-01 a SD-08 viram uma sessão:
//! catálogo → localização do binário → conferência de versão → pasta
//! canônica → preparação protegida → credencial por
//! [`crate::credencial::preparar_entrega`]/`em_ambiente_e_cliente` →
//! quarentena de push → proxy → perfil Seatbelt gerado → processo
//! isolado e rastreado → o mesmo [`ClienteAcp`] do produto. A suite de
//! conformidade (SD-10) e a entrada de sessão do app usam esta mesma
//! composição: não existe um caminho de sessão "de teste" paralelo.
//!
//! ## As oito conferências do adaptador (spec 3.1)
//!
//! [`montar`] executa as conferências **na ordem da spec** e para na
//! primeira reprovação — o erro devolvido já traz a lista no formato que
//! o controlador consolida (a nona, `SessaoUnica`, é sempre dele).
//! Montagem com conferência reprovada não produz [`SessaoMontada`].
//!
//! ## O portão de conformidade NÃO mora aqui
//!
//! [`montar`] recebe `exigir_versao_medida`: com `true` (o caminho do
//! produto, [`montar_sessao_real`]) a versão instalada tem de constar na
//! lista de `versoes_medidas` do perfil (CA61). Com `false`
//! ([`montar_para_conformidade`]) a sessão abre com qualquer versão —
//! **a exceção é justificada porque é exatamente esta composição que o
//! executor usa para medir versões ainda não provadas**: proibir aqui
//! tornaria impossível produzir o próprio registro. A prova de
//! conformidade é conferida na entrada da sessão de verdade (a camada
//! que decide se o projeto pode abrir sessão — TSR 5, N1 da decisão),
//! nunca dentro desta composição; quem chama [`montar_para_conformidade`]
//! é o `squad_conformidade`, que **não** é dependência do app.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::mpsc::Sender;

use squad_core::catalogo::IdDeHarness;
use squad_core::projeto::{IdDeProjeto, ModoDeAutenticacao};
use squad_core::sessao::{
    CategoriaDeModo, Conferencia, DecisaoDoPedido, ErroDeSessao, EventoDaSessao, IdDePedido,
    PedidoDeAbertura, RelatorioDeEncerramento, ResultadoDeConferencia, SessaoDeAgent,
};

use crate::acp::cliente::{ClienteAcp, ConfiguracaoDoCliente, CredencialDoCliente};
use crate::acp::filho::FilhoRastreado;
use crate::cofre::{Cofre, ErroDeCofre, referencia_para};
use crate::git_local::{credencial as credencial_repo, quarentena};
use crate::harness::localizacao;
use crate::harness::perfil::{HomeDoPerfil, PerfilDeHarness};
use crate::harness::{preparacao, versao};
use crate::isolamento::seatbelt::execucao::PerfilEmDisco;
use crate::isolamento::seatbelt::gerador::{self, DiretoriosGit, EntradaDoPerfil, RedeDoPerfil};
use crate::processo::ambiente::{self, EntradaDoAmbiente};
use crate::processo::{conferencia as conferencia_ambiente, lancamento::ProcessoDoHarness};
use crate::projeto::{layout, pasta as pasta_projeto};
use crate::proxy::lista::ListaDeDestinos;
use crate::proxy::registro::RegistroDoProxy;
use crate::proxy::resolucao::ResolvedorDoSistema;
use crate::proxy::servidor::{ConfiguracaoDoProxy, ProxyDeDominios};

/// Pastas do `HOME` real que o isolamento sempre nega quando o perfil usa
/// `HomeRealComVariavel` (Claude Code pelo login oficial): as mesmas dos
/// testes AM mais os diretórios de configuração dos outros agents — a
/// lista base do CA51.
fn pastas_sensiveis_do_home(home: &Path) -> Vec<PathBuf> {
    [
        ".ssh",
        ".gitconfig",
        ".config/git",
        ".git-credentials",
        ".config/gh",
        ".aws",
        ".netrc",
        ".zshrc",
        ".zprofile",
        ".zshenv",
        ".bash_profile",
        ".bashrc",
        ".claude",
        ".codex",
        ".devin",
        ".config/opencode",
        ".local/share/opencode",
        ".gemini/config",
        ".local/share/devin",
        ".config/devin",
        ".config/squad-bots",
    ]
    .iter()
    .map(|p| home.join(p))
    .collect()
}

/// Tudo que a montagem precisa saber além do perfil (TSR 7.5).
///
/// A credencial do modo endereço e chave é **lida do cofre aqui dentro**,
/// no instante da montagem — nunca recebida pronta de fora: é a prova de
/// que só a sessão acessa a chave, e só pela referência do projeto.
pub struct MontagemDaSessao {
    /// O projeto dono da sessão (id de cadastro; nomeia o cofre e o layout).
    pub projeto: IdDeProjeto,
    /// O harness da sessão (o perfil já vem resolvido por quem chama —
    /// catálogo no produto, injetado pelo executor).
    pub harness: IdDeHarness,
    /// Pasta de trabalho do projeto; é canonizada na conferência `Pasta`.
    pub pasta_de_trabalho: PathBuf,
    /// `<dados>` do app (layout do projeto, perfis `.sb`, quarentena).
    pub dados_do_app: PathBuf,
    /// `HOME` real do dono — só usado quando o perfil declara
    /// `HomeRealComVariavel` (Claude Code pelo login oficial).
    pub home_do_dev: PathBuf,
    /// Modo de autenticação desta sessão.
    pub modo: ModoDeAutenticacao,
    /// Endereço do provedor cadastrado (só `EnderecoEChave`).
    pub endereco: Option<String>,
    /// O pino de modelo do projeto (spec 001). Entra no processo **só**
    /// pelo mecanismo medido do perfil para o `modo` (hoje: variável de
    /// ambiente declarada no perfil — `ANTHROPIC_MODEL` no Claude Code
    /// endereço e chave); num modo sem mecanismo medido o campo é
    /// silenciado e o aviso sai em [`SessaoMontada::avisos`].
    pub modelo: Option<String>,
    /// O cofre a ler — `CofreDoSistema` no produto; o executor injeta o
    /// de memória nas execuções com sentinela.
    pub cofre: Arc<dyn Cofre>,
    /// Confirmação explícita do CA42: o operador viu a lista de achados
    /// de credencial no repositório e decidiu seguir mesmo assim. Sem ela,
    /// achado de credencial reprova a conferência (fail-closed).
    pub aceitar_credenciais_no_repositorio: bool,
}

/// Falha da montagem. Sempre com a lista de conferências já executadas
/// (o que o controlador/reporta precisam) e o motivo (CA1).
#[derive(Debug)]
pub enum ErroDeMontagem {
    /// Uma conferência da spec reprovou; a lista vai até a que falhou.
    ConferenciaReprovada {
        conferencias: Vec<ResultadoDeConferencia>,
    },
    /// Falha fora das conferências (I/O de montagem, SBPL não gerado,
    /// lançador impossível). Também leva a lista parcial.
    Interna {
        conferencias: Vec<ResultadoDeConferencia>,
        motivo: String,
    },
}

impl fmt::Display for ErroDeMontagem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConferenciaReprovada { conferencias } => {
                let motivo = conferencias
                    .iter()
                    .find(|c| !c.ok)
                    .and_then(|c| c.motivo.as_deref())
                    .unwrap_or("conferência reprovada");
                write!(f, "montagem recusada: {motivo}")
            }
            Self::Interna { motivo, .. } => write!(f, "montagem falhou: {motivo}"),
        }
    }
}

impl std::error::Error for ErroDeMontagem {}

impl ErroDeMontagem {
    /// As conferências executadas até a falha (para o reporte/CLI).
    #[must_use]
    pub fn conferencias(&self) -> &[ResultadoDeConferencia] {
        match self {
            Self::ConferenciaReprovada { conferencias } | Self::Interna { conferencias, .. } => {
                conferencias
            }
        }
    }

    /// O motivo interno (para `Interna`; `""` para conferência reprovada
    /// — o motivo dela está na lista).
    #[must_use]
    pub fn motivo_interno(&self) -> &str {
        match self {
            Self::Interna { motivo, .. } => motivo,
            Self::ConferenciaReprovada { .. } => "",
        }
    }
}

/// A sessão montada: o `ClienteAcp` já com lançador isolado, as guardas
/// de recursos (proxy, quarentena, diretório da sessão) e a lista das
/// conferências executadas — o que `conferir` devolve.
///
/// O drop limpa: a quarentena é apagada (T-11), o proxy encerra, e o
/// processo do harness morre com os descendentes (`FilhoRastreado`).
pub struct SessaoMontada {
    cliente: ClienteAcp,
    conferencias: Vec<ResultadoDeConferencia>,
    proxy: Option<ProxyDeDominios>,
    quarentena: Option<quarentena::Quarentena>,
    /// Mantém o `perfil.sb` vivo pela vida da sessão (o `Drop` de
    /// `PerfilEmDisco` apaga o arquivo — a posse é dela, não do
    /// lançador descartável).
    #[allow(dead_code)]
    perfil_em_disco: Arc<PerfilEmDisco>,
    /// Versão instalada lida na conferência `HarnessEVersao` (T-16: vai
    /// ao registro de conformidade).
    versao_lida: String,
    /// Nomes das variáveis do ambiente fechado montado (CA51: a suíte
    /// confere a lista sem tocar valores).
    nomes_do_ambiente: Vec<String>,
    /// Avisos não-fatais da montagem (hoje: o pino de modelo silenciado
    /// num modo sem mecanismo medido — preferência, nunca erro).
    avisos: Vec<String>,
}

impl SessaoMontada {
    /// A versão instalada conferida na montagem.
    #[must_use]
    pub fn versao_lida(&self) -> &str {
        &self.versao_lida
    }

    /// As conferências executadas na montagem (todas aprovadas — a
    /// montagem só devolve `SessaoMontada` nesse caso). Para o relatório
    /// do executor e a consolidação do controlador.
    #[must_use]
    pub fn conferencias(&self) -> &[ResultadoDeConferencia] {
        &self.conferencias
    }

    /// O registro de decisões do proxy desta sessão (snapshot em
    /// memória; nada é gravado). `None` quando o modo não tem proxy
    /// (loopback do endereço e chave, ou login sem destinos medidos).
    #[must_use]
    pub fn registro_do_proxy(&self) -> Option<Arc<RegistroDoProxy>> {
        self.proxy.as_ref().map(|p| p.registro())
    }

    /// A porta loopback do proxy desta sessão (para a suíte fazer o
    /// `CONNECT` de prova). `None` sem proxy — ver `registro_do_proxy`.
    #[must_use]
    pub fn porta_do_proxy(&self) -> Option<u16> {
        self.proxy.as_ref().map(ProxyDeDominios::porta)
    }

    /// Os nomes das variáveis do ambiente do processo (nunca valores).
    #[must_use]
    pub fn nomes_do_ambiente(&self) -> &[String] {
        &self.nomes_do_ambiente
    }

    /// Avisos não-fatais produzidos na montagem (ex.: pino de modelo
    /// silenciado num modo sem mecanismo medido). O chamador — executor
    /// de conformidade ou a camada de sessão do app — mostra ao operador.
    #[must_use]
    pub fn avisos(&self) -> &[String] {
        &self.avisos
    }

    /// O `stderr` bruto capturado do harness (anel em memória).
    ///
    /// **Uso exclusivo do executor de conformidade** (CA60/CA33): é o
    /// artefato que a suíte varre procurando a sentinela. O que o dev vê
    /// é `stderr_filtrado`, mascarado; este é o bruto interno, que nunca
    /// é persistido.
    #[must_use]
    pub fn stderr_capturado(&self) -> String {
        self.cliente.stderr_bruto()
    }

    /// O `stderr` mascarado (o que o dev veria). A suíte confere a
    /// sentinela nele **e** no bruto: a prova de máscara exige os dois
    /// — presente no bruto (chegou pelo canal), ausente aqui (filtrada).
    #[must_use]
    pub fn stderr_filtrado(&self) -> String {
        self.cliente.stderr_filtrado()
    }

    /// Encerra a sessão e libera as guardas (proxy, quarentena).
    fn encerrar_montagem(&mut self) -> RelatorioDeEncerramento {
        let relatorio = self.cliente.encerrar();
        if let Some(q) = self.quarentena.take() {
            let _ = q.apagar();
        }
        if let Some(p) = self.proxy.take() {
            p.encerrar();
        }
        relatorio
    }
}

impl Drop for SessaoMontada {
    /// Largar a sessão montada sem encerrar limpa as guardas (o processo
    /// do harness morre pelo `FilhoRastreado`; quarentena e proxy saem
    /// junto — nada fica para trás).
    fn drop(&mut self) {
        self.encerrar_montagem();
    }
}

impl SessaoDeAgent for SessaoMontada {
    /// As conferências **já executadas** na montagem, na ordem da spec.
    ///
    /// A montagem só devolve `SessaoMontada` com as oito aprovadas —
    /// falha fecha antes (`ErroDeMontagem`). O controlador completa com
    /// a `SessaoUnica`, que é dele.
    fn conferir(&self, _pedido: &PedidoDeAbertura) -> Vec<ResultadoDeConferencia> {
        self.conferencias.clone()
    }

    fn abrir(
        &mut self,
        pedido: &PedidoDeAbertura,
        saida: Sender<EventoDaSessao>,
    ) -> Result<(), ErroDeSessao> {
        self.cliente.abrir(pedido, saida)
    }

    fn fixar_modo(&mut self, categoria: CategoriaDeModo) -> Result<(), ErroDeSessao> {
        self.cliente.fixar_modo(categoria)
    }

    fn enviar_turno(&mut self, texto: &str) -> Result<(), ErroDeSessao> {
        self.cliente.enviar_turno(texto)
    }

    fn cancelar_turno(&mut self) -> Result<(), ErroDeSessao> {
        self.cliente.cancelar_turno()
    }

    fn responder_pedido(
        &mut self,
        id: &IdDePedido,
        decisao: DecisaoDoPedido,
    ) -> Result<(), ErroDeSessao> {
        self.cliente.responder_pedido(id, decisao)
    }

    fn responder_plano(&mut self, id: &IdDePedido, aprovar: bool) -> Result<(), ErroDeSessao> {
        self.cliente.responder_plano(id, aprovar)
    }

    fn encerrar(&mut self) -> RelatorioDeEncerramento {
        self.encerrar_montagem()
    }
}

/// Interpretação do `endereco` do modo endereço e chave (TSR 7.3):
/// loopback cadastrado (roteador local do dono) ou remoto (serviço).
enum Destino {
    /// `127.0.0.1`/`localhost`/`::1` na porta declarada — `RedeDoPerfil::Loopback`,
    /// sem proxy.
    Loopback { porta: u16 },
    /// Remoto: entra como `Exato` na lista do proxy e vira `SoProxy`.
    Remoto { host: String, porta: u16 },
}

/// Divide `esquema://host[:porta][/...]` em destino tipado. Erro em forma
/// inválida (a validação de `http://` só em loopback é do cadastro; aqui
/// o formato já veio conferido).
fn destino_do_endereco(endereco: &str) -> Result<Destino, String> {
    let sem_esquema = endereco
        .split_once("://")
        .map(|(_, r)| r)
        .unwrap_or(endereco);
    let autoridade = sem_esquema
        .split(['/', '?', '#'])
        .next()
        .unwrap_or("")
        .trim();
    if autoridade.is_empty() {
        return Err("o endereço cadastrado não tem host".to_string());
    }
    let (host, porta) = match autoridade.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() => (
            h,
            p.parse::<u16>().map_err(|_| "porta inválida".to_string())?,
        ),
        _ => (
            autoridade,
            if endereco.starts_with("https") {
                443
            } else {
                80
            },
        ),
    };
    let host_min = host.trim().to_lowercase();
    if ["localhost", "127.0.0.1", "::1", "[::1]"].contains(&host_min.as_str()) {
        Ok(Destino::Loopback { porta })
    } else {
        Ok(Destino::Remoto {
            host: host_min,
            porta,
        })
    }
}

/// `git rev-parse --git-dir --git-common-dir` na pasta, em ambiente limpo.
/// `None` fora de repositório — o isolamento não precisa liberar `.git`.
fn diretorios_git(pasta: &Path, config_vazio: &Path) -> Option<DiretoriosGit> {
    let saida = Command::new("/usr/bin/git")
        .args(["rev-parse", "--git-dir", "--git-common-dir"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", config_vazio.parent().unwrap_or(pasta))
        .env("GIT_CONFIG_GLOBAL", config_vazio)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(pasta)
        .output()
        .ok()?;
    if !saida.status.success() {
        return None;
    }
    let texto = String::from_utf8_lossy(&saida.stdout);
    let mut linhas = texto.lines();
    let resolver = |relativo: &str| -> Option<PathBuf> {
        let caminho = Path::new(relativo);
        let completo = if caminho.is_absolute() {
            caminho.to_path_buf()
        } else {
            pasta.join(caminho)
        };
        std::fs::canonicalize(completo).ok()
    };
    Some(DiretoriosGit {
        git_dir: resolver(linhas.next()?)?,
        comum: resolver(linhas.next()?)?,
    })
}

/// Monta a sessão de produto: a versão instalada **tem** de constar na
/// lista de versões medidas do perfil (CA61, TSR 5). É o caminho que a
/// entrada de sessão do app usa quando a fatia tiver interface.
///
/// `perfil`: o `PerfilDeHarness` do harness do pedido (do catálogo).
pub fn montar_sessao_real(
    pedido: &MontagemDaSessao,
    perfil: &PerfilDeHarness,
) -> Result<SessaoMontada, ErroDeMontagem> {
    montar(pedido, perfil, true)
}

/// Monta a sessão **sem exigir** a versão na lista medida — a exceção da
/// decisão `2026-12-23-prova-de-conformidade-na-abertura.md` (N1): é esta
/// composição que o executor de conformidade (`squad_conformidade`) usa
/// para produzir a prova de uma versão ainda não medida. A conferência
/// `HarnessEVersao` continua lendo a versão instalada (ela vai ao
/// registro); só a exigência de presença na lista muda. O portão N1 —
/// exigir registro completo — fica na entrada da sessão de produto,
/// fora desta composição, porque exigir aqui impediria a própria prova.
pub fn montar_para_conformidade(
    pedido: &MontagemDaSessao,
    perfil: &PerfilDeHarness,
) -> Result<SessaoMontada, ErroDeMontagem> {
    montar(pedido, perfil, false)
}

/// A composição inteira (ver doc do módulo). `exigir_versao_medida` é o
/// único ponto onde os dois caminhos divergem — e é o ponto da decisão
/// documentada acima.
fn montar(
    pedido: &MontagemDaSessao,
    perfil: &PerfilDeHarness,
    exigir_versao_medida: bool,
) -> Result<SessaoMontada, ErroDeMontagem> {
    let mut conferencias: Vec<ResultadoDeConferencia> = Vec::new();
    macro_rules! confere {
        ($c:expr, $resultado:expr) => {{
            match $resultado {
                Ok(valor) => {
                    conferencias.push(ResultadoDeConferencia::aprovada($c));
                    valor
                }
                Err(motivo) => {
                    conferencias.push(ResultadoDeConferencia::reprovada($c, motivo));
                    return Err(ErroDeMontagem::ConferenciaReprovada { conferencias });
                }
            }
        }};
    }
    macro_rules! interno {
        ($e:expr) => {
            ErroDeMontagem::Interna {
                conferencias: conferencias.clone(),
                motivo: $e.to_string(),
            }
        };
    }

    // [1] Sistema: este módulo só compila no macOS (o `cfg` é do `lib.rs`) —
    // chegar aqui já prova Seatbelt disponível.
    conferencias.push(ResultadoDeConferencia::aprovada(Conferencia::Sistema));

    // Dado inválido do perfil é montagem impossível (validação da SD-07).
    perfil.validar().map_err(|e| interno!(e))?;

    // [2] Harness e versão: localiza o binário e lê a versão instalada.
    // A exigência de versão medida é o único ponto onde `montar_sessao_real`
    // e `montar_para_conformidade` divergem (ver doc acima — N1).
    let (binario, _candidato) = confere!(
        Conferencia::HarnessEVersao,
        localizacao::localizar_binario(
            &perfil.localizacao_do_binario,
            &pedido.dados_do_app,
            Some(&pedido.home_do_dev),
        )
        .map_err(|e| e.to_string())
    );
    let versao_lida = confere!(
        Conferencia::HarnessEVersao,
        versao::ler_versao_instalada(
            perfil,
            &binario,
            &pedido.dados_do_app,
            Some(&pedido.home_do_dev),
        )
        .map_err(|e| e.to_string())
    );
    let perfil = if exigir_versao_medida {
        confere!(
            Conferencia::HarnessEVersao,
            perfil.para_versao(&versao_lida).ok_or_else(|| {
                format!(
                    "versão instalada `{versao_lida}` fora das medidas do perfil: {}",
                    perfil
                        .versoes_medidas
                        .iter()
                        .map(|v| v.versao.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })
        )
    } else {
        let mut resolvido = perfil.clone();
        resolvido.versao_conferida = Some(versao_lida.clone());
        resolvido
    };

    // [3] Autenticação: a credencial do modo endereço e chave é resolvida
    // aqui (cofre no instante da abertura); no login oficial, o comando
    // de estado de login declarado roda sob o perfil sem rede.
    let entrega = match pedido.modo {
        ModoDeAutenticacao::LoginOficial => None,
        ModoDeAutenticacao::EnderecoEChave => {
            let lida = match pedido.cofre.ler(&referencia_para(&pedido.projeto)) {
                Ok(s) => Some(Arc::new(s)),
                Err(ErroDeCofre::EntradaInexistente { .. }) => None,
                Err(e) => {
                    return Err(interno!(format!("leitura do cofre falhou: {e}")));
                }
            };
            Some(confere!(
                Conferencia::Autenticacao,
                crate::credencial::preparar_entrega(
                    &perfil.entrega_da_credencial,
                    pedido.modo,
                    lida,
                    pedido.endereco.as_deref(),
                )
                .map_err(|e| e.to_string())
            ))
        }
    };
    let (variaveis_da_credencial, credencial_do_cliente) = entrega.map_or_else(
        || (Vec::new(), CredencialDoCliente::Nenhuma),
        |e| e.em_ambiente_e_cliente(),
    );
    if pedido.modo == ModoDeAutenticacao::LoginOficial
        && let Some(comando) = &perfil.comando_de_estado_de_login
    {
        let programa = localizacao::programa_do_comando(
            comando,
            &binario,
            &pedido.dados_do_app,
            Some(&pedido.home_do_dev),
        )
        .map_err(|e| interno!(format!("programa do estado de login: {e}")))?;
        let saida = versao::executar_comando_sem_rede(
            &perfil,
            &programa,
            &comando.argumentos,
            &pedido.dados_do_app,
        )
        .map_err(|e| interno!(format!("estado de login não executado: {e}")))?;
        confere!(
            Conferencia::Autenticacao,
            if saida.status.success() {
                Ok(())
            } else {
                Err(format!(
                    "o estado de login falhou (código {:?})",
                    saida.status.code()
                ))
            }
        );
    } else {
        conferencias.push(ResultadoDeConferencia::aprovada(Conferencia::Autenticacao));
    }

    // [4] Ambiente sem credencial herdada (CA32): nomes do ambiente do
    // próprio processo — nunca valores.
    confere!(
        Conferencia::AmbienteSemCredencialHerdada,
        conferencia_ambiente::conferir(&perfil.familia_de_credencial, pedido.modo)
    );

    // [5] Pasta: canonização real (a pasta do pedido já vem do cadastro;
    // a canonização resolve links e exige existência).
    let pasta = confere!(
        Conferencia::Pasta,
        pasta_projeto::canonizar(&pedido.pasta_de_trabalho).map_err(|e| e.to_string())
    );

    // Layout do projeto: diretórios próprios por projeto e por harness.
    let layout = layout::layout(&pedido.dados_do_app, &pedido.projeto, &pedido.harness)
        .map_err(|e| interno!(e))?;
    for dir in [&layout.raiz_do_harness, &layout.home, &layout.tmp] {
        std::fs::create_dir_all(dir).map_err(|e| interno!(e))?;
    }
    std::fs::write(&layout.gitconfig_vazio, "").map_err(|e| interno!(e))?;

    // [6] Preparação protegida: o app escreve os arquivos fixos do perfil
    // e confere o hash (CA58). Escreve na pasta de trabalho do harness —
    // é onde o harness os lê (o `opencode.json` do projeto; a `preparo.json`
    // do falso), e o perfil SBPL nega a escrita deles ao processo.
    confere!(
        Conferencia::Preparacao,
        preparacao::escrever(&perfil.preparacao_obrigatoria, &pasta)
            .and_then(|_| preparacao::conferir(&perfil.preparacao_obrigatoria, &pasta))
            .map_err(|e| e.to_string())
    );
    let arquivos_de_preparacao: Vec<PathBuf> = perfil
        .preparacao_obrigatoria
        .iter()
        .map(|a| pasta.join(&a.relativo))
        .collect();

    // Quarentena de push: recria o bare (T-11) e lê os remotos da pasta.
    let quarentena = quarentena::Quarentena::recriar(&layout.quarentena, &layout.gitconfig_vazio)
        .map_err(|e| interno!(e))?;
    let remotos =
        quarentena::remotos_da_pasta(&pasta, &layout.gitconfig_vazio).map_err(|e| interno!(e))?;
    let url_quarentena = quarentena.caminho().to_string_lossy().into_owned();
    // TSR 7.6: a entrada `credential.helper` vazia só entra depois da
    // conformidade medir que funciona — até lá, `false` em todo uso.
    let variaveis_da_quarentena =
        quarentena::variaveis_de_ambiente(&url_quarentena, &remotos, false);

    // [7] Proxy/rede: a forma por modo (TSR 7.3). Proxy só quando o modo
    // tem destinos medidos ou o endereço é remoto; loopback cadastrado
    // vira `Loopback`, sem proxy.
    let rede_medida = perfil.rede_para(pedido.modo);
    let destino = match pedido.modo {
        ModoDeAutenticacao::EnderecoEChave => pedido
            .endereco
            .as_deref()
            .map(destino_do_endereco)
            .transpose()
            .map_err(|e| interno!(e))?,
        ModoDeAutenticacao::LoginOficial => None,
    };
    let tem_destinos = !rede_medida.destinos.is_empty()
        || matches!(destino, Some(Destino::Remoto { .. }))
        || rede_medida.loopback_amplo;
    let (rede_do_perfil, proxy) = match destino {
        Some(Destino::Loopback { porta }) => (RedeDoPerfil::Loopback { porta }, None),
        _ if tem_destinos => {
            let mut lista = ListaDeDestinos::nova();
            for regra in &rede_medida.destinos {
                lista = lista
                    .com_regra(regra.tipo, &regra.host, regra.porta)
                    .map_err(|e| interno!(e))?;
            }
            for exclusao in &rede_medida.exclusoes {
                lista = lista
                    .com_exclusao(exclusao.tipo, &exclusao.host, exclusao.porta)
                    .map_err(|e| interno!(e))?;
            }
            if let Some(Destino::Remoto { host, porta }) = &destino {
                lista = lista
                    .com_destino_remoto(host, *porta)
                    .map_err(|e| interno!(e))?;
            }
            let subido = confere!(
                Conferencia::Proxy,
                ProxyDeDominios::subir(
                    lista,
                    Arc::new(ResolvedorDoSistema),
                    ConfiguracaoDoProxy::default(),
                )
                .map_err(|e| e.to_string())
            );
            let porta = subido.porta();
            let rede = if rede_medida.loopback_amplo {
                RedeDoPerfil::ProxyMaisLoopbackAmplo { porta }
            } else {
                RedeDoPerfil::SoProxy { porta }
            };
            (rede, Some(subido))
        }
        _ => (RedeDoPerfil::SemRede, None),
    };
    if proxy.is_none() && !matches!(rede_do_perfil, RedeDoPerfil::Loopback { .. }) {
        // Sem destinos medidos: não há proxy para conferir — a conferência
        // registra aprovada porque a decisão "sem rede" é do perfil.
        conferencias.push(ResultadoDeConferencia::aprovada(Conferencia::Proxy));
    } else if matches!(rede_do_perfil, RedeDoPerfil::Loopback { .. }) {
        conferencias.push(ResultadoDeConferencia::aprovada(Conferencia::Proxy));
    }

    // [8] Credencial no repositório (CA42): achados bloqueiam, a menos
    // que o operador tenha confirmado explicitamente (flag documentada
    // do executor / confirmação na UI futura — nunca contorno silencioso).
    let deteccao = credencial_repo::detectar_credenciais(&pasta, &layout.gitconfig_vazio)
        .map_err(|e| interno!(e.to_string()))?;
    confere!(
        Conferencia::CredencialNoRepositorio,
        if !deteccao.tem_achados() || pedido.aceitar_credenciais_no_repositorio {
            Ok(())
        } else {
            Err(format!(
                "credencial suspeita no repositório ({} achados) — confira e confirme explicitamente para prosseguir",
                match &deteccao {
                    credencial_repo::ResultadoDaDeteccao::Detectado { achados } => achados.len(),
                    _ => 0,
                }
            ))
        }
    );

    // --- artefatos da sessão (fora das conferências) --------------------
    //
    // Ambiente fechado: HOME por modo (real só no caso medido), variáveis
    // do perfil (diretório de configuração e credencial), proxy por porta,
    // entradas da quarentena.
    let home_perfil = perfil.home_para(pedido.modo);
    let (home_env, e_o_real, mut variaveis_do_perfil) = match home_perfil {
        HomeDoPerfil::HomeProprio => (layout.home.clone(), false, Vec::new()),
        HomeDoPerfil::HomeRealComVariavel { nome } => (
            pedido.home_do_dev.clone(),
            true,
            vec![(nome.clone(), layout.home.to_string_lossy().into_owned())],
        ),
    };
    variaveis_do_perfil.extend(variaveis_da_credencial);
    // Pino de modelo: mesmo canal da credencial (variável do perfil por
    // modo). `NaoMedido` silencia com aviso — preferência, nunca erro,
    // nunca aplicado escondido.
    let (variavel_do_modelo, aviso_do_modelo) =
        crate::modelo::resolver_modelo(perfil.modelo_para(pedido.modo), pedido.modelo.as_deref());
    if let Some(par) = variavel_do_modelo {
        variaveis_do_perfil.push(par);
    }
    let mut avisos = Vec::new();
    if let Some(aviso) = aviso_do_modelo {
        avisos.push(aviso);
    }
    for (nome, _) in &variaveis_do_perfil {
        if perfil.ambiente_proibido.contains(nome) {
            return Err(interno!(format!(
                "a variável {nome} está na lista de proibidas do perfil"
            )));
        }
    }
    let mut diretorios_extras_no_path: Vec<PathBuf> = Vec::new();
    if let Some(dir) = binario.parent() {
        diretorios_extras_no_path.push(dir.to_path_buf());
    }
    for programa in &perfil.programas_do_path {
        if let Some(p) = localizacao::localizar_no_path(programa)
            && let Some(dir) = p.parent()
        {
            diretorios_extras_no_path.push(dir.to_path_buf());
        }
    }
    let entrada_ambiente = EntradaDoAmbiente {
        home: home_env,
        tmpdir: layout.tmp.clone(),
        git_config_vazio: layout.gitconfig_vazio.clone(),
        diretorios_extras_no_path,
        variaveis_do_perfil,
        porta_do_proxy: proxy.as_ref().map(ProxyDeDominios::porta),
        quarentena: variaveis_da_quarentena,
    };
    let ambiente = ambiente::montar_ambiente(&entrada_ambiente).map_err(|e| interno!(e))?;
    let nomes_do_ambiente: Vec<String> = ambiente.iter().map(|(nome, _)| nome.clone()).collect();

    // Perfil SBPL pelo mesmo gerador do produto.
    let entrada_perfil = EntradaDoPerfil {
        pasta: pasta.clone(),
        config_do_projeto: layout.raiz_do_harness.clone(),
        tmpdir: layout.tmp.clone(),
        git_config_vazio: layout.gitconfig_vazio.clone(),
        arquivos_de_preparacao,
        quarentena: Some(layout.quarentena.clone()),
        git: diretorios_git(&pasta, &layout.gitconfig_vazio),
        binarios_e_runtime: versao::binarios_e_runtime(&binario, &perfil, &pedido.dados_do_app),
        leitura_de_sistema: perfil
            .leitura_de_sistema
            .iter()
            .map(PathBuf::from)
            .collect(),
        mach_lookup: perfil.mach_lookup.clone(),
        pseudoterminal: perfil.pseudoterminal,
        rede: rede_do_perfil,
        home: gerador::HomeDoPerfil {
            caminho: entrada_ambiente.home.clone(),
            e_o_real,
        },
        pastas_sensiveis_do_home: if e_o_real {
            pastas_sensiveis_do_home(&pedido.home_do_dev)
        } else {
            Vec::new()
        },
        dados_do_app: pedido.dados_do_app.clone(),
        padroes_extras_de_segredo: Vec::new(),
        marcador_de_medicao: None,
    };
    let gerado = gerador::gerar(&entrada_perfil).map_err(|e| interno!(e))?;
    let dir_da_sessao = pedido
        .dados_do_app
        .join("sessoes")
        .join(pedido.projeto.como_str());
    std::fs::create_dir_all(&dir_da_sessao).map_err(|e| interno!(e))?;
    let perfil_em_disco =
        PerfilEmDisco::escrever(&dir_da_sessao, &gerado).map_err(|e| interno!(e))?;
    perfil_em_disco.validar_carga().map_err(|e| interno!(e))?;

    // O lançador real: `sandbox-exec -f perfil.sb` + `ProcessoDoHarness`
    // (env_clear, grupo próprio) + `FilhoRastreado` (descendentes). O
    // `PerfilEmDisco` é compartilhado (Arc) e guardado na SessaoMontada:
    // o lançador é FnOnce e o que ele captura morre no fim da chamada —
    // corrida que apagava o `.sb` antes do `sandbox-exec` o ler.
    let perfil_em_disco = Arc::new(perfil_em_disco);
    let perfil_do_lancador = Arc::clone(&perfil_em_disco);
    let argumentos = perfil.argumentos_acp.clone();
    let lancador = Box::new(move |_pedido: &PedidoDeAbertura| {
        let mut comando =
            perfil_do_lancador.comando(&binario, argumentos.iter().map(String::as_str));
        let processo = ProcessoDoHarness::iniciar(&mut comando, &ambiente, &pasta)
            .map_err(|e| ErroDeSessao::FalhaDoHarness(format!("lançamento isolado: {e}")))?;
        Ok(Box::new(FilhoRastreado::novo(processo)) as _)
    });

    let cliente = ClienteAcp::novo(
        perfil,
        lancador,
        ConfiguracaoDoCliente::default(),
        credencial_do_cliente,
        Vec::new(),
    )
    .com_conferencias(conferencias.clone());
    Ok(SessaoMontada {
        cliente,
        conferencias,
        proxy,
        quarentena: Some(quarentena),
        perfil_em_disco,
        versao_lida,
        nomes_do_ambiente,
        avisos,
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn destino_do_endereco_separa_loopback_de_remoto() {
        assert!(matches!(
            destino_do_endereco("http://localhost:8787").expect("ok"),
            Destino::Loopback { porta: 8787 }
        ));
        assert!(matches!(
            destino_do_endereco("http://127.0.0.1:9999/").expect("ok"),
            Destino::Loopback { porta: 9999 }
        ));
        assert!(matches!(
            destino_do_endereco("https://api.exemplo.invalido").expect("ok"),
            Destino::Remoto { porta: 443, .. }
        ));
        assert!(matches!(
            destino_do_endereco("https://api.exemplo.invalido:4443").expect("ok"),
            Destino::Remoto { porta: 4443, .. }
        ));
        assert!(destino_do_endereco("http://").is_err());
        assert!(destino_do_endereco("https://exemplo.invalido:abc").is_err());
    }
}
