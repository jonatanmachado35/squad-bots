//! Rastreio de descendentes do processo do harness (TSR 7.5, risco R5),
//! só macOS.
//!
//! A cada 1 s uma thread registra os descendentes do processo do harness
//! — pid **e instante de início**, para um pid reutilizado nunca ser
//! confundido com o processo visto antes — e o encerramento mata o que
//! escapou do grupo (`setsid`, `nohup`) mas continua descendente.
//!
//! A listagem usa libproc pelo crate `libc` (a escolha do T-8; a
//! alternativa `sysinfo` foi descartada por trazer uma árvore de
//! dependências para chamar as duas funções que a `libc` já expõe:
//! `proc_listpids` e `proc_pidinfo` com `PROC_PIDTBSDINFO`).
//!
//! Resíduo declarado (R5): um processo que abandona a árvore entre duas
//! amostras (dupla bifurcação mais `setsid`) não é alcançável por pid nem
//! por grupo; o encerramento o declara no relatório **se** ele foi visto
//! pelo menos uma vez.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CStr;
use std::mem;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Cadência da amostragem (TSR 7.5): 1 s.
pub const CADENCIA_DA_AMOSTRAGEM: Duration = Duration::from_secs(1);

/// Instante de início de um processo (relógio do kernel). Dois pids
/// iguais com instantes diferentes são processos diferentes: é o que
/// impede o encerramento de matar um processo alheio que reutilizou o
/// pid de um descendente morto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct InstanteDeInicio {
    pub segundos: u64,
    pub microssegundos: u64,
}

/// Um processo visto no sistema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessoVisto {
    pub pid: i32,
    /// Pid do pai no instante da amostragem.
    pub ppid: i32,
    /// Grupo do processo (`0` quando indisponível).
    pub pgid: i32,
    pub inicio: InstanteDeInicio,
    /// `pbi_comm` — nome curto do programa, só para o relatório.
    pub nome: String,
}

/// `PROC_ALL_PIDS` de `<sys/proc_info.h>`: toda a tabela. O `libc` expõe
/// a função mas não a constante.
const PROC_ALL_PIDS: u32 = 1;

/// `S_ZOMB` de `<sys/proc.h>`: processo já morto, ainda não colhido.
/// Contaria como "vivo" numa leitura ingênua da tabela.
const S_ZOMB: u32 = 5;

fn listar_pids() -> Vec<i32> {
    // SAFETY: `proc_listpids` lê a tabela de processos do kernel. Chamada
    // primeiro com buffer nulo para medir, depois com buffer de sobra (a
    // tabela pode crescer entre as duas chamadas).
    unsafe {
        let medida = libc::proc_listpids(PROC_ALL_PIDS, 0, std::ptr::null_mut(), 0);
        if medida <= 0 {
            return Vec::new();
        }
        let mut pids = vec![0i32; (medida as usize) + 64];
        let gravados = libc::proc_listpids(
            PROC_ALL_PIDS,
            0,
            pids.as_mut_ptr().cast(),
            (pids.len() * mem::size_of::<i32>()) as i32,
        );
        if gravados <= 0 {
            return Vec::new();
        }
        pids.truncate(gravados as usize);
        pids.retain(|pid| *pid > 0);
        pids
    }
}

fn info_do_processo(pid: i32) -> Option<libc::proc_bsdinfo> {
    // SAFETY: buffer com o tamanho exato do que se pede; o retorno só é
    // aceito quando o kernel escreveu a estrutura inteira.
    unsafe {
        let mut info: libc::proc_bsdinfo = mem::zeroed();
        let gravados = libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            (&raw mut info).cast(),
            mem::size_of::<libc::proc_bsdinfo>() as i32,
        );
        if gravados == mem::size_of::<libc::proc_bsdinfo>() as i32 {
            Some(info)
        } else {
            None
        }
    }
}

fn visto_de(pid: i32, info: &libc::proc_bsdinfo) -> ProcessoVisto {
    // `pbi_comm` é um array fixo de `MAXCOMLEN + 1` bytes dentro do
    // `proc_bsdinfo`, que o XNU preenche copiando `p_comm` com
    // `strlcpy`: sempre NUL-terminado dentro do buffer — por isso o
    // `CStr::from_ptr` não lê fora da estrutura.
    let nome = unsafe { CStr::from_ptr(info.pbi_comm.as_ptr()) }
        .to_string_lossy()
        .into_owned();
    ProcessoVisto {
        pid,
        ppid: info.pbi_ppid as i32,
        pgid: info.pbi_pgid as i32,
        inicio: InstanteDeInicio {
            segundos: info.pbi_start_tvsec,
            microssegundos: info.pbi_start_tvusec,
        },
        nome,
    }
}

