//! Encerramento do processo do harness (TSR 7.5, CA50), só macOS.
//!
//! Ordem exigida pelo TSR:
//!
//! 1. fecha o stdin;
//! 2. `SIGTERM` ao grupo (`killpg` no pgid, que é o próprio pid);
//! 3. espera até 3 s;
//! 4. `SIGKILL` ao grupo e a todo descendente registrado ainda vivo **com
//!    o mesmo instante de início** (o instante é o que impede matar um
//!    processo alheio que reutilizou o pid — risco R5);
//! 5. espera o filho e relata o que restou.
//!
//! O [`RelatorioDeEncerramento`] lista o que restou; lista não vazia é
//! aviso ao dev e falha de teste.

use std::thread;
use std::time::{Duration, Instant};

use squad_core::sessao::{ProcessoRestante, RelatorioDeEncerramento};

use super::lancamento::ProcessoDoHarness;
use super::rastreio::{ProcessoVisto, descendentes_de, vivo_com_mesmo_inicio};

/// Espera depois do `SIGTERM` (TSR 7.5): 3 s.
const ESPERA_DO_TERM: Duration = Duration::from_secs(3);

/// Passo do polling de `try_wait` e da espera final pelos descendentes.
const PASSO: Duration = Duration::from_millis(50);

/// Graça curta depois do `SIGKILL` para os descendentes saírem da tabela
/// de processos antes de listar o que restou (o `SIGKILL` é imediato, mas
/// o zombie demora um instante a ser colhido pelo `launchd`).
const GRACA_DO_KILL: Duration = Duration::from_millis(500);

fn sinal_grupo(pgid: i32, sinal: i32) {
    // SAFETY: `killpg` envia um sinal a um grupo. `ESRCH` (grupo já
    // inexistente) é esperado e ignorado: significa que o trabalho já
    // estava feito.
    unsafe {
        libc::killpg(pgid, sinal);
    }
}

fn sinal_processo(pid: i32, sinal: i32) {
    // SAFETY: idem, para um único processo.
    unsafe {
        libc::kill(pid, sinal);
    }
}

fn esperar_grupo_e_raiz_morrerem(processo: &mut ProcessoDoHarness, prazo: Duration) {
    let inicio = Instant::now();
    loop {
        match processo.filho().try_wait() {
            Ok(Some(_)) | Err(_) => return,
            Ok(None) => {}
        }
        if inicio.elapsed() >= prazo {
            return;
        }
        thread::sleep(PASSO);
    }
}

/// Encerra `processo` na ordem do TSR 7.5 e devolve o relatório.
///
/// `conhecidos` é a união das amostras do rastreio
/// ([`super::rastreio::RastreadorDeDescendentes::conhecidos`]): são os
/// descendentes que podem ter saído do grupo (`setsid`) e que o
/// `killpg` não alcança. Uma amostra final é tomada aqui dentro para
/// cobrir quem nasceu entre a última amostra e o encerramento.
///
/// O que escapou **sem nunca ser visto** (dupla bifurcação entre duas
/// amostras, risco R5) não é alcançável: fica como resíduo declarado —
/// não pode entrar no relatório porque não há como enumerá-lo.
pub fn encerrar(
    processo: &mut ProcessoDoHarness,
    conhecidos: &[ProcessoVisto],
) -> RelatorioDeEncerramento {
    processo.fechar_entrada();
    let pgid = processo.pid();
    sinal_grupo(pgid, libc::SIGTERM);
    esperar_grupo_e_raiz_morrerem(processo, ESPERA_DO_TERM);

    sinal_grupo(pgid, libc::SIGKILL);
    // Última chance de enxergar quem nasceu há pouco; no caso comum a
    // árvore já está morta e a amostra sai vazia.
    let mut todos: Vec<ProcessoVisto> = conhecidos.to_vec();
    for visto in descendentes_de(pgid) {
        if !todos.iter().any(|v| v.pid == visto.pid) {
            todos.push(visto);
        }
    }
    for visto in &todos {
        if vivo_com_mesmo_inicio(visto.pid, visto.inicio) {
            sinal_processo(visto.pid, libc::SIGKILL);
        }
    }

    let _ = processo.filho().wait();

    // Graça para os zombies saírem da tabela, depois o relatório.
    let inicio = Instant::now();
    let restantes = loop {
        let mut restantes: Vec<ProcessoRestante> = Vec::new();
        // O que sobrou do grupo (improvável depois do SIGKILL, mas
        // declarado: o relatório não mente).
        for visto in descendentes_de(pgid) {
            if vivo_com_mesmo_inicio(visto.pid, visto.inicio) {
                restantes.push(ProcessoRestante {
                    pid: visto.pid as u32,
                    nome: visto.nome,
                });
            }
        }
        // E quem saiu do grupo mas continua o mesmo processo visto.
        for visto in &todos {
            if vivo_com_mesmo_inicio(visto.pid, visto.inicio)
                && !restantes.iter().any(|r| r.pid == visto.pid as u32)
            {
                restantes.push(ProcessoRestante {
                    pid: visto.pid as u32,
                    nome: visto.nome.clone(),
                });
            }
        }
        if restantes.is_empty() || inicio.elapsed() >= GRACA_DO_KILL {
            break restantes;
        }
        thread::sleep(PASSO);
    };

    RelatorioDeEncerramento {
        processos_restantes: restantes,
    }
}
