//! O controlador numa thread própria, com um único canal de entrada.
//!
//! O dev (comandos), o adaptador (eventos) e o tempo (tique) escrevem no mesmo
//! canal [`Entrada`]; a thread lê com `recv_timeout`, o que dispensa `select` e
//! mantém o controlador como único dono do estado (TSR 6.4). Sem runtime
//! assíncrono: só `std::thread` e `std::sync::mpsc`.
//!
//! O adaptador recebe um `Sender<EventoDaSessao>` (a assinatura da porta). Uma
//! thread encaminhadora, enxuta, leva cada evento ao canal de entrada na mesma
//! ordem; ela termina sozinha quando o adaptador é descartado.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::{Controlador, ErroDoControlador, OrigemDoEncerramento};
use crate::consumo::ErroDeConsumo;
use crate::consumo::EstadoDoConsumo;
use crate::sessao::{
    CategoriaDeModo, DecisaoDoPedido, EventoDaSessao, IdDePedido, PedidoDeAbertura,
    RelatorioDeEncerramento,
};

/// Teto da espera por mensagem: a thread reavalia os prazos pelo menos assim.
const ESPERA_MAXIMA: Duration = Duration::from_secs(1);

type Resposta<T> = Sender<T>;

enum Comando {
    EnviarTurno(String, Resposta<Result<(), ErroDoControlador>>),
    CancelarTurno(Resposta<Result<(), ErroDoControlador>>),
    ResponderPedido(
        IdDePedido,
        DecisaoDoPedido,
        Resposta<Result<(), ErroDoControlador>>,
    ),
    ResponderPlano(IdDePedido, bool, Resposta<Result<(), ErroDoControlador>>),
    TrocarModo(CategoriaDeModo, Resposta<Result<(), ErroDoControlador>>),
    EstadoDoConsumo(Resposta<Result<EstadoDoConsumo, ErroDeConsumo>>),
    Encerrar(OrigemDoEncerramento, Resposta<RelatorioDeEncerramento>),
}

enum Entrada {
    Comando(Comando),
    Evento(EventoDaSessao),
    /// Acorda a thread para reavaliar os prazos.
    Tique,
}

/// Cabo do controlador que roda na thread. Cada método envia um comando e
/// espera a resposta.
pub struct ManipuladorDoControlador {
    entrada: Sender<Entrada>,
    fio: Option<JoinHandle<()>>,
    encerrado: bool,
}

/// Abre a sessão e deixa o controlador rodando numa thread própria.
///
/// A conferência e a abertura acontecem na thread; o resultado volta aqui. Em
/// erro (conferência reprovada, adaptador que não abre), a thread já terminou.
pub fn iniciar(
    mut controlador: Controlador,
    pedido: PedidoDeAbertura,
) -> Result<ManipuladorDoControlador, ErroDoControlador> {
    let (tx_entrada, rx_entrada) = channel::<Entrada>();
    let (tx_eventos, rx_eventos) = channel::<EventoDaSessao>();
    let (tx_abertura, rx_abertura) = channel::<Result<(), ErroDoControlador>>();

    let tx_encaminhador = tx_entrada.clone();
    thread::Builder::new()
        .name("squad-sessao-eventos".to_string())
        .spawn(move || {
            for evento in rx_eventos {
                if tx_encaminhador.send(Entrada::Evento(evento)).is_err() {
                    break;
                }
            }
        })
        .map_err(|e| ErroDoControlador::NaoFoiPossivelIniciar(e.to_string()))?;

    let fio = thread::Builder::new()
        .name("squad-sessao-controlador".to_string())
        .spawn(move || {
            let aberta = controlador.abrir(&pedido, tx_eventos);
            let ok = aberta.is_ok();
            // Quem iniciou pode ter desistido de esperar; sem problema.
            let _ = tx_abertura.send(aberta);
            if ok {
                laco(controlador, &rx_entrada);
            }
        })
        .map_err(|e| ErroDoControlador::NaoFoiPossivelIniciar(e.to_string()))?;

    match rx_abertura.recv() {
        Ok(Ok(())) => Ok(ManipuladorDoControlador {
            entrada: tx_entrada,
            fio: Some(fio),
            encerrado: false,
        }),
        Ok(Err(e)) => {
            let _ = fio.join();
            Err(e)
        }
        Err(_) => Err(ErroDoControlador::ControladorInativo),
    }
}

