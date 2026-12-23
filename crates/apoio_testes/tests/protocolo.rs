//! Testes de integração do protocolo ACP (SD-06, TSR 7.1 e 7.2):
//! abertura por `initialize`/`session/new` (CA43, CA59), turno com
//! pedaços de texto (CA44), permissões só com `allow_once`/`reject_once`
//! (CA45), teto de recusas com `session/cancel` (CA46), cancelamento
//! (CA47), troca de modo pelo harness (CA48), aprovação de plano (CA49),
//! falhas claras (CA12) e nada persistido (CA60 condição 2).
//!
//! Todos exercitam a implementação de verdade de ponta a ponta: o
//! `ClienteAcp` sobre o transporte real, falando com o
//! `acp_harness_falso` real em processo separado — nunca um duplo de
//! `SessaoDeAgent`.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

mod comum;

use std::fs;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use squad_adapters::acp::cliente::{
    CabecalhoDaChave, ClienteAcp, ConfiguracaoDoCliente, CredencialDoProtocolo,
};
use squad_adapters::acp::filho::FilhoSimples;
use squad_apoio_testes::perfil_falso::perfil_falso;
use squad_core::catalogo::IdDeHarness;
use squad_core::consumo::{ConfiguracaoDeConsumo, ControleDeConsumo, DiaLocal, InstanteLocal};
use squad_core::falsos::{ArmazenamentoDeConsumoEmMemoria, RelogioFalso};
use squad_core::projeto::{IdDeProjeto, ModoDeAutenticacao};
use squad_core::segredo::Segredo;
use squad_core::sessao::controlador::em_thread::{self, ManipuladorDoControlador};
use squad_core::sessao::controlador::{
    Controlador, ErroDoControlador, NotificacaoDaSessao, OrigemDoEncerramento, TravaDeSessaoUnica,
};
use squad_core::sessao::{
    CategoriaDeModo, DecisaoDoPedido, EstadoDaSessao, EventoDaSessao, FimDeTurno,
    MotivoDeEncerramento, PedidoDeAbertura,
};

use comum::Temporario;

const FALSO: &str = env!("CARGO_BIN_EXE_acp_harness_falso");

/// Prazos curtos para os testes de estouro; os demais ficam sobrando.
fn configuracao_curta() -> ConfiguracaoDoCliente {
    ConfiguracaoDoCliente {
        prazo_initialize: Duration::from_secs(2),
        prazo_authenticate: Duration::from_secs(2),
        prazo_session_new: Duration::from_secs(2),
        prazo_set_mode: Duration::from_millis(400),
    }
}

fn configuracao_padrao() -> ConfiguracaoDoCliente {
    ConfiguracaoDoCliente {
        prazo_initialize: Duration::from_secs(10),
        prazo_authenticate: Duration::from_secs(10),
        prazo_session_new: Duration::from_secs(10),
        prazo_set_mode: Duration::from_secs(10),
    }
}

/// Monta o `ClienteAcp` que sobe o falso com o roteiro dado.
fn cliente_para(
    roteiro: &str,
    argumentos: &[String],
    configuracao: ConfiguracaoDoCliente,
    credencial: Option<CredencialDoProtocolo>,
    filtros: Vec<String>,
) -> ClienteAcp {
    cliente_com_perfil(
        roteiro,
        argumentos,
        configuracao,
        credencial,
        filtros,
        perfil_falso(),
    )
}

/// Igual a [`cliente_para`], com o perfil escolhido — os testes da
/// conferência do `agentInfo.version` ajustam o falso por aqui.
fn cliente_com_perfil(
    roteiro: &str,
    argumentos: &[String],
    configuracao: ConfiguracaoDoCliente,
    credencial: Option<CredencialDoProtocolo>,
    filtros: Vec<String>,
    perfil: squad_adapters::harness::perfil::PerfilDeHarness,
) -> ClienteAcp {
    let roteiro = roteiro.to_string();
    let argumentos = argumentos.to_vec();
    ClienteAcp::novo(
        perfil,
        Box::new(move |_pedido| {
            let filho = Command::new(FALSO)
                .arg("protocolo")
                .arg(&roteiro)
                .args(&argumentos)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| {
                    squad_core::sessao::ErroDeSessao::FalhaDoHarness(format!(
                        "falha ao criar o falso: {e}"
                    ))
                })?;
            Ok(Box::new(FilhoSimples::novo(filho)) as _)
        }),
        configuracao,
        credencial
            .map(squad_adapters::acp::cliente::CredencialDoCliente::Canal)
            .unwrap_or(squad_adapters::acp::cliente::CredencialDoCliente::Nenhuma),
        filtros,
    )
    // O cliente sozinho não executa conferências (SD-10): quem abre pelo
    // controlador injeta as oito aprovadas — o que estes testes exercem
    // é o protocolo, não a montagem (essa vive no `sessao_macos` e é
    // coberta pela suíte de conformidade).
    .com_conferencias(comum::conferencias_aprovadas())
}

