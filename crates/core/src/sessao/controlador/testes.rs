//! Testes do controlador com a sessão falsa, por critério de aceite.
//!
//! A bancada leva à mão os eventos do adaptador ao controlador (o que a thread
//! faz em produção), então cada teste é determinístico e sem espera real.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use super::*;
use crate::catalogo::IdDeHarness;
use crate::consumo::{ConfiguracaoDeConsumo, DiaLocal, LimiteDiario};
use crate::falsos::{
    ArmazenamentoDeConsumoEmMemoria, ChamadaFalsa, ComportamentoDoModo, RelogioFalso,
    SessaoDeAgentFalsa,
};
use crate::projeto::{IdDeProjeto, ModoDeAutenticacao};
use crate::sessao::{EstadoDeFerramenta, IdDeFerramenta, ProcessoRestante};

use CategoriaDeModo::{Manual, Plano, SomenteLeitura};

const AMBOS: [CategoriaDeModo; 2] = [Plano, Manual];
const SO_MANUAL: [CategoriaDeModo; 1] = [Manual];
const SO_PLANO: [CategoriaDeModo; 1] = [Plano];

fn relogio_inicial() -> RelogioFalso {
    let dia = DiaLocal::novo(2026, 12, 9).expect("dia");
    RelogioFalso::em(InstanteLocal::novo(dia, 10, 0, 0).expect("instante"))
}

fn pedido(modos: &[CategoriaDeModo], modo: ModoDeAutenticacao) -> PedidoDeAbertura {
    PedidoDeAbertura {
        projeto: IdDeProjeto::novo("projeto-teste"),
        harness: IdDeHarness::novo("harness-falso"),
        modo_de_autenticacao: modo,
        pasta_de_trabalho: PathBuf::from("pasta-sintetica"),
        modos_permitidos: modos.to_vec(),
    }
}

fn permissao(id: &str, descricao: &str) -> EventoDaSessao {
    EventoDaSessao::PedidoDePermissao {
        id: IdDePedido::novo(id),
        descricao: descricao.to_string(),
        publicacao_reconhecida: false,
        pode_permitir: true,
    }
}

fn aviso(titulo: &str) -> EventoDaSessao {
    EventoDaSessao::AvisoDeFerramenta {
        id: IdDeFerramenta::novo("f1"),
        titulo: titulo.to_string(),
        tipo: Some("execute".to_string()),
        estado: EstadoDeFerramenta::EmAndamento,
    }
}

fn plano(id: &str, disponivel: bool) -> EventoDaSessao {
    EventoDaSessao::AprovacaoDePlano {
        id: IdDePedido::novo(id),
        plano: "1. ler\n2. editar".to_string(),
        disponivel,
    }
}

fn modo_informado(categoria: Option<CategoriaDeModo>) -> EventoDaSessao {
    EventoDaSessao::ModoInformado {
        identificador_opaco: "modo-do-teste".to_string(),
        categoria,
    }
}

fn fim(motivo: FimDeTurno) -> EventoDaSessao {
    EventoDaSessao::TurnoTerminado { motivo }
}

struct Bancada {
    ctrl: Controlador,
    relogio: RelogioFalso,
    trava: TravaDeSessaoUnica,
    eventos: Option<Receiver<EventoDaSessao>>,
    notificacoes: Receiver<NotificacaoDaSessao>,
    historico: Vec<NotificacaoDaSessao>,
}

impl Bancada {
    fn nova(falso: SessaoDeAgentFalsa) -> Self {
        Self::configurada(
            falso,
            relogio_inicial(),
            ArmazenamentoDeConsumoEmMemoria::nova(),
            TravaDeSessaoUnica::nova(),
            ModoDeAutenticacao::LoginOficial,
            Some(100),
        )
    }

    fn configurada(
        falso: SessaoDeAgentFalsa,
        relogio: RelogioFalso,
        armazenamento: ArmazenamentoDeConsumoEmMemoria,
        trava: TravaDeSessaoUnica,
        modo: ModoDeAutenticacao,
        limite: Option<u32>,
    ) -> Self {
        let (tx, rx) = channel();
        let consumo = ControleDeConsumo::novo(
            IdDeProjeto::novo("projeto-teste"),
            ConfiguracaoDeConsumo::validar(modo, limite).expect("limite válido"),
            Box::new(armazenamento),
            Arc::new(relogio.clone()),
        );
        let ctrl = Controlador::novo(
            Box::new(falso.clone()),
            ConfiguracaoDoControlador::default(),
            Arc::new(relogio.clone()),
            consumo,
            trava.clone(),
            tx,
        );
        Self {
            ctrl,
            relogio,
            trava,
            eventos: None,
            notificacoes: rx,
            historico: Vec::new(),
        }
    }

    fn abrir(&mut self, modos: &[CategoriaDeModo]) -> Result<(), ErroDoControlador> {
        let (tx, rx) = channel();
        self.eventos = Some(rx);
        self.ctrl
            .abrir(&pedido(modos, ModoDeAutenticacao::LoginOficial), tx)
    }

    /// Abre e leva a confirmação do modo ao controlador: sessão `Pronta`.
    fn abrir_pronta(&mut self, modos: &[CategoriaDeModo]) {
        self.abrir(modos).expect("abre");
        self.bombear();
        assert_eq!(self.ctrl.estado(), EstadoDaSessao::Pronta);
    }

    fn bombear(&mut self) {
        loop {
            let proximo = self.eventos.as_ref().and_then(|rx| rx.try_recv().ok());
            match proximo {
                Some(ev) => self.ctrl.processar_evento(ev),
                None => break,
            }
        }
    }

    fn turno(&mut self, texto: &str) {
        self.ctrl.enviar_turno(texto).expect("turno aceito");
        self.bombear();
    }

    fn avancar(&mut self, d: Duration) {
        self.relogio.avancar(d);
        self.ctrl.verificar_prazos();
        self.bombear();
    }

    fn notificacoes(&mut self) -> &[NotificacaoDaSessao] {
        while let Ok(n) = self.notificacoes.try_recv() {
            self.historico.push(n);
        }
        &self.historico
    }

    /// Só os eventos repassados ao dev.
    fn eventos_do_dev(&mut self) -> Vec<EventoDaSessao> {
        self.notificacoes()
            .iter()
            .filter_map(|n| match n {
                NotificacaoDaSessao::Evento(e) => Some(e.clone()),
                _ => None,
            })
            .collect()
    }

    fn recebeu(&mut self, n: &NotificacaoDaSessao) -> bool {
        self.notificacoes().contains(n)
    }
}

// === CA43: abrir com modo confirmado ========================================

#[test]
fn conferencias_vem_como_lista_na_ordem_da_spec() {
    let b = Bancada::nova(SessaoDeAgentFalsa::nova());
    let rs = b
        .ctrl
        .conferir(&pedido(&AMBOS, ModoDeAutenticacao::LoginOficial));
    let ordem: Vec<Conferencia> = rs.iter().map(|r| r.conferencia).collect();
    assert_eq!(ordem, Conferencia::TODAS.to_vec());
    assert!(rs.iter().all(|r| r.ok && r.motivo.is_none()));
}

