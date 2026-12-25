//! `ClienteAcp`: implementação genérica da `SessaoDeAgent` por ACP
//! (TSR 7.1), parametrizada por [`PerfilDeHarness`].
//!
//! O cliente não sabe qual harness é: tudo o que muda de um para outro
//! (identificadores de modo, confirmação, reconhecimento do pedido de
//! saída do Plano, textos de "não autenticado", credencial pelo canal) é
//! dado do perfil. Os três perfis reais entram na SD-07.
//!
//! O processo nasce por um `lancador` injetado — quem monta a sessão
//! decide comando, `sandbox-exec` e ambiente fechado. O `stderr` do
//! harness fica num anel de memória de 64 KiB, filtrado de segredos na
//! leitura, e nenhum registro de protocolo vai a disco (condição 2 da
//! emenda da decisão 008, CA60).

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Value, json};

use squad_core::projeto::ModoDeAutenticacao;
use squad_core::segredo::Segredo;
use squad_core::sessao::{
    CategoriaDeModo, DecisaoDoPedido, ErroDeSessao, EstadoDeFerramenta, EventoDaSessao, FimDeTurno,
    IdDeFerramenta, IdDePedido, OrigemDaFalha, PedidoDeAbertura, RelatorioDeEncerramento,
    ResultadoDeConferencia, SessaoDeAgent,
};

use crate::harness::perfil::{AprovacaoDePlano, ConfirmacaoDeModo, PerfilDeHarness};

use super::filho::FilhoDoHarness;
use super::mensagens::{self, PedidoDePermissao, ToolCall};
use super::transporte::{
    AnelDeBytes, Escrita, ManipuladorDeLinhas, Pendente, Transporte, esperar_resposta,
};

// Tempos do protocolo (TSR 7.1), como constantes nomeadas.
pub const PRAZO_DO_INITIALIZE: Duration = Duration::from_secs(30);
pub const PRAZO_DO_AUTHENTICATE: Duration = Duration::from_secs(30);
pub const PRAZO_DO_SESSION_NEW: Duration = Duration::from_secs(90);
pub const PRAZO_DO_SET_MODE: Duration = Duration::from_secs(30);
/// O controle de "modo confirmado 5 s depois da resposta" e do
/// "session/cancel respondido em 10 s" vive no controlador do núcleo
/// (`PRAZO_DE_CONFIRMACAO_DO_MODO`, `PRAZO_DO_CANCELAMENTO`); a
/// inatividade de 15 min idem (spec 11.12).
///
/// Prazos ajustáveis do cliente. O padrão é o do TSR 7.1; os testes
/// encurtam para exercitar os estouros.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfiguracaoDoCliente {
    pub prazo_initialize: Duration,
    pub prazo_authenticate: Duration,
    pub prazo_session_new: Duration,
    pub prazo_set_mode: Duration,
}

impl Default for ConfiguracaoDoCliente {
    fn default() -> Self {
        Self {
            prazo_initialize: PRAZO_DO_INITIALIZE,
            prazo_authenticate: PRAZO_DO_AUTHENTICATE,
            prazo_session_new: PRAZO_DO_SESSION_NEW,
            prazo_set_mode: PRAZO_DO_SET_MODE,
        }
    }
}

/// Forma medida de entregar a chave no cabeçalho de `authenticate`
/// (fase 2 do spike ACP).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CabecalhoDaChave {
    /// `Authorization: Bearer <chave>`.
    BearerToken,
    /// `x-api-key: <chave>`.
    XApiKey,
}

impl CabecalhoDaChave {
    fn nome(&self) -> &'static str {
        match self {
            Self::BearerToken => "Authorization",
            Self::XApiKey => "x-api-key",
        }
    }

    fn prefixo(&self) -> &'static str {
        match self {
            Self::BearerToken => "Bearer ",
            Self::XApiKey => "",
        }
    }
}

/// Credencial do modo endereço e chave entregue pelo canal do protocolo
/// (TSR 7.2 item 3, `CanalDoProtocolo`). **Quem alimenta:** a SD-08 lê a
/// chave do cofre no instante da abertura, num `Segredo`, e a entrega
/// aqui; o `Segredo` sai de escopo depois da entrega.
///
/// A chave é `Arc<Segredo>` porque ela tem dois usos na sessão: montar a
/// linha de `authenticate` no buffer do escritor **e** mascarar todo
/// texto do harness antes de ele alcançar o dev (o anel de `stderr`,
/// os erros classificados e os eventos — o harness, que recebeu a
/// chave, pode devolvê-la em qualquer string). Compartilhar a mesma
/// instância é o que evita uma cópia em claro da chave guardada na
/// sessão (condição 2 da decisão 008).
pub struct CredencialDoProtocolo {
    pub base_url: String,
    pub cabecalho: CabecalhoDaChave,
    pub chave: Arc<Segredo>,
}

/// A credencial que o cliente recebe da montagem da sessão (o que a
/// `credencial::preparar_entrega` resolveu). **Toda variante que
/// carrega chave carrega também o filtro de máscara** — é o tipo, não
/// uma convenção, que torna impossível montar uma sessão com a chave
/// entregue ao harness sem que o mascaramento correspondente esteja
/// ativo (BUG-01 do QA, rodada 1 da SD-08: a entrega por variáveis
/// deixava a chave fora do `filtro_da_chave`).
pub enum CredencialDoCliente {
    /// Sem credencial (modo login oficial).
    Nenhuma,
    /// Entrega pelo canal do protocolo: a mesma `Arc<Segredo>` monta o
    /// `authenticate` e mascara todo texto harness→dev.
    Canal(CredencialDoProtocolo),
    /// Entrega por variáveis de ambiente: a chave já foi ao `env` do
    /// processo (que é o caminho de entrega — ela CHEGA ao harness por
    /// contrato); aqui ela alimenta **só** o filtro de máscara, para o
    /// harness não devolvê-la em claro pelo stderr, pelos eventos nem
    /// pelos erros.
    Filtro(Arc<Segredo>),
}

