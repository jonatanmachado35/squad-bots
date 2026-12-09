//! Duplos de teste do núcleo (CA19). Compilados só com a feature `falsos` ou
//! nos testes do próprio crate.
//!
//! Cada duplo compartilha o estado entre cópias (`Clone` copia a referência,
//! não o conteúdo): o teste entrega uma cópia ao controlador e guarda outra
//! como controle remoto para roteirizar e inspecionar.

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::consumo::{
    ArmazenamentoDeConsumo, DiaLocal, ErroDeArmazenamento, InstanteLocal, Relogio,
};
use crate::projeto::IdDeProjeto;
use crate::sessao::{
    CategoriaDeModo, Conferencia, DecisaoDoPedido, ErroDeSessao, EventoDaSessao, FimDeTurno,
    IdDePedido, PedidoDeAbertura, ProcessoRestante, RelatorioDeEncerramento,
    ResultadoDeConferencia, SessaoDeAgent,
};

/// Trava tolerante a envenenamento: um teste que entrou em pânico não deve
/// derrubar os demais com um segundo pânico.
fn travar<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// --- Relógio falso ----------------------------------------------------------

#[derive(Debug)]
struct EstadoDoRelogio {
    local: InstanteLocal,
    monotonico: Duration,
}

/// Relógio controlado pelo teste: só anda quando mandado.
#[derive(Debug, Clone)]
pub struct RelogioFalso {
    interno: Arc<Mutex<EstadoDoRelogio>>,
}

impl RelogioFalso {
    /// Relógio parado em `local`, com o monotônico em zero.
    pub fn em(local: InstanteLocal) -> Self {
        Self {
            interno: Arc::new(Mutex::new(EstadoDoRelogio {
                local,
                monotonico: Duration::ZERO,
            })),
        }
    }

    /// Anda o relógio local e o monotônico pela mesma duração.
    pub fn avancar(&self, duracao: Duration) {
        let mut e = travar(&self.interno);
        e.local = e.local.somar(duracao);
        e.monotonico += duracao;
    }

    /// Reposiciona só o relógio local (por exemplo, o dev mudou o fuso).
    pub fn definir_local(&self, local: InstanteLocal) {
        travar(&self.interno).local = local;
    }
}

impl Relogio for RelogioFalso {
    fn agora_local(&self) -> InstanteLocal {
        travar(&self.interno).local
    }

    fn monotonico(&self) -> Duration {
        travar(&self.interno).monotonico
    }
}

// --- Armazenamento de consumo em memória ------------------------------------

#[derive(Debug, Default)]
struct EstadoDoArmazenamento {
    turnos: HashMap<(IdDeProjeto, DiaLocal), u32>,
    falhando: bool,
}

/// Contagem de turnos em memória. As cópias compartilham a contagem, o que
/// permite simular um reinício do app (controle novo, mesmo armazenamento).
#[derive(Debug, Clone, Default)]
pub struct ArmazenamentoDeConsumoEmMemoria {
    interno: Arc<Mutex<EstadoDoArmazenamento>>,
}

impl ArmazenamentoDeConsumoEmMemoria {
    pub fn nova() -> Self {
        Self::default()
    }

    /// Liga ou desliga a falha injetada (toda operação passa a falhar).
    pub fn falhar(&self, falhar: bool) {
        travar(&self.interno).falhando = falhar;
    }
}

impl ArmazenamentoDeConsumo for ArmazenamentoDeConsumoEmMemoria {
    fn turnos_do_dia(
        &self,
        projeto: &IdDeProjeto,
        dia: DiaLocal,
    ) -> Result<u32, ErroDeArmazenamento> {
        let e = travar(&self.interno);
        if e.falhando {
            return Err(ErroDeArmazenamento("falha injetada".to_string()));
        }
        Ok(e.turnos.get(&(projeto.clone(), dia)).copied().unwrap_or(0))
    }

    fn registrar_turno(
        &mut self,
        projeto: &IdDeProjeto,
        dia: DiaLocal,
    ) -> Result<u32, ErroDeArmazenamento> {
        let mut e = travar(&self.interno);
        if e.falhando {
            return Err(ErroDeArmazenamento("falha injetada".to_string()));
        }
        let total = e.turnos.entry((projeto.clone(), dia)).or_insert(0);
        *total += 1;
        Ok(*total)
    }
}

// --- Sessão de agent falsa --------------------------------------------------

/// Uma chamada recebida pela porta, na ordem em que aconteceu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChamadaFalsa {
    Conferir,
    Abrir,
    FixarModo(CategoriaDeModo),
    EnviarTurno(String),
    CancelarTurno,
    ResponderPedido(IdDePedido, DecisaoDoPedido),
    ResponderPlano(IdDePedido, bool),
    Encerrar,
}