fn laco(mut c: Controlador, entrada: &Receiver<Entrada>) {
    while !c.encerrada() {
        let espera = c
            .proximo_prazo()
            .map_or(ESPERA_MAXIMA, |d| d.min(ESPERA_MAXIMA));
        match entrada.recv_timeout(espera) {
            Ok(Entrada::Comando(comando)) => executar(&mut c, comando),
            Ok(Entrada::Evento(evento)) => c.processar_evento(evento),
            Ok(Entrada::Tique) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                c.encerrar(OrigemDoEncerramento::AppEncerrado);
            }
        }
        c.verificar_prazos();
    }
}

fn executar(c: &mut Controlador, comando: Comando) {
    // Quem perguntou pode ter ido embora: a resposta perdida não muda nada.
    match comando {
        Comando::EnviarTurno(texto, r) => {
            let _ = r.send(c.enviar_turno(&texto));
        }
        Comando::CancelarTurno(r) => {
            let _ = r.send(c.cancelar_turno());
        }
        Comando::ResponderPedido(id, decisao, r) => {
            let _ = r.send(c.responder_pedido(&id, decisao));
        }
        Comando::ResponderPlano(id, aprovar, r) => {
            let _ = r.send(c.responder_plano(&id, aprovar));
        }
        Comando::TrocarModo(categoria, r) => {
            let _ = r.send(c.trocar_modo(categoria));
        }
        Comando::EstadoDoConsumo(r) => {
            let _ = r.send(c.estado_do_consumo());
        }
        Comando::Encerrar(origem, r) => {
            let _ = r.send(c.encerrar(origem));
        }
    }
}

impl ManipuladorDoControlador {
    fn chamar<T>(
        &self,
        montar: impl FnOnce(Resposta<T>) -> Comando,
    ) -> Result<T, ErroDoControlador> {
        let (tx, rx) = channel();
        self.entrada
            .send(Entrada::Comando(montar(tx)))
            .map_err(|_| ErroDoControlador::ControladorInativo)?;
        rx.recv().map_err(|_| ErroDoControlador::ControladorInativo)
    }

    pub fn enviar_turno(&self, texto: &str) -> Result<(), ErroDoControlador> {
        self.chamar(|r| Comando::EnviarTurno(texto.to_string(), r))?
    }

    pub fn cancelar_turno(&self) -> Result<(), ErroDoControlador> {
        self.chamar(Comando::CancelarTurno)?
    }

    pub fn responder_pedido(
        &self,
        id: &IdDePedido,
        decisao: DecisaoDoPedido,
    ) -> Result<(), ErroDoControlador> {
        self.chamar(|r| Comando::ResponderPedido(id.clone(), decisao, r))?
    }

    pub fn responder_plano(&self, id: &IdDePedido, aprovar: bool) -> Result<(), ErroDoControlador> {
        self.chamar(|r| Comando::ResponderPlano(id.clone(), aprovar, r))?
    }

    pub fn trocar_modo(&self, categoria: CategoriaDeModo) -> Result<(), ErroDoControlador> {
        self.chamar(|r| Comando::TrocarModo(categoria, r))?
    }

    pub fn estado_do_consumo(&self) -> Result<EstadoDoConsumo, ErroDoControlador> {
        self.chamar(Comando::EstadoDoConsumo)?
            .map_err(|e| ErroDoControlador::ConsumoIndisponivel(e.to_string()))
    }

    /// Acorda a thread para reavaliar os prazos agora (útil quando o relógio
    /// injetado anda por fora da thread).
    pub fn tique(&self) {
        let _ = self.entrada.send(Entrada::Tique);
    }

    /// Encerra a sessão, espera a thread terminar e devolve o relatório.
    pub fn encerrar(
        mut self,
        origem: OrigemDoEncerramento,
    ) -> Result<RelatorioDeEncerramento, ErroDoControlador> {
        let relatorio = self.chamar(|r| Comando::Encerrar(origem, r));
        self.encerrado = true;
        if let Some(fio) = self.fio.take() {
            let _ = fio.join();
        }
        relatorio
    }
}

impl Drop for ManipuladorDoControlador {
    /// Largar o cabo sem encerrar encerra a sessão (`AppEncerrado`), para não
    /// deixar processo de harness para trás.
    fn drop(&mut self) {
        if !self.encerrado {
            let (tx, _rx) = channel();
            let _ = self.entrada.send(Entrada::Comando(Comando::Encerrar(
                OrigemDoEncerramento::AppEncerrado,
                tx,
            )));
        }
    }
}

