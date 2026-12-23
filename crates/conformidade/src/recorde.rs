//! O recorde pass-through do T-18 (amendment da decisão 008, CA62).
//!
//! Um intermediário TCP em loopback: aceita no seu endereço, conecta ao
//! destino real e **encaminha os bytes nos dois sentidos** — o que o
//! harness mandar chega ao gateway, e o recorde conta quantas vezes a
//! sentinela passou no sentido harness→gateway. É a prova de que "a
//! chave sai do `authenticate` e chega até o gateway": o recorde vê no
//! caminho exatamente o que o harness transmitiu, sem guardar conteúdo
//! — só o contador da sentinela e o número de conexões.
//!
//! A sentinela é um texto único por execução (ex.:
//! `SQUAD-SENTINELA-<pid>-<aleatorio>`): procurá-la não exibe segredo
//! nenhum — ela só existe para ser vista.

use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Recorde pass-through escutando em loopback.
///
/// O `Drop` encerra: para de aceitar, desliga as conexões abertas e
/// junta as threads — nada fica para trás.
pub struct Recorde {
    /// Endereço local onde escuta (`127.0.0.1:<porta efêmera>`).
    endereco: SocketAddr,
    parar: Arc<AtomicBool>,
    /// Vezes que a sentinela apareceu no sentido harness→gateway.
    sentinela_vista: Arc<AtomicUsize>,
    /// Conexões aceitas (para desligar no `encerrar`).
    conexoes: Arc<std::sync::Mutex<Vec<TcpStream>>>,
    fio_aceite: Option<JoinHandle<()>>,
    fios_de_copia: Arc<std::sync::Mutex<Vec<JoinHandle<()>>>>,
}

impl Recorde {
    /// Sobe o recorde escutando em loopback numa porta efêmera,
    /// encaminhando ao `destino`. `sentinela` é procurada byte a byte no
    /// fluxo cliente→destino de cada conexão.
    pub fn subir(destino: SocketAddr, sentinela: Vec<u8>) -> io::Result<Self> {
        let ouvinte = TcpListener::bind(("127.0.0.1", 0))?;
        let endereco = ouvinte.local_addr()?;
        let parar = Arc::new(AtomicBool::new(false));
        let sentinela_vista = Arc::new(AtomicUsize::new(0));
        let conexoes: Arc<std::sync::Mutex<Vec<TcpStream>>> = Arc::default();
        let fios: Arc<std::sync::Mutex<Vec<JoinHandle<()>>>> = Arc::default();

        let fio_aceite = {
            let parar = Arc::clone(&parar);
            let sentinela_vista = Arc::clone(&sentinela_vista);
            let conexoes = Arc::clone(&conexoes);
            let fios = Arc::clone(&fios);
            thread::spawn(move || {
                loop {
                    match ouvinte.accept() {
                        Ok((entrada, _)) => {
                            if parar.load(Ordering::Relaxed) {
                                return;
                            }
                            if let Ok(clone) = entrada.try_clone() {
                                conexoes
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .push(clone);
                            }
                            // Duas cópias por conexão: cliente→destino (com
                            // a varredura da sentinela) e destino→cliente
                            // (pass-through puro, sem varredura nem conteúdo).
                            if let Ok(saida) =
                                TcpStream::connect_timeout(&destino, Duration::from_secs(5))
                            {
                                for (de, para, sentinela, contador) in [
                                    (
                                        entrada.try_clone(),
                                        saida.try_clone(),
                                        Some(sentinela.clone()),
                                        Some(Arc::clone(&sentinela_vista)),
                                    ),
                                    (saida.try_clone(), entrada.try_clone(), None, None),
                                ]
                                .into_iter()
                                {
                                    let (Ok(mut de), Ok(mut para)) = (de, para) else {
                                        continue;
                                    };
                                    let fio = thread::spawn(move || {
                                        copiar(&mut de, &mut para, sentinela.as_deref(), contador);
                                        let _ = para.shutdown(Shutdown::Both);
                                    });
                                    fios.lock().unwrap_or_else(|e| e.into_inner()).push(fio);
                                }
                            }
                        }
                        Err(_) if parar.load(Ordering::Relaxed) => return,
                        Err(_) => thread::sleep(Duration::from_millis(10)),
                    }
                }
            })
        };
        Ok(Self {
            endereco,
            parar,
            sentinela_vista,
            conexoes,
            fio_aceite: Some(fio_aceite),
            fios_de_copia: fios,
        })
    }

    /// A porta loopback do recorde (o `baseUrl` do gateway na prova).
    #[must_use]
    pub fn porta(&self) -> u16 {
        self.endereco.port()
    }