/// Como o falso reage a `fixar_modo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComportamentoDoModo {
    /// Aceita e anuncia a categoria pedida.
    Confirma,
    /// Aceita e não anuncia nada (o modo nunca é confirmado).
    NaoConfirma,
    /// Aceita e anuncia outra categoria (`None` = modo fora da lista).
    ConfirmaOutro(Option<CategoriaDeModo>),
    /// Devolve erro na chamada.
    Recusa(ErroDeSessao),
}

struct Interno {
    conferencias: Vec<ResultadoDeConferencia>,
    erro_ao_abrir: Option<ErroDeSessao>,
    comportamento_do_modo: ComportamentoDoModo,
    erro_ao_enviar: Option<ErroDeSessao>,
    roteiros_de_turno: VecDeque<Vec<EventoDaSessao>>,
    confirma_cancelamento: bool,
    repetir_pedido_apos_recusa: Option<String>,
    destino_da_aprovacao: Option<CategoriaDeModo>,
    relatorio: RelatorioDeEncerramento,
    saida: Option<Sender<EventoDaSessao>>,
    chamadas: Vec<ChamadaFalsa>,
    repeticoes: u32,
    cancelado: bool,
}

impl Interno {
    fn emitir(&self, evento: EventoDaSessao) {
        if let Some(saida) = &self.saida {
            // Receptor fechado: o teste acabou de ouvir, nada a fazer.
            let _ = saida.send(evento);
        }
    }
}

/// Adaptador falso da porta `SessaoDeAgent`, roteirizável.
///
/// Padrões: todas as conferências aprovadas, abre sem erro, confirma o modo
/// pedido, confirma o cancelamento com `TurnoTerminado`, aprovação de plano
/// leva ao Manual, encerra sem processo restante.
#[derive(Clone)]
pub struct SessaoDeAgentFalsa {
    interno: Arc<Mutex<Interno>>,
}

impl Default for SessaoDeAgentFalsa {
    fn default() -> Self {
        Self::nova()
    }
}

impl SessaoDeAgentFalsa {
    pub fn nova() -> Self {
        let conferencias = Conferencia::TODAS
            .iter()
            .map(|&c| ResultadoDeConferencia::aprovada(c))
            .collect();
        Self {
            interno: Arc::new(Mutex::new(Interno {
                conferencias,
                erro_ao_abrir: None,
                comportamento_do_modo: ComportamentoDoModo::Confirma,
                erro_ao_enviar: None,
                roteiros_de_turno: VecDeque::new(),
                confirma_cancelamento: true,
                repetir_pedido_apos_recusa: None,
                destino_da_aprovacao: Some(CategoriaDeModo::Manual),
                relatorio: RelatorioDeEncerramento::default(),
                saida: None,
                chamadas: Vec::new(),
                repeticoes: 0,
                cancelado: false,
            })),
        }
    }

    // Roteiro (consomem e devolvem `self`; a configuração é compartilhada
    // entre cópias, então `falso.clone().com_...` muda o falso em uso).

    /// Faz uma conferência falhar, com motivo.
    pub fn com_conferencia_reprovada(self, conferencia: Conferencia, motivo: &str) -> Self {
        for r in travar(&self.interno).conferencias.iter_mut() {
            if r.conferencia == conferencia {
                *r = ResultadoDeConferencia::reprovada(conferencia, motivo);
            }
        }
        self
    }

    /// Faz a conferência falhar sem informar motivo.
    pub fn com_conferencia_reprovada_sem_motivo(self, conferencia: Conferencia) -> Self {
        for r in travar(&self.interno).conferencias.iter_mut() {
            if r.conferencia == conferencia {
                r.ok = false;
                r.motivo = None;
            }
        }
        self
    }

    /// O falso deixa de informar uma conferência (o controlador deve tratar
    /// como falha).
    pub fn sem_conferencia(self, conferencia: Conferencia) -> Self {
        travar(&self.interno)
            .conferencias
            .retain(|r| r.conferencia != conferencia);
        self
    }

    pub fn com_erro_ao_abrir(self, erro: ErroDeSessao) -> Self {
        travar(&self.interno).erro_ao_abrir = Some(erro);
        self
    }

    pub fn com_comportamento_do_modo(self, comportamento: ComportamentoDoModo) -> Self {
        travar(&self.interno).comportamento_do_modo = comportamento;
        self
    }

    pub fn com_erro_ao_enviar(self, erro: ErroDeSessao) -> Self {
        travar(&self.interno).erro_ao_enviar = Some(erro);
        self
    }