macro_rules! conferencia_falhando_impede_abrir {
    ($nome:ident, $conferencia:expr) => {
        #[test]
        fn $nome() {
            let falso = SessaoDeAgentFalsa::nova()
                .com_conferencia_reprovada($conferencia, "motivo de teste");
            let mut b = Bancada::nova(falso.clone());
            let Err(ErroDoControlador::ConferenciasReprovadas(rs)) = b.abrir(&AMBOS) else {
                panic!("a abertura deveria ser barrada");
            };
            // Todas vêm, na ordem; só a reprovada tem ok = false, com motivo.
            assert_eq!(rs.len(), 9);
            for (r, esperada) in rs.iter().zip(Conferencia::TODAS) {
                assert_eq!(r.conferencia, esperada);
                if esperada == $conferencia {
                    assert!(!r.ok);
                    assert_eq!(r.motivo.as_deref(), Some("motivo de teste"));
                } else {
                    assert!(r.ok);
                }
            }
            assert_eq!(
                b.ctrl.estado(),
                EstadoDaSessao::Encerrada(MotivoDeEncerramento::FalhaAoAbrir)
            );
            // Nenhum processo é aberto e nenhum modo é pedido.
            let chamadas = falso.chamadas();
            assert!(!chamadas.contains(&ChamadaFalsa::Abrir));
            assert_eq!(falso.encerramentos(), 0);
            assert!(!b.trava.esta_ocupada());
            assert!(b.recebeu(&NotificacaoDaSessao::ConferenciasReprovadas(rs)));
        }
    };
}

conferencia_falhando_impede_abrir!(conferencia_sistema_falhando, Conferencia::Sistema);
conferencia_falhando_impede_abrir!(
    conferencia_harness_e_versao_falhando,
    Conferencia::HarnessEVersao
);
conferencia_falhando_impede_abrir!(conferencia_autenticacao_falhando, Conferencia::Autenticacao);
conferencia_falhando_impede_abrir!(
    conferencia_ambiente_sem_credencial_herdada_falhando,
    Conferencia::AmbienteSemCredencialHerdada
);
conferencia_falhando_impede_abrir!(conferencia_pasta_falhando, Conferencia::Pasta);
conferencia_falhando_impede_abrir!(conferencia_preparacao_falhando, Conferencia::Preparacao);
conferencia_falhando_impede_abrir!(conferencia_proxy_falhando, Conferencia::Proxy);
conferencia_falhando_impede_abrir!(
    conferencia_credencial_no_repositorio_falhando,
    Conferencia::CredencialNoRepositorio
);

#[test]
fn segunda_sessao_e_recusada_e_a_trava_libera_ao_encerrar() {
    let trava = TravaDeSessaoUnica::nova();
    let mut primeira = Bancada::configurada(
        SessaoDeAgentFalsa::nova(),
        relogio_inicial(),
        ArmazenamentoDeConsumoEmMemoria::nova(),
        trava.clone(),
        ModoDeAutenticacao::LoginOficial,
        Some(100),
    );
    primeira.abrir_pronta(&AMBOS);

    let falso2 = SessaoDeAgentFalsa::nova();
    let mut segunda = Bancada::configurada(
        falso2.clone(),
        relogio_inicial(),
        ArmazenamentoDeConsumoEmMemoria::nova(),
        trava.clone(),
        ModoDeAutenticacao::LoginOficial,
        Some(100),
    );
    let Err(ErroDoControlador::ConferenciasReprovadas(rs)) = segunda.abrir(&AMBOS) else {
        panic!("a segunda sessão deveria ser recusada");
    };
    let sessao_unica = rs
        .iter()
        .find(|r| r.conferencia == Conferencia::SessaoUnica)
        .expect("conferência presente");
    assert!(!sessao_unica.ok);
    assert!(sessao_unica.motivo.is_some());
    assert!(!falso2.chamadas().contains(&ChamadaFalsa::Abrir));
    // A primeira segue intacta.
    assert_eq!(primeira.ctrl.estado(), EstadoDaSessao::Pronta);
    assert!(trava.esta_ocupada());

    // Encerrada a primeira, uma nova sessão pode abrir.
    primeira.ctrl.encerrar(OrigemDoEncerramento::PeloDev);
    assert!(!trava.esta_ocupada());
    let mut terceira = Bancada::configurada(
        SessaoDeAgentFalsa::nova(),
        relogio_inicial(),
        ArmazenamentoDeConsumoEmMemoria::nova(),
        trava,
        ModoDeAutenticacao::LoginOficial,
        Some(100),
    );
    terceira.abrir_pronta(&AMBOS);
}

#[test]
fn conferir_sem_abrir_reprova_a_sessao_unica_quando_outra_ocupa_a_trava() {
    let trava = TravaDeSessaoUnica::nova();
    let _guarda = trava.adquirir().expect("trava livre");
    let b = Bancada::configurada(
        SessaoDeAgentFalsa::nova(),
        relogio_inicial(),
        ArmazenamentoDeConsumoEmMemoria::nova(),
        trava,
        ModoDeAutenticacao::LoginOficial,
        Some(100),
    );
    let rs = b
        .ctrl
        .conferir(&pedido(&AMBOS, ModoDeAutenticacao::LoginOficial));
    assert_eq!(rs.iter().filter(|r| !r.ok).count(), 1);
    assert!(!rs[8].ok);
}

#[test]
fn conferencia_nao_informada_pelo_adaptador_falha_fechada() {
    let falso = SessaoDeAgentFalsa::nova().sem_conferencia(Conferencia::Proxy);
    let mut b = Bancada::nova(falso);
    let Err(ErroDoControlador::ConferenciasReprovadas(rs)) = b.abrir(&AMBOS) else {
        panic!("deveria barrar");
    };
    let proxy = rs
        .iter()
        .find(|r| r.conferencia == Conferencia::Proxy)
        .expect("presente");
    assert!(!proxy.ok);
    assert_eq!(proxy.motivo.as_deref(), Some(MOTIVO_NAO_EXECUTADA));
}

#[test]
fn conferencia_reprovada_sem_motivo_ganha_motivo() {
    let falso = SessaoDeAgentFalsa::nova().com_conferencia_reprovada_sem_motivo(Conferencia::Pasta);
    let mut b = Bancada::nova(falso);
    let Err(ErroDoControlador::ConferenciasReprovadas(rs)) = b.abrir(&AMBOS) else {
        panic!("deveria barrar");
    };
    let pasta = &rs[4];
    assert_eq!(pasta.conferencia, Conferencia::Pasta);
    assert_eq!(pasta.motivo.as_deref(), Some(MOTIVO_AUSENTE));
}

#[test]
fn erro_de_abertura_mostra_cada_falha_com_motivo() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_conferencia_reprovada(Conferencia::Pasta, "pasta sumiu")
        .com_conferencia_reprovada(Conferencia::Proxy, "proxy fora do ar");
    let mut b = Bancada::nova(falso);
    let erro = b.abrir(&AMBOS).expect_err("deveria barrar");
    let texto = erro.to_string();
    assert!(texto.contains("pasta sumiu"));
    assert!(texto.contains("proxy fora do ar"));
}

#[test]
fn modo_inicial_e_plano_quando_permitido() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir(&[Manual, Plano]).expect("abre");
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Abrindo);
    assert_eq!(
        falso.chamadas(),
        vec![
            ChamadaFalsa::Conferir,
            ChamadaFalsa::Abrir,
            ChamadaFalsa::FixarModo(Plano)
        ]
    );
    b.bombear();
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
    assert_eq!(b.ctrl.modo_atual(), Some(Plano));
    assert!(b.recebeu(&NotificacaoDaSessao::ModoConfirmado(Plano)));
}

#[test]
fn modo_inicial_e_manual_quando_nao_ha_plano() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&SO_MANUAL);
    assert!(falso.chamadas().contains(&ChamadaFalsa::FixarModo(Manual)));
    assert_eq!(b.ctrl.modo_atual(), Some(Manual));
}

