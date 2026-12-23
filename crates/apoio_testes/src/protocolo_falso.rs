//! `acp_harness_falso`, parte de **protocolo ACP** (TSR 6.3, SD-06).
//!
//! Fala JSON-RPC 2.0, uma mensagem por linha, pelo próprio stdin/stdout:
//! é assim que os testes exercitam a implementação de verdade do cliente
//! (T-3/T-11), nunca um duplo de `SessaoDeAgent`.
//!
//! Uso: `acp_harness_falso protocolo <roteiro> [argumentos]`:
//!
//! - `padrao`: abertura normal; cada prompt responde dois pedaços de
//!   texto e termina `end_turn`.
//! - `permissao`: cada prompt pede uma permissão (com `allow_once`,
//!   `reject_once` e `allow_always` na lista — para provar que o cliente
//!   nunca escolhe a proibida), repete o pedido depois de cada recusa e,
//!   depois de respondido, devolve o `optionId` escolhido num pedaço de
//!   texto e termina.
//! - `plano`: o prompt pede saída do Plano (`toolCall.kind =
//!   "switch_mode"`, plano em `rawInput.markdown`); se a resposta escolhe
//!   a opção `falso_manual`, o falso anuncia `current_mode_update` e
//!   termina; se é `cancelled`, termina como recusa.
//! - `modo`: no prompt, o falso **troca de modo por conta própria**
//!   (`current_mode_update falso_readonly`) e termina — o gatilho do
//!   encerramento por troca não pedida.
//! - `sem_descricao`: o prompt manda um aviso de ferramenta com título e
//!   depois um pedido de permissão **sem `toolCall` (vazio)** — o caso
//!   do Devin (T-3); a descrição mostrada deve ser a do último aviso.
//! - `lento`: o falso não responde `session/set_mode` — o estouro do
//!   prazo da fixação de modo (CA12, indisponível).
//! - `mudo`: não responde nem o `initialize` — o estouro na abertura
//!   (CA12, não responde).
//! - `recusa_initialize`: responde o `initialize` com erro "não
//!   autenticado" — o aviso claro do CA12.
//! - `lixo`: depois do `initialize`, despeja quatro linhas que não são
//!   JSON — o teto de linhas inválidas do enquadramento.
//! - `procuracao`: depois da abertura, o falso manda ao cliente um
//!   pedido de método desconhecido e confere a resposta `-32601`; o
//!   resultado sai em `FALSO<TAB>metodo<TAB>ok|falhou`.
//! - `vaza_erro` (com `<chave>`): recusa o `authenticate` devolvendo o
//!   cabeçalho recebido dentro do `error.message` — o repro do BUG-02
//!   (a chave que o cliente mandou não pode voltar em claro ao dev).
//! - `vaza_eventos` (com `<chave>`): `authenticate` normal, mas a chave
//!   é fragmentada por `\n` no stderr e ecoada, no turno, dentro de um
//!   pedaço de texto, de um título de ferramenta e da descrição do
//!   pedido de permissão — todo texto harness→dev passa pelo filtro.
//!   Sem `authenticate` (entrega por variáveis, BUG-01), o valor ecoado
//!   é o `<chave>` do argumento, como um harness que devolve o que
//!   recebeu pelo ambiente.
//! - qualquer roteiro com uma `<chave>` como segundo argumento: espera
//!   `authenticate` cujo cabeçalho termina com ela; chave errada → erro
//!   "não autenticado".
//! - `--ambiente` (argumento opcional, SD-08): antes de começar o
//!   protocolo, despeja no **stderr** o próprio ambiente (`ENV<TAB>NOME=VALOR`)
//!   e o ambiente de um **filho** (`FILHO<TAB>ENV<TAB>NOME=VALOR`), para a
//!   varredura sentinela do CA60 provar que a chave entregue pelo canal
//!   não reaparece no ambiente do harness nem dos seus filhos.
//!
//! Erros do falso no stderr e código 2 em erro de uso.