/// Como o processo do harness nasce. Quem monta a sessão decide o
/// comando (sandbox-exec, argumentos do perfil, ambiente fechado); o
/// cliente só fala pelos canais.
pub type Lancador =
    Box<dyn FnOnce(&PedidoDeAbertura) -> Result<Box<dyn FilhoDoHarness>, ErroDeSessao> + Send>;

fn travar<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Mascara `segredo` em `texto`, inclusive quando ele veio fragmentado
/// por `\n`/`\r` (QA, rodada 2): cada pedaço sozinho pode parecer
/// inofensivo, mas juntos recompõem a chave — o casamento opera sobre o
/// conteúdo como um todo, não linha a linha. O segredo nunca vira
/// `String` persistente: só é lido byte a byte durante o casamento.
fn mascarar_um(texto: &str, segredo: &str) -> String {
    if segredo.is_empty() || texto.is_empty() {
        return texto.to_string();
    }
    let tb = texto.as_bytes();
    let sb = segredo.as_bytes();
    let mut saida = String::with_capacity(texto.len());
    let mut i = 0;
    while let Some(ch) = texto.get(i..).and_then(|t| t.chars().next()) {
        if tb[i] == sb[0] {
            // Tenta casar o segredo a partir daqui, tolerando quebras de
            // linha intercaladas (a fragmentação provada pelo QA).
            let (mut j, mut k) = (i, 0);
            while k < sb.len() && j < tb.len() {
                if tb[j] == sb[k] {
                    j += 1;
                    k += 1;
                } else if matches!(tb[j], b'\n' | b'\r') {
                    j += 1;
                } else {
                    break;
                }
            }
            if k == sb.len() {
                saida.push_str("‹segredo›");
                i = j;
                continue;
            }
        }
        saida.push(ch);
        i += ch.len_utf8();
    }
    saida
}

/// O mascaramento de um segredo em um texto, para quem monta texto
/// próprio a partir de saída do harness (o executor de conformidade):
/// a mesma rotina do cliente, inclusive para a chave fragmentada por
/// quebra de linha.
#[doc(hidden)]
#[must_use]
pub fn mascarar_segredo_em(texto: &str, segredo: &str) -> String {
    mascarar_um(texto, segredo)
}

/// A rotina única de mascaramento (regra 6): qualquer texto vindo do
/// harness que possa alcançar um evento de sessão, um erro exposto ou
/// um registro passa por aqui — o anel de `stderr`, os erros
/// classificados e os eventos do `Nucleo`. A chave da sessão entra pelo
/// `Segredo` (nunca copiada para `String`); os extras já são textos.
fn mascarar_segredos(texto: &str, chave: Option<&Segredo>, filtros: &[String]) -> String {
    let mut texto = texto.to_string();
    if let Some(chave) = chave.filter(|c| !c.esta_vazio()) {
        texto = mascarar_um(&texto, chave.expor());
    }
    for filtro in filtros {
        if !filtro.is_empty() {
            texto = mascarar_um(&texto, filtro);
        }
    }
    texto
}

/// Pedido de permissão do harness aguardando resposta do dev.
struct PermissaoPendente {
    /// O `id` JSON-RPC como veio (número ou texto): a resposta o devolve
    /// no mesmo formato.
    id_json: Value,
    options: Vec<mensagens::Opcao>,
}

/// Estado compartilhado entre a thread leitora e o cliente.
struct Nucleo {
    escritor: Mutex<Option<Sender<Escrita>>>,
    saida: Mutex<Option<Sender<EventoDaSessao>>>,
    permissoes: Mutex<HashMap<String, PermissaoPendente>>,
    /// Tipos de `sessionUpdate` ignorados, contados em memória (TSR 7.1).
    ignorados: Mutex<BTreeMap<String, u64>>,
    falha_evento_enviado: AtomicBool,
    modos: Vec<(String, CategoriaDeModo)>,
    aprovacao: Option<AprovacaoDePlano>,
    /// A mesma instância da chave do `authenticate`, para mascará-la em
    /// todo texto harness→dev (BUG-02 do QA: o harness recebe a chave e
    /// pode devolvê-la em qualquer string do protocolo).
    filtro_da_chave: Option<Arc<Segredo>>,
    filtros_de_segredo: Vec<String>,
}

impl Nucleo {
    /// Mascara a chave e os filtros extras num texto vindo do harness
    /// antes de ele virar evento de sessão ou detalhe de falha (regra 6).
    fn mascarar(&self, texto: &str) -> String {
        mascarar_segredos(
            texto,
            self.filtro_da_chave.as_deref(),
            &self.filtros_de_segredo,
        )
    }
}

impl Nucleo {
    fn emitir(&self, evento: EventoDaSessao) {
        if let Some(saida) = travar(&self.saida).as_ref() {
            let _ = saida.send(evento);
        }
    }

    fn escrever(&self, linha: Vec<u8>) -> Result<(), ()> {
        match travar(&self.escritor).as_ref() {
            Some(escritor) => escritor.send(Escrita::Linha(linha)).map_err(|_| ()),
            None => Err(()),
        }
    }

    fn categoria_do_modo(&self, id: &str) -> Option<CategoriaDeModo> {
        self.modos.iter().find(|(m, _)| m == id).map(|(_, c)| *c)
    }