#[cfg(test)]
mod testes {
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use super::*;
    use crate::catalogo::IdDeHarness;
    use crate::consumo::{ConfiguracaoDeConsumo, ControleDeConsumo, DiaLocal, InstanteLocal};
    use crate::falsos::{
        ArmazenamentoDeConsumoEmMemoria, ChamadaFalsa, RelogioFalso, SessaoDeAgentFalsa,
    };
    use crate::projeto::{IdDeProjeto, ModoDeAutenticacao};
    use crate::sessao::controlador::{
        ConfiguracaoDoControlador, INATIVIDADE_DO_TURNO, NotificacaoDaSessao, TravaDeSessaoUnica,
    };
    use crate::sessao::{
        Conferencia, EstadoDaSessao, FimDeTurno, MotivoDeEncerramento, OrigemDaFalha,
    };

    const ESPERA: Duration = Duration::from_secs(5);

    struct Cenario {
        falso: SessaoDeAgentFalsa,
        relogio: RelogioFalso,
        trava: TravaDeSessaoUnica,
        notificacoes: Receiver<NotificacaoDaSessao>,
        controlador: Controlador,
    }

    fn cenario(falso: SessaoDeAgentFalsa) -> Cenario {
        let dia = DiaLocal::novo(2026, 12, 9).expect("dia");
        let relogio = RelogioFalso::em(InstanteLocal::novo(dia, 10, 0, 0).expect("instante"));
        let trava = TravaDeSessaoUnica::nova();
        let (tx, notificacoes) = channel();
        let consumo = ControleDeConsumo::novo(
            IdDeProjeto::novo("projeto-teste"),
            ConfiguracaoDeConsumo::validar(ModoDeAutenticacao::LoginOficial, Some(100))
                .expect("limite"),
            Box::new(ArmazenamentoDeConsumoEmMemoria::nova()),
            Arc::new(relogio.clone()),
        );
        let controlador = Controlador::novo(
            Box::new(falso.clone()),
            ConfiguracaoDoControlador::default(),
            Arc::new(relogio.clone()),
            consumo,
            trava.clone(),
            tx,
        );
        Cenario {
            falso,
            relogio,
            trava,
            notificacoes,
            controlador,
        }
    }

    fn pedido() -> PedidoDeAbertura {
        PedidoDeAbertura {
            projeto: IdDeProjeto::novo("projeto-teste"),
            harness: IdDeHarness::novo("harness-falso"),
            modo_de_autenticacao: ModoDeAutenticacao::LoginOficial,
            pasta_de_trabalho: PathBuf::from("pasta-sintetica"),
            modos_permitidos: vec![CategoriaDeModo::Plano, CategoriaDeModo::Manual],
        }
    }

    /// Espera (com limite) por uma notificação que satisfaça o predicado.
    fn esperar(rx: &Receiver<NotificacaoDaSessao>, quando: impl Fn(&NotificacaoDaSessao) -> bool) {
        let limite = Instant::now() + ESPERA;
        loop {
            let restante = limite.saturating_duration_since(Instant::now());
            match rx.recv_timeout(restante) {
                Ok(n) if quando(&n) => return,
                Ok(_) => {}
                Err(_) => panic!("a notificação esperada não chegou"),
            }
        }
    }