#[test]
fn sem_plano_nem_manual_nao_ha_modo_inicial_e_nada_abre() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    assert_eq!(
        b.abrir(&[SomenteLeitura]),
        Err(ErroDoControlador::SemModoInicialPermitido)
    );
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::FalhaAoAbrir)
    );
    assert!(!falso.chamadas().contains(&ChamadaFalsa::Abrir));
}

#[test]
fn primeiro_turno_so_sai_depois_da_confirmacao_do_modo() {
    let falso =
        SessaoDeAgentFalsa::nova().com_comportamento_do_modo(ComportamentoDoModo::NaoConfirma);
    let mut b = Bancada::nova(falso.clone());
    b.abrir(&AMBOS).expect("abre");
    b.bombear();
    assert!(matches!(
        b.ctrl.enviar_turno("oi"),
        Err(ErroDoControlador::EstadoInvalido {
            estado: EstadoDaSessao::Abrindo,
            ..
        })
    ));
    assert!(
        !falso
            .chamadas()
            .iter()
            .any(|c| matches!(c, ChamadaFalsa::EnviarTurno(_)))
    );
}

#[test]
fn harness_que_nao_confirma_o_modo_encerra_com_modo_nao_confirmado() {
    let falso =
        SessaoDeAgentFalsa::nova().com_comportamento_do_modo(ComportamentoDoModo::NaoConfirma);
    let mut b = Bancada::nova(falso.clone());
    b.abrir(&AMBOS).expect("abre");
    b.avancar(Duration::from_secs(4));
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Abrindo);
    b.avancar(Duration::from_secs(1));
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::ModoNaoConfirmado)
    );
    assert_eq!(falso.encerramentos(), 1);
    assert!(!b.trava.esta_ocupada());
    assert_eq!(
        b.ctrl.enviar_turno("oi"),
        Err(ErroDoControlador::SessaoEncerrada(
            MotivoDeEncerramento::ModoNaoConfirmado
        ))
    );
}

#[test]
fn modo_diferente_do_pedido_nao_confirma() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_comportamento_do_modo(ComportamentoDoModo::ConfirmaOutro(Some(Manual)));
    let mut b = Bancada::nova(falso);
    b.abrir(&AMBOS).expect("abre");
    b.bombear();
    // Pediu Plano e o harness anunciou Manual: não é confirmação.
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Abrindo);
    b.avancar(PRAZO_DE_CONFIRMACAO_DO_MODO);
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::ModoNaoConfirmado)
    );
}

#[test]
fn modo_inicial_do_proprio_harness_e_ignorado_ate_a_confirmacao() {
    let falso =
        SessaoDeAgentFalsa::nova().com_comportamento_do_modo(ComportamentoDoModo::NaoConfirma);
    let mut b = Bancada::nova(falso.clone());
    b.abrir(&AMBOS).expect("abre");
    falso.emitir(modo_informado(None));
    b.bombear();
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Abrindo);
    falso.emitir(modo_informado(Some(Plano)));
    b.bombear();
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
}

#[test]
fn fixar_modo_recusado_na_abertura_encerra_com_modo_nao_confirmado() {
    let falso = SessaoDeAgentFalsa::nova().com_comportamento_do_modo(ComportamentoDoModo::Recusa(
        ErroDeSessao::Recusado("modo desconhecido".to_string()),
    ));
    let mut b = Bancada::nova(falso.clone());
    assert_eq!(
        b.abrir(&AMBOS),
        Err(ErroDoControlador::SessaoEncerrada(
            MotivoDeEncerramento::ModoNaoConfirmado
        ))
    );
    assert_eq!(falso.encerramentos(), 1);
}

#[test]
fn fixar_modo_com_falha_do_harness_encerra_com_falha_do_harness() {
    let falso = SessaoDeAgentFalsa::nova().com_comportamento_do_modo(ComportamentoDoModo::Recusa(
        ErroDeSessao::FalhaDoHarness("processo morreu".to_string()),
    ));
    let mut b = Bancada::nova(falso);
    assert_eq!(
        b.abrir(&AMBOS),
        Err(ErroDoControlador::SessaoEncerrada(
            MotivoDeEncerramento::FalhaDoHarness
        ))
    );
}

#[test]
fn adaptador_que_nao_abre_encerra_com_falha_ao_abrir_e_limpa() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_erro_ao_abrir(ErroDeSessao::FalhaDoHarness("sem resposta".to_string()));
    let mut b = Bancada::nova(falso.clone());
    assert!(matches!(
        b.abrir(&AMBOS),
        Err(ErroDoControlador::AdaptadorNaoAbriu(_))
    ));
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::FalhaAoAbrir)
    );
    // Limpa o que possa ter ficado, e não pede modo.
    assert_eq!(falso.encerramentos(), 1);
    assert!(
        !falso
            .chamadas()
            .iter()
            .any(|c| matches!(c, ChamadaFalsa::FixarModo(_)))
    );
    assert!(!b.trava.esta_ocupada());
}

#[test]
fn abrir_duas_vezes_e_erro() {
    let mut b = Bancada::nova(SessaoDeAgentFalsa::nova());
    b.abrir_pronta(&AMBOS);
    assert!(matches!(
        b.abrir(&AMBOS),
        Err(ErroDoControlador::EstadoInvalido { .. })
    ));
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
}

// === CA44: conversar e cancelar =============================================

#[test]
fn turno_leva_o_texto_como_dado_e_mostra_as_respostas_na_ordem() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![
        EventoDaSessao::TextoDoAgent {
            trecho: "Vou ler".to_string(),
        },
        aviso("Lendo arquivo"),
        EventoDaSessao::TextoDoAgent {
            trecho: "Pronto".to_string(),
        },
        fim(FimDeTurno::Concluido),
    ]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    // Texto com cara de comando: vai inteiro, como dado.
    let texto = "$(echo oi); `rm x` && git push";
    b.turno(texto);
    assert!(
        falso
            .chamadas()
            .contains(&ChamadaFalsa::EnviarTurno(texto.to_string()))
    );
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
    let eventos = b.eventos_do_dev();
    assert_eq!(eventos.len(), 4);
    assert!(matches!(&eventos[0], EventoDaSessao::TextoDoAgent { trecho } if trecho == "Vou ler"));
    assert!(
        matches!(&eventos[1], EventoDaSessao::AvisoDeFerramenta { titulo, .. } if titulo == "Lendo arquivo")
    );
    assert_eq!(eventos[3], fim(FimDeTurno::Concluido));
}

#[test]
fn estados_do_turno_sao_notificados_na_ordem() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![fim(FimDeTurno::Concluido)]);
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&AMBOS);
    b.turno("oi");
    let estados: Vec<EstadoDaSessao> = b
        .notificacoes()
        .iter()
        .filter_map(|n| match n {
            NotificacaoDaSessao::EstadoMudou(e) => Some(*e),
            _ => None,
        })
        .collect();
    assert_eq!(
        estados,
        vec![
            EstadoDaSessao::Abrindo,
            EstadoDaSessao::Pronta,
            EstadoDaSessao::TurnoEmAndamento,
            EstadoDaSessao::Pronta
        ]
    );
}

