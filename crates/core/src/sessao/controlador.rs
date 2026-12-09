//! Controlador da sessão: a máquina de estados da spec 3.6 e as regras 3.1 a
//! 3.5.
//!
//! O controlador é o **único dono do estado** da sessão e não faz I/O. Ele é
//! movido por três coisas, todas chamadas pelo mesmo fio de execução:
//!
//! 1. comandos do dev (métodos públicos, com resposta imediata);
//! 2. eventos do adaptador ([`Controlador::processar_evento`]);
//! 3. o passar do tempo ([`Controlador::verificar_prazos`]).
//!
//! O que o dev precisa ver sai como [`NotificacaoDaSessao`] no `Sender` dado na
//! construção. O submódulo [`em_thread`] liga isso a uma thread própria com um
//! único canal de entrada (sem `select`).
//!
//! Regras que o controlador aplica:
//! - nove conferências como lista, na ordem da spec, falhando fechado;
//! - modo inicial Plano se permitido, senão Manual; o primeiro turno só sai com
//!   o modo confirmado (prazo de confirmação, senão `ModoNaoConfirmado`);
//! - troca de modo do dev só entre turnos, só para categoria da lista, com
//!   confirmação;
//! - troca de modo feita pelo harness encerra a sessão, salvo a transição da
//!   aprovação de plano, que fixa e confirma o Manual;
//! - teto de recusas por turno (3), contando as novas tentativas;
//! - inatividade do turno cancela o turno, sem encerrar a sessão;
//! - uma sessão por vez (trava compartilhada);
//! - limite diário de turnos (CA64) antes de cada turno;
//! - encerramento sempre com motivo, uma única vez.

pub mod em_thread;

#[cfg(test)]
mod testes;

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::Duration;

use crate::consumo::{ControleDeConsumo, ErroDeConsumo, EstadoDoConsumo, InstanteLocal, Relogio};
use crate::sessao::publicacao::reconhece_publicacao;
use crate::sessao::{
    CategoriaDeModo, Conferencia, DecisaoDoPedido, ErroDeSessao, EstadoDaSessao, EventoDaSessao,
    FimDeTurno, IdDePedido, MotivoDeEncerramento, OrigemDaFalha, PedidoDeAbertura,
    RelatorioDeEncerramento, ResultadoDeConferencia, SessaoDeAgent,
};

/// Teto de pedidos recusados por turno (condição 5 do parecer).
pub const TETO_DE_RECUSAS_POR_TURNO: u32 = 3;
/// Sem mensagem do harness por este tempo em `TurnoEmAndamento`, o turno é
/// cancelado (spec 11.12). Não conta `AguardandoDev`.
pub const INATIVIDADE_DO_TURNO: Duration = Duration::from_secs(15 * 60);
/// Prazo para o harness confirmar o modo pedido.
pub const PRAZO_DE_CONFIRMACAO_DO_MODO: Duration = Duration::from_secs(5);
/// Prazo para o harness terminar o turno depois de um cancelamento.
pub const PRAZO_DO_CANCELAMENTO: Duration = Duration::from_secs(10);

const DESCRICAO_PADRAO_DO_PEDIDO: &str = "O harness não descreveu este pedido.";
const MOTIVO_AUSENTE: &str = "A conferência falhou sem informar o motivo.";
const MOTIVO_NAO_EXECUTADA: &str = "O adaptador não executou esta conferência.";
const MOTIVO_SESSAO_UNICA: &str = "Já existe uma sessão sob demanda aberta no app.";

/// Valores ajustáveis do controlador. O padrão é o da spec e do TSR.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfiguracaoDoControlador {
    pub teto_de_recusas: u32,
    pub inatividade: Duration,
    pub prazo_de_confirmacao_do_modo: Duration,
    pub prazo_do_cancelamento: Duration,
}

impl Default for ConfiguracaoDoControlador {
    fn default() -> Self {
        Self {
            teto_de_recusas: TETO_DE_RECUSAS_POR_TURNO,
            inatividade: INATIVIDADE_DO_TURNO,
            prazo_de_confirmacao_do_modo: PRAZO_DE_CONFIRMACAO_DO_MODO,
            prazo_do_cancelamento: PRAZO_DO_CANCELAMENTO,
        }
    }
}

/// O que o controlador conta a quem está de olho na sessão (a janela).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificacaoDaSessao {
    /// A abertura foi barrada; cada conferência com seu resultado e motivo.
    ConferenciasReprovadas(Vec<ResultadoDeConferencia>),
    EstadoMudou(EstadoDaSessao),
    /// O modo da sessão foi confirmado pelo harness.
    ModoConfirmado(CategoriaDeModo),
    /// Evento repassado ao dev (texto, aviso de ferramenta, pedido, plano,
    /// fim de turno, tentativa de publicação, falha de infraestrutura).
    Evento(EventoDaSessao),
    /// O limite diário foi atingido. O turno em curso segue; o próximo é
    /// bloqueado até `retomada`.
    ConsumoEmPausa {
        retomada: InstanteLocal,
    },
    /// Relatório do encerramento (processos que sobraram, se houver).
    Relatorio(RelatorioDeEncerramento),
}