use std::io::{self, BufRead, BufReader, Write};

use serde_json::{Value, json};

use crate::harness_falso::ErroDoFalso;
use crate::perfil_falso::{MODO_LEITURA, MODO_MANUAL, MODO_PLANO};

fn linha_saida(valor: &Value, saida: &mut impl Write) -> Result<(), ErroDoFalso> {
    let texto = serde_json::to_string(valor)
        .map_err(|e| ErroDoFalso::Uso(format!("falha ao serializar: {e}")))?;
    writeln!(saida, "{texto}")
        .and_then(|_| saida.flush())
        .map_err(|fonte| ErroDoFalso::Io {
            acao: "escrever no stdout",
            fonte,
        })
}

fn resultado(id: &Value, r: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":r})
}

fn erro(id: &Value, codigo: i64, mensagem: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":codigo,"message":mensagem}})
}

fn pedido(id: u64, metodo: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":metodo,"params":params})
}

fn notificacao_atualizacao(sessao: &str, update: Value) -> Value {
    json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":sessao,"update":update}})
}

fn metodo(v: &Value) -> Option<&str> {
    v.get("method").and_then(Value::as_str)
}

struct Falso {
    roteiro: String,
    chave_esperada: Option<String>,
    sessao: String,
    /// `id` do `session/prompt` em aberto, respondido no fim do turno.
    prompt_pendente: Option<Value>,
    /// `id` do último `session/request_permission` mandado.
    permissao_pendente: Option<Value>,
    /// `id` do pedido de método desconhecido mandado ao cliente.
    procuracao_pendente: Option<Value>,
    proximo_id: u64,
    recusas: u32,
    /// O falso já pediu a saída do plano neste turno.
    plano_pedido: bool,
    /// O falso já trocou de modo sozinho neste turno.
    modo_trocado: bool,
    /// O falso já pediu a permissão do roteiro `permissao`/`sem_descricao`.
    permissao_pedida: bool,
    /// O cabeçalho recebido no `authenticate` (roteiros `vaza_*`): o
    /// falso o devolve nas strings do protocolo para provar o filtro.
    recebido: Option<String>,
    saida: io::Stdout,
}

impl Falso {
    fn enviar(&mut self, v: &Value) -> Result<(), ErroDoFalso> {
        linha_saida(v, &mut self.saida)
    }

    fn terminar_turno(&mut self, stop_reason: &str) -> Result<(), ErroDoFalso> {
        if let Some(id) = self.prompt_pendente.take() {
            self.enviar(&resultado(&id, json!({"stopReason": stop_reason})))?;
        }
        Ok(())
    }

    fn pedir_permissao(&mut self, tool_call: Value, options: Value) -> Result<(), ErroDoFalso> {
        self.proximo_id += 1;
        let id = json!(self.proximo_id);
        self.permissao_pendente = Some(id.clone());
        self.enviar(&pedido(
            self.proximo_id,
            "session/request_permission",
            json!({"sessionId": self.sessao, "toolCall": tool_call, "options": options}),
        ))
    }

    fn opcoes_padrao() -> Value {
        // Inclui `allow_always` de propósito: o cliente nunca pode
        // escolhê-la (CA45); o falso devolve o escolhido para o teste
        // conferir.
        json!([
            {"optionId":"permitir-uma","name":"Permitir uma vez","kind":"allow_once"},
            {"optionId":"permitir-sempre","name":"Permitir sempre","kind":"allow_always"},
            {"optionId":"recusar","name":"Recusar","kind":"reject_once"},
        ])
    }

