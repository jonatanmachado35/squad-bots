//! Consumo contado pelo app (CA64, spec seção 7).
//!
//! O app conta os **turnos enviados pelo dev**, por projeto e por dia local,
//! contra um limite diário (inicial: 100). Ao atingir, o projeto entra em
//! pausa: nenhuma mensagem nova é enviada até a meia-noite local. O limite é
//! obrigatório no modo endereço e chave e nenhuma configuração de provedor o
//! aumenta ou desliga; no login oficial o dev pode removê-lo.
//!
//! O módulo não conhece calendário do sistema nem banco: o "agora" vem da
//! porta [`Relogio`] e a contagem fica atrás de [`ArmazenamentoDeConsumo`]
//! (em memória nos testes; SQLite na SD-09).

use std::fmt;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

use crate::projeto::{IdDeProjeto, ModoDeAutenticacao};

/// Limite diário inicial de turnos por projeto (resposta do dono à pergunta 1).
pub const LIMITE_DIARIO_PADRAO: u32 = 100;

const SEGUNDOS_POR_DIA: u32 = 86_400;

/// Dia do calendário no fuso local do dev (sem fuso embutido: o adaptador do
/// relógio converte o instante do sistema para a data local).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DiaLocal {
    ano: i32,
    mes: u8,
    dia: u8,
}

fn bissexto(ano: i32) -> bool {
    (ano % 4 == 0 && ano % 100 != 0) || ano % 400 == 0
}

fn dias_no_mes(ano: i32, mes: u8) -> u8 {
    match mes {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if bissexto(ano) => 29,
        2 => 28,
        _ => 0,
    }
}

impl DiaLocal {
    /// Cria um dia válido; `None` se o mês ou o dia não existem.
    pub fn novo(ano: i32, mes: u8, dia: u8) -> Option<Self> {
        if (1..=12).contains(&mes) && dia >= 1 && dia <= dias_no_mes(ano, mes) {
            Some(Self { ano, mes, dia })
        } else {
            None
        }
    }

    pub fn ano(&self) -> i32 {
        self.ano
    }

    pub fn mes(&self) -> u8 {
        self.mes
    }

    pub fn dia(&self) -> u8 {
        self.dia
    }

    /// O dia seguinte (virada de mês, de ano e ano bissexto incluídos).
    pub fn seguinte(self) -> Self {
        if self.dia < dias_no_mes(self.ano, self.mes) {
            Self {
                dia: self.dia + 1,
                ..self
            }
        } else if self.mes < 12 {
            Self {
                mes: self.mes + 1,
                dia: 1,
                ..self
            }
        } else {
            Self {
                ano: self.ano + 1,
                mes: 1,
                dia: 1,
            }
        }
    }
}

impl fmt::Display for DiaLocal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.ano, self.mes, self.dia)
    }
}

/// Instante no relógio de parede local: dia mais segundos desde a meia-noite.
///
/// A ordem derivada é cronológica. Dias com mudança de horário de verão não
/// são tratados à parte: o app só precisa de "meia-noite do dia seguinte".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InstanteLocal {
    dia: DiaLocal,
    segundo_do_dia: u32,
}

impl InstanteLocal {
    /// Cria um instante válido; `None` se hora, minuto ou segundo estão fora
    /// da faixa.
    pub fn novo(dia: DiaLocal, hora: u8, minuto: u8, segundo: u8) -> Option<Self> {
        if hora < 24 && minuto < 60 && segundo < 60 {
            Some(Self {
                dia,
                segundo_do_dia: u32::from(hora) * 3600
                    + u32::from(minuto) * 60
                    + u32::from(segundo),
            })
        } else {
            None
        }
    }

    /// 00:00:00 do dia dado.
    pub fn inicio_do_dia(dia: DiaLocal) -> Self {
        Self {
            dia,
            segundo_do_dia: 0,
        }
    }

    pub fn dia(&self) -> DiaLocal {
        self.dia
    }

    /// Soma segundos inteiros (a parte fracionária da duração é ignorada).
    pub fn somar(self, duracao: Duration) -> Self {
        let total = u64::from(self.segundo_do_dia) + duracao.as_secs();
        let dias = total / u64::from(SEGUNDOS_POR_DIA);
        // O resto é menor que 86400, cabe em u32.
        let resto = u32::try_from(total % u64::from(SEGUNDOS_POR_DIA)).unwrap_or(0);
        let mut dia = self.dia;
        for _ in 0..dias {
            dia = dia.seguinte();
        }
        Self {
            dia,
            segundo_do_dia: resto,
        }
    }
}