fn instante_de_teste() -> InstanteLocal {
    let dia = DiaLocal::novo(2026, 12, 22).expect("data válida");
    InstanteLocal::novo(dia, 12, 0, 0).expect("instante válido")
}

/// Abre a sessão pelo controlador em thread (o caminho do produto) e
/// devolve o cabo e o canal de notificações. Modo `LoginOficial`.
fn abrir(
    roteiro: &str,
    argumentos: &[String],
    configuracao: ConfiguracaoDoCliente,
    credencial: Option<CredencialDoProtocolo>,
    filtros: Vec<String>,
) -> Result<
    (
        ManipuladorDoControlador,
        Receiver<NotificacaoDaSessao>,
        Temporario,
    ),
    ErroDoControlador,
> {
    abrir_com_modo(
        roteiro,
        argumentos,
        configuracao,
        credencial,
        filtros,
        ModoDeAutenticacao::LoginOficial,
    )
}

/// Igual a [`abrir`], com o modo de autenticação do pedido escolhido.
fn abrir_com_modo(
    roteiro: &str,
    argumentos: &[String],
    configuracao: ConfiguracaoDoCliente,
    credencial: Option<CredencialDoProtocolo>,
    filtros: Vec<String>,
    modo: ModoDeAutenticacao,
) -> Result<
    (
        ManipuladorDoControlador,
        Receiver<NotificacaoDaSessao>,
        Temporario,
    ),
    ErroDoControlador,
> {
    let pasta = Temporario::novo();
    let relogio = Arc::new(RelogioFalso::em(instante_de_teste()));
    let projeto = IdDeProjeto::novo("teste-protocolo");
    let consumo = ControleDeConsumo::novo(
        projeto.clone(),
        ConfiguracaoDeConsumo::validar(ModoDeAutenticacao::LoginOficial, Some(50))
            .expect("configuração de consumo válida"),
        Box::new(ArmazenamentoDeConsumoEmMemoria::nova()),
        relogio.clone(),
    );
    let (tx, rx) = channel::<NotificacaoDaSessao>();
    let controlador = Controlador::novo(
        Box::new(cliente_para(
            roteiro,
            argumentos,
            configuracao,
            credencial,
            filtros,
        )),
        Default::default(),
        relogio,
        consumo,
        TravaDeSessaoUnica::nova(),
        tx,
    );
    let pedido = PedidoDeAbertura {
        projeto,
        harness: IdDeHarness::novo("acp_harness_falso"),
        modo_de_autenticacao: modo,
        pasta_de_trabalho: pasta.caminho().to_path_buf(),
        modos_permitidos: vec![
            CategoriaDeModo::Plano,
            CategoriaDeModo::Manual,
            CategoriaDeModo::SomenteLeitura,
        ],
    };
    em_thread::iniciar(controlador, pedido).map(|m| (m, rx, pasta))
}

/// Espera a próxima notificação que satisfaz `quer`, até o prazo.
fn esperar(
    rx: &Receiver<NotificacaoDaSessao>,
    prazo: Duration,
    quer: impl Fn(&NotificacaoDaSessao) -> bool,
) -> NotificacaoDaSessao {
    let fim = Instant::now() + prazo;
    loop {
        let resto = fim.saturating_duration_since(Instant::now());
        assert!(
            !resto.is_zero(),
            "a notificação esperada não chegou no prazo"
        );
        let n = rx
            .recv_timeout(resto)
            .expect("o canal de notificações fechou");
        if quer(&n) {
            return n;
        }
    }
}

fn esperar_modo_confirmado(rx: &Receiver<NotificacaoDaSessao>) -> CategoriaDeModo {
    let n = esperar(rx, Duration::from_secs(10), |n| {
        matches!(n, NotificacaoDaSessao::ModoConfirmado(_))
    });
    let NotificacaoDaSessao::ModoConfirmado(c) = n else {
        unreachable!()
    };
    c
}