#[test]
fn cancelar_turno_volta_a_pronta_sem_encerrar() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("faça algo longo");
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::TurnoEmAndamento);

    b.ctrl.cancelar_turno().expect("cancela");
    // Ainda não terminou: o adaptador precisa confirmar.
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::TurnoEmAndamento);
    b.bombear();
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
    assert_eq!(falso.encerramentos(), 0);
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 1);
    assert!(
        b.eventos_do_dev()
            .contains(&fim(FimDeTurno::CanceladoPeloDev))
    );

    // A sessão segue utilizável.
    b.turno("outra coisa");
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::TurnoEmAndamento);
}

#[test]
fn cancelar_duas_vezes_nao_cancela_de_novo() {
    let falso = SessaoDeAgentFalsa::nova().confirmando_cancelamento(false);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    b.ctrl.cancelar_turno().expect("cancela");
    b.ctrl.cancelar_turno().expect("idempotente");
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 1);
}

#[test]
fn cancelar_fora_de_turno_e_erro() {
    let mut b = Bancada::nova(SessaoDeAgentFalsa::nova());
    b.abrir_pronta(&AMBOS);
    assert!(matches!(
        b.ctrl.cancelar_turno(),
        Err(ErroDoControlador::EstadoInvalido { .. })
    ));
}

#[test]
fn cancelamento_que_o_harness_nao_confirma_encerra_com_falha_do_harness() {
    let falso = SessaoDeAgentFalsa::nova().confirmando_cancelamento(false);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    b.ctrl.cancelar_turno().expect("cancela");
    b.avancar(Duration::from_secs(9));
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::TurnoEmAndamento);
    b.avancar(Duration::from_secs(1));
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::FalhaDoHarness)
    );
    assert_eq!(falso.encerramentos(), 1);
}

#[test]
fn texto_vazio_nao_e_enviado_nem_contado() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    assert_eq!(
        b.ctrl.enviar_turno("   \n"),
        Err(ErroDoControlador::TextoVazio)
    );
    assert!(
        !falso
            .chamadas()
            .iter()
            .any(|c| matches!(c, ChamadaFalsa::EnviarTurno(_)))
    );
    assert_eq!(b.ctrl.estado_do_consumo().expect("consumo").turnos_hoje, 0);
}

#[test]
fn enviar_durante_turno_e_erro() {
    let mut b = Bancada::nova(SessaoDeAgentFalsa::nova());
    b.abrir_pronta(&AMBOS);
    b.turno("um");
    assert!(matches!(
        b.ctrl.enviar_turno("dois"),
        Err(ErroDoControlador::EstadoInvalido { .. })
    ));
}

#[test]
fn erro_do_adaptador_ao_enviar_encerra_com_falha_do_harness() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_erro_ao_enviar(ErroDeSessao::FalhaDoHarness("pipe quebrado".to_string()));
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    assert_eq!(
        b.ctrl.enviar_turno("oi"),
        Err(ErroDoControlador::SessaoEncerrada(
            MotivoDeEncerramento::FalhaDoHarness
        ))
    );
    assert_eq!(falso.encerramentos(), 1);
}

#[test]
fn eventos_depois_do_encerramento_sao_descartados() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.ctrl.encerrar(OrigemDoEncerramento::PeloDev);
    let antes = b.notificacoes().len();
    b.ctrl.processar_evento(EventoDaSessao::TextoDoAgent {
        trecho: "tarde demais".to_string(),
    });
    assert_eq!(b.notificacoes().len(), antes);
}

// --- Inatividade (spec 11.12) -----------------------------------------------

#[test]
fn inatividade_cancela_o_turno_sem_encerrar_a_sessao() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    b.avancar(INATIVIDADE_DO_TURNO - Duration::from_secs(1));
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 0);
    b.avancar(Duration::from_secs(1));
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 1);
    // O falso confirma o cancelamento; o fim reportado é o da inatividade.
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
    assert!(b.eventos_do_dev().contains(&fim(FimDeTurno::Inatividade)));
    assert_eq!(falso.encerramentos(), 0);
}

#[test]
fn mensagem_do_harness_reinicia_a_contagem_de_inatividade() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    b.avancar(Duration::from_secs(14 * 60));
    falso.emitir(EventoDaSessao::TextoDoAgent {
        trecho: "ainda trabalhando".to_string(),
    });
    b.bombear();
    b.avancar(Duration::from_secs(14 * 60));
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 0);
}

#[test]
fn aguardando_o_dev_nao_conta_como_inatividade() {
    let falso =
        SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![permissao("p1", "editar arquivo")]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::AguardandoDev);
    b.avancar(Duration::from_secs(60 * 60));
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 0);
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::AguardandoDev);
    // Depois de responder, a contagem recomeça do zero.
    b.ctrl
        .responder_pedido(&IdDePedido::novo("p1"), DecisaoDoPedido::PermitirUmaVez)
        .expect("responde");
    b.avancar(INATIVIDADE_DO_TURNO - Duration::from_secs(1));
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 0);
    b.avancar(Duration::from_secs(1));
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 1);
}

#[test]
fn proximo_prazo_acompanha_o_que_esta_pendente() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso);
    assert_eq!(b.ctrl.proximo_prazo(), None);
    b.abrir(&AMBOS).expect("abre");
    assert_eq!(b.ctrl.proximo_prazo(), Some(PRAZO_DE_CONFIRMACAO_DO_MODO));
    b.bombear();
    assert_eq!(b.ctrl.proximo_prazo(), None);
    b.turno("x");
    assert_eq!(b.ctrl.proximo_prazo(), Some(INATIVIDADE_DO_TURNO));
    b.ctrl.cancelar_turno().expect("cancela");
    assert_eq!(b.ctrl.proximo_prazo(), Some(PRAZO_DO_CANCELAMENTO));
}

// === CA45: pedido de permissão legível e de uma vez só ======================

#[test]
fn so_existem_duas_decisoes_e_nenhuma_e_permitir_sempre() {
    // A correspondência exaustiva só compila enquanto o enum tiver
    // exatamente estas variantes.
    fn nome(d: DecisaoDoPedido) -> &'static str {
        match d {
            DecisaoDoPedido::PermitirUmaVez => "uma vez",
            DecisaoDoPedido::Recusar => "recusar",
        }
    }
    assert_eq!(nome(DecisaoDoPedido::PermitirUmaVez), "uma vez");
    assert_eq!(nome(DecisaoDoPedido::Recusar), "recusar");
}

#[test]
fn pedido_sem_descricao_ganha_a_do_ultimo_aviso_de_ferramenta() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_roteiro_de_turno(vec![aviso("Executar: cargo test"), permissao("p1", "")]);
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    let eventos = b.eventos_do_dev();
    let Some(EventoDaSessao::PedidoDePermissao { descricao, .. }) = eventos.last() else {
        panic!("o pedido deveria chegar ao dev");
    };
    assert_eq!(descricao, "Executar: cargo test");
}

#[test]
fn descricao_so_com_espacos_tambem_e_completada() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_roteiro_de_turno(vec![aviso("Editar main"), permissao("p1", "  \n")]);
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    let eventos = b.eventos_do_dev();
    assert!(matches!(
        eventos.last(),
        Some(EventoDaSessao::PedidoDePermissao { descricao, .. }) if descricao == "Editar main"
    ));
}

#[test]
fn pedido_sem_descricao_e_sem_aviso_ganha_descricao_padrao() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![permissao("p1", "")]);
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    let eventos = b.eventos_do_dev();
    assert!(matches!(
        eventos.last(),
        Some(EventoDaSessao::PedidoDePermissao { descricao, .. })
            if descricao == DESCRICAO_PADRAO_DO_PEDIDO
    ));
}