impl fmt::Display for InstanteLocal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = self.segundo_do_dia;
        write!(
            f,
            "{} {:02}:{:02}:{:02}",
            self.dia,
            s / 3600,
            (s % 3600) / 60,
            s % 60
        )
    }
}

/// Porta do relógio. Existe para o domínio não depender do sistema e para os
/// testes controlarem o tempo.
pub trait Relogio: Send + Sync {
    /// Data e hora no fuso local do dev.
    fn agora_local(&self) -> InstanteLocal;

    /// Tempo monotônico desde uma origem qualquer (só diferenças importam).
    /// Usado para prazos: confirmação de modo, cancelamento e inatividade.
    fn monotonico(&self) -> Duration;
}

/// Falha do armazenamento de consumo, sempre com texto legível.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroDeArmazenamento(pub String);

impl fmt::Display for ErroDeArmazenamento {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "armazenamento de consumo: {}", self.0)
    }
}

impl std::error::Error for ErroDeArmazenamento {}

/// Porta da contagem de turnos por projeto e dia local.
///
/// A implementação real (SQLite, SD-09) tem de preservar a contagem entre
/// reinícios do app.
pub trait ArmazenamentoDeConsumo: Send {
    /// Turnos já contados para o projeto naquele dia (zero se nenhum).
    fn turnos_do_dia(
        &self,
        projeto: &IdDeProjeto,
        dia: DiaLocal,
    ) -> Result<u32, ErroDeArmazenamento>;

    /// Soma um turno e devolve o total do dia depois da soma.
    fn registrar_turno(
        &mut self,
        projeto: &IdDeProjeto,
        dia: DiaLocal,
    ) -> Result<u32, ErroDeArmazenamento>;
}

/// Limite diário de turnos, sempre maior que zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimiteDiario(NonZeroU32);

impl LimiteDiario {
    pub fn novo(valor: u32) -> Option<Self> {
        NonZeroU32::new(valor).map(Self)
    }

    /// O limite inicial do produto (100).
    pub fn padrao() -> Self {
        Self(NonZeroU32::MIN.saturating_add(LIMITE_DIARIO_PADRAO - 1))
    }

    pub fn valor(&self) -> u32 {
        self.0.get()
    }
}

/// Erros da regra de consumo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDeConsumo {
    /// Modo endereço e chave sem limite: o limite é obrigatório (CA64).
    LimiteObrigatorio,
    /// Limite zero não faz sentido: bloquearia o projeto para sempre.
    LimiteZero,
    /// O limite do dia foi atingido; o projeto está em pausa até `retomada`.
    LimiteAtingido { retomada: InstanteLocal },
    /// O armazenamento falhou. Falha fecha: sem saber a contagem, o turno não
    /// é enviado.
    Armazenamento(ErroDeArmazenamento),
}

impl fmt::Display for ErroDeConsumo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LimiteObrigatorio => {
                f.write_str("O modo endereço e chave exige um limite diário de turnos.")
            }
            Self::LimiteZero => {
                f.write_str("O limite diário de turnos precisa ser maior que zero.")
            }
            Self::LimiteAtingido { retomada } => write!(
                f,
                "Limite diário de turnos atingido. O projeto volta a aceitar mensagens em {retomada}."
            ),
            Self::Armazenamento(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ErroDeConsumo {}

/// Limite configurado de um projeto, já validado contra o modo de autenticação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConfiguracaoDeConsumo {
    limite: Option<LimiteDiario>,
}

impl ConfiguracaoDeConsumo {
    /// Valida o limite configurado.
    ///
    /// - Endereço e chave: obrigatório e maior que zero.
    /// - Login oficial: pode ser `None` (o dev removeu o limite); se vier, tem
    ///   de ser maior que zero.
    pub fn validar(modo: ModoDeAutenticacao, limite: Option<u32>) -> Result<Self, ErroDeConsumo> {
        match (modo, limite) {
            (_, Some(0)) => Err(ErroDeConsumo::LimiteZero),
            (ModoDeAutenticacao::EnderecoEChave, None) => Err(ErroDeConsumo::LimiteObrigatorio),
            (_, valor) => Ok(Self {
                limite: valor.and_then(LimiteDiario::novo),
            }),
        }
    }

