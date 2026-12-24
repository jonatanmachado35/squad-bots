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
                            let _ = entrada.set_nodelay(true);
                            // Duas cópias por conexão: cliente→destino (com
                            // a varredura da sentinela) e destino→cliente
                            // (pass-through puro, sem varredura nem conteúdo).
                            let Ok(saida) =
                                TcpStream::connect_timeout(&destino, Duration::from_secs(5))
                            else {
                                // Destino inalcançável: o cliente precisa
                                // ver o fim da conexão agora, não só no
                                // `encerrar`.
                                let _ = entrada.shutdown(Shutdown::Both);
                                continue;
                            };
                            let _ = saida.set_nodelay(true);
                            // Os dois lados ficam registrados para o
                            // `encerrar` desligar (nada pendura o `join`).
                            {
                                let mut abertas =
                                    conexoes.lock().unwrap_or_else(|e| e.into_inner());
                                abertas.extend(entrada.try_clone());
                                abertas.extend(saida.try_clone());
                            }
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
                                    let fim_limpo =
                                        copiar(&mut de, &mut para, sentinela.as_deref(), contador);
                                    // EOF de um lado só fecha a escrita do
                                    // outro (meia-conexão): o sentido
                                    // contrário segue entregando a resposta.
                                    // Erro derruba os dois sentidos.
                                    if fim_limpo {
                                        let _ = para.shutdown(Shutdown::Write);
                                    } else {
                                        let _ = para.shutdown(Shutdown::Both);
                                        let _ = de.shutdown(Shutdown::Both);
                                    }
                                });
                                fios.lock().unwrap_or_else(|e| e.into_inner()).push(fio);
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
/// e nada do conteúdo é guardado (só o contador). Devolve `true` quando
/// terminou por EOF limpo, `false` por erro de leitura ou de escrita.
fn copiar(
    de: &mut TcpStream,
    para: &mut TcpStream,
    sentinela: Option<&[u8]>,
    contador: Option<Arc<AtomicUsize>>,
) -> bool {
    let mut cauda: Vec<u8> = Vec::new();
    let mut bloco = [0u8; 8192];
    loop {
        match de.read(&mut bloco) {
            Ok(0) => return true,
            Err(_) => return false,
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
                    return false;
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

    /// Espera (até 3 s) o contador chegar a `n`.
    fn espera_contar(recorde: &Recorde, n: usize) -> bool {
        let fim = std::time::Instant::now() + Duration::from_secs(3);
        while std::time::Instant::now() < fim {
            if recorde.sentinela_vista() >= n {
                return true;
            }
            thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// A chave partida em várias leituras (um byte por escrita, com
    /// pausa) ainda é vista exatamente uma vez.
    #[test]
    fn sentinela_partida_em_varias_leituras_conta_uma_vez() {
        let (destino, _eco) = eco();
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.set_nodelay(true).expect("nodelay");
        for byte in b"x-api-key: SEGREDO-X\r\n" {
            c.write_all(&[*byte]).expect("escreve");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(espera_contar(&recorde, 1), "a chave partida não foi vista");
        thread::sleep(Duration::from_millis(100));
        assert_eq!(recorde.sentinela_vista(), 1, "contou mais de uma vez");
        recorde.encerrar();
    }

    /// Meia-conexão: o cliente fecha só a escrita depois do pedido e a
    /// resposta do destino ainda tem de chegar inteira.
    #[test]
    fn cliente_que_fecha_so_a_escrita_ainda_recebe_a_resposta() {
        let ouvinte = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let destino = ouvinte.local_addr().expect("addr");
        let servidor = thread::spawn(move || {
            let (mut c, _) = ouvinte.accept().expect("accept");
            // Lê o pedido até o EOF (o cliente fechou a escrita) e só
            // então responde.
            let mut pedido = Vec::new();
            c.read_to_end(&mut pedido).expect("lê o pedido");
            thread::sleep(Duration::from_millis(100));
            c.write_all(b"resposta completa").expect("responde");
            pedido
        });
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        c.write_all(b"pedido com SEGREDO-X").expect("escreve");
        c.shutdown(Shutdown::Write).expect("fecha a escrita");
        let mut resposta = Vec::new();
        c.read_to_end(&mut resposta).expect("lê a resposta");
        assert_eq!(resposta, b"resposta completa");
        assert_eq!(servidor.join().expect("servidor"), b"pedido com SEGREDO-X");
        assert_eq!(recorde.sentinela_vista(), 1);
        recorde.encerrar();
    }

    /// Streaming (A6): um bloco da resposta chega ao cliente **antes** de
    /// o destino enviar o último — o recorde não acumula até o EOF.
    #[test]
    fn resposta_em_blocos_chega_antes_do_ultimo_bloco_ser_enviado() {
        let ouvinte = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let destino = ouvinte.local_addr().expect("addr");
        let (recebeu_o_primeiro, espera) = channel::<()>();
        let servidor = thread::spawn(move || {
            let (mut c, _) = ouvinte.accept().expect("accept");
            let mut buf = [0u8; 64];
            let _ = c.read(&mut buf).expect("lê o pedido");
            c.write_all(b"bloco-1\n").expect("bloco 1");
            // O último bloco só sai depois de o cliente confirmar que já
            // recebeu o primeiro: se o recorde acumulasse, o cliente
            // nunca veria o primeiro e o teste falharia por prazo.
            let liberado = espera.recv_timeout(Duration::from_secs(10)).is_ok();
            if liberado {
                c.write_all(b"bloco-2\n").expect("bloco 2");
            }
            liberado
        });
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        c.write_all(b"pedido").expect("escreve");
        let mut buf = [0u8; 64];
        let n = c
            .read(&mut buf)
            .expect("o primeiro bloco tem de chegar antes do último ser enviado");
        assert_eq!(&buf[..n], b"bloco-1\n");
        recebeu_o_primeiro.send(()).expect("avisa o servidor");
        let mut resto = Vec::new();
        c.read_to_end(&mut resto).expect("lê o resto");
        assert_eq!(resto, b"bloco-2\n");
        assert!(servidor.join().expect("servidor"));
        recorde.encerrar();
    }

    /// Destino inalcançável: o cliente vê o fim da conexão na hora, não
    /// só quando o recorde encerra.
    #[test]
    fn destino_inalcancavel_fecha_a_conexao_do_cliente() {
        let fechado = {
            let l = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
            l.local_addr().expect("addr")
        }; // o ouvinte morre aqui: a porta fica sem ninguém.
        let recorde = Recorde::subir(fechado, b"x".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.set_read_timeout(Some(Duration::from_secs(3)))
            .expect("timeout");
        let mut buf = [0u8; 8];
        match c.read(&mut buf) {
            Ok(0) => {}
            Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
            outro => panic!("a conexão devia ter sido fechada, veio {outro:?}"),
        }
        recorde.encerrar();
    }
}