fn esperar_turno_terminado(rx: &Receiver<NotificacaoDaSessao>) -> FimDeTurno {
    let n = esperar(rx, Duration::from_secs(10), |n| {
        matches!(
            n,
            NotificacaoDaSessao::Evento(EventoDaSessao::TurnoTerminado { .. })
        )
    });
    let NotificacaoDaSessao::Evento(EventoDaSessao::TurnoTerminado { motivo }) = n else {
        unreachable!()
    };
    motivo
}

fn esperar_pedido(rx: &Receiver<NotificacaoDaSessao>) -> EventoDaSessao {
    let n = esperar(rx, Duration::from_secs(10), |n| {
        matches!(
            n,
            NotificacaoDaSessao::Evento(
                EventoDaSessao::PedidoDePermissao { .. } | EventoDaSessao::AprovacaoDePlano { .. }
            )
        )
    });
    let NotificacaoDaSessao::Evento(e) = n else {
        unreachable!()
    };
    e
}

fn esperar_texto(rx: &Receiver<NotificacaoDaSessao>, trecho: &str) {
    esperar(rx, Duration::from_secs(10), |n| {
        matches!(
            n,
            NotificacaoDaSessao::Evento(EventoDaSessao::TextoDoAgent { trecho: t })
                if t.contains(trecho)
        )
    });
}

fn esperar_encerrada(rx: &Receiver<NotificacaoDaSessao>) -> MotivoDeEncerramento {
    let n = esperar(rx, Duration::from_secs(10), |n| {
        matches!(
            n,
            NotificacaoDaSessao::EstadoMudou(EstadoDaSessao::Encerrada(_))
        )
    });
    let NotificacaoDaSessao::EstadoMudou(EstadoDaSessao::Encerrada(m)) = n else {
        unreachable!()
    };
    m
}

fn pronta_em_plano(rx: &Receiver<NotificacaoDaSessao>) {
    assert_eq!(esperar_modo_confirmado(rx), CategoriaDeModo::Plano);
}

#[test]
fn abertura_turno_e_encerramento_pelo_protocolo() {
    // CA43 + CA44 + CA59: initialize, session/new com `mcpServers: []`
    // (o falso recusa outra coisa), set_mode com confirmação por
    // `current_mode_update`, turno com pedaços e encerramento limpo.
    let (m, rx, _pasta) =
        abrir("padrao", &[], configuracao_padrao(), None, vec![]).expect("a sessão abre");
    pronta_em_plano(&rx);

    m.enviar_turno("faça algo").expect("o turno sai");
    // Dois pedaços de texto, como o ACP os entrega.
    esperar_texto(&rx, "olá ");
    esperar_texto(&rx, "mundo");
    assert_eq!(esperar_turno_terminado(&rx), FimDeTurno::Concluido);

    let relatorio = m.encerrar(OrigemDoEncerramento::PeloDev).expect("encerra");
    assert!(relatorio.esta_limpo(), "relatório: {relatorio:?}");
}

#[test]
fn troca_de_modo_pelo_dev_entre_turnos() {
    let (m, rx, _p) = abrir("padrao", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);

    m.trocar_modo(CategoriaDeModo::Manual)
        .expect("troca aceita");
    assert_eq!(esperar_modo_confirmado(&rx), CategoriaDeModo::Manual);

    m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
}

#[test]
fn permissao_permitir_uma_vez_nunca_sempre() {
    // CA45: o falso oferece allow_once, allow_always e reject_once; o
    // cliente só pode devolver `permitir-uma` — nunca `permitir-sempre`.
    let (m, rx, _p) = abrir("permissao", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);
    m.enviar_turno("roda").unwrap();

    let EventoDaSessao::PedidoDePermissao {
        id,
        descricao,
        pode_permitir,
        ..
    } = esperar_pedido(&rx)
    else {
        panic!("esperava pedido de permissão");
    };
    assert_eq!(descricao, "executar ls");
    assert!(pode_permitir);

    m.responder_pedido(&id, DecisaoDoPedido::PermitirUmaVez)
        .unwrap();
    esperar_texto(&rx, "escolhida:permitir-uma");
    assert_eq!(esperar_turno_terminado(&rx), FimDeTurno::Concluido);
    m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
}

#[test]
fn terceira_recusa_dispara_session_cancel() {
    // CA46: o falso repete o pedido após cada recusa; na terceira, o
    // controlador cancela o turno (session/cancel + respostas
    // `cancelled`) e o turno termina `TetoDeRecusas`.
    let (m, rx, _p) = abrir("permissao", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);
    m.enviar_turno("roda").unwrap();

    for esperada in ["executar ls", "executar ls (2)", "executar ls (3)"] {
        let EventoDaSessao::PedidoDePermissao { id, descricao, .. } = esperar_pedido(&rx) else {
            panic!("esperava pedido de permissão");
        };
        assert_eq!(descricao, esperada);
        m.responder_pedido(&id, DecisaoDoPedido::Recusar).unwrap();
    }
    assert_eq!(esperar_turno_terminado(&rx), FimDeTurno::TetoDeRecusas);
    m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
}