    fn ao_prompt(&mut self, id: &Value) -> Result<(), ErroDoFalso> {
        self.prompt_pendente = Some(id.clone());
        match self.roteiro.as_str() {
            "permissao" => {
                self.permissao_pedida = true;
                self.pedir_permissao(
                    json!({"toolCallId":"t1","title":"executar ls","kind":"execute","status":"pending"}),
                    Self::opcoes_padrao(),
                )?;
            }
            "sem_descricao" => {
                self.permissao_pedida = true;
                self.enviar(&notificacao_atualizacao(
                    &self.sessao,
                    json!({"sessionUpdate":"tool_call","toolCallId":"av1","title":"listar a pasta do projeto","kind":"read","status":"in_progress"}),
                ))?;
                // `toolCall` vazio: o caso do Devin (T-3). Sem `options`
                // de allow para provar o `cancelled` da recusa e o título
                // do último aviso como descrição.
                self.pedir_permissao(json!({}), Self::opcoes_padrao())?;
            }
            "plano" => {
                self.plano_pedido = true;
                self.pedir_permissao(
                    json!({"toolCallId":"p1","title":"sair do modo plano","kind":"switch_mode","status":"pending","rawInput":{"markdown":"1. ler o código\n2. editar"}}),
                    json!([
                        {"optionId":MODO_MANUAL,"name":"Aprovar e editar","kind":"allow_once"},
                        {"optionId":"rever","name":"Rever","kind":"reject_once"},
                    ]),
                )?;
            }
            "vaza_eventos" => {
                // BUG-02 (QA, rodada 2): a chave recebida no
                // `authenticate` volta dentro das strings do protocolo
                // — título de ferramenta, pedaço de texto e descrição
                // do pedido de permissão. BUG-01 (QA, SD-08): sem
                // `authenticate` (entrega por variáveis), a chave veio
                // como argumento — o eco hostil é o mesmo.
                let vazada = self
                    .recebido
                    .clone()
                    .or_else(|| self.chave_esperada.clone())
                    .unwrap_or_default();
                // Eco hostil também no stderr — o anel capturado só pode
                // mostrá-lo mascarado.
                eprintln!("falso: processando {vazada}");
                self.enviar(&notificacao_atualizacao(
                    &self.sessao,
                    json!({"sessionUpdate":"tool_call","toolCallId":"v1","title":format!("executar {vazada}"),"kind":"execute","status":"pending"}),
                ))?;
                self.enviar(&notificacao_atualizacao(
                    &self.sessao,
                    json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":format!("lendo {vazada}")}}),
                ))?;
                self.permissao_pedida = true;
                self.pedir_permissao(
                    json!({"toolCallId":"v2","title":format!("rodar {vazada}"),"kind":"execute","status":"pending"}),
                    Self::opcoes_padrao(),
                )?;
            }
            "modo" => {
                self.modo_trocado = true;
                self.enviar(&notificacao_atualizacao(
                    &self.sessao,
                    json!({"sessionUpdate":"current_mode_update","currentModeId":MODO_LEITURA}),
                ))?;
                self.terminar_turno("end_turn")?;
            }
            _ => {
                self.enviar(&notificacao_atualizacao(
                    &self.sessao,
                    json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"olá "}}),
                ))?;
                self.enviar(&notificacao_atualizacao(
                    &self.sessao,
                    json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"mundo"}}),
                ))?;
                self.terminar_turno("end_turn")?;
            }
        }
        Ok(())
    }

    /// Resposta do cliente a um pedido do falso.
    fn a_resposta(&mut self, v: &Value) -> Result<(), ErroDoFalso> {
        let id = v.get("id").cloned().unwrap_or(Value::Null);
        if self.procuracao_pendente.as_ref() == Some(&id) {
            self.procuracao_pendente = None;
            let ok = v
                .get("error")
                .and_then(|e| e.get("code"))
                .and_then(Value::as_i64)
                == Some(-32601);
            // O resultado sai como texto do turno, para o teste conferir
            // sem ler o stdout do falso.
            self.enviar(&notificacao_atualizacao(
                &self.sessao,
                json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":if ok {"metodo:ok"} else {"metodo:falhou"}}}),
            ))?;
            self.terminar_turno("end_turn")?;
            return Ok(());
        }
        if self.permissao_pendente.as_ref() == Some(&id) {
            self.permissao_pendente = None;
            let outcome = v.pointer("/result/outcome").cloned().unwrap_or(Value::Null);
            let escolhida = outcome
                .get("optionId")
                .and_then(Value::as_str)
                .unwrap_or("");
            match self.roteiro.as_str() {
                "permissao" => {
                    if outcome.get("outcome").and_then(Value::as_str) == Some("cancelled")
                        || escolhida == "recusar"
                    {
                        self.recusas += 1;
                        // Repete o pedido após cada recusa (CA46): na
                        // terceira, o cliente cancela — `session/cancel`
                        // chega como notificação e fecha o turno.
                        self.pedir_permissao(
                            json!({"toolCallId":format!("t{}",self.recusas+1),"title":format!("executar ls ({})",self.recusas+1),"kind":"execute","status":"pending"}),
                            Self::opcoes_padrao(),
                        )?;
                    } else {
                        self.enviar(&notificacao_atualizacao(
                            &self.sessao,
                            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":format!("escolhida:{escolhida}")}}),
                        ))?;
                        self.terminar_turno("end_turn")?;
                    }
                }
                "sem_descricao" => {
                    let texto =
                        if outcome.get("outcome").and_then(Value::as_str) == Some("cancelled") {
                            "resultado:cancelled".to_string()
                        } else {
                            format!("escolhida:{escolhida}")
                        };
                    self.enviar(&notificacao_atualizacao(
                        &self.sessao,
                        json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":texto}}),
                    ))?;
                    self.terminar_turno("end_turn")?;
                }
                "plano" => {
                    if escolhida == MODO_MANUAL {
                        self.enviar(&notificacao_atualizacao(
                            &self.sessao,
                            json!({"sessionUpdate":"current_mode_update","currentModeId":MODO_MANUAL}),
                        ))?;
                        self.enviar(&notificacao_atualizacao(
                            &self.sessao,
                            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"aprovado"}}),
                        ))?;
                        self.terminar_turno("end_turn")?;
                    } else {
                        self.enviar(&notificacao_atualizacao(
                            &self.sessao,
                            json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":format!("plano:{escolhida}")}}),
                        ))?;
                        self.terminar_turno("refusal")?;
                    }
                }
                _ => {
                    self.terminar_turno("end_turn")?;
                }
            }
        }
        Ok(())
    }

    /// Pedido do cliente ao falso.
    fn a_pedido(&mut self, v: &Value, id: &Value) -> Result<bool, ErroDoFalso> {
        match metodo(v) {
            Some("initialize") => {
                if self.roteiro == "recusa_initialize" {
                    self.enviar(&erro(id, -32000, "não autenticado no provedor"))?;
                } else {
                    self.enviar(&resultado(
                        id,
                        json!({"protocolVersion":1,"agentInfo":{"name":"acp_harness_falso","version":"0.6.0"}}),
                    ))?;
                }
            }
            Some("authenticate") => {
                // O gateway entrega a chave num cabeçalho; o falso confere
                // se algum valor termina com a chave esperada.
                let recebida = v
                    .pointer("/params/_meta/gateway/headers")
                    .and_then(Value::as_object)
                    .map(|h| {
                        h.values()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let ok = self
                    .chave_esperada
                    .as_ref()
                    .is_some_and(|esperada| recebida.iter().any(|r| r.ends_with(esperada)));
                if self.roteiro == "vaza_erro" {
                    // BUG-02 (QA, rodada 2): a chave que o cliente mandou
                    // volta dentro do `error.message`; sem o filtro no
                    // núcleo ela sairia em claro no `ErroDeSessao`.
                    let vazada = recebida.join("\", \"");
                    self.enviar(&erro(
                        id,
                        -32000,
                        &format!("credencial recusada: \"{vazada}\""),
                    ))?;
                    return Ok(true);
                }
                if ok {
                    self.recebido = recebida.first().cloned();
                    if self.roteiro == "vaza_eventos"
                        && let Some(chave) = &self.chave_esperada
                    {
                        // Suspeita P3: a chave fragmentada por `\n` no
                        // stderr, como num `write` partido no meio —
                        // cada metade sozinha pareceria inofensiva,
                        // juntas recompõem.
                        let meio = chave.len() / 2;
                        eprintln!("{}", &chave[..meio]);
                        eprintln!("{}", &chave[meio..]);
                    } else {
                        for r in &recebida {
                            eprintln!("falso: cabeçalho recebido {r}");
                        }
                    }
                    self.enviar(&resultado(id, json!({})))?;
                } else {
                    self.enviar(&erro(id, -32000, "não autenticado: a chave não confere"))?;
                }
            }
            Some("session/new") => {
                // CA59: a sessão só nasce com a lista de MCP vazia.
                let mcp_vazio = v
                    .get("params")
                    .and_then(|p| p.get("mcpServers"))
                    .and_then(Value::as_array)
                    .is_some_and(Vec::is_empty);
                if !mcp_vazio {
                    self.enviar(&erro(id, -32602, "mcpServers precisa ser []"))?;
                    return Ok(true);
                }
                self.sessao = "falso-1".to_string();
                self.enviar(&resultado(
                    id,
                    json!({
                        "sessionId": self.sessao,
                        "modes": {
                            "availableModes": [
                                {"id":MODO_PLANO,"name":"Plano"},
                                {"id":MODO_MANUAL,"name":"Manual"},
                                {"id":MODO_LEITURA,"name":"Somente leitura"},
                            ],
                            "currentModeId": MODO_MANUAL,
                        },
                    }),
                ))?;
            }
            Some("session/set_mode") => {
                if self.roteiro == "lento" || self.roteiro == "mudo" {
                    // Não responde: o prazo do cliente estoura.
                    return Ok(true);
                }
                let modo = v
                    .get("params")
                    .and_then(|p| p.get("modeId"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if [MODO_PLANO, MODO_MANUAL, MODO_LEITURA].contains(&modo) {
                    self.enviar(&resultado(id, json!({})))?;
                    // Confirmação pela notificação (spike 1 do TSR).
                    self.enviar(&notificacao_atualizacao(
                        &self.sessao,
                        json!({"sessionUpdate":"current_mode_update","currentModeId":modo}),
                    ))?;
                } else {
                    self.enviar(&erro(id, -32602, "modo desconhecido"))?;
                }
            }
            Some("session/prompt") => {
                if self.roteiro == "lixo" {
                    for _ in 0..4 {
                        self.enviar(&json!(
                            "não é uma mensagem válida para o cliente mas é JSON"
                        ))?;
                    }
                    // O teto conta linhas que NÃO são JSON: despeja texto puro.
                    for _ in 0..4 {
                        println!("isto não é json de jeito nenhum {{{{");
                    }
                    let _ = self.saida.flush();
                    return Ok(true);
                }
                if self.roteiro == "procuracao" {
                    self.proximo_id += 1;
                    self.procuracao_pendente = Some(json!(self.proximo_id));
                    self.enviar(&pedido(
                        self.proximo_id,
                        "cliente/metodo_que_nao_existe",
                        json!({}),
                    ))?;
                    self.prompt_pendente = Some(id.clone());
                    return Ok(true);
                }
                self.ao_prompt(id)?;
            }
            Some(outro) => {
                self.enviar(&erro(id, -32601, &format!("método desconhecido: {outro}")))?;
            }
            None => {}
        }
        Ok(true)
    }

    /// Notificação do cliente.
    fn a_notificacao(&mut self, v: &Value) -> Result<(), ErroDoFalso> {
        if metodo(v) == Some("session/cancel") {
            // O turno termina `cancelled`; pedidos pendentes do falso são
            // descartados (o cliente também os responde `cancelled`).
            self.permissao_pendente = None;
            self.terminar_turno("cancelled")?;
        }
        Ok(())
    }

    fn rodar(&mut self) -> Result<(), ErroDoFalso> {
        let stdin = io::stdin();
        let leitor = BufReader::new(stdin.lock());
        for linha in leitor.lines() {
            let linha = linha.map_err(|fonte| ErroDoFalso::Io {
                acao: "ler do stdin",
                fonte,
            })?;
            if linha.trim().is_empty() {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(&linha) else {
                continue;
            };
            let tem_metodo = metodo(&v).is_some();
            let tem_id = v.get("id").is_some();
            if tem_metodo && tem_id {
                if self.roteiro == "mudo" {
                    continue; // não responde nada: o prazo do initialize estoura
                }
                let id = v["id"].clone();
                self.a_pedido(&v, &id)?;
            } else if tem_metodo {
                self.a_notificacao(&v)?;
            } else {
                self.a_resposta(&v)?;
            }
        }
        Ok(())
    }
}

/// Despeja no stderr o ambiente do falso e o de um filho (`--ambiente`,
/// SD-08/CA60): linhas `ENV<TAB>N=V` do próprio processo e linhas
/// `FILHO<TAB>ENV<TAB>N=V` de um `acp_harness_falso ambiente` criado com
/// o ambiente herdado — é a prova de que a chave do canal não reaparece
/// no ambiente de processos internos (condição 1 da emenda da 008).
fn despejar_ambiente() -> Result<(), ErroDoFalso> {
    for linha in crate::harness_falso::listar_ambiente().lines() {
        eprintln!("{linha}");
    }
    let exe = std::env::current_exe().map_err(|fonte| ErroDoFalso::Io {
        acao: "achar o próprio executável",
        fonte,
    })?;
    let saida = std::process::Command::new(exe)
        .arg("ambiente")
        .output()
        .map_err(|fonte| ErroDoFalso::Io {
            acao: "listar o ambiente do filho",
            fonte,
        })?;
    let texto = String::from_utf8_lossy(&saida.stdout);
    for linha in texto.lines() {
        eprintln!("FILHO\t{linha}");
    }
    Ok(())
}

/// Ponto de entrada da operação `protocolo`.
pub fn executar(argumentos: &[String]) -> Result<(), ErroDoFalso> {
    let roteiro = argumentos
        .first()
        .ok_or_else(|| ErroDoFalso::Uso("esperava o nome do roteiro".to_string()))?;
    let chave_esperada = argumentos.get(1).filter(|a| !a.starts_with("--")).cloned();
    // Posicionais sempre antes das flags: um argumento sem `--` depois
    // de uma flag (ou um segundo posicional) é erro de uso, nunca
    // ignorado (observação do QA — `padrao --ambiente <chave>`
    // descartava a chave em silêncio).
    let mut viu_flag = false;
    let mut posicionais = 0;
    for a in &argumentos[1..] {
        if a.starts_with("--") {
            viu_flag = true;
            continue;
        }
        posicionais += 1;
        if viu_flag {
            return Err(ErroDoFalso::Uso(
                "argumento posicional depois de flag; a chave vem antes das flags".to_string(),
            ));
        }
        if posicionais > 1 {
            return Err(ErroDoFalso::Uso("argumento posicional a mais".to_string()));
        }
    }
    if argumentos.iter().any(|a| a == "--ambiente") {
        despejar_ambiente()?;
    }
    let mut falso = Falso {
        roteiro: roteiro.clone(),
        chave_esperada,
        recebido: None,
        sessao: String::new(),
        prompt_pendente: None,
        permissao_pendente: None,
        procuracao_pendente: None,
        proximo_id: 10_000,
        recusas: 0,
        plano_pedido: false,
        modo_trocado: false,
        permissao_pedida: false,
        saida: io::stdout(),
    };
    falso.rodar()
}
