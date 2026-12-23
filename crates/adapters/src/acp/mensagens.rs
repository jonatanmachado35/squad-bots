//! Mensagens ACP (JSON-RPC 2.0) usadas pelo cliente (TSR 7.1, T-3).
//!
//! Só os métodos e campos que o cliente usa: `initialize`, `authenticate`,
//! `session/new`, `session/set_mode` (e `session/set_config_option` como
//! alternativa declarada), `session/prompt`, `session/cancel` e, vindos do
//! harness, `session/update` e `session/request_permission`.
//!
//! **Tolerância:** tudo desserializa com `serde(default)` e sem
//! `deny_unknown_fields` — campos desconhecidos e `_meta` de extensão são
//! ignorados (T-3). Pedido de permissão sem `toolCall` (o caso do Devin)
//! desserializa igual.
//!
//! Nada da conversa é registrado: os tipos aqui não têm `Serialize` de
//! volta nem entram em log (condição 2 da emenda da decisão 008, CA60).

use serde::Deserialize;
use serde_json::Value;

/// Versão do protocolo, medida nos spikes (TSR 7.1).
pub const PROTOCOL_VERSION: u32 = 1;

/// Nome do cliente informado no `initialize`.
pub const CLIENTE_NOME: &str = "squad-bots";

/// Método do harness que pede permissão ao cliente.
pub const METODO_PEDIDO_DE_PERMISSAO: &str = "session/request_permission";

/// Notificação do harness com o andamento da sessão.
pub const METODO_ATUALIZACAO: &str = "session/update";

/// Erro JSON-RPC para método desconhecido que o harness pede ao cliente.
pub const CODIGO_METODO_DESCONHECIDO: i64 = -32601;

// --- Respostas que o cliente lê -------------------------------------------

/// Resultado de `initialize`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoDeInitialize {
    #[serde(default)]
    pub protocol_version: u32,
    #[serde(default)]
    pub agent_info: Option<InfoDoAgent>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoDoAgent {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub version: Option<String>,
}

/// Resultado de `session/new`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoDeSessaoNova {
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub modes: Option<ModosDaSessao>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModosDaSessao {
    #[serde(default)]
    pub available_modes: Vec<ModoOferecido>,
    #[serde(default)]
    pub current_mode_id: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ModoOferecido {
    pub id: String,
}

/// Resultado de `session/prompt`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultadoDePrompt {
    #[serde(default)]
    pub stop_reason: Option<String>,
}

// --- Pedidos e notificações vindos do harness ------------------------------

/// `toolCall` de um aviso ou de um pedido de permissão. Todo campo é
/// opcional: o Devin manda o `toolCall` do pedido vazio (T-3).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    #[serde(default)]
    pub tool_call_id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub raw_input: Option<Value>,
}

/// Uma opção de resposta oferecida pelo harness num pedido de permissão.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Opcao {
    #[serde(default)]
    pub option_id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub kind: Option<String>,
}

impl Opcao {
    /// Casa esta opção com a `opcao_para_o_manual` do perfil, por
    /// `optionId`, `kind` ou `name`.
    pub fn casa(&self, alvo: &str) -> bool {
        self.option_id == alvo
            || self.kind.as_deref() == Some(alvo)
            || self.name.as_deref() == Some(alvo)
    }

    /// A opção tem o `kind` pedido (`allow_once`, `reject_once`).
    pub fn tem_kind(&self, kind: &str) -> bool {
        self.kind.as_deref() == Some(kind)
    }
}

/// `params` de `session/request_permission`. Tolerante a `toolCall`
/// ausente ou vazio (Devin) e a campos extras (T-3).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PedidoDePermissao {
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub tool_call: Option<ToolCall>,
    #[serde(default)]
    pub options: Vec<Opcao>,
}

// --- Montagem de mensagens de saída ----------------------------------------

/// Corpo de um pedido JSON-RPC do cliente.
pub fn pedido(id: u64, metodo: &str, params: Value) -> Vec<u8> {
    let mensagem = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": metodo,
        "params": params,
    });
    serde_json::to_vec(&mensagem).unwrap_or_else(|_| b"{}".to_vec())
}

/// Corpo de uma notificação JSON-RPC do cliente.
pub fn notificacao(metodo: &str, params: Value) -> Vec<u8> {
    let mensagem = serde_json::json!({
        "jsonrpc": "2.0",
        "method": metodo,
        "params": params,
    });
    serde_json::to_vec(&mensagem).unwrap_or_else(|_| b"{}".to_vec())
}

/// Corpo de uma resposta a um pedido do harness.
///
/// `id_bruto` é o `id` **como veio** na linha (número ou texto): o JSON-RPC
/// exige devolvê-lo no mesmo formato.
pub fn resposta(id_bruto: &Value, resultado: Value) -> Vec<u8> {
    let mensagem = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id_bruto,
        "result": resultado,
    });
    serde_json::to_vec(&mensagem).unwrap_or_else(|_| b"{}".to_vec())
}

/// Corpo de uma resposta de erro a um pedido do harness.
pub fn resposta_de_erro(id_bruto: &Value, codigo: i64, mensagem: &str) -> Vec<u8> {
    let corpo = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id_bruto,
        "error": { "code": codigo, "message": mensagem },
    });
    serde_json::to_vec(&corpo).unwrap_or_else(|_| b"{}".to_vec())
}

/// Resposta `selected` a um `session/request_permission`.
pub fn resultado_selecionado(option_id: &str) -> Value {
    serde_json::json!({
        "outcome": { "outcome": "selected", "optionId": option_id }
    })
}

/// Resposta `cancelled` a um `session/request_permission`.
pub fn resultado_cancelado() -> Value {
    serde_json::json!({
        "outcome": { "outcome": "cancelled" }
    })
}