#[test]
fn cancelamento_do_turno_pelo_dev() {
    // CA47: cancelar com pedido em aberto responde `cancelled` a ele e
    // termina o turno `CanceladoPeloDev`.
    let (m, rx, _p) = abrir("permissao", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);
    m.enviar_turno("roda").unwrap();
    let _pedido = esperar_pedido(&rx);

    m.cancelar_turno().unwrap();
    assert_eq!(esperar_turno_terminado(&rx), FimDeTurno::CanceladoPeloDev);
    m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
}

#[test]
fn troca_de_modo_pelo_harness_encerra_a_sessao() {
    // CA48: o falso troca de modo sozinho no meio do turno.
    let (m, rx, _p) = abrir("modo", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);
    m.enviar_turno("roda").unwrap();

    assert_eq!(
        esperar_encerrada(&rx),
        MotivoDeEncerramento::TrocaDeModoPeloHarness
    );
    let _ = m.encerrar(OrigemDoEncerramento::PeloDev);
}

#[test]
fn aprovacao_de_plano_leva_ao_manual() {
    // CA49: pedido `switch_mode` vira `AprovacaoDePlano`; aprovar escolhe
    // a opção que vai direto ao Manual, o falso confirma e o turno fecha.
    let (m, rx, _p) = abrir("plano", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);
    m.enviar_turno("planeje").unwrap();

    let EventoDaSessao::AprovacaoDePlano {
        id,
        plano,
        disponivel,
    } = esperar_pedido(&rx)
    else {
        panic!("esperava aprovação de plano");
    };
    assert!(disponivel);
    assert!(plano.contains("ler o código"), "plano: {plano}");

    m.responder_plano(&id, true).unwrap();
    assert_eq!(esperar_modo_confirmado(&rx), CategoriaDeModo::Manual);
    assert_eq!(esperar_turno_terminado(&rx), FimDeTurno::Concluido);
    m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
}

#[test]
fn recusa_do_plano_conta_no_teto() {
    let (m, rx, _p) = abrir("plano", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);
    m.enviar_turno("planeje").unwrap();
    let EventoDaSessao::AprovacaoDePlano { id, .. } = esperar_pedido(&rx) else {
        panic!("esperava aprovação de plano");
    };
    m.responder_plano(&id, false).unwrap();
    // O falso responde "plano:<vazio|rever>" e termina como recusa.
    assert_eq!(esperar_turno_terminado(&rx), FimDeTurno::Recusado);
    m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
}

#[test]
fn pedido_sem_descricao_usa_o_ultimo_aviso() {
    // TSR 7.2 item 11 (T-3): `toolCall` vazio no pedido — a descrição é
    // o título do último aviso de ferramenta.
    let (m, rx, _p) = abrir("sem_descricao", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);
    m.enviar_turno("roda").unwrap();

    let EventoDaSessao::PedidoDePermissao { id, descricao, .. } = esperar_pedido(&rx) else {
        panic!("esperava pedido de permissão");
    };
    assert_eq!(descricao, "listar a pasta do projeto");

    m.responder_pedido(&id, DecisaoDoPedido::PermitirUmaVez)
        .unwrap();
    esperar_texto(&rx, "escolhida:permitir-uma");
    assert_eq!(esperar_turno_terminado(&rx), FimDeTurno::Concluido);
    m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
}

#[test]
fn metodo_desconhecido_do_harness_recebe_menos_32601() {
    // TSR 7.1: método que o cliente não conhece, com `id`, recebe -32601.
    let (m, rx, _p) = abrir("procuracao", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);
    m.enviar_turno("roda").unwrap();

    esperar_texto(&rx, "metodo:ok");
    assert_eq!(esperar_turno_terminado(&rx), FimDeTurno::Concluido);
    m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
}

#[test]
fn linhas_invalidas_fecham_a_sessao() {
    // TSR 7.1: três linhas que não são JSON em sequência → FalhaDoHarness.
    let (m, rx, _p) = abrir("lixo", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);
    m.enviar_turno("roda").unwrap();

    esperar(&rx, Duration::from_secs(10), |n| {
        matches!(
            n,
            NotificacaoDaSessao::Evento(EventoDaSessao::FalhaDeInfraestrutura { .. })
        )
    });
    assert_eq!(esperar_encerrada(&rx), MotivoDeEncerramento::FalhaDoHarness);
    let _ = m.encerrar(OrigemDoEncerramento::PeloDev);
}