/// Como o dev encerra a sessão. Os demais motivos são do controlador.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrigemDoEncerramento {
    PeloDev,
    JanelaFechada,
    AppEncerrado,
}

impl From<OrigemDoEncerramento> for MotivoDeEncerramento {
    fn from(o: OrigemDoEncerramento) -> Self {
        match o {
            OrigemDoEncerramento::PeloDev => Self::PeloDev,
            OrigemDoEncerramento::JanelaFechada => Self::JanelaFechada,
            OrigemDoEncerramento::AppEncerrado => Self::AppEncerrado,
        }
    }
}

/// Erro de um comando ao controlador. Todo erro tem texto legível (CA1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDoControlador {
    /// Alguma conferência de abertura falhou; vêm as nove, na ordem.
    ConferenciasReprovadas(Vec<ResultadoDeConferencia>),
    /// Nem Plano nem Manual estão na lista de permitidos: não há modo inicial.
    SemModoInicialPermitido,
    /// O adaptador não conseguiu abrir a sessão.
    AdaptadorNaoAbriu(String),
    /// A ação não cabe no estado atual.
    EstadoInvalido {
        acao: &'static str,
        estado: EstadoDaSessao,
    },
    /// A sessão foi encerrada (antes ou por causa desta chamada).
    SessaoEncerrada(MotivoDeEncerramento),
    TextoVazio,
    /// O limite diário foi atingido; o projeto está em pausa.
    ConsumoEmPausa {
        retomada: InstanteLocal,
    },
    /// O consumo não pôde ser conferido; falha fecha.
    ConsumoIndisponivel(String),
    /// O modo anterior ainda não foi confirmado pelo harness.
    AguardandoConfirmacaoDoModo,
    /// A categoria não está na lista de permitidos deste harness e versão.
    CategoriaNaoPermitida(CategoriaDeModo),
    JaEstaNesseModo,
    /// A troca de modo só é possível entre turnos.
    TrocaDuranteTurno,
    PedidoDesconhecido(IdDePedido),
    /// O harness não ofereceu "permitir uma vez" para este pedido.
    PermissaoIndisponivel,
    /// O fio do controlador não existe mais.
    ControladorInativo,
    /// Não foi possível iniciar o fio do controlador.
    NaoFoiPossivelIniciar(String),
}

impl fmt::Display for ErroDoControlador {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConferenciasReprovadas(rs) => {
                f.write_str("A sessão não abriu. Conferências reprovadas:")?;
                for r in rs.iter().filter(|r| !r.ok) {
                    write!(
                        f,
                        " [{}: {}]",
                        r.conferencia.nome(),
                        r.motivo.as_deref().unwrap_or(MOTIVO_AUSENTE)
                    )?;
                }
                Ok(())
            }
            Self::SemModoInicialPermitido => f.write_str(
                "O harness não tem Plano nem Manual na lista de modos permitidos: não há modo inicial.",
            ),
            Self::AdaptadorNaoAbriu(m) => write!(f, "Não foi possível abrir a sessão: {m}"),
            Self::EstadoInvalido { acao, estado } => {
                write!(f, "Não é possível {acao} no estado {estado:?}.")
            }
            Self::SessaoEncerrada(m) => write!(f, "A sessão está encerrada: {m}."),
            Self::TextoVazio => f.write_str("A mensagem está vazia."),
            Self::ConsumoEmPausa { retomada } => write!(
                f,
                "Limite diário de turnos atingido. O projeto volta a aceitar mensagens em {retomada}."
            ),
            Self::ConsumoIndisponivel(m) => {
                write!(f, "Não foi possível conferir o consumo do dia: {m}")
            }
            Self::AguardandoConfirmacaoDoModo => {
                f.write_str("Aguardando o harness confirmar o modo da sessão.")
            }
            Self::CategoriaNaoPermitida(c) => {
                write!(f, "O modo {c} não está entre os permitidos para este harness.")
            }
            Self::JaEstaNesseModo => f.write_str("A sessão já está nesse modo."),
            Self::TrocaDuranteTurno => {
                f.write_str("A troca de modo só é possível entre turnos.")
            }
            Self::PedidoDesconhecido(id) => {
                write!(f, "Não há pedido pendente com o id {}.", id.como_str())
            }
            Self::PermissaoIndisponivel => {
                f.write_str("O harness não ofereceu permitir uma vez para este pedido.")
            }
            Self::ControladorInativo => f.write_str("O controlador da sessão não está ativo."),
            Self::NaoFoiPossivelIniciar(m) => {
                write!(f, "Não foi possível iniciar o controlador da sessão: {m}")
            }
        }
    }
}

impl std::error::Error for ErroDoControlador {}

/// Trava de sessão única (conferência 9): no máximo uma sessão aberta no app.
/// As cópias compartilham a trava.
#[derive(Debug, Clone, Default)]
pub struct TravaDeSessaoUnica {
    ocupada: Arc<AtomicBool>,
}