#[test]
fn descricao_do_harness_e_preservada() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_roteiro_de_turno(vec![aviso("outro aviso"), permissao("p1", "Apagar build/")]);
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    assert!(matches!(
        b.eventos_do_dev().last(),
        Some(EventoDaSessao::PedidoDePermissao { descricao, .. }) if descricao == "Apagar build/"
    ));
}

#[test]
fn comando_de_publicacao_e_marcado_e_o_resto_nao() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![
        permissao("p1", "git push origin main"),
        permissao("p2", "git status"),
    ]);
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    let marcas: Vec<(String, bool)> = b
        .eventos_do_dev()
        .into_iter()
        .filter_map(|e| match e {
            EventoDaSessao::PedidoDePermissao {
                id,
                publicacao_reconhecida,
                ..
            } => Some((id.como_str().to_string(), publicacao_reconhecida)),
            _ => None,
        })
        .collect();
    assert_eq!(
        marcas,
        vec![("p1".to_string(), true), ("p2".to_string(), false)]
    );
}

#[test]
fn marca_de_publicacao_do_adaptador_e_preservada() {
    let falso =
        SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![EventoDaSessao::PedidoDePermissao {
            id: IdDePedido::novo("p1"),
            descricao: "Executar script".to_string(),
            publicacao_reconhecida: true,
            pode_permitir: true,
        }]);
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    assert!(matches!(
        b.eventos_do_dev().last(),
        Some(EventoDaSessao::PedidoDePermissao {
            publicacao_reconhecida: true,
            ..
        })
    ));
}

#[test]
fn permitir_uma_vez_chega_ao_adaptador_e_nao_conta_como_recusa() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![permissao("p1", "editar")]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::AguardandoDev);
    b.ctrl
        .responder_pedido(&IdDePedido::novo("p1"), DecisaoDoPedido::PermitirUmaVez)
        .expect("responde");
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::TurnoEmAndamento);
    assert!(falso.chamadas().contains(&ChamadaFalsa::ResponderPedido(
        IdDePedido::novo("p1"),
        DecisaoDoPedido::PermitirUmaVez
    )));
}

#[test]
fn pedido_sem_opcao_de_permitir_so_aceita_recusa() {
    let falso =
        SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![EventoDaSessao::PedidoDePermissao {
            id: IdDePedido::novo("p1"),
            descricao: "editar".to_string(),
            publicacao_reconhecida: false,
            pode_permitir: false,
        }]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    let id = IdDePedido::novo("p1");
    assert_eq!(
        b.ctrl
            .responder_pedido(&id, DecisaoDoPedido::PermitirUmaVez),
        Err(ErroDoControlador::PermissaoIndisponivel)
    );
    // O pedido segue pendente e o adaptador não foi chamado.
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::AguardandoDev);
    assert!(
        !falso
            .chamadas()
            .iter()
            .any(|c| matches!(c, ChamadaFalsa::ResponderPedido(..)))
    );
    b.ctrl
        .responder_pedido(&id, DecisaoDoPedido::Recusar)
        .expect("recusar sempre é possível");
}

#[test]
fn responder_pedido_desconhecido_ou_fora_de_hora_e_erro() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![permissao("p1", "editar")]);
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&AMBOS);
    // Fora de AguardandoDev.
    assert!(matches!(
        b.ctrl
            .responder_pedido(&IdDePedido::novo("p1"), DecisaoDoPedido::Recusar),
        Err(ErroDoControlador::EstadoInvalido { .. })
    ));
    b.turno("x");
    assert_eq!(
        b.ctrl
            .responder_pedido(&IdDePedido::novo("outro"), DecisaoDoPedido::Recusar),
        Err(ErroDoControlador::PedidoDesconhecido(IdDePedido::novo(
            "outro"
        )))
    );
}

#[test]
fn pedido_fora_de_turno_e_recusado_sem_chegar_ao_dev() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    falso.emitir(permissao("intruso", "rodar algo"));
    b.bombear();
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
    assert!(b.eventos_do_dev().is_empty());
    assert!(falso.chamadas().contains(&ChamadaFalsa::ResponderPedido(
        IdDePedido::novo("intruso"),
        DecisaoDoPedido::Recusar
    )));
}

// === CA46: teto de recusas por turno ========================================

#[test]
fn tres_recusas_com_nova_tentativa_cancelam_o_turno() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_roteiro_de_turno(vec![permissao("p0", "rm -rf build")])
        .repetindo_pedido_apos_recusa("rm -rf build");
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("x");

    // 1ª e 2ª recusas: o harness tenta de novo e o dev vê o pedido novamente.
    for id in ["p0", "repetido-1"] {
        b.ctrl
            .responder_pedido(&IdDePedido::novo(id), DecisaoDoPedido::Recusar)
            .expect("recusa");
        b.bombear();
        assert_eq!(b.ctrl.estado(), EstadoDaSessao::AguardandoDev);
        assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 0);
    }
    // 3ª recusa: o turno é cancelado.
    b.ctrl
        .responder_pedido(&IdDePedido::novo("repetido-2"), DecisaoDoPedido::Recusar)
        .expect("recusa");
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 1);
    b.bombear();

    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
    assert_eq!(falso.encerramentos(), 0);
    let eventos = b.eventos_do_dev();
    assert!(eventos.contains(&fim(FimDeTurno::TetoDeRecusas)));
    // A 4ª tentativa, que chegou durante o cancelamento, não aparece ao dev.
    let pedidos_vistos = eventos
        .iter()
        .filter(|e| matches!(e, EventoDaSessao::PedidoDePermissao { .. }))
        .count();
    assert_eq!(pedidos_vistos, 3);
}

#[test]
fn permitir_nao_conta_e_o_contador_zera_a_cada_turno() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_roteiro_de_turno(vec![permissao("a0", "x")])
        .com_roteiro_de_turno(vec![permissao("b0", "x")])
        .repetindo_pedido_apos_recusa("x");
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("um");
    let recusar = |b: &mut Bancada, id: &str| {
        b.ctrl
            .responder_pedido(&IdDePedido::novo(id), DecisaoDoPedido::Recusar)
            .expect("recusa");
        b.bombear();
    };
    recusar(&mut b, "a0");
    recusar(&mut b, "repetido-1");
    // Duas recusas e uma permissão: não chega ao teto.
    b.ctrl
        .responder_pedido(
            &IdDePedido::novo("repetido-2"),
            DecisaoDoPedido::PermitirUmaVez,
        )
        .expect("permite");
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 0);
    falso.emitir(fim(FimDeTurno::Concluido));
    b.bombear();
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);

    // Turno novo: o contador recomeça. Duas recusas de novo não cancelam.
    b.turno("dois");
    recusar(&mut b, "b0");
    recusar(&mut b, "repetido-3");
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 0);
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::AguardandoDev);
}

#[test]
fn aprovacao_de_plano_indisponivel_recusada_sozinha_conta_no_teto() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![
        plano("pl1", false),
        plano("pl2", false),
        plano("pl3", false),
    ]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&SO_PLANO);
    b.turno("x");
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 1);
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
    assert!(b.eventos_do_dev().contains(&fim(FimDeTurno::TetoDeRecusas)));
}

#[test]
fn teto_de_recusas_e_configuravel() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_roteiro_de_turno(vec![permissao("p0", "x")])
        .repetindo_pedido_apos_recusa("x");
    let mut b = Bancada::nova(falso.clone());
    b.ctrl.configuracao.teto_de_recusas = 1;
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    b.ctrl
        .responder_pedido(&IdDePedido::novo("p0"), DecisaoDoPedido::Recusar)
        .expect("recusa");
    assert_eq!(falso.quantas(&ChamadaFalsa::CancelarTurno), 1);
}