    /// Responde a um `session/request_permission` guardado.
    fn responder_permissao(&self, id: &IdDePedido, resultado: Value) -> Result<(), ErroDeSessao> {
        let pendente = travar(&self.permissoes).remove(id.como_str());
        let Some(pendente) = pendente else {
            return Err(ErroDeSessao::EstadoInvalido(format!(
                "não há pedido pendente com o id {}",
                id.como_str()
            )));
        };
        let linha = mensagens::resposta(&pendente.id_json, resultado);
        self.escrever(linha)
            .map_err(|_| ErroDeSessao::FalhaDoHarness("o canal com o harness caiu".to_string()))
    }

    /// Responde `cancelled` a todos os pedidos pendentes (TSR 7.1: todo
    /// `session/request_permission` pendente no cancelamento).
    fn cancelar_pedidos_pendentes(&self) {
        let pendentes = std::mem::take(&mut *travar(&self.permissoes));
        for (_, pendente) in pendentes {
            let linha = mensagens::resposta(&pendente.id_json, mensagens::resultado_cancelado());
            let _ = self.escrever(linha);
        }
    }
}

impl ManipuladorDeLinhas for Nucleo {
    fn ao_pedido_do_harness(&self, mensagem: &Value) {
        match mensagens::metodo(mensagem) {
            Some(metodo) if metodo == mensagens::METODO_PEDIDO_DE_PERMISSAO => {
                self.ao_pedido_de_permissao(mensagem);
            }
            _ => {
                // Todo método desconhecido do harness, com `id`, recebe
                // -32601 (TSR 7.1).
                if let Some(id) = mensagem.get("id") {
                    let linha = mensagens::resposta_de_erro(
                        id,
                        mensagens::CODIGO_METODO_DESCONHECIDO,
                        "método não suportado por este cliente",
                    );
                    let _ = self.escrever(linha);
                }
            }
        }
    }

    fn a_notificacao(&self, mensagem: &Value) {
        if mensagens::metodo(mensagem) != Some(mensagens::METODO_ATUALIZACAO) {
            return;
        }
        let Some(update) = mensagens::update(mensagem) else {
            return;
        };
        match mensagens::tipo_de_update(update) {
            "agent_message_chunk" => {
                if let Some(trecho) = mensagens::texto_do_chunk(update) {
                    self.emitir(EventoDaSessao::TextoDoAgent {
                        trecho: self.mascarar(trecho),
                    });
                }
            }
            "tool_call" | "tool_call_update" => {
                let tool: ToolCall = serde_json::from_value(update.clone()).unwrap_or(ToolCall {
                    tool_call_id: String::new(),
                    title: None,
                    kind: None,
                    status: None,
                    raw_input: None,
                });
                self.emitir(EventoDaSessao::AvisoDeFerramenta {
                    id: IdDeFerramenta::novo(tool.tool_call_id),
                    titulo: tool
                        .title
                        .map(|t| self.mascarar(&t))
                        .unwrap_or_else(|| "ferramenta".to_string()),
                    tipo: tool.kind,
                    estado: estado_de_ferramenta(tool.status.as_deref()),
                });
            }
            "current_mode_update" => {
                if let Some(id) = mensagens::modo_atual(update) {
                    self.emitir(EventoDaSessao::ModoInformado {
                        identificador_opaco: self.mascarar(id),
                        categoria: self.categoria_do_modo(id),
                    });
                }
            }
            outro => {
                // Ignorado, com só o nome contado em memória (TSR 7.1).
                *travar(&self.ignorados)
                    .entry(outro.to_string())
                    .or_insert(0) += 1;
            }
        }
    }

    fn ao_falhar(&self, detalhe: String) {
        if !self.falha_evento_enviado.swap(true, Ordering::AcqRel) {
            self.emitir(EventoDaSessao::FalhaDeInfraestrutura {
                origem: OrigemDaFalha::Harness,
                detalhe: self.mascarar(&detalhe),
            });
        }
    }
}

impl Nucleo {
    fn ao_pedido_de_permissao(&self, mensagem: &Value) {
        let Some(id_texto) = mensagens::id_como_texto(mensagem) else {
            return;
        };
        let id_json = mensagem.get("id").cloned().unwrap_or(Value::Null);
        let pedido: PedidoDePermissao = mensagem
            .get("params")
            .and_then(|p| serde_json::from_value(p.clone()).ok())
            .unwrap_or(PedidoDePermissao {
                session_id: String::new(),
                tool_call: None,
                options: Vec::new(),
            });
        travar(&self.permissoes).insert(
            id_texto.clone(),
            PermissaoPendente {
                id_json,
                options: pedido.options.clone(),
            },
        );

        let tool = pedido.tool_call.unwrap_or(ToolCall {
            tool_call_id: String::new(),
            title: None,
            kind: None,
            status: None,
            raw_input: None,
        });

        // Pedido de saída do Plano ou pedido de permissão comum? O perfil
        // reconhece pelo `kind` do toolCall (item 12; T-9/T-10).
        let plano = self.aprovacao.as_ref().and_then(|a| {
            tool.kind
                .as_deref()
                .filter(|kind| a.kinds_do_pedido.iter().any(|k| k == kind))
                .map(|_| a)
        });
        let id = IdDePedido::novo(id_texto);
        if let Some(aprovacao) = plano {
            let texto_do_plano = aprovacao
                .campo_do_plano
                .as_deref()
                .and_then(|campo| {
                    tool.raw_input
                        .as_ref()
                        .and_then(|r| r.get(campo))
                        .and_then(Value::as_str)
                })
                .or(tool.title.as_deref())
                .unwrap_or("")
                .to_string();
            // T-9: aprovação só é oferecida se a opção que leva direto ao
            // Manual estiver entre as oferecidas pelo harness.
            let disponivel = pedido
                .options
                .iter()
                .any(|o| o.casa(&aprovacao.opcao_para_o_manual));
            self.emitir(EventoDaSessao::AprovacaoDePlano {
                id,
                plano: self.mascarar(&texto_do_plano),
                disponivel,
            });
        } else {
            self.emitir(EventoDaSessao::PedidoDePermissao {
                id,
                descricao: tool.title.map(|t| self.mascarar(&t)).unwrap_or_default(),
                // O reconhecimento de comando de publicação completa-se
                // no controlador, sobre a descrição final (CA45).
                publicacao_reconhecida: false,
                pode_permitir: pedido.options.iter().any(|o| o.tem_kind("allow_once")),
            });
        }
    }
}