    /// Enfileira o que o falso emite no próximo `enviar_turno` (um roteiro
    /// por turno, na ordem).
    pub fn com_roteiro_de_turno(self, eventos: Vec<EventoDaSessao>) -> Self {
        travar(&self.interno).roteiros_de_turno.push_back(eventos);
        self
    }

    /// Se `false`, o falso não termina o turno ao receber `cancelar_turno`
    /// (simula harness que não responde ao cancelamento).
    pub fn confirmando_cancelamento(self, confirma: bool) -> Self {
        travar(&self.interno).confirma_cancelamento = confirma;
        self
    }

    /// Depois de cada recusa, o falso repete o pedido (CA46), com `descricao`.
    /// Para de repetir quando o turno é cancelado.
    pub fn repetindo_pedido_apos_recusa(self, descricao: &str) -> Self {
        travar(&self.interno).repetir_pedido_apos_recusa = Some(descricao.to_string());
        self
    }

    /// Categoria que o falso anuncia ao aprovar o plano (`None` = não anuncia
    /// nada).
    pub fn aprovacao_leva_a(self, destino: Option<CategoriaDeModo>) -> Self {
        travar(&self.interno).destino_da_aprovacao = destino;
        self
    }

    pub fn com_relatorio_de_encerramento(self, processos: Vec<ProcessoRestante>) -> Self {
        travar(&self.interno).relatorio = RelatorioDeEncerramento {
            processos_restantes: processos,
        };
        self
    }

    // Controle remoto.

    /// Emite um evento como se o harness o tivesse mandado. Só funciona depois
    /// de `abrir`.
    pub fn emitir(&self, evento: EventoDaSessao) {
        travar(&self.interno).emitir(evento);
    }

    /// Todas as chamadas recebidas, na ordem.
    pub fn chamadas(&self) -> Vec<ChamadaFalsa> {
        travar(&self.interno).chamadas.clone()
    }

    /// Quantas vezes a chamada ocorreu.
    pub fn quantas(&self, chamada: &ChamadaFalsa) -> usize {
        travar(&self.interno)
            .chamadas
            .iter()
            .filter(|c| *c == chamada)
            .count()
    }

    /// Quantas vezes `encerrar` foi chamado.
    pub fn encerramentos(&self) -> usize {
        self.quantas(&ChamadaFalsa::Encerrar)
    }

    fn identificador_do_modo(categoria: Option<CategoriaDeModo>) -> String {
        match categoria {
            Some(c) => format!("modo-falso-{c:?}"),
            None => "modo-falso-fora-da-lista".to_string(),
        }
    }
}

impl SessaoDeAgent for SessaoDeAgentFalsa {
    fn conferir(&self, _pedido: &PedidoDeAbertura) -> Vec<ResultadoDeConferencia> {
        let mut e = travar(&self.interno);
        e.chamadas.push(ChamadaFalsa::Conferir);
        e.conferencias.clone()
    }

    fn abrir(
        &mut self,
        _pedido: &PedidoDeAbertura,
        saida: Sender<EventoDaSessao>,
    ) -> Result<(), ErroDeSessao> {
        let mut e = travar(&self.interno);
        e.chamadas.push(ChamadaFalsa::Abrir);
        if let Some(erro) = e.erro_ao_abrir.clone() {
            return Err(erro);
        }
        e.saida = Some(saida);
        Ok(())
    }

    fn fixar_modo(&mut self, categoria: CategoriaDeModo) -> Result<(), ErroDeSessao> {
        let mut e = travar(&self.interno);
        e.chamadas.push(ChamadaFalsa::FixarModo(categoria));
        match e.comportamento_do_modo.clone() {
            ComportamentoDoModo::Confirma => e.emitir(EventoDaSessao::ModoInformado {
                identificador_opaco: Self::identificador_do_modo(Some(categoria)),
                categoria: Some(categoria),
            }),
            ComportamentoDoModo::NaoConfirma => {}
            ComportamentoDoModo::ConfirmaOutro(outra) => e.emitir(EventoDaSessao::ModoInformado {
                identificador_opaco: Self::identificador_do_modo(outra),
                categoria: outra,
            }),
            ComportamentoDoModo::Recusa(erro) => return Err(erro),
        }
        Ok(())
    }

    fn enviar_turno(&mut self, texto: &str) -> Result<(), ErroDeSessao> {
        let mut e = travar(&self.interno);
        e.chamadas
            .push(ChamadaFalsa::EnviarTurno(texto.to_string()));
        if let Some(erro) = e.erro_ao_enviar.clone() {
            return Err(erro);
        }
        e.cancelado = false;
        if let Some(roteiro) = e.roteiros_de_turno.pop_front() {
            for evento in roteiro {
                e.emitir(evento);
            }
        }
        Ok(())
    }