impl TravaDeSessaoUnica {
    pub fn nova() -> Self {
        Self::default()
    }

    /// Tenta ocupar a trava. `None` se já está ocupada.
    pub fn adquirir(&self) -> Option<GuardaDeSessaoUnica> {
        self.ocupada
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| GuardaDeSessaoUnica {
                ocupada: Arc::clone(&self.ocupada),
            })
    }

    pub fn esta_ocupada(&self) -> bool {
        self.ocupada.load(Ordering::Acquire)
    }
}

/// Posse da trava; libera ao sair de escopo.
#[derive(Debug)]
pub struct GuardaDeSessaoUnica {
    ocupada: Arc<AtomicBool>,
}

impl Drop for GuardaDeSessaoUnica {
    fn drop(&mut self) {
        self.ocupada.store(false, Ordering::Release);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OrigemDaConfirmacao {
    /// Modo inicial: o harness pode anunciar o modo dele antes de confirmar.
    Abertura,
    TrocaDoDev,
    AprovacaoDePlano,
}

#[derive(Debug, Clone, Copy)]
struct ConfirmacaoDeModo {
    alvo: CategoriaDeModo,
    origem: OrigemDaConfirmacao,
    prazo: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TipoDePendente {
    Permissao { pode_permitir: bool },
    Plano,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Pendente {
    id: IdDePedido,
    tipo: TipoDePendente,
}

#[derive(Debug, Clone, Copy)]
struct Cancelamento {
    fim: FimDeTurno,
    prazo: Duration,
}

#[derive(Debug)]
struct Turno {
    recusas: u32,
    pendentes: Vec<Pendente>,
    ultima_atividade: Duration,
    ultimo_aviso: Option<String>,
    cancelando: Option<Cancelamento>,
}

/// Controlador da sessão. Ver a documentação do módulo.
pub struct Controlador {
    sessao: Box<dyn SessaoDeAgent>,
    configuracao: ConfiguracaoDoControlador,
    relogio: Arc<dyn Relogio>,
    consumo: ControleDeConsumo,
    trava: TravaDeSessaoUnica,
    guarda: Option<GuardaDeSessaoUnica>,
    saida: Sender<NotificacaoDaSessao>,
    estado: EstadoDaSessao,
    abriu: bool,
    adaptador_aberto: bool,
    modos_permitidos: Vec<CategoriaDeModo>,
    modo_atual: Option<CategoriaDeModo>,
    confirmacao: Option<ConfirmacaoDeModo>,
    turno: Option<Turno>,
    relatorio: Option<RelatorioDeEncerramento>,
    publicacao_avisada: bool,
}

/// Junta o que o adaptador informou com a conferência da sessão única, na
/// ordem da spec. Conferência não informada ou sem motivo falha fechada.
fn consolidar_conferencias(
    do_adaptador: &[ResultadoDeConferencia],
    sessao_unica_ok: bool,
) -> Vec<ResultadoDeConferencia> {
    Conferencia::TODAS
        .iter()
        .map(|&c| {
            if c == Conferencia::SessaoUnica {
                return if sessao_unica_ok {
                    ResultadoDeConferencia::aprovada(c)
                } else {
                    ResultadoDeConferencia::reprovada(c, MOTIVO_SESSAO_UNICA)
                };
            }
            match do_adaptador.iter().find(|r| r.conferencia == c) {
                None => ResultadoDeConferencia::reprovada(c, MOTIVO_NAO_EXECUTADA),
                Some(r) if r.ok => ResultadoDeConferencia::aprovada(c),
                Some(r) => {
                    let motivo = r
                        .motivo
                        .as_deref()
                        .filter(|m| !m.trim().is_empty())
                        .unwrap_or(MOTIVO_AUSENTE);
                    ResultadoDeConferencia::reprovada(c, motivo)
                }
            }
        })
        .collect()
}

/// Plano se permitido, senão Manual (spec 2).
fn modo_inicial(permitidos: &[CategoriaDeModo]) -> Option<CategoriaDeModo> {
    [CategoriaDeModo::Plano, CategoriaDeModo::Manual]
        .into_iter()
        .find(|c| permitidos.contains(c))
}

impl Controlador {
    /// Monta o controlador. Nada acontece até [`Controlador::abrir`].
    pub fn novo(
        sessao: Box<dyn SessaoDeAgent>,
        configuracao: ConfiguracaoDoControlador,
        relogio: Arc<dyn Relogio>,
        consumo: ControleDeConsumo,
        trava: TravaDeSessaoUnica,
        saida: Sender<NotificacaoDaSessao>,
    ) -> Self {
        Self {
            sessao,
            configuracao,
            relogio,
            consumo,
            trava,
            guarda: None,
            saida,
            estado: EstadoDaSessao::Abrindo,
            abriu: false,
            adaptador_aberto: false,
            modos_permitidos: Vec::new(),
            modo_atual: None,
            confirmacao: None,
            turno: None,
            relatorio: None,
            publicacao_avisada: false,
        }
    }

    // --- Consulta -----------------------------------------------------------

    pub fn estado(&self) -> EstadoDaSessao {
        self.estado
    }

    /// Modo confirmado da sessão (`None` até a primeira confirmação).
    pub fn modo_atual(&self) -> Option<CategoriaDeModo> {
        self.modo_atual
    }

    /// Há um modo pedido que o harness ainda não confirmou?
    pub fn aguardando_confirmacao_de_modo(&self) -> bool {
        self.confirmacao.is_some()
    }

    pub fn encerrada(&self) -> bool {
        matches!(self.estado, EstadoDaSessao::Encerrada(_))
    }

    /// Consumo do dia local, com pausa e retomada se o limite foi atingido.
    pub fn estado_do_consumo(&self) -> Result<EstadoDoConsumo, ErroDeConsumo> {
        self.consumo.estado()
    }

    /// As nove conferências, na ordem da spec, sem abrir nada (comando
    /// `sessao_conferir`). A sessão única só reprova se outra sessão ocupa a
    /// trava.
    pub fn conferir(&self, pedido: &PedidoDeAbertura) -> Vec<ResultadoDeConferencia> {
        let livre = self.guarda.is_some() || !self.trava.esta_ocupada();
        consolidar_conferencias(&self.sessao.conferir(pedido), livre)
    }

    // --- Abertura -----------------------------------------------------------

    /// Abre a sessão: ocupa a trava, roda as nove conferências, abre o
    /// adaptador e pede o modo inicial. Devolve `Ok` com o modo **pedido**; a
    /// sessão só fica `Pronta` quando o harness confirma (evento
    /// `ModoInformado`) dentro do prazo. `canal` é entregue ao adaptador para
    /// os eventos; quem chama leva esses eventos a
    /// [`Controlador::processar_evento`].
    pub fn abrir(
        &mut self,
        pedido: &PedidoDeAbertura,
        canal: Sender<EventoDaSessao>,
    ) -> Result<(), ErroDoControlador> {
        if self.abriu {
            return Err(self.estado_invalido("abrir a sessão"));
        }
        self.abriu = true;
        self.notificar(NotificacaoDaSessao::EstadoMudou(EstadoDaSessao::Abrindo));

        self.guarda = self.trava.adquirir();
        let conferencias =
            consolidar_conferencias(&self.sessao.conferir(pedido), self.guarda.is_some());
        if conferencias.iter().any(|r| !r.ok) {
            self.notificar(NotificacaoDaSessao::ConferenciasReprovadas(
                conferencias.clone(),
            ));
            self.encerrar_com(MotivoDeEncerramento::FalhaAoAbrir);
            return Err(ErroDoControlador::ConferenciasReprovadas(conferencias));
        }

        let Some(alvo) = modo_inicial(&pedido.modos_permitidos) else {
            self.encerrar_com(MotivoDeEncerramento::FalhaAoAbrir);
            return Err(ErroDoControlador::SemModoInicialPermitido);
        };
        self.modos_permitidos = pedido.modos_permitidos.clone();

        self.adaptador_aberto = true;
        if let Err(e) = self.sessao.abrir(pedido, canal) {
            self.encerrar_com(MotivoDeEncerramento::FalhaAoAbrir);
            return Err(ErroDoControlador::AdaptadorNaoAbriu(e.to_string()));
        }

        // O app nunca aceita o modo inicial do próprio harness: fixa o dele e
        // só libera o primeiro turno depois da confirmação.
        if let Err(e) = self.sessao.fixar_modo(alvo) {
            let motivo = match e {
                ErroDeSessao::FalhaDoHarness(_) => MotivoDeEncerramento::FalhaDoHarness,
                _ => MotivoDeEncerramento::ModoNaoConfirmado,
            };
            self.encerrar_com(motivo);
            return Err(ErroDoControlador::SessaoEncerrada(motivo));
        }
        self.aguardar_confirmacao(alvo, OrigemDaConfirmacao::Abertura);
        Ok(())
    }

    // --- Comandos do dev ----------------------------------------------------

    /// Envia uma mensagem do dev. O texto vai ao harness como dado.
    pub fn enviar_turno(&mut self, texto: &str) -> Result<(), ErroDoControlador> {
        if self.estado != EstadoDaSessao::Pronta {
            return Err(self.estado_invalido("enviar uma mensagem"));
        }
        if self.confirmacao.is_some() {
            return Err(ErroDoControlador::AguardandoConfirmacaoDoModo);
        }
        if texto.trim().is_empty() {
            return Err(ErroDoControlador::TextoVazio);
        }
        // Conta antes de enviar: o limite é duro e, se o armazenamento falha,
        // o turno não sai.
        match self.consumo.registrar_turno() {
            Ok(estado) => {
                if let Some(pausa) = estado.pausa {
                    self.notificar(NotificacaoDaSessao::ConsumoEmPausa {
                        retomada: pausa.retomada,
                    });
                }
            }
            Err(ErroDeConsumo::LimiteAtingido { retomada }) => {
                self.notificar(NotificacaoDaSessao::ConsumoEmPausa { retomada });
                return Err(ErroDoControlador::ConsumoEmPausa { retomada });
            }
            Err(e) => return Err(ErroDoControlador::ConsumoIndisponivel(e.to_string())),
        }
        if let Err(e) = self.sessao.enviar_turno(texto) {
            return Err(self.falha_do_adaptador(&e));
        }
        self.turno = Some(Turno {
            recusas: 0,
            pendentes: Vec::new(),
            ultima_atividade: self.relogio.monotonico(),
            ultimo_aviso: None,
            cancelando: None,
        });
        self.mudar_estado(EstadoDaSessao::TurnoEmAndamento);
        Ok(())
    }

    /// Cancela o turno em andamento. A sessão só volta a `Pronta` quando o
    /// adaptador termina o turno; sem isso em [`PRAZO_DO_CANCELAMENTO`], a
    /// sessão encerra com `FalhaDoHarness`.
    pub fn cancelar_turno(&mut self) -> Result<(), ErroDoControlador> {
        if !matches!(
            self.estado,
            EstadoDaSessao::TurnoEmAndamento | EstadoDaSessao::AguardandoDev
        ) {
            return Err(self.estado_invalido("cancelar o turno"));
        }
        if self.turno.as_ref().is_some_and(|t| t.cancelando.is_some()) {
            return Ok(());
        }
        self.iniciar_cancelamento(FimDeTurno::CanceladoPeloDev)
    }

    /// Responde a um pedido de permissão: só "permitir uma vez" ou "recusar".
    pub fn responder_pedido(
        &mut self,
        id: &IdDePedido,
        decisao: DecisaoDoPedido,
    ) -> Result<(), ErroDoControlador> {
        if self.estado != EstadoDaSessao::AguardandoDev {
            return Err(self.estado_invalido("responder a um pedido"));
        }
        let pendente =
            self.achar_pendente(id, |t| matches!(t, TipoDePendente::Permissao { .. }))?;
        if decisao == DecisaoDoPedido::PermitirUmaVez
            && pendente.tipo
                == (TipoDePendente::Permissao {
                    pode_permitir: false,
                })
        {
            return Err(ErroDoControlador::PermissaoIndisponivel);
        }
        self.remover_pendente(id);
        if let Err(e) = self.sessao.responder_pedido(id, decisao) {
            return Err(self.falha_do_adaptador(&e));
        }
        if decisao == DecisaoDoPedido::Recusar {
            self.contar_recusa()?;
        }
        self.voltar_ao_turno_se_nada_pendente();
        Ok(())
    }

    /// Aprova ou recusa o plano. Aprovar escolhe a opção que leva direto ao
    /// Manual e passa a esperar o harness confirmá-lo; qualquer outra troca de
    /// modo nesse intervalo encerra a sessão. Recusar mantém o Plano e conta
    /// como pedido recusado.
    pub fn responder_plano(
        &mut self,
        id: &IdDePedido,
        aprovar: bool,
    ) -> Result<(), ErroDoControlador> {
        if self.estado != EstadoDaSessao::AguardandoDev {
            return Err(self.estado_invalido("responder à aprovação do plano"));
        }
        self.achar_pendente(id, |t| matches!(t, TipoDePendente::Plano))?;
        self.remover_pendente(id);
        if aprovar {
            self.aguardar_confirmacao(
                CategoriaDeModo::Manual,
                OrigemDaConfirmacao::AprovacaoDePlano,
            );
        }
        if let Err(e) = self.sessao.responder_plano(id, aprovar) {
            return Err(self.falha_do_adaptador(&e));
        }
        if !aprovar {
            self.contar_recusa()?;
        }
        self.voltar_ao_turno_se_nada_pendente();
        Ok(())
    }

    /// Troca de modo pelo dev: só entre turnos, só para categoria da lista, e
    /// o novo modo precisa ser confirmado antes do turno seguinte.
    pub fn trocar_modo(&mut self, categoria: CategoriaDeModo) -> Result<(), ErroDoControlador> {
        match self.estado {
            EstadoDaSessao::Pronta => {}
            EstadoDaSessao::TurnoEmAndamento | EstadoDaSessao::AguardandoDev => {
                return Err(ErroDoControlador::TrocaDuranteTurno);
            }
            _ => return Err(self.estado_invalido("trocar de modo")),
        }
        if self.confirmacao.is_some() {
            return Err(ErroDoControlador::AguardandoConfirmacaoDoModo);
        }
        if !self.modos_permitidos.contains(&categoria) {
            return Err(ErroDoControlador::CategoriaNaoPermitida(categoria));
        }
        if self.modo_atual == Some(categoria) {
            return Err(ErroDoControlador::JaEstaNesseModo);
        }
        if let Err(e) = self.sessao.fixar_modo(categoria) {
            let motivo = match e {
                ErroDeSessao::FalhaDoHarness(_) => MotivoDeEncerramento::FalhaDoHarness,
                _ => MotivoDeEncerramento::ModoNaoConfirmado,
            };
            self.encerrar_com(motivo);
            return Err(ErroDoControlador::SessaoEncerrada(motivo));
        }
        self.aguardar_confirmacao(categoria, OrigemDaConfirmacao::TrocaDoDev);
        Ok(())
    }

    /// Encerra a sessão por ação do dev, da janela ou do app. Idempotente:
    /// chamadas seguintes devolvem o relatório já produzido.
    pub fn encerrar(&mut self, origem: OrigemDoEncerramento) -> RelatorioDeEncerramento {
        self.encerrar_com(origem.into())
    }

    // --- Eventos do adaptador -----------------------------------------------

    /// Aplica um evento do adaptador ao estado. Eventos que chegam depois do
    /// encerramento são descartados.
    pub fn processar_evento(&mut self, evento: EventoDaSessao) {
        if self.encerrada() {
            return;
        }
        let agora = self.relogio.monotonico();
        if self.estado == EstadoDaSessao::TurnoEmAndamento
            && let Some(t) = self.turno.as_mut()
        {
            t.ultima_atividade = agora;
        }
        match evento {
            EventoDaSessao::ModoInformado { categoria, .. } => self.ao_modo_informado(categoria),
            EventoDaSessao::FalhaDeInfraestrutura { origem, detalhe } => {
                self.notificar(NotificacaoDaSessao::Evento(
                    EventoDaSessao::FalhaDeInfraestrutura { origem, detalhe },
                ));
                self.encerrar_com(match origem {
                    OrigemDaFalha::Harness => MotivoDeEncerramento::FalhaDoHarness,
                    OrigemDaFalha::IsolamentoDeRede => {
                        MotivoDeEncerramento::FalhaDoIsolamentoDeRede
                    }
                });
            }
            EventoDaSessao::TentativaDePublicacao => {
                if !self.publicacao_avisada {
                    self.publicacao_avisada = true;
                    self.notificar(NotificacaoDaSessao::Evento(
                        EventoDaSessao::TentativaDePublicacao,
                    ));
                }
            }
            EventoDaSessao::TurnoTerminado { motivo } => self.ao_turno_terminado(motivo),
            EventoDaSessao::TextoDoAgent { trecho } => {
                if !self.cancelando() {
                    self.notificar(NotificacaoDaSessao::Evento(EventoDaSessao::TextoDoAgent {
                        trecho,
                    }));
                }
            }
            EventoDaSessao::AvisoDeFerramenta {
                id,
                titulo,
                tipo,
                estado,
            } => {
                if let Some(t) = self.turno.as_mut() {
                    t.ultimo_aviso = Some(titulo.clone());
                }
                if !self.cancelando() {
                    self.notificar(NotificacaoDaSessao::Evento(
                        EventoDaSessao::AvisoDeFerramenta {
                            id,
                            titulo,
                            tipo,
                            estado,
                        },
                    ));
                }
            }
            EventoDaSessao::PedidoDePermissao {
                id,
                descricao,
                publicacao_reconhecida,
                pode_permitir,
            } => self.ao_pedido_de_permissao(id, descricao, publicacao_reconhecida, pode_permitir),
            EventoDaSessao::AprovacaoDePlano {
                id,
                plano,
                disponivel,
            } => self.ao_pedido_de_plano(id, plano, disponivel),
        }
    }

    // --- Tempo --------------------------------------------------------------

    /// Aplica os prazos vencidos: confirmação de modo, cancelamento e
    /// inatividade. Chamar quando o tempo passa (a thread faz isso a cada
    /// volta).
    pub fn verificar_prazos(&mut self) {
        if self.encerrada() {
            return;
        }
        let agora = self.relogio.monotonico();
        if let Some(c) = self.confirmacao
            && agora >= c.prazo
        {
            self.encerrar_com(MotivoDeEncerramento::ModoNaoConfirmado);
            return;
        }
        let Some((cancelando, ultima_atividade)) = self
            .turno
            .as_ref()
            .map(|t| (t.cancelando, t.ultima_atividade))
        else {
            return;
        };
        match cancelando {
            Some(c) if agora >= c.prazo => {
                self.encerrar_com(MotivoDeEncerramento::FalhaDoHarness);
            }
            Some(_) => {}
            None => {
                if self.estado == EstadoDaSessao::TurnoEmAndamento
                    && agora.saturating_sub(ultima_atividade) >= self.configuracao.inatividade
                {
                    // Se o adaptador falhar, `iniciar_cancelamento` já encerra
                    // a sessão com o motivo certo.
                    let _ = self.iniciar_cancelamento(FimDeTurno::Inatividade);
                }
            }
        }
    }

    /// Quanto falta para o próximo prazo, para a espera da thread.
    pub fn proximo_prazo(&self) -> Option<Duration> {
        if self.encerrada() {
            return None;
        }
        let agora = self.relogio.monotonico();
        let mut proximo: Option<Duration> = None;
        let mut considerar = |instante: Duration| {
            let falta = instante.saturating_sub(agora);
            proximo = Some(proximo.map_or(falta, |p| p.min(falta)));
        };
        if let Some(c) = self.confirmacao {
            considerar(c.prazo);
        }
        if let Some(t) = &self.turno {
            match t.cancelando {
                Some(c) => considerar(c.prazo),
                None if self.estado == EstadoDaSessao::TurnoEmAndamento => {
                    considerar(t.ultima_atividade + self.configuracao.inatividade);
                }
                None => {}
            }
        }
        proximo
    }

    // --- Internos -----------------------------------------------------------

    fn notificar(&self, n: NotificacaoDaSessao) {
        // Janela fechada: ninguém para ouvir, e a sessão não depende disso.
        let _ = self.saida.send(n);
    }

    fn mudar_estado(&mut self, novo: EstadoDaSessao) {
        if self.estado != novo {
            self.estado = novo;
            self.notificar(NotificacaoDaSessao::EstadoMudou(novo));
        }
    }

    fn estado_invalido(&self, acao: &'static str) -> ErroDoControlador {
        match self.estado {
            EstadoDaSessao::Encerrada(m) => ErroDoControlador::SessaoEncerrada(m),
            estado => ErroDoControlador::EstadoInvalido { acao, estado },
        }
    }

    fn cancelando(&self) -> bool {
        self.turno.as_ref().is_some_and(|t| t.cancelando.is_some())
    }

    fn aguardar_confirmacao(&mut self, alvo: CategoriaDeModo, origem: OrigemDaConfirmacao) {
        self.confirmacao = Some(ConfirmacaoDeModo {
            alvo,
            origem,
            prazo: self.relogio.monotonico() + self.configuracao.prazo_de_confirmacao_do_modo,
        });
    }

    /// Erro do adaptador durante um comando: a sessão não é confiável, encerra.
    fn falha_do_adaptador(&mut self, _erro: &ErroDeSessao) -> ErroDoControlador {
        self.encerrar_com(MotivoDeEncerramento::FalhaDoHarness);
        ErroDoControlador::SessaoEncerrada(MotivoDeEncerramento::FalhaDoHarness)
    }

    fn encerrar_com(&mut self, motivo: MotivoDeEncerramento) -> RelatorioDeEncerramento {
        if let Some(r) = &self.relatorio {
            return r.clone();
        }
        let relatorio = if self.adaptador_aberto {
            self.sessao.encerrar()
        } else {
            RelatorioDeEncerramento::default()
        };
        self.relatorio = Some(relatorio.clone());
        self.estado = EstadoDaSessao::Encerrada(motivo);
        self.turno = None;
        self.confirmacao = None;
        // Libera a sessão única só depois de o adaptador ter encerrado.
        self.guarda = None;
        self.notificar(NotificacaoDaSessao::EstadoMudou(self.estado));
        self.notificar(NotificacaoDaSessao::Relatorio(relatorio.clone()));
        relatorio
    }

    fn achar_pendente(
        &self,
        id: &IdDePedido,
        tipo_aceito: impl Fn(&TipoDePendente) -> bool,
    ) -> Result<Pendente, ErroDoControlador> {
        self.turno
            .as_ref()
            .and_then(|t| t.pendentes.iter().find(|p| &p.id == id))
            .filter(|p| tipo_aceito(&p.tipo))
            .cloned()
            .ok_or_else(|| ErroDoControlador::PedidoDesconhecido(id.clone()))
    }

    fn remover_pendente(&mut self, id: &IdDePedido) {
        if let Some(t) = self.turno.as_mut() {
            t.pendentes.retain(|p| &p.id != id);
        }
    }

    fn voltar_ao_turno_se_nada_pendente(&mut self) {
        let agora = self.relogio.monotonico();
        let vazio = match self.turno.as_mut() {
            Some(t) if t.pendentes.is_empty() => {
                // Voltar de `AguardandoDev` reinicia a contagem de inatividade.
                t.ultima_atividade = agora;
                true
            }
            _ => false,
        };
        if vazio && self.estado == EstadoDaSessao::AguardandoDev {
            self.mudar_estado(EstadoDaSessao::TurnoEmAndamento);
        }
    }

    /// Conta uma recusa no turno; no teto, cancela o turno.
    fn contar_recusa(&mut self) -> Result<(), ErroDoControlador> {
        let teto = self.configuracao.teto_de_recusas;
        let atingiu = match self.turno.as_mut() {
            Some(t) => {
                t.recusas += 1;
                t.recusas >= teto && t.cancelando.is_none()
            }
            None => false,
        };
        if atingiu {
            self.iniciar_cancelamento(FimDeTurno::TetoDeRecusas)?;
        }
        Ok(())
    }

    fn iniciar_cancelamento(&mut self, fim: FimDeTurno) -> Result<(), ErroDoControlador> {
        if let Err(e) = self.sessao.cancelar_turno() {
            return Err(self.falha_do_adaptador(&e));
        }
        let prazo = self.relogio.monotonico() + self.configuracao.prazo_do_cancelamento;
        if let Some(t) = self.turno.as_mut() {
            t.cancelando = Some(Cancelamento { fim, prazo });
            t.pendentes.clear();
        }
        // Durante o cancelamento o turno segue "em andamento" até o adaptador
        // confirmar o fim.
        self.mudar_estado(EstadoDaSessao::TurnoEmAndamento);
        Ok(())
    }

    /// Recusa sem contar e sem mostrar ao dev: pedido fora de hora (sem turno
    /// ou durante cancelamento). Rede de proteção, nunca autoriza.
    fn recusar_pedido_fora_de_hora(&mut self, id: &IdDePedido) {
        // Se falhar, o adaptador também avisa por `FalhaDeInfraestrutura`.
        let _ = self.sessao.responder_pedido(id, DecisaoDoPedido::Recusar);
    }

    fn ao_pedido_de_permissao(
        &mut self,
        id: IdDePedido,
        descricao: String,
        publicacao_reconhecida: bool,
        pode_permitir: bool,
    ) {
        if self.turno.is_none() || self.cancelando() {
            self.recusar_pedido_fora_de_hora(&id);
            return;
        }
        // Todo pedido chega ao dev com descrição legível (CA45): sem texto do
        // harness, vale o título do último aviso de ferramenta.
        let descricao = if descricao.trim().is_empty() {
            self.turno
                .as_ref()
                .and_then(|t| t.ultimo_aviso.clone())
                .filter(|a| !a.trim().is_empty())
                .unwrap_or_else(|| DESCRICAO_PADRAO_DO_PEDIDO.to_string())
        } else {
            descricao
        };
        let publicacao_reconhecida = publicacao_reconhecida || reconhece_publicacao(&descricao);
        if let Some(t) = self.turno.as_mut() {
            t.pendentes.push(Pendente {
                id: id.clone(),
                tipo: TipoDePendente::Permissao { pode_permitir },
            });
        }
        self.mudar_estado(EstadoDaSessao::AguardandoDev);
        self.notificar(NotificacaoDaSessao::Evento(
            EventoDaSessao::PedidoDePermissao {
                id,
                descricao,
                publicacao_reconhecida,
                pode_permitir,
            },
        ));
    }

    fn ao_pedido_de_plano(&mut self, id: IdDePedido, plano: String, disponivel: bool) {
        if self.turno.is_none() || self.cancelando() {
            // Pedido fora de hora: recusa sem contar.
            let _ = self.sessao.responder_plano(&id, false);
            return;
        }
        // Aprovar leva ao Manual (T-9): sem Manual na lista, ou fora do Plano,
        // não há aprovação possível.
        let disponivel = disponivel
            && self.modo_atual == Some(CategoriaDeModo::Plano)
            && self.modos_permitidos.contains(&CategoriaDeModo::Manual);
        self.notificar(NotificacaoDaSessao::Evento(
            EventoDaSessao::AprovacaoDePlano {
                id: id.clone(),
                plano,
                disponivel,
            },
        ));
        if disponivel {
            if let Some(t) = self.turno.as_mut() {
                t.pendentes.push(Pendente {
                    id,
                    tipo: TipoDePendente::Plano,
                });
            }
            self.mudar_estado(EstadoDaSessao::AguardandoDev);
        } else {
            // Aprovação indisponível: recusa automática, que conta no teto
            // (T-10).
            if let Err(e) = self.sessao.responder_plano(&id, false) {
                self.falha_do_adaptador(&e);
                return;
            }
            let _ = self.contar_recusa();
        }
    }

    fn ao_modo_informado(&mut self, categoria: Option<CategoriaDeModo>) {
        if let Some(c) = self.confirmacao
            && categoria == Some(c.alvo)
        {
            self.confirmacao = None;
            self.modo_atual = Some(c.alvo);
            self.notificar(NotificacaoDaSessao::ModoConfirmado(c.alvo));
            if c.origem != OrigemDaConfirmacao::AprovacaoDePlano {
                self.mudar_estado(EstadoDaSessao::Pronta);
            }
            return;
        }
        // O harness anuncia o modo inicial dele antes da confirmação: não é
        // troca, só informação.
        if self
            .confirmacao
            .is_some_and(|c| c.origem == OrigemDaConfirmacao::Abertura)
        {
            return;
        }
        // Repetir o modo em que já está não é troca.
        if categoria.is_some() && categoria == self.modo_atual {
            return;
        }
        // Qualquer outra troca, da lista ou fora dela, que o app não pediu.
        self.encerrar_com(MotivoDeEncerramento::TrocaDeModoPeloHarness);
    }

    fn ao_turno_terminado(&mut self, motivo: FimDeTurno) {
        let Some(turno) = self.turno.take() else {
            return;
        };
        let fim = turno.cancelando.map_or(motivo, |c| c.fim);
        self.mudar_estado(EstadoDaSessao::Pronta);
        self.notificar(NotificacaoDaSessao::Evento(
            EventoDaSessao::TurnoTerminado { motivo: fim },
        ));
    }
}