fn estado_de_ferramenta(status: Option<&str>) -> EstadoDeFerramenta {
    match status {
        Some("pending") => EstadoDeFerramenta::Pendente,
        Some("completed") => EstadoDeFerramenta::Concluida,
        Some("failed") => EstadoDeFerramenta::Falhou,
        _ => EstadoDeFerramenta::EmAndamento,
    }
}

fn fim_de_turno(stop_reason: Option<&str>) -> FimDeTurno {
    match stop_reason {
        Some("cancelled") => FimDeTurno::CanceladoPeloDev,
        Some("refusal") => FimDeTurno::Recusado,
        _ => FimDeTurno::Concluido,
    }
}

/// O cliente ACP genérico. Ver a documentação do módulo.
pub struct ClienteAcp {
    perfil: PerfilDeHarness,
    credencial: Option<CredencialDoProtocolo>,
    configuracao: ConfiguracaoDoCliente,
    filtros_de_segredo: Vec<String>,
    /// A mesma instância da chave entregue ao `authenticate`, mantida
    /// para mascará-la no anel de `stderr` — nenhuma cópia em claro.
    filtro_da_chave: Option<Arc<Segredo>>,
    lancador: Option<Lancador>,
    nucleo: Arc<Nucleo>,
    transporte: Option<Transporte>,
    filho: Option<Box<dyn FilhoDoHarness>>,
    sessao_id: Option<String>,
    proximo_id: AtomicU64,
    stderr: Arc<Mutex<AnelDeBytes>>,
    /// As conferências executadas por quem montou a sessão (ver
    /// `conferir`). Vazia até `com_conferencias` — e a lista vazia é
    /// reprovação na consolidação do controlador, por construção.
    conferencias: Vec<ResultadoDeConferencia>,
}

impl ClienteAcp {
    /// Monta o cliente. Nada acontece até `abrir`.
    ///
    /// `credencial`: a [`CredencialDoCliente`] resolvida pela entrega
    /// (`credencial::preparar_entrega`). Qualquer mecanismo que entregue
    /// chave ao harness entrega junto o filtro de máscara — o enum não
    /// tem como representar "chave sem filtro".
    ///
    /// `filtros_de_segredo_extras`: textos a mascarar no `stderr`
    /// capturado, além da chave (que entra sozinha pela credencial).
    pub fn novo(
        perfil: PerfilDeHarness,
        lancador: Lancador,
        configuracao: ConfiguracaoDoCliente,
        credencial: CredencialDoCliente,
        filtros_de_segredo_extras: Vec<String>,
    ) -> Self {
        let (credencial, filtro_da_chave) = match credencial {
            CredencialDoCliente::Nenhuma => (None, None),
            CredencialDoCliente::Canal(credencial) => {
                let filtro = Arc::clone(&credencial.chave);
                (Some(credencial), Some(filtro))
            }
            CredencialDoCliente::Filtro(segredo) => (None, Some(segredo)),
        };
        Self {
            nucleo: Arc::new(Nucleo {
                escritor: Mutex::new(None),
                saida: Mutex::new(None),
                permissoes: Mutex::new(HashMap::new()),
                ignorados: Mutex::new(BTreeMap::new()),
                falha_evento_enviado: AtomicBool::new(false),
                modos: perfil.modos_permitidos.clone(),
                aprovacao: perfil.aprovacao_de_plano.clone(),
                filtro_da_chave: filtro_da_chave.clone(),
                filtros_de_segredo: filtros_de_segredo_extras.clone(),
            }),
            perfil,
            credencial,
            configuracao,
            filtros_de_segredo: filtros_de_segredo_extras,
            filtro_da_chave,
            lancador: Some(lancador),
            transporte: None,
            filho: None,
            sessao_id: None,
            proximo_id: AtomicU64::new(0),
            stderr: Arc::new(Mutex::new(AnelDeBytes::novo(
                super::transporte::CAPACIDADE_DO_STDERR,
            ))),
            conferencias: Vec::new(),
        }
    }

    /// Registra as conferências de abertura já executadas por quem montou
    /// a sessão (a fábrica `sessao_macos` no produto; os testes de
    /// protocolo injetam aprovadas próprias). É a lista que `conferir`
    /// devolve ao controlador.
    #[must_use]
    pub fn com_conferencias(mut self, conferencias: Vec<ResultadoDeConferencia>) -> Self {
        self.conferencias = conferencias;
        self
    }

    /// O `stderr` bruto capturado do harness, sem máscara.
    ///
    /// **Uso exclusivo do executor de conformidade** (CA60/CA33): é o
    /// artefato que a suíte varre procurando a sentinela — mascarado, o
    /// teste provaria só o filtro, não a ausência real. Nunca é
    /// persistido nem exposto ao dev (esse vê `stderr_filtrado`).
    #[must_use]
    pub fn stderr_bruto(&self) -> String {
        travar(&self.stderr).texto()
    }

    /// O `stderr` capturado, filtrado de segredos (TSR 7.1). Some com a
    /// sessão: vive no cliente e morre com ele.
    pub fn stderr_filtrado(&self) -> String {
        let texto = travar(&self.stderr).texto();
        mascarar_segredos(
            &texto,
            self.filtro_da_chave.as_deref(),
            &self.filtros_de_segredo,
        )
    }