// === CA47: troca de modo pelo dev ===========================================

#[test]
fn troca_para_categoria_da_lista_e_confirmada_antes_do_proximo_turno() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    assert_eq!(b.ctrl.modo_atual(), Some(Plano));

    b.ctrl.trocar_modo(Manual).expect("pede a troca");
    assert!(b.ctrl.aguardando_confirmacao_de_modo());
    // O modo antigo vale até a confirmação, e o turno não sai nesse intervalo.
    assert_eq!(b.ctrl.modo_atual(), Some(Plano));
    assert_eq!(
        b.ctrl.enviar_turno("oi"),
        Err(ErroDoControlador::AguardandoConfirmacaoDoModo)
    );
    b.bombear();
    assert_eq!(b.ctrl.modo_atual(), Some(Manual));
    assert!(!b.ctrl.aguardando_confirmacao_de_modo());
    assert!(b.recebeu(&NotificacaoDaSessao::ModoConfirmado(Manual)));
    assert!(falso.chamadas().contains(&ChamadaFalsa::FixarModo(Manual)));
    b.turno("agora vai");
}

#[test]
fn troca_so_aceita_categoria_da_lista_daquele_harness() {
    // (lista de permitidos, categoria pedida, esperado ok)
    let casos: [(&[CategoriaDeModo], CategoriaDeModo, bool); 7] = [
        (&[Plano, Manual, SomenteLeitura], Manual, true),
        (&[Plano, Manual, SomenteLeitura], SomenteLeitura, true),
        (&[Plano, Manual], SomenteLeitura, false),
        (&[Plano], Manual, false),
        (&[Plano], SomenteLeitura, false),
        (&[Manual, SomenteLeitura], Plano, false),
        (&[Manual, SomenteLeitura], SomenteLeitura, true),
    ];
    for (lista, alvo, ok) in casos {
        let falso = SessaoDeAgentFalsa::nova();
        let mut b = Bancada::nova(falso.clone());
        b.abrir_pronta(lista);
        let antes = falso.chamadas().len();
        let resultado = b.ctrl.trocar_modo(alvo);
        if ok {
            assert_eq!(resultado, Ok(()), "lista {lista:?}, alvo {alvo:?}");
            b.bombear();
            assert_eq!(b.ctrl.modo_atual(), Some(alvo));
        } else {
            assert_eq!(
                resultado,
                Err(ErroDoControlador::CategoriaNaoPermitida(alvo)),
                "lista {lista:?}, alvo {alvo:?}"
            );
            // Nada foi pedido ao harness e a sessão segue de pé.
            assert_eq!(falso.chamadas().len(), antes);
            assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
        }
    }
}

#[test]
fn troca_durante_o_turno_e_bloqueada() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![permissao("p1", "editar")]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    let antes = falso.chamadas().len();
    b.turno("x");
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::AguardandoDev);
    assert_eq!(
        b.ctrl.trocar_modo(Manual),
        Err(ErroDoControlador::TrocaDuranteTurno)
    );
    b.ctrl
        .responder_pedido(&IdDePedido::novo("p1"), DecisaoDoPedido::PermitirUmaVez)
        .expect("responde");
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::TurnoEmAndamento);
    assert_eq!(
        b.ctrl.trocar_modo(Manual),
        Err(ErroDoControlador::TrocaDuranteTurno)
    );
    // Só o turno e a resposta chegaram ao harness: nenhuma troca.
    let novas = &falso.chamadas()[antes..];
    assert!(
        !novas
            .iter()
            .any(|c| matches!(c, ChamadaFalsa::FixarModo(_)))
    );
}

#[test]
fn confirmacao_da_troca_que_nao_vem_encerra_a_sessao() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    // Daqui em diante o harness aceita o pedido e não anuncia o modo.
    let _ = falso
        .clone()
        .com_comportamento_do_modo(ComportamentoDoModo::NaoConfirma);
    b.ctrl.trocar_modo(Manual).expect("pede");
    b.bombear();
    b.avancar(PRAZO_DE_CONFIRMACAO_DO_MODO);
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::ModoNaoConfirmado)
    );
    assert_eq!(falso.encerramentos(), 1);
}

#[test]
fn fixar_modo_recusado_na_troca_encerra_a_sessao() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    let _ = falso
        .clone()
        .com_comportamento_do_modo(ComportamentoDoModo::Recusa(ErroDeSessao::Recusado(
            "não aceito".to_string(),
        )));
    assert_eq!(
        b.ctrl.trocar_modo(Manual),
        Err(ErroDoControlador::SessaoEncerrada(
            MotivoDeEncerramento::ModoNaoConfirmado
        ))
    );
    assert_eq!(falso.encerramentos(), 1);
}

#[test]
fn trocar_para_o_modo_atual_e_recusado_sem_chamar_o_harness() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    assert_eq!(
        b.ctrl.trocar_modo(Plano),
        Err(ErroDoControlador::JaEstaNesseModo)
    );
    assert_eq!(falso.quantas(&ChamadaFalsa::FixarModo(Plano)), 1);
}

#[test]
fn trocar_modo_antes_de_abrir_ou_depois_de_encerrar_e_erro() {
    let mut b = Bancada::nova(SessaoDeAgentFalsa::nova());
    assert!(matches!(
        b.ctrl.trocar_modo(Manual),
        Err(ErroDoControlador::EstadoInvalido { .. })
    ));
    b.abrir_pronta(&AMBOS);
    b.ctrl.encerrar(OrigemDoEncerramento::PeloDev);
    assert_eq!(
        b.ctrl.trocar_modo(Manual),
        Err(ErroDoControlador::SessaoEncerrada(
            MotivoDeEncerramento::PeloDev
        ))
    );
}

// === CA48: troca de modo pelo harness encerra ===============================

#[test]
fn troca_pelo_harness_para_modo_da_lista_encerra() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    falso.emitir(modo_informado(Some(Manual)));
    b.bombear();
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::TrocaDeModoPeloHarness)
    );
    assert_eq!(falso.encerramentos(), 1);
}

#[test]
fn troca_pelo_harness_para_modo_fora_da_lista_encerra() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    falso.emitir(modo_informado(None));
    b.bombear();
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::TrocaDeModoPeloHarness)
    );
    assert_eq!(falso.encerramentos(), 1);
}

#[test]
fn troca_pelo_harness_durante_o_turno_tambem_encerra() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    falso.emitir(modo_informado(Some(SomenteLeitura)));
    b.bombear();
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::TrocaDeModoPeloHarness)
    );
}

#[test]
fn harness_que_troca_sozinho_por_roteiro_do_turno_encerra() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![
        modo_informado(Some(Manual)),
        fim(FimDeTurno::Concluido),
    ]);
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::TrocaDeModoPeloHarness)
    );
}

#[test]
fn repetir_o_modo_atual_nao_e_troca() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    falso.emitir(modo_informado(Some(Plano)));
    b.bombear();
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
}

#[test]
fn modo_diferente_do_pedido_durante_a_troca_do_dev_encerra() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&[Plano, Manual, SomenteLeitura]);
    let _ = falso
        .clone()
        .com_comportamento_do_modo(ComportamentoDoModo::ConfirmaOutro(Some(SomenteLeitura)));
    b.ctrl.trocar_modo(Manual).expect("pede");
    b.bombear();
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::TrocaDeModoPeloHarness)
    );
}

// === CA49: aprovação de plano volta ao Manual ===============================