    fn esperar_ate(mut condicao: impl FnMut() -> bool) {
        let limite = Instant::now() + ESPERA;
        while !condicao() {
            assert!(Instant::now() < limite, "a condição não se cumpriu a tempo");
            thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn conversa_completa_pela_thread() {
        let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![
            EventoDaSessao::TextoDoAgent {
                trecho: "olá".to_string(),
            },
            EventoDaSessao::TurnoTerminado {
                motivo: FimDeTurno::Concluido,
            },
        ]);
        let c = cenario(falso.clone());
        let manipulador = iniciar(c.controlador, pedido()).expect("abre");

        // O modo inicial é confirmado pelo encaminhador de eventos.
        esperar(&c.notificacoes, |n| {
            *n == NotificacaoDaSessao::ModoConfirmado(CategoriaDeModo::Plano)
        });
        manipulador.enviar_turno("oi").expect("turno");
        esperar(&c.notificacoes, |n| {
            *n == NotificacaoDaSessao::Evento(EventoDaSessao::TurnoTerminado {
                motivo: FimDeTurno::Concluido,
            })
        });
        assert_eq!(
            manipulador
                .estado_do_consumo()
                .expect("consumo")
                .turnos_hoje,
            1
        );

        manipulador
            .trocar_modo(CategoriaDeModo::Manual)
            .expect("troca");
        esperar(&c.notificacoes, |n| {
            *n == NotificacaoDaSessao::ModoConfirmado(CategoriaDeModo::Manual)
        });
        assert_eq!(
            manipulador.trocar_modo(CategoriaDeModo::Manual),
            Err(ErroDoControlador::JaEstaNesseModo)
        );

        let relatorio = manipulador
            .encerrar(OrigemDoEncerramento::PeloDev)
            .expect("encerra");
        assert!(relatorio.esta_limpo());
        assert_eq!(falso.encerramentos(), 1);
        assert!(!c.trava.esta_ocupada());
        esperar(&c.notificacoes, |n| {
            *n == NotificacaoDaSessao::EstadoMudou(EstadoDaSessao::Encerrada(
                MotivoDeEncerramento::PeloDev,
            ))
        });
    }

    #[test]
    fn conferencia_reprovada_nao_deixa_thread_nem_trava() {
        let falso = SessaoDeAgentFalsa::nova()
            .com_conferencia_reprovada(Conferencia::Proxy, "proxy fora do ar");
        let c = cenario(falso.clone());
        let Err(ErroDoControlador::ConferenciasReprovadas(rs)) = iniciar(c.controlador, pedido())
        else {
            panic!("a abertura deveria ser barrada");
        };
        assert!(rs.iter().any(|r| !r.ok));
        assert!(!c.trava.esta_ocupada());
        assert!(!falso.chamadas().contains(&ChamadaFalsa::Abrir));
    }

    #[test]
    fn inatividade_e_aplicada_pela_thread_depois_de_um_tique() {
        let c = cenario(SessaoDeAgentFalsa::nova());
        let manipulador = iniciar(c.controlador, pedido()).expect("abre");
        esperar(&c.notificacoes, |n| {
            matches!(n, NotificacaoDaSessao::ModoConfirmado(_))
        });
        manipulador.enviar_turno("x").expect("turno");

        c.relogio.avancar(INATIVIDADE_DO_TURNO);
        manipulador.tique();
        esperar(&c.notificacoes, |n| {
            *n == NotificacaoDaSessao::Evento(EventoDaSessao::TurnoTerminado {
                motivo: FimDeTurno::Inatividade,
            })
        });
        assert_eq!(c.falso.quantas(&ChamadaFalsa::CancelarTurno), 1);
        // A sessão segue aberta.
        manipulador.enviar_turno("outra").expect("segue utilizável");
        manipulador
            .encerrar(OrigemDoEncerramento::JanelaFechada)
            .expect("encerra");
    }

    #[test]
    fn falha_do_isolamento_de_rede_encerra_e_a_thread_termina() {
        let c = cenario(SessaoDeAgentFalsa::nova());
        let manipulador = iniciar(c.controlador, pedido()).expect("abre");
        esperar(&c.notificacoes, |n| {
            matches!(n, NotificacaoDaSessao::ModoConfirmado(_))
        });
        c.falso.emitir(EventoDaSessao::FalhaDeInfraestrutura {
            origem: OrigemDaFalha::IsolamentoDeRede,
            detalhe: "proxy caiu".to_string(),
        });
        esperar(&c.notificacoes, |n| {
            *n == NotificacaoDaSessao::EstadoMudou(EstadoDaSessao::Encerrada(
                MotivoDeEncerramento::FalhaDoIsolamentoDeRede,
            ))
        });
        assert_eq!(c.falso.encerramentos(), 1);
        assert!(!c.trava.esta_ocupada());
        // Depois do fim, a thread não existe mais.
        esperar_ate(|| {
            manipulador.enviar_turno("oi") == Err(ErroDoControlador::ControladorInativo)
        });
    }

    #[test]
    fn largar_o_manipulador_encerra_a_sessao() {
        let c = cenario(SessaoDeAgentFalsa::nova());
        let manipulador = iniciar(c.controlador, pedido()).expect("abre");
        esperar(&c.notificacoes, |n| {
            matches!(n, NotificacaoDaSessao::ModoConfirmado(_))
        });
        drop(manipulador);
        esperar(&c.notificacoes, |n| {
            *n == NotificacaoDaSessao::EstadoMudou(EstadoDaSessao::Encerrada(
                MotivoDeEncerramento::AppEncerrado,
            ))
        });
        assert_eq!(c.falso.encerramentos(), 1);
        assert!(!c.trava.esta_ocupada());
    }
}