    /// Tipos de `sessionUpdate` ignorados e quantas vezes vieram
    /// (diagnóstico em memória, TSR 7.1).
    pub fn tipos_ignorados(&self) -> BTreeMap<String, u64> {
        travar(&self.nucleo.ignorados).clone()
    }

    // --- internos -----------------------------------------------------------

    fn falha_ou(&self, detalhe: &str) -> ErroDeSessao {
        let detalhe = self
            .transporte
            .as_ref()
            .and_then(|t| t.detalhe_da_falha())
            .unwrap_or_else(|| detalhe.to_string());
        ErroDeSessao::FalhaDoHarness(self.nucleo.mascarar(&detalhe))
    }

    fn classificar_erro(&self, erro: &Value) -> ErroDeSessao {
        // `erro` é o objeto `error` da resposta (ou um texto solto). O
        // casamento dos textos medidos roda sobre a mensagem crua; o que
        // sai ao dev é mascarado — o harness pode devolver a chave que
        // recebeu dentro do `error.message` (BUG-02, regra 6).
        let mensagem = mensagens::mensagem_de_erro(erro)
            .or_else(|| erro.get("message").and_then(Value::as_str))
            .or_else(|| erro.as_str())
            .unwrap_or("erro sem mensagem");
        let minusculo = mensagem.to_lowercase();
        // CA12: "não autenticado" vira aviso claro, identificado pelos
        // textos medidos do perfil (item 6).
        if self
            .perfil
            .textos_de_nao_autenticado
            .iter()
            .any(|t| !t.is_empty() && minusculo.contains(&t.to_lowercase()))
        {
            return ErroDeSessao::Recusado(format!(
                "o harness informou que não está autenticado ({})",
                self.nucleo.mascarar(mensagem)
            ));
        }
        ErroDeSessao::Recusado(self.nucleo.mascarar(mensagem))
    }

    /// Envia um pedido e espera a resposta com prazo.
    fn pedir(
        &mut self,
        metodo: &str,
        params: Value,
        prazo: Duration,
    ) -> Result<Value, ErroDeSessao> {
        let id = self.proximo_id.fetch_add(1, Ordering::Relaxed) + 1;
        let (tx, rx) = channel();
        let transporte = self
            .transporte
            .as_ref()
            .ok_or_else(|| ErroDeSessao::EstadoInvalido("a sessão não está aberta".to_string()))?;
        if transporte.falhou() {
            return Err(self.falha_ou("o canal com o harness caiu"));
        }
        transporte.registrar_pendente(id.to_string(), Pendente::Resposta(tx));
        let linha = mensagens::pedido(id, metodo, params);
        if self.nucleo.escrever(linha).is_err() {
            return Err(ErroDeSessao::FalhaDoHarness(
                "o canal com o harness caiu".to_string(),
            ));
        }
        match esperar_resposta(&rx, prazo) {
            Ok(Ok(resultado)) => Ok(resultado),
            Ok(Err(erro)) => Err(self.classificar_erro(&erro)),
            Err(detalhe) => Err(ErroDeSessao::FalhaDoHarness(detalhe)),
        }
    }

    /// Envia `authenticate` pelo canal, com a linha montada a partir do
    /// `Segredo` direto no buffer do escritor (TSR 7.1).
    fn autenticar_pelo_canal(
        &mut self,
        credencial: CredencialDoProtocolo,
    ) -> Result<(), ErroDeSessao> {
        // A chave entra num marcador de controle (\x1f, que nunca aparece
        // em JSON sem escape): serializado, vira `\u001f` na linha. Os
        // pedaços antes e depois do valor seguem prontos; o escritor
        // monta a linha final a partir do Segredo, direto no buffer.
        let marcador = "\u{1f}";
        let params = json!({
            "methodId": "gateway",
            "_meta": { "gateway": {
                "baseUrl": credencial.base_url,
                "headers": {
                    credencial.cabecalho.nome():
                        format!("{}{}", credencial.cabecalho.prefixo(), marcador),
                },
            }},
        });
        let id = self.proximo_id.fetch_add(1, Ordering::Relaxed) + 1;
        let linha = mensagens::pedido(id, "authenticate", params);
        let texto = String::from_utf8(linha).map_err(|_| {
            ErroDeSessao::FalhaDoHarness("falha ao montar o authenticate".to_string())
        })?;
        let Some((antes, depois)) = texto.split_once("\\u001f") else {
            return Err(ErroDeSessao::FalhaDoHarness(
                "falha ao montar o authenticate".to_string(),
            ));
        };

        let (tx, rx) = channel();
        let transporte = self
            .transporte
            .as_ref()
            .ok_or_else(|| ErroDeSessao::EstadoInvalido("a sessão não está aberta".to_string()))?;
        transporte.registrar_pendente(id.to_string(), Pendente::Resposta(tx));
        let escrita = Escrita::ComSegredo {
            antes: antes.as_bytes().to_vec(),
            segredo: credencial.chave,
            depois: depois.as_bytes().to_vec(),
        };
        let enviado = match travar(&self.nucleo.escritor).as_ref() {
            Some(escritor) => escritor.send(escrita).is_ok(),
            None => false,
        };
        if !enviado {
            return Err(ErroDeSessao::FalhaDoHarness(
                "o canal com o harness caiu".to_string(),
            ));
        }
        match esperar_resposta(&rx, self.configuracao.prazo_authenticate) {
            Ok(Ok(_)) => Ok(()),
            Ok(Err(erro)) => Err(self.classificar_erro(&erro)),
            Err(detalhe) => Err(ErroDeSessao::FalhaDoHarness(detalhe)),
        }
    }