    pub fn limite(&self) -> Option<LimiteDiario> {
        self.limite
    }
}

/// Pausa por limite atingido, visível ao dev com o horário de retomada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PausaDoConsumo {
    pub retomada: InstanteLocal,
}

/// Retrato do consumo de um projeto no dia local atual.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EstadoDoConsumo {
    pub dia: DiaLocal,
    pub turnos_hoje: u32,
    pub limite: Option<LimiteDiario>,
    /// `Some` quando o limite foi atingido: a próxima mensagem é bloqueada.
    pub pausa: Option<PausaDoConsumo>,
}

/// Contador de turnos de um projeto.
pub struct ControleDeConsumo {
    projeto: IdDeProjeto,
    configuracao: ConfiguracaoDeConsumo,
    armazenamento: Box<dyn ArmazenamentoDeConsumo>,
    relogio: Arc<dyn Relogio>,
}

impl ControleDeConsumo {
    pub fn novo(
        projeto: IdDeProjeto,
        configuracao: ConfiguracaoDeConsumo,
        armazenamento: Box<dyn ArmazenamentoDeConsumo>,
        relogio: Arc<dyn Relogio>,
    ) -> Self {
        Self {
            projeto,
            configuracao,
            armazenamento,
            relogio,
        }
    }

    fn montar_estado(&self, dia: DiaLocal, usados: u32) -> EstadoDoConsumo {
        let limite = self.configuracao.limite();
        let pausa = limite
            .filter(|l| usados >= l.valor())
            .map(|_| PausaDoConsumo {
                retomada: InstanteLocal::inicio_do_dia(dia.seguinte()),
            });
        EstadoDoConsumo {
            dia,
            turnos_hoje: usados,
            limite,
            pausa,
        }
    }

    /// Consumo do dia local atual, sem alterar a contagem.
    pub fn estado(&self) -> Result<EstadoDoConsumo, ErroDeConsumo> {
        let dia = self.relogio.agora_local().dia();
        let usados = self
            .armazenamento
            .turnos_do_dia(&self.projeto, dia)
            .map_err(ErroDeConsumo::Armazenamento)?;
        Ok(self.montar_estado(dia, usados))
    }