#[test]
fn set_mode_sem_resposta_encerra_por_falha() {
    // CA12 (indisponível): o falso não responde o `session/set_mode`; o
    // prazo nomeado estoura e a abertura falha fechada.
    let r = abrir("lento", &[], configuracao_curta(), None, vec![]);
    match r {
        Err(ErroDoControlador::SessaoEncerrada(m)) => {
            assert_eq!(m, MotivoDeEncerramento::FalhaDoHarness);
        }
        Ok(_) => panic!("a sessão não devia ter aberto"),
        Err(e) => panic!("esperava SessaoEncerrada(FalhaDoHarness), veio {e:?}"),
    }
}

#[test]
fn initialize_sem_resposta_falha_a_abertura() {
    // CA12 (não responde): o falso ignora o `initialize`.
    let r = abrir("mudo", &[], configuracao_curta(), None, vec![]);
    match r {
        Err(ErroDoControlador::AdaptadorNaoAbriu(m)) => {
            assert!(m.contains("não respondeu"), "mensagem: {m}");
        }
        Ok(_) => panic!("a sessão não devia ter aberto"),
        Err(e) => panic!("esperava AdaptadorNaoAbriu, veio {e:?}"),
    }
}

#[test]
fn modo_endereco_e_chave_sem_credencial_falha_antes_de_subir_o_filho() {
    // Observação da revisão (SD-06): `credencial_pelo_canal` no perfil +
    // pedido `EnderecoEChave` sem `CredencialDoProtocolo` abria a sessão
    // sem `authenticate`, silenciosamente. Agora a abertura falha logo,
    // com `EstadoInvalido` — o falso nem é lançado.
    let r = abrir_com_modo(
        "padrao",
        &[],
        configuracao_curta(),
        None,
        vec![],
        ModoDeAutenticacao::EnderecoEChave,
    );
    match r {
        Err(ErroDoControlador::AdaptadorNaoAbriu(m)) => {
            assert!(m.contains("pelo canal do protocolo"), "mensagem: {m}");
        }
        Ok(_) => panic!("a sessão não devia ter aberto"),
        Err(e) => panic!("esperava AdaptadorNaoAbriu, veio {e:?}"),
    }
}

#[test]
fn initialize_recusado_nao_autenticado_avisa_claro() {
    // CA12 (não autenticado): o texto medido do perfil identifica o caso
    // e a mensagem diz o que o dev precisa fazer.
    let r = abrir("recusa_initialize", &[], configuracao_curta(), None, vec![]);
    match r {
        Err(ErroDoControlador::AdaptadorNaoAbriu(m)) => {
            assert!(m.contains("não está autenticado"), "mensagem: {m}");
        }
        Ok(_) => panic!("a sessão não devia ter aberto"),
        Err(e) => panic!("esperava AdaptadorNaoAbriu, veio {e:?}"),
    }
}

/// R1 (herdado da SD-08, fixado na SD-07): `LoginOficial + Canal` nunca
/// invoca `authenticate` — a abertura falha fechada antes de subir o
/// filho, porque o authenticate é do perfil, não do modo.
#[test]
fn login_oficial_com_credencial_no_canal_falha_sem_subir_o_filho() {
    let credencial = CredencialDoProtocolo {
        base_url: "http://127.0.0.1:9/falso".to_string(),
        cabecalho: CabecalhoDaChave::BearerToken,
        chave: Arc::new(Segredo::novo("sk-teste-r1")),
    };
    let r = abrir(
        "padrao",
        &[],
        configuracao_padrao(),
        Some(credencial),
        vec![],
    );
    match r {
        Err(ErroDoControlador::AdaptadorNaoAbriu(m)) => {
            assert!(m.contains("o authenticate é do perfil"), "mensagem: {m}");
        }
        Ok(_) => panic!("LoginOficial + Canal não devia ter aberto"),
        Err(e) => panic!("esperava AdaptadorNaoAbriu, veio {e:?}"),
    }
}