    fn cancelar_turno(&mut self) -> Result<(), ErroDeSessao> {
        let mut e = travar(&self.interno);
        e.chamadas.push(ChamadaFalsa::CancelarTurno);
        e.cancelado = true;
        if e.confirma_cancelamento {
            e.emitir(EventoDaSessao::TurnoTerminado {
                motivo: FimDeTurno::CanceladoPeloDev,
            });
        }
        Ok(())
    }

    fn responder_pedido(
        &mut self,
        id: &IdDePedido,
        decisao: DecisaoDoPedido,
    ) -> Result<(), ErroDeSessao> {
        let mut e = travar(&self.interno);
        e.chamadas
            .push(ChamadaFalsa::ResponderPedido(id.clone(), decisao));
        if decisao == DecisaoDoPedido::Recusar
            && !e.cancelado
            && let Some(descricao) = e.repetir_pedido_apos_recusa.clone()
        {
            e.repeticoes += 1;
            let novo = IdDePedido::novo(format!("repetido-{}", e.repeticoes));
            e.emitir(EventoDaSessao::PedidoDePermissao {
                id: novo,
                descricao,
                publicacao_reconhecida: false,
                pode_permitir: true,
            });
        }
        Ok(())
    }

    fn responder_plano(&mut self, id: &IdDePedido, aprovar: bool) -> Result<(), ErroDeSessao> {
        let mut e = travar(&self.interno);
        e.chamadas
            .push(ChamadaFalsa::ResponderPlano(id.clone(), aprovar));
        if aprovar && let Some(destino) = e.destino_da_aprovacao {
            e.emitir(EventoDaSessao::ModoInformado {
                identificador_opaco: Self::identificador_do_modo(Some(destino)),
                categoria: Some(destino),
            });
        }
        Ok(())
    }

    fn encerrar(&mut self) -> RelatorioDeEncerramento {
        let mut e = travar(&self.interno);
        e.chamadas.push(ChamadaFalsa::Encerrar);
        e.relatorio.clone()
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::consumo::DiaLocal;
    use std::sync::mpsc::channel;

    #[test]
    fn relogio_falso_anda_local_e_monotonico_juntos() {
        let dia = DiaLocal::novo(2026, 12, 9).expect("dia");
        let r = RelogioFalso::em(InstanteLocal::novo(dia, 23, 59, 0).expect("instante"));
        assert_eq!(r.monotonico(), Duration::ZERO);
        r.avancar(Duration::from_secs(120));
        assert_eq!(r.monotonico(), Duration::from_secs(120));
        assert_eq!(
            r.agora_local(),
            InstanteLocal::novo(dia.seguinte(), 0, 1, 0).expect("instante")
        );
    }

    #[test]
    fn armazenamento_em_memoria_compartilha_entre_copias() {
        let a = ArmazenamentoDeConsumoEmMemoria::nova();
        let mut b = a.clone();
        let p = IdDeProjeto::novo("p");
        let dia = DiaLocal::novo(2026, 12, 9).expect("dia");
        assert_eq!(b.registrar_turno(&p, dia), Ok(1));
        assert_eq!(a.turnos_do_dia(&p, dia), Ok(1));
        assert_eq!(a.turnos_do_dia(&p, dia.seguinte()), Ok(0));
    }

    #[test]
    fn sessao_falsa_registra_chamadas_e_emite_eventos() {
        let falso = SessaoDeAgentFalsa::nova();
        let mut usado = falso.clone();
        let (tx, rx) = channel();
        let pedido = PedidoDeAbertura {
            projeto: IdDeProjeto::novo("p"),
            harness: crate::catalogo::IdDeHarness::novo("h"),
            modo_de_autenticacao: crate::projeto::ModoDeAutenticacao::LoginOficial,
            pasta_de_trabalho: std::path::PathBuf::from("pasta-sintetica"),
            modos_permitidos: vec![CategoriaDeModo::Manual],
        };
        usado.abrir(&pedido, tx).expect("abre");
        usado.fixar_modo(CategoriaDeModo::Manual).expect("fixa");
        assert_eq!(
            rx.try_recv(),
            Ok(EventoDaSessao::ModoInformado {
                identificador_opaco: "modo-falso-Manual".to_string(),
                categoria: Some(CategoriaDeModo::Manual),
            })
        );
        assert_eq!(
            falso.chamadas(),
            vec![
                ChamadaFalsa::Abrir,
                ChamadaFalsa::FixarModo(CategoriaDeModo::Manual)
            ]
        );
    }
}