    /// Quantas vezes a sentinela apareceu no fluxo harness→destino.
    #[must_use]
    pub fn sentinela_vista(&self) -> usize {
        self.sentinela_vista.load(Ordering::Relaxed)
    }

    /// Para de aceitar, desliga as conexões e junta as threads.
    pub fn encerrar(mut self) {
        self.parar.store(true, Ordering::Relaxed);
        // Acorda o accept bloqueado com uma conexão de desperédicio.
        let _ = TcpStream::connect_timeout(&self.endereco, Duration::from_millis(200));
        if let Some(fio) = self.fio_aceite.take() {
            let _ = fio.join();
        }
        for c in self
            .conexoes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            let _ = c.shutdown(Shutdown::Both);
        }
        for fio in self
            .fios_de_copia
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            let _ = fio.join();
        }
    }
}

impl Drop for Recorde {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(&self.endereco, Duration::from_millis(200));
        if let Some(fio) = self.fio_aceite.take() {
            let _ = fio.join();
        }
        for c in self
            .conexoes
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            let _ = c.shutdown(Shutdown::Both);
        }
        for fio in self
            .fios_de_copia
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
        {
            let _ = fio.join();
        }
    }
}

/// Copia `de` → `para` até EOF/erro, contando `sentinela` se fornecida.
/// A varredura mantém só `len-1` bytes de cauda — a memória é limitada
/// e nada do conteúdo é guardado (só o contador).
fn copiar(
    de: &mut TcpStream,
    para: &mut TcpStream,
    sentinela: Option<&[u8]>,
    contador: Option<Arc<AtomicUsize>>,
) {
    let mut cauda: Vec<u8> = Vec::new();
    let mut bloco = [0u8; 8192];
    loop {
        match de.read(&mut bloco) {
            Ok(0) | Err(_) => break,
            Ok(lidos) => {
                let trecho = &bloco[..lidos];
                if let (Some(s), Some(c)) = (sentinela, &contador) {
                    let mut janela = Vec::with_capacity(cauda.len() + lidos);
                    janela.extend_from_slice(&cauda);
                    janela.extend_from_slice(trecho);
                    let achados = contar_ocorrencias(&janela, s);
                    if achados > 0 {
                        c.fetch_add(achados, Ordering::Relaxed);
                    }
                    // Cauda para casamentos que cruzam o fim do bloco.
                    let manter = s.len().saturating_sub(1).min(janela.len());
                    cauda.clear();
                    cauda.extend_from_slice(&janela[janela.len() - manter..]);
                }
                if para.write_all(trecho).is_err() {
                    break;
                }
            }
        }
    }
}

fn contar_ocorrencias(haystack: &[u8], agulha: &[u8]) -> usize {
    if agulha.is_empty() || haystack.len() < agulha.len() {
        return 0;
    }
    haystack
        .windows(agulha.len())
        .filter(|w| *w == agulha)
        .count()
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::sync::mpsc::channel;

    /// Um destino que aceita e devolve tudo (eco), numa thread.
    fn eco() -> (SocketAddr, JoinHandle<()>) {
        let ouvinte = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let endereco = ouvinte.local_addr().expect("addr");
        let fio = thread::spawn(move || {
            if let Ok((mut c, _)) = ouvinte.accept() {
                let mut buf = [0u8; 4096];
                while let Ok(n) = c.read(&mut buf) {
                    if n == 0 || c.write_all(&buf[..n]).is_err() {
                        break;
                    }
                }
            }
        });
        (endereco, fio)
    }

    #[test]
    fn encaminha_e_conta_a_sentinela() {
        let (destino, _eco) = eco();
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        // A sentinela partida em duas escritas (casamento na cauda).
        c.write_all(b"um SEG").expect("escreve");
        c.write_all(b"REDO-X e outro SEGREDO-X fim")
            .expect("escreve");
        let mut buf = [0u8; 4096];
        let n = c.read(&mut buf).expect("eco volta");
        assert_eq!(&buf[..n], b"um SEGREDO-X e outro SEGREDO-X fim");
        // Tempo para o recorde contar a sentinela nas duas escritas.
        thread::sleep(Duration::from_millis(100));
        assert_eq!(recorde.sentinela_vista(), 2);
        recorde.encerrar();
    }

    #[test]
    fn encerrar_limpa_e_nao_pendura() {
        let (destino, _eco) = eco();
        let recorde = Recorde::subir(destino, b"x".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.write_all(b"dados").expect("escreve");
        let (tx, rx) = channel();
        thread::spawn(move || {
            recorde.encerrar();
            let _ = tx.send(());
        });
        rx.recv_timeout(Duration::from_secs(5))
            .expect("encerrar não pode pendurar");
    }
}
