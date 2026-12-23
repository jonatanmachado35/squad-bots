//! Relógio do sistema: implementação real da porta
//! `squad_core::consumo::Relogio` (TSR 7.9, SD-09).
//!
//! O dia local que chaveia a contagem de turnos (CA64) vem daqui, via
//! `time::OffsetDateTime::now_local` (o TSR permite `chrono` ou `time`;
//! `chrono` foi reprovado pelo `cargo deny` — RUSTSEC-2026-0543, crate
//! sem manutenção — e a escolha ficou com o `time`). O monotônico usa
//! `std::time::Instant`, que não é afetado por ajuste do relógio de
//! parede — é ele que mede os prazos do protocolo (confirmação de modo,
//! cancelamento, inatividade).
//!
//! **Falha fecha:** se o fuso do sistema estiver indeterminado ou a data
//! não couber no tipo do domínio, `agora_local` devolve o **último
//! instante válido lido**, nunca um dia futuro — um relógio congelado não
//! antecipa a virada do dia nem libera limite antes da hora. A primeira
//! leitura acontece na construção: se já falha ali, `novo` devolve
//! [`ErroDeRelogio`] e a sessão não abre.

use std::fmt;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use time::OffsetDateTime;

use squad_core::consumo::{DiaLocal, InstanteLocal, Relogio};

/// A leitura do relógio do sistema não coube num `InstanteLocal` (fuso
/// indeterminado ou data fora do calendário válido). Falha na construção
/// do adaptador — sem relógio não há dia local, e sem dia local não há
/// contagem (CA64).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErroDeRelogio;

impl fmt::Display for ErroDeRelogio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("o relógio do sistema não devolveu uma data local válida")
    }
}

impl std::error::Error for ErroDeRelogio {}

/// Lê o relógio de parede local e converte para o tipo do domínio.
/// `None` quando o fuso do sistema está indeterminado ou quando a
/// data/hora não cabe nas faixas de `DiaLocal`/`InstanteLocal` (o
/// calendário civil sempre cabe: mês 1–12, dia válido do mês, hora 0–23).
fn ler_agora() -> Option<InstanteLocal> {
    let agora = OffsetDateTime::now_local().ok()?;
    let dia = DiaLocal::novo(agora.year(), agora.month() as u8, agora.day())?;
    InstanteLocal::novo(dia, agora.hour(), agora.minute(), agora.second())
}

/// Relógio real: parede local pelo `time`, monotônico pelo `Instant`.
pub struct RelogioDoSistema {
    inicio: Instant,
    /// Último instante local lido com sucesso. Começa na leitura feita na
    /// construção — por isso `novo` pode falhar: nunca existe um estado em
    /// que `agora_local` precise inventar data.
    ultimo_local: Mutex<InstanteLocal>,
}

impl RelogioDoSistema {
    /// Cria o relógio já com a primeira leitura validada. Falha aqui é
    /// falha de abertura da sessão (o controlador não abre sem relógio).
    pub fn novo() -> Result<Self, ErroDeRelogio> {
        let local = ler_agora().ok_or(ErroDeRelogio)?;
        Ok(Self {
            inicio: Instant::now(),
            ultimo_local: Mutex::new(local),
        })
    }
}

impl Relogio for RelogioDoSistema {
    fn agora_local(&self) -> InstanteLocal {
        // Trava tolerante a envenenamento: um pânico em outro lugar não
        // deve derrubar a contagem de consumo.
        let mut ultimo = self.ultimo_local.lock().unwrap_or_else(|e| e.into_inner());
        match ler_agora() {
            Some(agora) => {
                *ultimo = agora;
                agora
            }
            // Leitura corrompida: devolve o último válido. Um dia que
            // "não vira" segura o limite, nunca o afrouxa.
            None => *ultimo,
        }
    }

    fn monotonico(&self) -> Duration {
        self.inicio.elapsed()
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn relogio_do_sistema_devolve_dia_local_valido() {
        let relogio = RelogioDoSistema::novo().expect("relógio funciona");
        let agora = relogio.agora_local();
        // O instante é representável e o dia é o civil atual (comparação
        // com o próprio `time`, não com data fixa).
        let hoje = OffsetDateTime::now_local()
            .expect("fuso determinado")
            .date();
        assert_eq!(agora.dia().ano(), hoje.year());
        assert_eq!(agora.dia().mes(), hoje.month() as u8);
        assert_eq!(agora.dia().dia(), hoje.day());
    }

    #[test]
    fn monotonico_so_cresce() {
        let relogio = RelogioDoSistema::novo().expect("relógio funciona");
        let a = relogio.monotonico();
        let b = relogio.monotonico();
        assert!(b >= a);
    }
}