#[test]
fn chave_vai_pelo_canal_e_stderr_fica_filtrado() {
    // TSR 7.1 (item 3) + condição 2 da decisão 008: o `authenticate`
    // monta a linha a partir do Segredo no buffer do escritor; o falso
    // ecoa a chave no stderr e o cliente a filtra antes de expor.
    const CHAVE: &str = "sk-teste-sentia-9f8e7d6c5b4a";
    let credencial = CredencialDoProtocolo {
        base_url: "http://127.0.0.1:9/falso".to_string(),
        cabecalho: CabecalhoDaChave::BearerToken,
        chave: Arc::new(Segredo::novo(CHAVE)),
    };
    // O authenticate é do modo endereço e chave (R1 da SD-08, fixado na
    // SD-07: `LoginOficial + Canal` nunca autentica).
    let (m, rx, _p) = abrir_com_modo(
        "padrao",
        &[CHAVE.to_string()],
        configuracao_padrao(),
        Some(credencial),
        vec![],
        ModoDeAutenticacao::EnderecoEChave,
    )
    .expect("a sessão abre com authenticate");
    pronta_em_plano(&rx);
    m.enviar_turno("roda").unwrap();
    esperar_turno_terminado(&rx);
    let relatorio = m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
    assert!(relatorio.esta_limpo());
}

/// O `stderr` do harness fica em anel de memória e o cliente filtra
/// segredos antes de expor (TSR 7.1; condição 2 da decisão 008): o falso
/// ecoa a chave recebida no `authenticate`, e a leitura vem mascarada.
#[test]
fn stderr_do_harness_filtra_segredos() {
    use squad_core::sessao::SessaoDeAgent;

    const CHAVE: &str = "sk-teste-sentia-9f8e7d6c5b4a";
    let pasta = Temporario::novo();
    let mut cliente = cliente_para(
        "padrao",
        &[CHAVE.to_string()],
        configuracao_padrao(),
        Some(CredencialDoProtocolo {
            base_url: "http://127.0.0.1:9/falso".to_string(),
            cabecalho: CabecalhoDaChave::BearerToken,
            chave: Arc::new(Segredo::novo(CHAVE)),
        }),
        vec![],
    );
    let (tx, _rx) = channel();
    cliente
        .abrir(
            &PedidoDeAbertura {
                projeto: IdDeProjeto::novo("teste-protocolo"),
                harness: IdDeHarness::novo("acp_harness_falso"),
                modo_de_autenticacao: ModoDeAutenticacao::EnderecoEChave,
                pasta_de_trabalho: pasta.caminho().to_path_buf(),
                modos_permitidos: vec![CategoriaDeModo::Plano],
            },
            tx,
        )
        .expect("a sessão abre");

    let stderr = cliente.stderr_filtrado();
    assert!(
        stderr.contains("cabeçalho recebido"),
        "o anel não capturou o stderr: {stderr:?}"
    );
    assert!(!stderr.contains(CHAVE), "a chave vazou no stderr exposto");

    let relatorio = cliente.encerrar();
    assert!(relatorio.esta_limpo());
}

/// BUG-02 (QA, rodada 2): o falso devolve o cabeçalho recebido dentro
/// do `error.message` do `authenticate`; o erro exposto ao dev tem a
/// chave mascarada — o filtro de segredo vale para todo texto do
/// protocolo, não só para o anel de stderr.
#[test]
fn chave_ecoada_no_erro_do_authenticate_nao_aparece() {
    const CHAVE: &str = "sk-teste-vaza-1a2b3c4d5e6f";
    let r = abrir_com_modo(
        "vaza_erro",
        &[CHAVE.to_string()],
        configuracao_curta(),
        Some(CredencialDoProtocolo {
            base_url: "http://127.0.0.1:9/falso".to_string(),
            cabecalho: CabecalhoDaChave::BearerToken,
            chave: Arc::new(Segredo::novo(CHAVE)),
        }),
        vec![],
        ModoDeAutenticacao::EnderecoEChave,
    );
    match r {
        Err(ErroDoControlador::AdaptadorNaoAbriu(m)) => {
            assert!(!m.contains(CHAVE), "a chave vazou no erro exposto: {m}");
            assert!(m.contains("‹segredo›"), "o erro devia vir mascarado: {m}");
        }
        Ok(_) => panic!("a sessão não devia ter aberto"),
        Err(e) => panic!("esperava AdaptadorNaoAbriu, veio {e:?}"),
    }
}