    /// Fecha o que a abertura deixou meio aberta (falha no handshake).
    fn abortar_abertura(&mut self) {
        if let Some(t) = &self.transporte {
            t.marcar_encerramento();
        }
        if let Some(f) = self.filho.as_mut() {
            f.encerrar();
        }
        if let Some(t) = self.transporte.take() {
            t.terminar();
        }
        self.filho = None;
        *travar(&self.nucleo.escritor) = None;
    }
}

impl SessaoDeAgent for ClienteAcp {
    /// As conferências de abertura **registradas por quem montou** este
    /// cliente.
    ///
    /// O cliente ACP, sozinho, não tem o que conferir sem subir processo:
    /// as oito conferências do adaptador pertencem à montagem da sessão
    /// (sistema, binário e versão, autenticação, ambiente, pasta,
    /// preparação, proxy e credencial no repositório), que vive em
    /// `sessao_macos` e acontece **antes** de o cliente existir — é ela
    /// quem injeta a lista aqui por [`ClienteAcp::com_conferencias`]. A
    /// nona (`SessaoUnica`) é sempre do controlador.
    ///
    /// Fora da montagem (os testes de protocolo do `squad_apoio_testes`,
    /// que injetam lançador e lista próprios), o cliente devolve o que
    /// recebeu — uma lista vazia reprova tudo no controlador
    /// (`MOTIVO_NAO_EXECUTADA`), o que mantém o fail-closed por
    /// construção.
    fn conferir(&self, _pedido: &PedidoDeAbertura) -> Vec<ResultadoDeConferencia> {
        self.conferencias.clone()
    }