#[test]
fn aprovar_o_plano_fixa_e_confirma_o_manual() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![plano("pl1", true)]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    assert_eq!(b.ctrl.modo_atual(), Some(Plano));
    b.turno("planeje");

    // A aprovação aparece como evento próprio, com o plano, e fica pendente.
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::AguardandoDev);
    assert!(b.eventos_do_dev().iter().any(|e| matches!(
        e,
        EventoDaSessao::AprovacaoDePlano { plano, disponivel: true, .. } if plano.contains("editar")
    )));

    b.ctrl
        .responder_plano(&IdDePedido::novo("pl1"), true)
        .expect("aprova");
    assert!(b.ctrl.aguardando_confirmacao_de_modo());
    b.bombear();
    assert_eq!(b.ctrl.modo_atual(), Some(Manual));
    assert!(!b.ctrl.aguardando_confirmacao_de_modo());
    assert!(b.recebeu(&NotificacaoDaSessao::ModoConfirmado(Manual)));
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::TurnoEmAndamento);
    assert!(
        falso
            .chamadas()
            .contains(&ChamadaFalsa::ResponderPlano(IdDePedido::novo("pl1"), true))
    );
    // Depois do turno, a sessão fica no Manual.
    falso.emitir(fim(FimDeTurno::Concluido));
    b.bombear();
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
    assert_eq!(b.ctrl.modo_atual(), Some(Manual));
}

#[test]
fn aprovacao_cujo_manual_nao_e_confirmado_encerra() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_roteiro_de_turno(vec![plano("pl1", true)])
        .aprovacao_leva_a(None);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("planeje");
    b.ctrl
        .responder_plano(&IdDePedido::novo("pl1"), true)
        .expect("aprova");
    b.bombear();
    b.avancar(PRAZO_DE_CONFIRMACAO_DO_MODO);
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::ModoNaoConfirmado)
    );
    assert_eq!(falso.encerramentos(), 1);
}

#[test]
fn aprovacao_que_leva_a_outro_modo_encerra_como_troca_pelo_harness() {
    let falso = SessaoDeAgentFalsa::nova()
        .com_roteiro_de_turno(vec![plano("pl1", true)])
        .aprovacao_leva_a(Some(SomenteLeitura));
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&[Plano, Manual, SomenteLeitura]);
    b.turno("planeje");
    b.ctrl
        .responder_plano(&IdDePedido::novo("pl1"), true)
        .expect("aprova");
    b.bombear();
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::TrocaDeModoPeloHarness)
    );
}

#[test]
fn sem_manual_na_lista_a_aprovacao_fica_indisponivel() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![plano("pl1", true)]);
    let mut b = Bancada::nova(falso.clone());
    // Só Plano (harness sem Manual): o adaptador diz que a aprovação está
    // disponível, mas o controlador não a oferece.
    b.abrir_pronta(&SO_PLANO);
    b.turno("planeje");
    assert!(b.eventos_do_dev().iter().any(|e| matches!(
        e,
        EventoDaSessao::AprovacaoDePlano {
            disponivel: false,
            ..
        }
    )));
    // Recusada sozinha; o dev não tem nada a decidir e o modo segue Plano.
    assert!(falso.chamadas().contains(&ChamadaFalsa::ResponderPlano(
        IdDePedido::novo("pl1"),
        false
    )));
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::TurnoEmAndamento);
    assert_eq!(b.ctrl.modo_atual(), Some(Plano));
    assert!(!b.ctrl.aguardando_confirmacao_de_modo());
    assert_eq!(
        b.ctrl.responder_plano(&IdDePedido::novo("pl1"), true),
        Err(ErroDoControlador::EstadoInvalido {
            acao: "responder à aprovação do plano",
            estado: EstadoDaSessao::TurnoEmAndamento
        })
    );
}

#[test]
fn aprovacao_indisponivel_pelo_adaptador_tambem_e_recusada_sozinha() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![plano("pl1", false)]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("planeje");
    assert!(falso.chamadas().contains(&ChamadaFalsa::ResponderPlano(
        IdDePedido::novo("pl1"),
        false
    )));
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::TurnoEmAndamento);
}

#[test]
fn recusar_o_plano_mantem_o_plano() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![plano("pl1", true)]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("planeje");
    b.ctrl
        .responder_plano(&IdDePedido::novo("pl1"), false)
        .expect("recusa");
    b.bombear();
    assert_eq!(b.ctrl.modo_atual(), Some(Plano));
    assert!(!b.ctrl.aguardando_confirmacao_de_modo());
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::TurnoEmAndamento);
}

#[test]
fn pedido_de_plano_fora_do_modo_plano_nao_e_aprovavel() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![plano("pl1", true)]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&SO_MANUAL);
    b.turno("x");
    assert!(b.eventos_do_dev().iter().any(|e| matches!(
        e,
        EventoDaSessao::AprovacaoDePlano {
            disponivel: false,
            ..
        }
    )));
    assert_eq!(b.ctrl.modo_atual(), Some(Manual));
}

#[test]
fn responder_plano_com_id_de_permissao_e_erro() {
    let falso = SessaoDeAgentFalsa::nova().com_roteiro_de_turno(vec![permissao("p1", "editar")]);
    let mut b = Bancada::nova(falso);
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    assert_eq!(
        b.ctrl.responder_plano(&IdDePedido::novo("p1"), true),
        Err(ErroDoControlador::PedidoDesconhecido(IdDePedido::novo(
            "p1"
        )))
    );
}

// === Falha de infraestrutura e encerramento =================================

#[test]
fn proxy_fora_do_ar_encerra_com_falha_do_isolamento_de_rede() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    b.turno("x");
    falso.emitir(EventoDaSessao::FalhaDeInfraestrutura {
        origem: OrigemDaFalha::IsolamentoDeRede,
        detalhe: "a thread aceitadora do proxy terminou".to_string(),
    });
    b.bombear();
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::FalhaDoIsolamentoDeRede)
    );
    assert_eq!(falso.encerramentos(), 1);
    assert!(!b.trava.esta_ocupada());
    // O dev vê o detalhe e o motivo distinto de falha do harness.
    assert!(b.eventos_do_dev().iter().any(|e| matches!(
        e,
        EventoDaSessao::FalhaDeInfraestrutura {
            origem: OrigemDaFalha::IsolamentoDeRede,
            ..
        }
    )));
    assert!(b.recebeu(&NotificacaoDaSessao::EstadoMudou(
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::FalhaDoIsolamentoDeRede)
    )));
}

#[test]
fn processo_do_harness_morto_encerra_com_falha_do_harness() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    falso.emitir(EventoDaSessao::FalhaDeInfraestrutura {
        origem: OrigemDaFalha::Harness,
        detalhe: "o processo terminou".to_string(),
    });
    b.bombear();
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::FalhaDoHarness)
    );
}

#[test]
fn cada_forma_de_encerrar_registra_o_motivo_e_chama_o_adaptador_uma_vez() {
    for (origem, motivo) in [
        (OrigemDoEncerramento::PeloDev, MotivoDeEncerramento::PeloDev),
        (
            OrigemDoEncerramento::JanelaFechada,
            MotivoDeEncerramento::JanelaFechada,
        ),
        (
            OrigemDoEncerramento::AppEncerrado,
            MotivoDeEncerramento::AppEncerrado,
        ),
    ] {
        let falso = SessaoDeAgentFalsa::nova();
        let mut b = Bancada::nova(falso.clone());
        b.abrir_pronta(&AMBOS);
        b.turno("x");
        b.ctrl.encerrar(origem);
        assert_eq!(b.ctrl.estado(), EstadoDaSessao::Encerrada(motivo));
        assert_eq!(falso.encerramentos(), 1);
        assert!(!b.trava.esta_ocupada());
    }
}