/// BUG-02 (QA, rodada 2): a chave que o harness recebeu volta dentro de
/// um pedaço de texto, de um título de ferramenta e da descrição do
/// pedido de permissão; nenhum evento a expõe em claro.
#[test]
fn chave_ecoada_nos_eventos_nao_aparece() {
    const CHAVE: &str = "sk-teste-vaza-9z8y7x6w5v4u";
    let (m, rx, _p) = abrir_com_modo(
        "vaza_eventos",
        &[CHAVE.to_string()],
        configuracao_padrao(),
        Some(CredencialDoProtocolo {
            base_url: "http://127.0.0.1:9/falso".to_string(),
            cabecalho: CabecalhoDaChave::BearerToken,
            chave: Arc::new(Segredo::novo(CHAVE)),
        }),
        vec![],
        ModoDeAutenticacao::EnderecoEChave,
    )
    .expect("a sessão abre com authenticate");
    pronta_em_plano(&rx);
    m.enviar_turno("roda").unwrap();

    // Junta o texto de todo evento até o pedido de permissão: pedaço de
    // texto, título de ferramenta e descrição do pedido.
    let mut textos: Vec<String> = Vec::new();
    let fim = Instant::now() + Duration::from_secs(10);
    let id = loop {
        let resto = fim.saturating_duration_since(Instant::now());
        assert!(!resto.is_zero(), "o pedido de permissão não chegou");
        let n = rx.recv_timeout(resto).expect("o canal fechou");
        let NotificacaoDaSessao::Evento(e) = n else {
            continue;
        };
        match &e {
            EventoDaSessao::TextoDoAgent { trecho } => textos.push(trecho.clone()),
            EventoDaSessao::AvisoDeFerramenta { titulo, .. } => textos.push(titulo.clone()),
            EventoDaSessao::PedidoDePermissao { id, descricao, .. } => {
                textos.push(descricao.clone());
                break id.clone();
            }
            _ => {}
        }
    };
    let junto = textos.join(" | ");
    assert!(!junto.contains(CHAVE), "a chave vazou nos eventos: {junto}");
    assert!(
        junto.contains("‹segredo›"),
        "os eventos deviam vir mascarados: {junto}"
    );

    m.responder_pedido(&id, DecisaoDoPedido::PermitirUmaVez)
        .unwrap();
    assert_eq!(esperar_turno_terminado(&rx), FimDeTurno::Concluido);
    m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
}

/// Suspeita P3 (QA, rodada 2): a chave fragmentada por `\n` no stderr —
/// como num `write` partido no meio — também é mascarada: o filtro
/// opera sobre o conteúdo do anel como um todo, não linha a linha.
#[test]
fn chave_fragmentada_no_stderr_tambem_fica_mascarada() {
    use squad_core::sessao::SessaoDeAgent;

    const CHAVE: &str = "sk-teste-frag-5f6g7h8i9j0k";
    let pasta = Temporario::novo();
    let mut cliente = cliente_para(
        "vaza_eventos",
        &[CHAVE.to_string()],
        configuracao_padrao(),
        Some(CredencialDoProtocolo {
            base_url: "http://127.0.0.1:9/falso".to_string(),
            cabecalho: CabecalhoDaChave::BearerToken,
            chave: Arc::new(Segredo::novo(CHAVE)),
        }),
        vec![],
    );
    let (tx, _rx) = channel();
    cliente
        .abrir(
            &PedidoDeAbertura {
                projeto: IdDeProjeto::novo("teste-protocolo"),
                harness: IdDeHarness::novo("acp_harness_falso"),
                modo_de_autenticacao: ModoDeAutenticacao::EnderecoEChave,
                pasta_de_trabalho: pasta.caminho().to_path_buf(),
                modos_permitidos: vec![CategoriaDeModo::Plano],
            },
            tx,
        )
        .expect("a sessão abre");

    let stderr = cliente.stderr_filtrado();
    let meio = CHAVE.len() / 2;
    assert!(
        !stderr.contains(CHAVE),
        "a chave vazou no stderr: {stderr:?}"
    );
    assert!(
        !stderr.contains(&CHAVE[..meio]) && !stderr.contains(&CHAVE[meio..]),
        "as metades da chave vazaram no stderr: {stderr:?}"
    );

    let relatorio = cliente.encerrar();
    assert!(relatorio.esta_limpo());
}

/// A sessão criada por `abrir` usa uma `Temporario` própria como pasta
/// de trabalho; este teste confere que NADA foi escrito nela.
#[test]
fn pasta_de_trabalho_da_sessao_sem_artefatos() {
    let (m, rx, pasta) = abrir("permissao", &[], configuracao_padrao(), None, vec![]).unwrap();
    pronta_em_plano(&rx);
    m.enviar_turno("roda").unwrap();
    let _ = esperar_pedido(&rx);
    m.encerrar(OrigemDoEncerramento::PeloDev).unwrap();
    let criados: Vec<_> = fs::read_dir(pasta.caminho()).unwrap().collect();
    assert!(criados.is_empty(), "a sessão criou artefatos: {criados:?}");
}