// --- Leitura de campos de mensagens recebidas -------------------------------

/// `method` da mensagem, se houver.
pub fn metodo(v: &Value) -> Option<&str> {
    v.get("method").and_then(Value::as_str)
}

/// `id` como texto de correlação (aceita número ou texto).
pub fn id_como_texto(v: &Value) -> Option<String> {
    let id = v.get("id")?;
    if let Some(n) = id.as_u64() {
        return Some(n.to_string());
    }
    if let Some(n) = id.as_i64() {
        return Some(n.to_string());
    }
    id.as_str().map(str::to_string)
}

/// A mensagem é uma resposta a um pedido do cliente.
pub fn e_resposta(v: &Value) -> bool {
    metodo(v).is_none()
        && id_como_texto(v).is_some()
        && (v.get("result").is_some() || v.get("error").is_some())
}

/// A mensagem é um pedido do harness ao cliente (tem `id` e `method`).
pub fn e_pedido_do_harness(v: &Value) -> bool {
    metodo(v).is_some() && id_como_texto(v).is_some()
}

/// O `params.update` de um `session/update`, se houver.
pub fn update(v: &Value) -> Option<&Value> {
    v.get("params").and_then(|p| p.get("update"))
}

/// `update.sessionUpdate`.
pub fn tipo_de_update(u: &Value) -> &str {
    u.get("sessionUpdate").and_then(Value::as_str).unwrap_or("")
}

/// Mensagem de erro de uma resposta (`error.message`), se houver.
pub fn mensagem_de_erro(v: &Value) -> Option<&str> {
    v.get("error")
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
}

/// `update.content.text` quando `content.type == "text"`.
pub fn texto_do_chunk(u: &Value) -> Option<&str> {
    let conteudo = u.get("content")?;
    if conteudo.get("type").and_then(Value::as_str) == Some("text") {
        conteudo.get("text").and_then(Value::as_str)
    } else {
        None
    }
}

/// `update.currentModeId` de um `current_mode_update`.
pub fn modo_atual(u: &Value) -> Option<&str> {
    u.get("currentModeId").and_then(Value::as_str)
}

/// Escreve `texto` escapado como conteúdo de string JSON direto no buffer
/// (sem criar `String` intermediária com o valor — contrato do TSR 7.1
/// para a chave de `authenticate`).
pub fn escapar_json_no_buffer(texto: &str, buffer: &mut Vec<u8>) {
    for c in texto.chars() {
        match c {
            '"' => buffer.extend_from_slice(b"\\\""),
            '\\' => buffer.extend_from_slice(b"\\\\"),
            '\n' => buffer.extend_from_slice(b"\\n"),
            '\r' => buffer.extend_from_slice(b"\\r"),
            '\t' => buffer.extend_from_slice(b"\\t"),
            c if (c as u32) < 0x20 => {
                buffer.extend_from_slice(format!("\\u{:04x}", c as u32).as_bytes());
            }
            c => {
                let mut bytes = [0u8; 4];
                buffer.extend_from_slice(c.encode_utf8(&mut bytes).as_bytes());
            }
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use serde_json::json;

    #[test]
    fn pedido_de_permissao_tolera_toolcall_ausente_e_campos_desconhecidos() {
        // O caso do Devin (T-3): `toolCall` vazio e `_meta` de extensão.
        let params = json!({
            "sessionId": "s1",
            "toolCall": {},
            "options": [
                { "optionId": "a", "name": "permitir", "kind": "allow_once" }
            ],
            "_meta": { "algo": 1 },
            "campo_novo": true,
        });
        let pedido: PedidoDePermissao =
            serde_json::from_value(params).expect("desserializa com tolerância");
        assert_eq!(pedido.session_id, "s1");
        let tool = pedido
            .tool_call
            .expect("toolCall presente, ainda que vazio");
        assert!(tool.title.is_none());
        assert_eq!(pedido.options.len(), 1);
        assert!(pedido.options[0].tem_kind("allow_once"));
    }

    #[test]
    fn opcao_casa_por_id_kind_ou_nome() {
        let o = Opcao {
            option_id: "manual".to_string(),
            name: Some("Aprovar".to_string()),
            kind: Some("allow_once".to_string()),
        };
        assert!(o.casa("manual"));
        assert!(o.casa("allow_once"));
        assert!(o.casa("Aprovar"));
        assert!(!o.casa("reject_once"));
    }

    #[test]
    fn classificacao_das_linhas() {
        let resp = json!({"jsonrpc":"2.0","id":3,"result":{}});
        assert!(e_resposta(&resp));
        assert_eq!(id_como_texto(&resp).as_deref(), Some("3"));
        let pedido =
            json!({"jsonrpc":"2.0","id":"p1","method":"session/request_permission","params":{}});
        assert!(e_pedido_do_harness(&pedido));
        assert!(!e_resposta(&pedido));
        assert_eq!(id_como_texto(&pedido).as_deref(), Some("p1"));
        let notif = json!({"jsonrpc":"2.0","method":"session/update","params":{"update":{"sessionUpdate":"x"}}});
        assert!(!e_resposta(&notif));
        assert!(!e_pedido_do_harness(&notif));
        assert_eq!(tipo_de_update(update(&notif).expect("update")), "x");
    }

    #[test]
    fn escape_de_segredo_no_buffer() {
        let mut b = Vec::new();
        b.push(b'"');
        escapar_json_no_buffer("a\"b\nc\\d\x01", &mut b);
        b.push(b'"');
        let v: Value = serde_json::from_slice(&b).expect("o buffer é uma string JSON válida");
        assert_eq!(v.as_str(), Some("a\"b\nc\\d\x01"));
    }
}