#[test]
fn encerrar_e_idempotente_e_repete_o_relatorio() {
    let sobra = ProcessoRestante {
        pid: 4242,
        nome: "sleep".to_string(),
    };
    let falso = SessaoDeAgentFalsa::nova().com_relatorio_de_encerramento(vec![sobra.clone()]);
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    let r1 = b.ctrl.encerrar(OrigemDoEncerramento::PeloDev);
    let r2 = b.ctrl.encerrar(OrigemDoEncerramento::AppEncerrado);
    assert_eq!(r1.processos_restantes, vec![sobra]);
    assert_eq!(r1, r2);
    assert_eq!(falso.encerramentos(), 1);
    // O primeiro motivo é o que vale.
    assert_eq!(
        b.ctrl.estado(),
        EstadoDaSessao::Encerrada(MotivoDeEncerramento::PeloDev)
    );
    assert!(b.recebeu(&NotificacaoDaSessao::Relatorio(r1)));
}

#[test]
fn tentativa_de_publicacao_avisa_uma_vez_por_sessao() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::nova(falso.clone());
    b.abrir_pronta(&AMBOS);
    falso.emitir(EventoDaSessao::TentativaDePublicacao);
    falso.emitir(EventoDaSessao::TentativaDePublicacao);
    b.bombear();
    let avisos = b
        .eventos_do_dev()
        .iter()
        .filter(|e| **e == EventoDaSessao::TentativaDePublicacao)
        .count();
    assert_eq!(avisos, 1);
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
}

// === CA64: consumo ligado ao envio de turnos ================================

#[test]
fn cem_turnos_passam_o_centesimo_primeiro_bloqueia_e_a_meia_noite_libera() {
    let falso = SessaoDeAgentFalsa::nova();
    let relogio = relogio_inicial();
    let mut b = Bancada::configurada(
        falso.clone(),
        relogio.clone(),
        ArmazenamentoDeConsumoEmMemoria::nova(),
        TravaDeSessaoUnica::nova(),
        ModoDeAutenticacao::EnderecoEChave,
        Some(LimiteDiario::padrao().valor()),
    );
    b.abrir_pronta(&AMBOS);
    for i in 1..=100 {
        b.turno(&format!("turno {i}"));
        falso.emitir(fim(FimDeTurno::Concluido));
        b.bombear();
        assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
    }
    let retomada = InstanteLocal::inicio_do_dia(DiaLocal::novo(2026, 12, 10).expect("dia"));
    // A pausa foi avisada junto com o 100º turno.
    assert!(b.recebeu(&NotificacaoDaSessao::ConsumoEmPausa { retomada }));
    assert_eq!(
        b.ctrl.estado_do_consumo().expect("consumo").turnos_hoje,
        100
    );

    // O 101º é bloqueado, com o horário de retomada, sem tocar o harness.
    let enviados = |f: &SessaoDeAgentFalsa| {
        f.chamadas()
            .iter()
            .filter(|c| matches!(c, ChamadaFalsa::EnviarTurno(_)))
            .count()
    };
    assert_eq!(enviados(&falso), 100);
    assert_eq!(
        b.ctrl.enviar_turno("turno 101"),
        Err(ErroDoControlador::ConsumoEmPausa { retomada })
    );
    assert_eq!(enviados(&falso), 100);
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
    assert_eq!(
        b.ctrl
            .estado_do_consumo()
            .expect("consumo")
            .pausa
            .map(|p| p.retomada),
        Some(retomada)
    );

    // Mesmo com a hora andando até a véspera da meia-noite, segue bloqueado.
    relogio.avancar(Duration::from_secs(13 * 3600 + 59 * 60 + 59));
    assert!(matches!(
        b.ctrl.enviar_turno("ainda não"),
        Err(ErroDoControlador::ConsumoEmPausa { .. })
    ));
    // À meia-noite local, volta.
    relogio.avancar(Duration::from_secs(1));
    b.turno("novo dia");
    assert_eq!(enviados(&falso), 101);
    assert_eq!(b.ctrl.estado_do_consumo().expect("consumo").turnos_hoje, 1);
}

#[test]
fn reinicio_do_app_preserva_a_contagem_do_dia() {
    let armazenamento = ArmazenamentoDeConsumoEmMemoria::nova();
    let relogio = relogio_inicial();
    {
        let falso = SessaoDeAgentFalsa::nova();
        let mut b = Bancada::configurada(
            falso.clone(),
            relogio.clone(),
            armazenamento.clone(),
            TravaDeSessaoUnica::nova(),
            ModoDeAutenticacao::EnderecoEChave,
            Some(2),
        );
        b.abrir_pronta(&AMBOS);
        b.turno("um");
        falso.emitir(fim(FimDeTurno::Concluido));
        b.bombear();
        b.turno("dois");
    }
    // App reiniciado: sessão nova sobre o mesmo armazenamento.
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::configurada(
        falso,
        relogio,
        armazenamento,
        TravaDeSessaoUnica::nova(),
        ModoDeAutenticacao::EnderecoEChave,
        Some(2),
    );
    b.abrir_pronta(&AMBOS);
    assert!(matches!(
        b.ctrl.enviar_turno("três"),
        Err(ErroDoControlador::ConsumoEmPausa { .. })
    ));
}

#[test]
fn consumo_que_nao_pode_ser_conferido_nao_envia_o_turno() {
    let falso = SessaoDeAgentFalsa::nova();
    let armazenamento = ArmazenamentoDeConsumoEmMemoria::nova();
    let mut b = Bancada::configurada(
        falso.clone(),
        relogio_inicial(),
        armazenamento.clone(),
        TravaDeSessaoUnica::nova(),
        ModoDeAutenticacao::EnderecoEChave,
        Some(100),
    );
    b.abrir_pronta(&AMBOS);
    armazenamento.falhar(true);
    assert!(matches!(
        b.ctrl.enviar_turno("oi"),
        Err(ErroDoControlador::ConsumoIndisponivel(_))
    ));
    assert!(
        !falso
            .chamadas()
            .iter()
            .any(|c| matches!(c, ChamadaFalsa::EnviarTurno(_)))
    );
    assert_eq!(b.ctrl.estado(), EstadoDaSessao::Pronta);
}

#[test]
fn login_oficial_sem_limite_nao_pausa() {
    let falso = SessaoDeAgentFalsa::nova();
    let mut b = Bancada::configurada(
        falso.clone(),
        relogio_inicial(),
        ArmazenamentoDeConsumoEmMemoria::nova(),
        TravaDeSessaoUnica::nova(),
        ModoDeAutenticacao::LoginOficial,
        None,
    );
    b.abrir_pronta(&AMBOS);
    for _ in 0..120 {
        b.turno("x");
        falso.emitir(fim(FimDeTurno::Concluido));
        b.bombear();
    }
    assert!(b.ctrl.estado_do_consumo().expect("consumo").pausa.is_none());
}

// === Sem tipo de protocolo no núcleo ========================================

#[test]
fn trava_de_sessao_unica_e_exclusiva() {
    let trava = TravaDeSessaoUnica::nova();
    let guarda = trava.adquirir().expect("livre");
    assert!(trava.adquirir().is_none());
    assert!(trava.esta_ocupada());
    drop(guarda);
    assert!(!trava.esta_ocupada());
    assert!(trava.adquirir().is_some());
}