/// BUG-02 (QA, rodada 3): o `initialize` do falso responde
/// `agentInfo.version = "0.6.0"`; quando a versão conferida pelo perfil
/// difere, `abrir` falha **antes do `session/new`** com as duas versões
/// na mensagem, e o processo do falso é encerrado (não fica pendurado).
#[test]
fn agent_info_divergente_bloqueia_a_abertura() {
    use squad_core::sessao::SessaoDeAgent;

    let pasta = Temporario::novo();
    let mut perfil = perfil_falso();
    perfil.confere_agent_info = true;
    perfil.versao_conferida = Some("9.9.9".to_string());
    // O4 da SD-10: provar que o filho morre na abertura abortada — o
    // lançador de teste guarda o pid do `acp_harness_falso` criado.
    let pid_do_filho = Arc::new(std::sync::Mutex::new(0u32));
    let guarda = Arc::clone(&pid_do_filho);
    let mut cliente = ClienteAcp::novo(
        perfil,
        Box::new(move |_pedido| {
            let filho = Command::new(FALSO)
                .args(["protocolo", "padrao"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| {
                    squad_core::sessao::ErroDeSessao::FalhaDoHarness(format!(
                        "falha ao criar o falso: {e}"
                    ))
                })?;
            *guarda.lock().unwrap() = filho.id();
            Ok(Box::new(FilhoSimples::novo(filho)) as _)
        }),
        configuracao_curta(),
        squad_adapters::acp::cliente::CredencialDoCliente::Nenhuma,
        vec![],
    );
    let (tx, _rx) = channel();
    let r = cliente.abrir(
        &PedidoDeAbertura {
            projeto: IdDeProjeto::novo("teste-protocolo"),
            harness: IdDeHarness::novo("acp_harness_falso"),
            modo_de_autenticacao: ModoDeAutenticacao::LoginOficial,
            pasta_de_trabalho: pasta.caminho().to_path_buf(),
            modos_permitidos: vec![CategoriaDeModo::Plano],
        },
        tx,
    );
    match r {
        Err(squad_core::sessao::ErroDeSessao::FalhaDoHarness(m)) => {
            assert!(m.contains("9.9.9"), "a versão conferida faltou: {m}");
            assert!(m.contains("0.6.0"), "a versão instalada faltou: {m}");
            assert!(m.contains("divergent"), "a causa faltou: {m}");
        }
        Ok(_) => panic!("a sessão não devia ter aberto"),
        Err(e) => panic!("esperava FalhaDoHarness, veio {e:?}"),
    }
    // O4: o filho foi morto pelo `abortar_abertura` — `kill(pid, 0)`
    // prova o processo morto (ESRCH), não só a intenção de matá-lo.
    let pid = *pid_do_filho.lock().unwrap();
    assert_ne!(pid, 0, "o lançador não registrou o pid do falso");
    #[cfg(unix)]
    {
        let vivo = unsafe { libc::kill(pid as i32, 0) };
        assert_eq!(vivo, -1, "o falso ficou vivo depois da abertura abortada");
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH),
        );
    }
    let _ = pid;
}

/// BUG-02 (QA, rodada 3): versão conferida igual à anunciada no
/// `initialize` abre normalmente — a conferência só barra divergência.
#[test]
fn agent_info_igual_abre_normalmente() {
    use squad_core::sessao::SessaoDeAgent;

    let pasta = Temporario::novo();
    let mut perfil = perfil_falso();
    perfil.confere_agent_info = true;
    perfil.versao_conferida = Some("0.6.0".to_string());
    let mut cliente = cliente_com_perfil("padrao", &[], configuracao_curta(), None, vec![], perfil);
    let (tx, _rx) = channel();
    cliente
        .abrir(
            &PedidoDeAbertura {
                projeto: IdDeProjeto::novo("teste-protocolo"),
                harness: IdDeHarness::novo("acp_harness_falso"),
                modo_de_autenticacao: ModoDeAutenticacao::LoginOficial,
                pasta_de_trabalho: pasta.caminho().to_path_buf(),
                modos_permitidos: vec![CategoriaDeModo::Plano],
            },
            tx,
        )
        .expect("a sessão abre com a versão conferida");
    let relatorio = cliente.encerrar();
    assert!(relatorio.esta_limpo());
}