    /// Conta um turno. Se o limite do dia já foi atingido, não conta e devolve
    /// [`ErroDeConsumo::LimiteAtingido`] com o horário de retomada (a
    /// meia-noite local seguinte). O estado devolvido já mostra a pausa
    /// quando este turno foi o último permitido do dia.
    pub fn registrar_turno(&mut self) -> Result<EstadoDoConsumo, ErroDeConsumo> {
        let atual = self.estado()?;
        if let Some(pausa) = atual.pausa {
            return Err(ErroDeConsumo::LimiteAtingido {
                retomada: pausa.retomada,
            });
        }
        let total = self
            .armazenamento
            .registrar_turno(&self.projeto, atual.dia)
            .map_err(ErroDeConsumo::Armazenamento)?;
        Ok(self.montar_estado(atual.dia, total))
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::falsos::{ArmazenamentoDeConsumoEmMemoria, RelogioFalso};

    fn dia(ano: i32, mes: u8, d: u8) -> DiaLocal {
        DiaLocal::novo(ano, mes, d).expect("data de teste válida")
    }

    fn instante(ano: i32, mes: u8, d: u8, h: u8, m: u8, s: u8) -> InstanteLocal {
        InstanteLocal::novo(dia(ano, mes, d), h, m, s).expect("instante de teste válido")
    }

    #[test]
    fn dia_seguinte_cobre_virada_de_mes_ano_e_bissexto() {
        assert_eq!(dia(2026, 12, 9).seguinte(), dia(2026, 12, 10));
        assert_eq!(dia(2026, 1, 31).seguinte(), dia(2026, 2, 1));
        assert_eq!(dia(2026, 12, 31).seguinte(), dia(2027, 1, 1));
        assert_eq!(dia(2028, 2, 28).seguinte(), dia(2028, 2, 29));
        assert_eq!(dia(2028, 2, 29).seguinte(), dia(2028, 3, 1));
        assert_eq!(dia(2027, 2, 28).seguinte(), dia(2027, 3, 1));
        assert_eq!(dia(2100, 2, 28).seguinte(), dia(2100, 3, 1));
        assert_eq!(dia(2000, 2, 28).seguinte(), dia(2000, 2, 29));
        assert_eq!(dia(2026, 4, 30).seguinte(), dia(2026, 5, 1));
    }

    #[test]
    fn data_invalida_e_recusada() {
        assert!(DiaLocal::novo(2026, 13, 1).is_none());
        assert!(DiaLocal::novo(2026, 0, 1).is_none());
        assert!(DiaLocal::novo(2026, 2, 29).is_none());
        assert!(DiaLocal::novo(2026, 4, 31).is_none());
        assert!(InstanteLocal::novo(dia(2026, 1, 1), 24, 0, 0).is_none());
        assert!(InstanteLocal::novo(dia(2026, 1, 1), 0, 60, 0).is_none());
    }

    #[test]
    fn somar_atravessa_a_meia_noite() {
        let i = instante(2026, 12, 31, 23, 59, 59);
        assert_eq!(
            i.somar(Duration::from_secs(1)),
            InstanteLocal::inicio_do_dia(dia(2027, 1, 1))
        );
        assert_eq!(
            i.somar(Duration::from_secs(86_400 * 2)),
            instante(2027, 1, 2, 23, 59, 59)
        );
        assert_eq!(format!("{i}"), "2026-12-31 23:59:59");
    }

    #[test]
    fn ordem_dos_instantes_e_cronologica() {
        assert!(instante(2026, 12, 31, 23, 59, 59) < instante(2027, 1, 1, 0, 0, 0));
        assert!(instante(2026, 12, 9, 9, 0, 0) < instante(2026, 12, 9, 9, 0, 1));
    }

    fn controle(
        relogio: &RelogioFalso,
        armazenamento: &ArmazenamentoDeConsumoEmMemoria,
        modo: ModoDeAutenticacao,
        limite: Option<u32>,
    ) -> ControleDeConsumo {
        ControleDeConsumo::novo(
            IdDeProjeto::novo("p1"),
            ConfiguracaoDeConsumo::validar(modo, limite).expect("configuração válida"),
            Box::new(armazenamento.clone()),
            Arc::new(relogio.clone()),
        )
    }

    // CA64: 100 turnos passam, o 101º bloqueia, com pausa e retomada à
    // meia-noite local.
    #[test]
    fn cem_turnos_passam_e_o_centesimo_primeiro_bloqueia() {
        let relogio = RelogioFalso::em(instante(2026, 12, 9, 15, 30, 0));
        let arm = ArmazenamentoDeConsumoEmMemoria::nova();
        let mut c = controle(
            &relogio,
            &arm,
            ModoDeAutenticacao::LoginOficial,
            Some(LIMITE_DIARIO_PADRAO),
        );
        for i in 1..=100u32 {
            let estado = c.registrar_turno().expect("turno dentro do limite");
            assert_eq!(estado.turnos_hoje, i);
            // A pausa só aparece com o 100º.
            assert_eq!(estado.pausa.is_some(), i == 100);
        }
        let retomada = instante(2026, 12, 10, 0, 0, 0);
        assert_eq!(
            c.registrar_turno(),
            Err(ErroDeConsumo::LimiteAtingido { retomada })
        );
        // O bloqueio não conta turno.
        assert_eq!(c.estado().expect("estado").turnos_hoje, 100);
        assert_eq!(
            c.estado().expect("estado").pausa,
            Some(PausaDoConsumo { retomada })
        );
    }

    #[test]
    fn retomada_a_meia_noite_local_zera_a_contagem() {
        let relogio = RelogioFalso::em(instante(2026, 12, 31, 23, 59, 58));
        let arm = ArmazenamentoDeConsumoEmMemoria::nova();
        let mut c = controle(&relogio, &arm, ModoDeAutenticacao::EnderecoEChave, Some(2));
        c.registrar_turno().expect("1");
        c.registrar_turno().expect("2");
        let retomada = instante(2027, 1, 1, 0, 0, 0);
        assert_eq!(
            c.registrar_turno(),
            Err(ErroDeConsumo::LimiteAtingido { retomada })
        );
        // Um segundo antes da meia-noite ainda bloqueado.
        relogio.avancar(Duration::from_secs(1));
        assert!(c.registrar_turno().is_err());
        // Na meia-noite, volta.
        relogio.avancar(Duration::from_secs(1));
        let estado = c.registrar_turno().expect("novo dia");
        assert_eq!(estado.turnos_hoje, 1);
        assert_eq!(estado.dia, dia(2027, 1, 1));
        assert!(estado.pausa.is_none());
    }

    // CA64: endereço e chave sem limite é recusado.
    #[test]
    fn endereco_e_chave_sem_limite_e_recusado() {
        assert_eq!(
            ConfiguracaoDeConsumo::validar(ModoDeAutenticacao::EnderecoEChave, None),
            Err(ErroDeConsumo::LimiteObrigatorio)
        );
        assert_eq!(
            ConfiguracaoDeConsumo::validar(ModoDeAutenticacao::EnderecoEChave, Some(0)),
            Err(ErroDeConsumo::LimiteZero)
        );
        assert_eq!(
            ConfiguracaoDeConsumo::validar(ModoDeAutenticacao::LoginOficial, Some(0)),
            Err(ErroDeConsumo::LimiteZero)
        );
        let ok = ConfiguracaoDeConsumo::validar(ModoDeAutenticacao::EnderecoEChave, Some(7))
            .expect("válido");
        assert_eq!(ok.limite().map(|l| l.valor()), Some(7));
    }

    #[test]
    fn login_oficial_pode_ficar_sem_limite() {
        let relogio = RelogioFalso::em(instante(2026, 12, 9, 10, 0, 0));
        let arm = ArmazenamentoDeConsumoEmMemoria::nova();
        let mut c = controle(&relogio, &arm, ModoDeAutenticacao::LoginOficial, None);
        for _ in 0..150 {
            c.registrar_turno().expect("sem limite");
        }
        let estado = c.estado().expect("estado");
        assert_eq!(estado.turnos_hoje, 150);
        assert!(estado.pausa.is_none());
        assert!(estado.limite.is_none());
    }

    #[test]
    fn limite_padrao_e_cem() {
        assert_eq!(LimiteDiario::padrao().valor(), 100);
        assert!(LimiteDiario::novo(0).is_none());
    }

    #[test]
    fn contagem_e_por_projeto() {
        let relogio = RelogioFalso::em(instante(2026, 12, 9, 10, 0, 0));
        let arm = ArmazenamentoDeConsumoEmMemoria::nova();
        let mut a = controle(&relogio, &arm, ModoDeAutenticacao::LoginOficial, Some(1));
        let mut b = ControleDeConsumo::novo(
            IdDeProjeto::novo("p2"),
            ConfiguracaoDeConsumo::validar(ModoDeAutenticacao::LoginOficial, Some(1))
                .expect("válido"),
            Box::new(arm.clone()),
            Arc::new(relogio.clone()),
        );
        a.registrar_turno().expect("a1");
        assert!(a.registrar_turno().is_err());
        b.registrar_turno()
            .expect("b1 não é afetado pelo projeto a");
    }

    #[test]
    fn reinicio_preserva_a_contagem_quando_o_armazenamento_persiste() {
        let relogio = RelogioFalso::em(instante(2026, 12, 9, 10, 0, 0));
        let arm = ArmazenamentoDeConsumoEmMemoria::nova();
        {
            let mut c = controle(&relogio, &arm, ModoDeAutenticacao::EnderecoEChave, Some(3));
            c.registrar_turno().expect("1");
            c.registrar_turno().expect("2");
        }
        // "Reinício": controle novo sobre o mesmo armazenamento.
        let mut c = controle(&relogio, &arm, ModoDeAutenticacao::EnderecoEChave, Some(3));
        assert_eq!(c.estado().expect("estado").turnos_hoje, 2);
        c.registrar_turno().expect("3");
        assert!(c.registrar_turno().is_err());
    }

    #[test]
    fn falha_do_armazenamento_fecha() {
        let relogio = RelogioFalso::em(instante(2026, 12, 9, 10, 0, 0));
        let arm = ArmazenamentoDeConsumoEmMemoria::nova();
        let mut c = controle(&relogio, &arm, ModoDeAutenticacao::LoginOficial, Some(5));
        arm.falhar(true);
        assert!(matches!(
            c.registrar_turno(),
            Err(ErroDeConsumo::Armazenamento(_))
        ));
        assert!(matches!(c.estado(), Err(ErroDeConsumo::Armazenamento(_))));
        arm.falhar(false);
        assert_eq!(c.registrar_turno().expect("volta").turnos_hoje, 1);
    }
}