    fn abrir(
        &mut self,
        pedido: &PedidoDeAbertura,
        saida: Sender<EventoDaSessao>,
    ) -> Result<(), ErroDeSessao> {
        if self.transporte.is_some() {
            return Err(ErroDeSessao::EstadoInvalido(
                "a sessão já está aberta".to_string(),
            ));
        }
        // Modo endereço e chave **sempre** exige a credencial do
        // mecanismo que o perfil declara — falha antes de subir o
        // processo, nunca sessão silenciosamente não autenticada
        // (BUG-03 do QA: o check só cobria o canal, e um
        // `CredencialDoCliente::Nenhuma` num perfil de variáveis abria
        // a sessão sem credencial e sem filtro).
        //
        // - `credencial_pelo_canal`: exige a `Canal` (a que monta o
        //   `authenticate`). Uma `Filtro` aqui é composição errada —
        //   chave que nunca sai.
        // - entrega por variáveis: exige a `Filtro` — a única prova
        //   que este cliente tem de que a composição entregou a chave
        //   ao `env` (`em_ambiente_e_cliente` só produz `Filtro` junto
        //   com as variáveis). O `Canal` também carrega
        //   `filtro_da_chave`, mas vem com `credencial.is_some()`:
        //   `credencial.is_none() && filtro_da_chave.is_some()` é
        //   exatamente a variante `Filtro`, nem `Nenhuma` nem `Canal`.
        // R1 (herdado da SD-08, fail-closed simétrico): `authenticate`
        // é por **perfil**, não por modo — uma composição errada que
        // entregue `Canal` num pedido de `LoginOficial` dispararia o
        // `authenticate` pelo caminho `canal` abaixo. O cliente recusa
        // aqui, antes de subir qualquer processo: no login oficial
        // nenhuma credencial chega ao cliente (a montagem usa
        // `em_ambiente_e_cliente()`, que produz `Nenhuma`). Vale para
        // `Canal` e para `Filtro`: chave composta no modo errado é
        // sempre composição inválida.
        if pedido.modo_de_autenticacao == ModoDeAutenticacao::LoginOficial
            && (self.credencial.is_some() || self.filtro_da_chave.is_some())
        {
            return Err(ErroDeSessao::EstadoInvalido(
                "o modo login oficial não aceita credencial endereço e chave: \
                 o authenticate é do perfil, não do modo"
                    .to_string(),
            ));
        }
        if pedido.modo_de_autenticacao == ModoDeAutenticacao::EnderecoEChave {
            let credencial_do_mecanismo = if self.perfil.credencial_pelo_canal() {
                self.credencial.is_some()
            } else {
                self.credencial.is_none() && self.filtro_da_chave.is_some()
            };
            if !credencial_do_mecanismo {
                let mecanismo = if self.perfil.credencial_pelo_canal() {
                    "pelo canal do protocolo"
                } else {
                    "por variáveis de ambiente"
                };
                return Err(ErroDeSessao::EstadoInvalido(format!(
                    "o modo endereço e chave pede a credencial {mecanismo}, \
                     mas nenhuma credencial desse mecanismo foi entregue"
                )));
            }
        }
        *travar(&self.nucleo.saida) = Some(saida);

        let lancador = self.lancador.take().ok_or_else(|| {
            ErroDeSessao::EstadoInvalido("o cliente não tem lançador".to_string())
        })?;
        let abertura = (|| -> Result<(), ErroDeSessao> {
            let mut filho = lancador(pedido)?;
            let canais = filho.canais().map_err(|e| {
                ErroDeSessao::FalhaDoHarness(format!("falha ao abrir os canais do harness: {e}"))
            })?;
            let transporte =
                Transporte::iniciar(canais, self.nucleo.clone(), Arc::clone(&self.stderr))
                    .map_err(|e| {
                        ErroDeSessao::FalhaDoHarness(format!("falha ao iniciar o transporte: {e}"))
                    })?;
            *travar(&self.nucleo.escritor) = Some(transporte.escritor());
            self.filho = Some(filho);
            self.transporte = Some(transporte);

            // initialize, com as capabilities exatas dos spikes: o app
            // nunca lê nem escreve arquivo nem dá terminal ao harness
            // (ele usa as próprias ferramentas, dentro do isolamento).
            let mut capabilities = json!({
                "fs": { "readTextFile": false, "writeTextFile": false },
                "terminal": false,
            });
            let canal = self.perfil.credencial_pelo_canal() && self.credencial.is_some();
            if canal {
                capabilities["auth"] = json!({ "_meta": { "gateway": true } });
            }
            let resultado_initialize = self.pedir(
                "initialize",
                json!({
                    "protocolVersion": mensagens::PROTOCOL_VERSION,
                    "clientCapabilities": capabilities,
                    "clientInfo": {
                        "name": mensagens::CLIENTE_NOME,
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                }),
                self.configuracao.prazo_initialize,
            )?;

            // CA61 (TSR 7.5): quando o perfil declara que o
            // `agentInfo.version` existe, ele é conferido contra a
            // versão medida **antes de qualquer uso da sessão** —
            // divergência é `FalhaAoAbrir` e a abertura aborta com o
            // processo encerrado (`abortar_abertura` abaixo). Falta do
            // campo, falta da versão conferida ou divergência: tudo
            // falha fechado.
            if self.perfil.confere_agent_info {
                let info: mensagens::ResultadoDeInitialize =
                    serde_json::from_value(resultado_initialize).map_err(|_| {
                        ErroDeSessao::FalhaDoHarness(
                            "o initialize veio sem agentInfo legível".to_string(),
                        )
                    })?;
                let anunciada = info.agent_info.and_then(|a| a.version).ok_or_else(|| {
                    ErroDeSessao::FalhaDoHarness(
                        "o perfil declara agentInfo, mas o initialize não o trouxe".to_string(),
                    )
                })?;
                let esperada = self.perfil.versao_conferida.clone().ok_or_else(|| {
                    ErroDeSessao::FalhaDoHarness(
                        "o perfil pede a conferência do agentInfo, mas a montagem \
                         não conferiu a versão antes de abrir"
                            .to_string(),
                    )
                })?;
                if anunciada != esperada {
                    return Err(ErroDeSessao::FalhaDoHarness(format!(
                        "o initialize anunciou a versão `{anunciada}`, \
                         divergente da conferida `{esperada}`"
                    )));
                }
            }

            if canal {
                // O Segredo é consumido aqui e sai de escopo no fim do
                // envio (TSR 7.8); quem o lê do cofre é a SD-08.
                if let Some(credencial) = self.credencial.take() {
                    self.autenticar_pelo_canal(credencial)?;
                }
            }

            // CA59: `mcpServers` sempre vazio — nenhum servidor MCP na
            // sessão, nem do dev nem da conta do provedor.
            let pasta = pedido.pasta_de_trabalho.to_str().ok_or_else(|| {
                ErroDeSessao::FalhaDoHarness("a pasta de trabalho não é UTF-8".to_string())
            })?;
            let sessao: mensagens::ResultadoDeSessaoNova = self
                .pedir(
                    "session/new",
                    json!({ "cwd": pasta, "mcpServers": [] }),
                    self.configuracao.prazo_session_new,
                )
                .and_then(|v| {
                    serde_json::from_value(v).map_err(|_| {
                        ErroDeSessao::FalhaDoHarness("o session/new veio sem sessionId".to_string())
                    })
                })?;
            self.sessao_id = Some(sessao.session_id);
            Ok(())
        })();

        if let Err(e) = abertura {
            self.abortar_abertura();
            return Err(e);
        }
        Ok(())
    }

    fn fixar_modo(&mut self, categoria: CategoriaDeModo) -> Result<(), ErroDeSessao> {
        let sessao_id = self
            .sessao_id
            .clone()
            .ok_or_else(|| ErroDeSessao::EstadoInvalido("a sessão não está aberta".to_string()))?;
        let id_modo = self
            .perfil
            .id_do_modo(categoria)
            .map(str::to_string)
            .ok_or_else(|| {
                ErroDeSessao::EstadoInvalido(format!("o perfil não lista um modo para {categoria}"))
            })?;

        let resultado = self.pedir(
            "session/set_mode",
            json!({ "sessionId": sessao_id, "modeId": id_modo }),
            self.configuracao.prazo_set_mode,
        );
        // `session/set_config_option` como alternativa, só se o perfil o
        // declara medido (TSR 7.1).
        let resultado = match resultado {
            Err(ErroDeSessao::Recusado(_)) if self.perfil.set_config_option_como_alternativa => {
                self.pedir(
                    "session/set_config_option",
                    json!({ "sessionId": sessao_id, "configId": "mode", "value": id_modo }),
                    self.configuracao.prazo_set_mode,
                )
            }
            outro => outro,
        };
        resultado?;

        if self.perfil.confirmacao_do_modo == ConfirmacaoDeModo::RespostaDoSetMode {
            // A resposta já é a confirmação: o cliente anuncia.
            self.nucleo.emitir(EventoDaSessao::ModoInformado {
                identificador_opaco: id_modo,
                categoria: Some(categoria),
            });
        }
        // Com RespostaMaisNotificacao, quem anuncia é o harness, pelo
        // `current_mode_update` que a leitora transforma em ModoInformado.
        Ok(())
    }

    fn enviar_turno(&mut self, texto: &str) -> Result<(), ErroDeSessao> {
        let sessao_id = self
            .sessao_id
            .clone()
            .ok_or_else(|| ErroDeSessao::EstadoInvalido("a sessão não está aberta".to_string()))?;
        let transporte = self
            .transporte
            .as_ref()
            .ok_or_else(|| ErroDeSessao::EstadoInvalido("a sessão não está aberta".to_string()))?;
        if transporte.falhou() {
            return Err(self.falha_ou("o canal com o harness caiu"));
        }

        // O `session/prompt` não é esperado: a resposta só chega no fim
        // do turno e vira `TurnoTerminado` (ou `FalhaDeInfraestrutura`).
        let id = self.proximo_id.fetch_add(1, Ordering::Relaxed) + 1;
        let nucleo = Arc::clone(&self.nucleo);
        transporte.registrar_pendente(
            id.to_string(),
            Pendente::Evento(Box::new(move |mensagem: &Value| {
                if mensagem.get("error").is_some() {
                    let detalhe = nucleo.mascarar(
                        mensagens::mensagem_de_erro(mensagem).unwrap_or("o prompt foi recusado"),
                    );
                    nucleo.emitir(EventoDaSessao::FalhaDeInfraestrutura {
                        origem: OrigemDaFalha::Harness,
                        detalhe,
                    });
                    return;
                }
                let stop = mensagem
                    .get("result")
                    .and_then(|r| {
                        serde_json::from_value::<mensagens::ResultadoDePrompt>(r.clone()).ok()
                    })
                    .and_then(|r| r.stop_reason);
                nucleo.emitir(EventoDaSessao::TurnoTerminado {
                    motivo: fim_de_turno(stop.as_deref()),
                });
            })),
        );
        let linha = mensagens::pedido(
            id,
            "session/prompt",
            // O texto do dev vai como dado, num bloco `text` (CA21).
            json!({ "sessionId": sessao_id, "prompt": [ { "type": "text", "text": texto } ] }),
        );
        self.nucleo
            .escrever(linha)
            .map_err(|_| ErroDeSessao::FalhaDoHarness("o canal com o harness caiu".to_string()))
    }

    fn cancelar_turno(&mut self) -> Result<(), ErroDeSessao> {
        let sessao_id = self
            .sessao_id
            .clone()
            .ok_or_else(|| ErroDeSessao::EstadoInvalido("a sessão não está aberta".to_string()))?;
        // Notificação; todo pedido pendente é respondido `cancelled`
        // (TSR 7.1). O fim do turno chega como resposta do prompt.
        let linha = mensagens::notificacao("session/cancel", json!({ "sessionId": sessao_id }));
        self.nucleo
            .escrever(linha)
            .map_err(|_| ErroDeSessao::FalhaDoHarness("o canal com o harness caiu".to_string()))?;
        self.nucleo.cancelar_pedidos_pendentes();
        Ok(())
    }

    /// Só `allow_once` ou `reject_once` são escolhidos (CA45); sem
    /// `reject_once` na lista, a resposta é `cancelled`.
    fn responder_pedido(
        &mut self,
        id: &IdDePedido,
        decisao: DecisaoDoPedido,
    ) -> Result<(), ErroDeSessao> {
        let options = {
            let pendentes = travar(&self.nucleo.permissoes);
            pendentes.get(id.como_str()).map(|p| p.options.clone())
        };
        let resultado = match decisao {
            DecisaoDoPedido::PermitirUmaVez => options
                .as_ref()
                .and_then(|ops| ops.iter().find(|o| o.tem_kind("allow_once")))
                .map(|o| mensagens::resultado_selecionado(&o.option_id))
                .unwrap_or_else(mensagens::resultado_cancelado),
            DecisaoDoPedido::Recusar => options
                .as_ref()
                .and_then(|ops| ops.iter().find(|o| o.tem_kind("reject_once")))
                .map(|o| mensagens::resultado_selecionado(&o.option_id))
                .unwrap_or_else(mensagens::resultado_cancelado),
        };
        self.nucleo.responder_permissao(id, resultado)
    }

    /// Aprovar escolhe a opção medida que leva direto ao Manual (T-9);
    /// recusar escolhe `reject_once` ou `cancelled`.
    fn responder_plano(&mut self, id: &IdDePedido, aprovar: bool) -> Result<(), ErroDeSessao> {
        let options = {
            let pendentes = travar(&self.nucleo.permissoes);
            pendentes.get(id.como_str()).map(|p| p.options.clone())
        };
        let resultado = if aprovar {
            let opcao = self
                .perfil
                .aprovacao_de_plano
                .as_ref()
                .and_then(|a| {
                    options
                        .as_ref()
                        .and_then(|ops| ops.iter().find(|o| o.casa(&a.opcao_para_o_manual)))
                })
                .map(|o| o.option_id.clone());
            match opcao {
                Some(option_id) => mensagens::resultado_selecionado(&option_id),
                // Sem a opção medida na lista, aprovar não existe: recusa.
                None => options
                    .as_ref()
                    .and_then(|ops| ops.iter().find(|o| o.tem_kind("reject_once")))
                    .map(|o| mensagens::resultado_selecionado(&o.option_id))
                    .unwrap_or_else(mensagens::resultado_cancelado),
            }
        } else {
            options
                .as_ref()
                .and_then(|ops| ops.iter().find(|o| o.tem_kind("reject_once")))
                .map(|o| mensagens::resultado_selecionado(&o.option_id))
                .unwrap_or_else(mensagens::resultado_cancelado)
        };
        self.nucleo.responder_permissao(id, resultado)
    }

    fn encerrar(&mut self) -> RelatorioDeEncerramento {
        if let Some(t) = &self.transporte {
            t.marcar_encerramento();
        }
        self.nucleo.cancelar_pedidos_pendentes();
        let relatorio = self
            .filho
            .as_mut()
            .map_or_else(RelatorioDeEncerramento::default, |f| f.encerrar());
        if let Some(t) = self.transporte.take() {
            t.terminar();
        }
        self.filho = None;
        *travar(&self.nucleo.escritor) = None;
        relatorio
    }
}