/// Instantâneo da tabela de processos relevante: pid → visto.
fn instantaneo() -> BTreeMap<i32, ProcessoVisto> {
    let mut mapa = BTreeMap::new();
    for pid in listar_pids() {
        if let Some(info) = info_do_processo(pid) {
            mapa.insert(pid, visto_de(pid, &info));
        }
    }
    mapa
}

/// Descendentes de `raiz` neste instante (por cadeia de `ppid`).
///
/// Sem o próprio `raiz`. O resultado inclui processos zombie, que a
/// comparação de instante trata como mortos no encerramento.
#[must_use]
pub fn descendentes_de(raiz: i32) -> Vec<ProcessoVisto> {
    descendentes_no_mapa(raiz, &instantaneo())
}

fn descendentes_no_mapa(raiz: i32, mapa: &BTreeMap<i32, ProcessoVisto>) -> Vec<ProcessoVisto> {
    let mut filhos_de: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
    for (pid, visto) in mapa {
        filhos_de.entry(visto.ppid).or_default().push(*pid);
    }
    let mut descendentes = Vec::new();
    let mut visitados: BTreeSet<i32> = BTreeSet::new();
    let mut pilha = vec![raiz];
    while let Some(atual) = pilha.pop() {
        if let Some(filhos) = filhos_de.get(&atual) {
            for filho in filhos {
                // O guarda de visitado cobre a janela patológica em que o
                // próprio `raiz` aparece como descendente (pid reutilizado).
                if visitados.insert(*filho)
                    && *filho != raiz
                    && let Some(visto) = mapa.get(filho)
                {
                    descendentes.push(visto.clone());
                    pilha.push(*filho);
                }
            }
        }
    }
    descendentes
}

/// `true` se `pid` existe, não é zombie e tem o **mesmo** instante de
/// início — ou seja, é o mesmo processo visto antes, não um reutilizador
/// do pid (risco R5).
#[must_use]
pub fn vivo_com_mesmo_inicio(pid: i32, inicio: InstanteDeInicio) -> bool {
    info_do_processo(pid).is_some_and(|info| {
        info.pbi_status != S_ZOMB
            && info.pbi_start_tvsec == inicio.segundos
            && info.pbi_start_tvusec == inicio.microssegundos
    })
}

/// Rastreador de descendentes: uma thread que a cada
/// [`CADENCIA_DA_AMOSTRAGEM`] atualiza o conjunto de descendentes
/// conhecidos de `raiz`.
///
/// Não é "descobrir no fim": um descendente pode sair da árvore antes do
/// encerramento (o caso do `nohup`/dupla bifurcação do R5), e só quem foi
/// registrado em vida pode ser morto pelo encerramento.
pub struct RastreadorDeDescendentes {
    parar: Arc<AtomicBool>,
    conhecidos: Arc<Mutex<BTreeMap<i32, ProcessoVisto>>>,
    thread: Option<JoinHandle<()>>,
}

impl RastreadorDeDescendentes {
    /// Começa a vigiar `raiz`. A primeira amostra é imediata (antes do
    /// primeiro sono de 1 s), para a janela entre lançamento e primeira
    /// amostra ser a menor possível.
    #[must_use]
    pub fn vigiar(raiz: i32) -> Self {
        let parar = Arc::new(AtomicBool::new(false));
        let conhecidos: Arc<Mutex<BTreeMap<i32, ProcessoVisto>>> =
            Arc::new(Mutex::new(BTreeMap::new()));
        let thread = {
            let parar = Arc::clone(&parar);
            let conhecidos = Arc::clone(&conhecidos);
            thread::spawn(move || {
                while !parar.load(Ordering::Acquire) {
                    let amostra = descendentes_de(raiz);
                    if let Ok(mut guarda) = conhecidos.lock() {
                        for visto in amostra {
                            guarda.entry(visto.pid).or_insert(visto);
                        }
                    } else {
                        return;
                    }
                    thread::sleep(CADENCIA_DA_AMOSTRAGEM);
                }
            })
        };
        Self {
            parar,
            conhecidos,
            thread: Some(thread),
        }
    }

    /// Descendentes conhecidos até agora (união das amostras).
    #[must_use]
    pub fn conhecidos(&self) -> Vec<ProcessoVisto> {
        match self.conhecidos.lock() {
            Ok(guarda) => guarda.values().cloned().collect(),
            Err(e) => e.into_inner().values().cloned().collect(),
        }
    }

    /// Para a thread e devolve os conhecidos finais.
    pub fn parar(mut self) -> Vec<ProcessoVisto> {
        self.parar.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        self.conhecidos()
    }
}

impl Drop for RastreadorDeDescendentes {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
