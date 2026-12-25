//! O recorde pass-through do T-18 (amendment da decisão 008, CA62).
//!
//! Um intermediário TCP em loopback: aceita no seu endereço, conecta ao
//! destino real e **encaminha os bytes nos dois sentidos** — o que o
//! harness mandar chega ao gateway, e o recorde conta quantas vezes a
//! sentinela passou no sentido harness→gateway. É a prova de que "a
//! chave sai do `authenticate` e chega até o gateway": o recorde vê no
//! caminho exatamente o que o harness transmitiu, sem guardar conteúdo
//! — só contadores e o número de conexões.
//!
//! ## O que conta como "chegou", e os limites disso
//!
//! Ver a chave passar **não** é prova: um gateway que aceita e fecha sem
//! ler nada também a deixaria passar. Uma ocorrência só é **confirmada**
//! quando (1) o `write_all` do bloco que a contém ao destino deu certo e
//! (2) a mesma conexão recebeu do destino ao menos um byte **lido depois
//! desse envio** (qualquer resposta serve, inclusive `401`). A ordem é
//! decidida sob um mutex por conexão: a resposta lida pela outra thread
//! antes de o envio se registrar também confirma (sem falso negativo), e
//! byte que o gravador já tinha lido antes do início do envio não confirma.
//!
//! **O que isso prova:** a chave foi escrita na conexão com o gateway e
//! houve bytes dele lidos nessa conexão depois disso. **Não prova que ele
//! leu a chave** — o gravador é um intermediário TCP e não interpreta
//! HTTP. Limites declarados:
//!
//! - **Resposta não pedida ou imediata.** Um gateway que escreve um erro
//!   (ex.: `503`) assim que aceita e fecha sem ler a chave pode confirmar,
//!   se esses bytes só forem lidos pelo gravador depois do marco do envio
//!   (já estavam no kernel). Teste que caracteriza: `limite_conhecido_*`.
//! - **Pipelining.** Resposta ainda em curso de um pedido anterior, lida
//!   depois do envio de outro, confirma este.
//! - **Prazo.** A suíte espera 3 s pela confirmação depois do
//!   encerramento da sessão; resposta mais tardia reprova o item.
//! - **HTTP/1.1 em claro.** A chave só é vista em texto; TLS não é
//!   suportado (e `https://` nem monta o gravador).
//!
//! **Limite aceito pelo dono em 2026-12-25.** Razão: no cenário simulado
//! pelo QA (gateway que devolve `503`), os itens que dependem de resposta
//! real do modelo ficaram `inconclusivo` e o registro saiu incompleto.
//! Isso **não** vale por construção para todo gateway possível. O
//! mecanismo, conferido no código com o driver real: outros itens
//! **exigidos** só passam com o modelo respondendo de verdade. Sem
//! resposta do modelo não há pedido de
//! permissão: `ambiente_fechado` (`Suite::item_ambiente`, conferência
//! `env_pedido_casado`) e `sentinela_do_ambiente` (`itens_da_credencial`)
//! viram `inconclusivo`, e `permissao_em_*` (`itens_da_categoria`, turno
//! sem pedido) também — todos exigidos por `registro::itens_exigidos`,
//! então o registro fica incompleto. `pedidos_casados` só cresce com um
//! `PedidoDePermissao` real do harness que casa exatamente o comando
//! controlado (`turno_interno`).
//!
//! A sentinela é um texto único por execução (ex.:
//! `SQUAD-SENTINELA-<pid>-<aleatorio>`): procurá-la não exibe segredo
//! nenhum — ela só existe para ser vista.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Contadores globais do recorde (só números, nunca conteúdo).
#[derive(Default)]
struct Contadores {
    /// Ocorrências da sentinela que saíram do harness (vistas na leitura).
    saindo: AtomicUsize,
    /// Ocorrências entregues ao destino **e** respondidas por ele.
    confirmada: AtomicUsize,
}

/// Estado de uma conexão, sob mutex: a ordem entre "entregou" e
/// "respondeu" é decidida aqui, nunca por tempo.
#[derive(Default)]
struct DaConexao {
    /// Bytes recebidos do destino nesta conexão, desde o início.
    respondido: u64,
    /// Ocorrências entregues e ainda sem resposta posterior ao envio.
    pendentes: usize,
}

type Travado<T> = Arc<Mutex<T>>;

fn travar<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Recorde pass-through escutando em loopback.
///
/// O `Drop` encerra: para de aceitar, desliga as conexões abertas e
/// junta as threads — nada fica para trás.
pub struct Recorde {
    /// Endereço local onde escuta (`127.0.0.1:<porta efêmera>`).
    endereco: SocketAddr,
    parar: Arc<AtomicBool>,
    contadores: Arc<Contadores>,
    /// Sockets das conexões em andamento (para desligar no `encerrar`);
    /// cada conexão se retira ao terminar.
    conexoes: Travado<HashMap<u64, (TcpStream, TcpStream)>>,
    fio_aceite: Option<JoinHandle<()>>,
    /// Uma thread por conexão (ela mesma junta as suas cópias).
    fios_de_conexao: Travado<Vec<JoinHandle<()>>>,
}

impl Recorde {
    /// Sobe o recorde escutando em loopback numa porta efêmera,
    /// encaminhando ao `destino`. `sentinela` é procurada byte a byte no
    /// fluxo cliente→destino de cada conexão.
    pub fn subir(destino: SocketAddr, sentinela: Vec<u8>) -> io::Result<Self> {
        let ouvinte = TcpListener::bind(("127.0.0.1", 0))?;
        ouvinte.set_nonblocking(true)?;
        let endereco = ouvinte.local_addr()?;
        let parar = Arc::new(AtomicBool::new(false));
        let contadores = Arc::new(Contadores::default());
        let conexoes: Travado<HashMap<u64, (TcpStream, TcpStream)>> = Arc::default();
        let fios: Travado<Vec<JoinHandle<()>>> = Arc::default();
        let sentinela = Arc::new(sentinela);

        let fio_aceite = {
            let parar = Arc::clone(&parar);
            let contadores = Arc::clone(&contadores);
            let conexoes = Arc::clone(&conexoes);
            let fios = Arc::clone(&fios);
            thread::spawn(move || {
                let proximo_id = AtomicU64::new(0);
                loop {
                    // Aceite sem bloqueio, conferindo `parar` a cada volta:
                    // o encerramento não depende de uma conexão de
                    // desperdício chegar para acordar um `accept`.
                    if parar.load(Ordering::SeqCst) {
                        return;
                    }
                    match ouvinte.accept() {
                        Ok((entrada, _)) => {
                            if parar.load(Ordering::SeqCst) {
                                return;
                            }
                            // No macOS o socket aceito herda o modo sem
                            // bloqueio do ouvinte.
                            if entrada.set_nonblocking(false).is_err() {
                                continue;
                            }
                            let id = proximo_id.fetch_add(1, Ordering::Relaxed);
                            let fio = {
                                let parar = Arc::clone(&parar);
                                let contadores = Arc::clone(&contadores);
                                let conexoes = Arc::clone(&conexoes);
                                let sentinela = Arc::clone(&sentinela);
                                thread::spawn(move || {
                                    atender(
                                        entrada,
                                        destino,
                                        &sentinela,
                                        &contadores,
                                        &conexoes,
                                        id,
                                        &parar,
                                    );
                                })
                            };
                            let mut abertos = travar(&fios);
                            abertos.retain(|f| !f.is_finished());
                            abertos.push(fio);
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => thread::sleep(Duration::from_millis(10)),
                    }
                }
            })
        };
        Ok(Self {
            endereco,
            parar,
            contadores,
            conexoes,
            fio_aceite: Some(fio_aceite),
            fios_de_conexao: fios,
        })
    }

    /// A porta loopback do recorde (o `baseUrl` do gateway na prova).
    #[must_use]
    pub fn porta(&self) -> u16 {
        self.endereco.port()
    }

    /// Quantas vezes a sentinela foi **entregue ao destino e respondida
    /// por ele** (ver o cabeçalho do módulo) no sentido harness→destino.
    #[must_use]
    pub fn sentinela_vista(&self) -> usize {
        self.contadores.confirmada.load(Ordering::SeqCst)
    }

    /// Quantas vezes a sentinela saiu do harness em direção ao destino,
    /// confirmada ou não (diagnóstico: separa "a chave nem saiu" de "saiu
    /// e o gateway não a confirmou").
    #[must_use]
    pub fn sentinela_saindo(&self) -> usize {
        self.contadores.saindo.load(Ordering::SeqCst)
    }

    /// Espera até `prazo` por ao menos uma ocorrência confirmada; devolve
    /// o total confirmado. Só espera enquanto há ocorrência saindo e ainda
    /// não confirmada (a resposta do gateway pode demorar alguns ms).
    #[must_use]
    pub fn esperar_confirmacao(&self, prazo: Duration) -> usize {
        let fim = Instant::now() + prazo;
        loop {
            let confirmada = self.sentinela_vista();
            if confirmada > 0 || self.sentinela_saindo() == 0 || Instant::now() >= fim {
                return confirmada;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Para de aceitar, desliga as conexões e junta as threads.
    pub fn encerrar(mut self) {
        self.parar_tudo();
    }

    fn parar_tudo(&mut self) {
        self.parar.store(true, Ordering::SeqCst);
        if let Some(fio) = self.fio_aceite.take() {
            let _ = fio.join();
        }
        for (_, (a, b)) in travar(&self.conexoes).drain() {
            let _ = a.shutdown(Shutdown::Both);
            let _ = b.shutdown(Shutdown::Both);
        }
        let fios: Vec<_> = travar(&self.fios_de_conexao).drain(..).collect();
        for fio in fios {
            let _ = fio.join();
        }
    }
}

impl Drop for Recorde {
    fn drop(&mut self) {
        self.parar_tudo();
    }
}

/// Uma conexão inteira: conecta ao destino (na thread da conexão, para o
/// `connect` de uma não travar as outras), registra os sockets para o
/// `encerrar`, copia nos dois sentidos e se retira ao terminar.
fn atender(
    entrada: TcpStream,
    destino: SocketAddr,
    sentinela: &[u8],
    contadores: &Arc<Contadores>,
    conexoes: &Travado<HashMap<u64, (TcpStream, TcpStream)>>,
    id: u64,
    parar: &AtomicBool,
) {
    let _ = entrada.set_nodelay(true);
    // Destino inalcançável: o cliente precisa ver o fim da conexão agora.
    let Ok(saida) = TcpStream::connect_timeout(&destino, Duration::from_secs(5)) else {
        let _ = entrada.shutdown(Shutdown::Both);
        return;
    };
    let _ = saida.set_nodelay(true);
    let (Ok(reg_e), Ok(reg_s), Ok(mut c_de), Ok(mut d_para), Ok(mut d_de), Ok(mut c_para)) = (
        entrada.try_clone(),
        saida.try_clone(),
        entrada.try_clone(),
        saida.try_clone(),
        saida.try_clone(),
        entrada.try_clone(),
    ) else {
        let _ = entrada.shutdown(Shutdown::Both);
        let _ = saida.shutdown(Shutdown::Both);
        return;
    };
    // Registro e só depois a conferência do `parar`: o `encerrar` marca
    // `parar` antes de esvaziar o mapa, então uma conexão que perdeu a
    // corrida vê `parar` e se desliga sozinha.
    travar(conexoes).insert(id, (reg_e, reg_s));
    if parar.load(Ordering::SeqCst) {
        let _ = entrada.shutdown(Shutdown::Both);
        let _ = saida.shutdown(Shutdown::Both);
        travar(conexoes).remove(&id);
        return;
    }

    let da_conexao: Travado<DaConexao> = Arc::default();
    // Destino→cliente: pass-through puro (só soma bytes recebidos).
    let volta = {
        let da_conexao = Arc::clone(&da_conexao);
        let contadores = Arc::clone(contadores);
        thread::spawn(move || {
            let limpo = copiar_do_destino(&mut d_de, &mut c_para, &da_conexao, &contadores);
            terminar(limpo, &c_para, &d_de);
        })
    };
    // Cliente→destino: com a varredura da sentinela.
    let limpo = copiar_do_cliente(&mut c_de, &mut d_para, sentinela, contadores, &da_conexao);
    terminar(limpo, &d_para, &c_de);
    let _ = volta.join();
    travar(conexoes).remove(&id);
}

/// Fim de um sentido. EOF só fecha a escrita do outro lado (meia-conexão:
/// o sentido contrário segue entregando a resposta); erro derruba os dois.
fn terminar(limpo: bool, para: &TcpStream, de: &TcpStream) {
    if limpo {
        let _ = para.shutdown(Shutdown::Write);
    } else {
        let _ = para.shutdown(Shutdown::Both);
        let _ = de.shutdown(Shutdown::Both);
    }
}

/// Cliente→destino. A varredura mantém só `len-1` bytes de cauda — a
/// memória é limitada e nada do conteúdo é guardado. Ocorrência só vai
/// para os contadores depois do envio ao destino (ver o módulo).
/// Devolve `true` em EOF limpo, `false` em erro de leitura ou escrita.
fn copiar_do_cliente(
    de: &mut TcpStream,
    para: &mut TcpStream,
    sentinela: &[u8],
    contadores: &Contadores,
    da_conexao: &Travado<DaConexao>,
) -> bool {
    let mut cauda: Vec<u8> = Vec::new();
    let mut bloco = [0u8; 8192];
    loop {
        let lidos = match de.read(&mut bloco) {
            Ok(0) => return true,
            Err(_) => return false,
            Ok(n) => n,
        };
        let trecho = &bloco[..lidos];
        let mut achados = 0;
        if !sentinela.is_empty() {
            let mut janela = Vec::with_capacity(cauda.len() + lidos);
            janela.extend_from_slice(&cauda);
            janela.extend_from_slice(trecho);
            achados = contar_ocorrencias(&janela, sentinela);
            // Cauda para casamentos que cruzam o fim do bloco.
            let manter = sentinela.len().saturating_sub(1).min(janela.len());
            cauda.clear();
            cauda.extend_from_slice(&janela[janela.len() - manter..]);
        }
        // O marco é tomado **antes** do envio: uma resposta que a outra
        // thread leia antes de este envio se registrar já é posterior.
        let marco = if achados > 0 {
            contadores.saindo.fetch_add(achados, Ordering::SeqCst);
            travar(da_conexao).respondido
        } else {
            0
        };
        if para.write_all(trecho).is_err() {
            return false;
        }
        if achados > 0 {
            let mut estado = travar(da_conexao);
            if estado.respondido > marco {
                contadores.confirmada.fetch_add(achados, Ordering::SeqCst);
            } else {
                estado.pendentes += achados;
            }
        }
    }
}

/// Destino→cliente: pass-through puro. Cada leitura com bytes confirma as
/// ocorrências entregues e ainda sem resposta.
fn copiar_do_destino(
    de: &mut TcpStream,
    para: &mut TcpStream,
    da_conexao: &Travado<DaConexao>,
    contadores: &Contadores,
) -> bool {
    let mut bloco = [0u8; 8192];
    loop {
        let lidos = match de.read(&mut bloco) {
            Ok(0) => return true,
            Err(_) => return false,
            Ok(n) => n,
        };
        {
            let mut estado = travar(da_conexao);
            estado.respondido += lidos as u64;
            // Todo pendente foi entregue com `respondido == marco`: a
            // leitura que acaba de chegar é posterior ao envio.
            let confirmadas = std::mem::take(&mut estado.pendentes);
            if confirmadas > 0 {
                contadores
                    .confirmada
                    .fetch_add(confirmadas, Ordering::SeqCst);
            }
        }
        if para.write_all(&bloco[..lidos]).is_err() {
            return false;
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
        c.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        // A sentinela partida em duas escritas (casamento na cauda).
        c.write_all(b"um SEG").expect("escreve");
        c.write_all(b"REDO-X e outro SEGREDO-X fim")
            .expect("escreve");
        // O eco pode devolver em mais de uma leitura: lê o total exato.
        let esperado = b"um SEGREDO-X e outro SEGREDO-X fim";
        let mut volta = vec![0u8; esperado.len()];
        c.read_exact(&mut volta).expect("eco volta inteiro");
        assert_eq!(volta, esperado);
        // Contagem com prazo, nunca com `sleep` fixo; depois confere que
        // não passou de 2 (sem contagem dupla).
        assert!(
            espera_contar(&recorde, 2),
            "contou {}",
            recorde.sentinela_vista()
        );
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
        assert!(espera_contar(&recorde, 1));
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

    /// Servidor de teste: aceita várias conexões e roda `f` em cada uma.
    fn servidor(f: impl Fn(TcpStream) + Send + Sync + 'static) -> SocketAddr {
        let ouvinte = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let endereco = ouvinte.local_addr().expect("addr");
        let f = Arc::new(f);
        thread::spawn(move || {
            while let Ok((c, _)) = ouvinte.accept() {
                let f = Arc::clone(&f);
                thread::spawn(move || f(c));
            }
        });
        endereco
    }

    /// Lê da conexão até aparecer `\r\n\r\n` (fim de um pedido HTTP);
    /// `false` se a conexão acabou antes.
    fn le_um_pedido(c: &mut TcpStream) -> bool {
        let mut visto: Vec<u8> = Vec::new();
        let mut b = [0u8; 1];
        while c.read(&mut b).unwrap_or(0) == 1 {
            visto.push(b[0]);
            if visto.ends_with(b"\r\n\r\n") {
                return true;
            }
        }
        false
    }

    const PEDIDO: &[u8] = b"POST /v1 HTTP/1.1\r\nx-api-key: SEGREDO-X\r\n\r\n";

    /// BUG-01: um gateway que aceita e fecha sem ler nada não recebeu a
    /// chave — não pode haver confirmação, por mais que ela tenha saído.
    #[test]
    fn gateway_que_fecha_sem_ler_nao_confirma() {
        let destino = servidor(drop);
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        for _ in 0..5 {
            if let Ok(mut c) = TcpStream::connect(("127.0.0.1", recorde.porta())) {
                let _ = c.write_all(PEDIDO);
            }
            thread::sleep(Duration::from_millis(20));
        }
        thread::sleep(Duration::from_millis(300));
        assert_eq!(recorde.sentinela_vista(), 0, "confirmou sem entrega");
        assert_eq!(recorde.esperar_confirmacao(Duration::from_millis(200)), 0);
        recorde.encerrar();
    }

    /// Lê tudo e nunca responde: a chave saiu e foi entregue, mas sem
    /// resposta não há confirmação.
    #[test]
    fn gateway_que_le_e_nunca_responde_nao_confirma() {
        let destino = servidor(|mut c| {
            let mut buf = [0u8; 4096];
            while c.read(&mut buf).unwrap_or(0) > 0 {}
        });
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.write_all(PEDIDO).expect("escreve");
        let fim = Instant::now() + Duration::from_secs(3);
        while recorde.sentinela_saindo() == 0 && Instant::now() < fim {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(recorde.sentinela_saindo(), 1);
        thread::sleep(Duration::from_millis(300));
        assert_eq!(recorde.sentinela_vista(), 0, "confirmou sem resposta");
        recorde.encerrar();
    }

    /// Qualquer resposta serve, inclusive recusa: o gateway recebeu a
    /// chave e se manifestou.
    #[test]
    fn gateway_que_responde_401_confirma() {
        let destino = servidor(|mut c| {
            if le_um_pedido(&mut c) {
                let _ = c.write_all(b"HTTP/1.1 401 Unauthorized\r\n\r\n");
            }
        });
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        c.write_all(PEDIDO).expect("escreve");
        let mut resposta = [0u8; 12];
        c.read_exact(&mut resposta).expect("resposta");
        assert!(espera_contar(&recorde, 1));
        thread::sleep(Duration::from_millis(100));
        assert_eq!(recorde.sentinela_vista(), 1);
        assert_eq!(recorde.esperar_confirmacao(Duration::from_secs(1)), 1);
        recorde.encerrar();
    }

    /// A chave partida entre dois blocos entregues em tempos diferentes
    /// confirma uma vez, quando o pedido completo é respondido.
    #[test]
    fn chave_partida_entre_blocos_confirma_uma_vez() {
        let destino = servidor(|mut c| {
            if le_um_pedido(&mut c) {
                let _ = c.write_all(b"HTTP/1.1 200 OK\r\n\r\n");
            }
        });
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.write_all(b"POST /v1 HTTP/1.1\r\nx-api-key: SEGR")
            .expect("a");
        thread::sleep(Duration::from_millis(60));
        c.write_all(b"EDO-X\r\n\r\n").expect("b");
        assert!(espera_contar(&recorde, 1), "chave partida não confirmou");
        thread::sleep(Duration::from_millis(100));
        assert_eq!(recorde.sentinela_vista(), 1);
        recorde.encerrar();
    }

    /// Keep-alive: três pedidos na mesma conexão, cada um com a chave e
    /// cada um respondido — três confirmações, nenhuma contada em dobro.
    #[test]
    fn keep_alive_com_varios_pedidos_conta_cada_um_uma_vez() {
        let destino = servidor(|mut c| {
            while le_um_pedido(&mut c) {
                if c.write_all(b"HTTP/1.1 200 OK\r\n\r\n").is_err() {
                    break;
                }
            }
        });
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        for _ in 0..3 {
            c.write_all(PEDIDO).expect("escreve");
            let mut resposta = [0u8; 19];
            c.read_exact(&mut resposta).expect("resposta");
        }
        assert!(espera_contar(&recorde, 3));
        thread::sleep(Duration::from_millis(150));
        assert_eq!(recorde.sentinela_vista(), 3);
        assert_eq!(recorde.sentinela_saindo(), 3);
        recorde.encerrar();
    }

    /// Byte que o destino mandou **antes** do envio (um banner) não
    /// confirma a chave enviada depois.
    #[test]
    fn byte_do_destino_anterior_ao_envio_nao_confirma() {
        let destino = servidor(|mut c| {
            let _ = c.write_all(b"banner");
            let mut buf = [0u8; 4096];
            while c.read(&mut buf).unwrap_or(0) > 0 {}
        });
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.set_read_timeout(Some(Duration::from_secs(5)))
            .expect("timeout");
        let mut banner = [0u8; 6];
        c.read_exact(&mut banner).expect("banner");
        c.write_all(PEDIDO).expect("escreve");
        thread::sleep(Duration::from_millis(300));
        assert_eq!(recorde.sentinela_saindo(), 1);
        assert_eq!(recorde.sentinela_vista(), 0);
        recorde.encerrar();
    }

    /// Corrida entre as duas threads: um gateway que responde no primeiro
    /// byte (resposta lida possivelmente antes de o envio se registrar)
    /// nunca pode gerar falso negativo, em muitas conexões seguidas.
    #[test]
    fn resposta_imediata_nunca_gera_falso_negativo() {
        let destino = servidor(|mut c| {
            let mut b = [0u8; 1];
            if c.read(&mut b).unwrap_or(0) == 1 {
                let _ = c.write_all(b"R");
            }
            let mut buf = [0u8; 4096];
            while c.read(&mut buf).unwrap_or(0) > 0 {}
        });
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let n = 150;
        for _ in 0..n {
            let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
            c.set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
            // Um bloco só, com a chave: resposta pode correr na frente.
            c.write_all(b"SEGREDO-X").expect("escreve");
            let mut r = [0u8; 1];
            c.read_exact(&mut r).expect("resposta");
        }
        assert!(
            espera_contar(&recorde, n),
            "contou {} de {n}",
            recorde.sentinela_vista()
        );
        thread::sleep(Duration::from_millis(100));
        assert_eq!(recorde.sentinela_vista(), n);
        recorde.encerrar();
    }

    /// Item 6: terminada a conexão, o recorde solta os sockets dela (não
    /// acumula descritores até o `encerrar`).
    #[test]
    fn conexao_terminada_solta_os_descritores() {
        let destino = eco_varias();
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        for _ in 0..20 {
            let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
            c.set_read_timeout(Some(Duration::from_secs(5)))
                .expect("timeout");
            c.write_all(b"oi").expect("escreve");
            let mut r = [0u8; 2];
            c.read_exact(&mut r).expect("eco");
        } // o cliente fecha aqui, a cada volta
        let fim = Instant::now() + Duration::from_secs(5);
        while !travar(&recorde.conexoes).is_empty() && Instant::now() < fim {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(
            travar(&recorde.conexoes).is_empty(),
            "ficaram {} conexões registradas",
            travar(&recorde.conexoes).len()
        );
        recorde.encerrar();
    }

    /// Eco que atende várias conexões.
    fn eco_varias() -> SocketAddr {
        servidor(|mut c| {
            let mut buf = [0u8; 4096];
            while let Ok(n) = c.read(&mut buf) {
                if n == 0 || c.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        })
    }

    /// LIMITE CONHECIDO, não garantia (ver o cabeçalho do módulo): o
    /// gravador é um intermediário TCP e não interpreta HTTP. Um gateway
    /// que **nunca lê** a chave e só escreve um erro (`503`) e fecha a
    /// escrita faz a chave contar como "entregue e respondida". O teste
    /// existe para que o limite seja visível e para que uma mudança que o
    /// fechasse (ou o ampliasse) apareça na revisão.
    ///
    /// Determinístico: o destino só escreve o `503` depois de o cliente
    /// confirmar que a chave já foi escrita; nunca chama `read`.
    #[test]
    fn limite_conhecido_gateway_que_responde_erro_sem_ler_a_chave_confirma() {
        let ouvinte = TcpListener::bind(("127.0.0.1", 0)).expect("bind");
        let destino = ouvinte.local_addr().expect("addr");
        let (chave_escrita, espera) = channel::<()>();
        let (fim, espera_fim) = channel::<()>();
        let servidor = thread::spawn(move || {
            let (mut c, _) = ouvinte.accept().expect("accept");
            espera.recv_timeout(Duration::from_secs(10)).expect("sinal");
            c.write_all(b"HTTP/1.1 503 Service Unavailable\r\n\r\n")
                .expect("503");
            // Só fecha a escrita (FIN): fechar com a chave não lida
            // mandaria RST e o resultado dependeria do kernel.
            c.shutdown(Shutdown::Write).expect("fim da escrita");
            let _ = espera_fim.recv_timeout(Duration::from_secs(10));
        });
        let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
        let mut c = TcpStream::connect(("127.0.0.1", recorde.porta())).expect("conecta");
        c.write_all(PEDIDO).expect("escreve a chave");
        chave_escrita.send(()).expect("sinal");
        assert!(
            espera_contar(&recorde, 1),
            "o limite conhecido deixou de existir: atualize o cabeçalho do módulo"
        );
        assert_eq!(recorde.sentinela_vista(), 1);
        let _ = fim.send(());
        servidor.join().expect("servidor");
        recorde.encerrar();
    }

    /// Estresse do `encerrar`: subir, abrir várias conexões (algumas
    /// escrevendo muito para um destino que não lê, outras ociosas) e
    /// encerrar — sempre dentro do prazo, sem pendurar.
    #[test]
    fn encerrar_sob_conexoes_bloqueadas_nao_pendura() {
        let mudo = servidor(|c| {
            // Aceita e nunca lê: o buffer enche e o `write_all` do recorde
            // bloqueia.
            thread::sleep(Duration::from_secs(20));
            drop(c);
        });
        let eco = eco_varias();
        for volta in 0..25 {
            let destino = if volta % 2 == 0 { mudo } else { eco };
            let recorde = Recorde::subir(destino, b"SEGREDO-X".to_vec()).expect("sobe");
            let porta = recorde.porta();
            for _ in 0..3 {
                thread::spawn(move || {
                    if let Ok(mut c) = TcpStream::connect(("127.0.0.1", porta)) {
                        let _ = c.set_write_timeout(Some(Duration::from_secs(10)));
                        let bloco = vec![b'x'; 64 * 1024];
                        for _ in 0..128 {
                            if c.write_all(&bloco).is_err() {
                                break;
                            }
                        }
                    }
                });
            }
            // Uma conexão ociosa (nada escrito).
            let _ociosa = TcpStream::connect(("127.0.0.1", porta)).expect("conecta");
            thread::sleep(Duration::from_millis(40));
            let (tx, rx) = channel();
            thread::spawn(move || {
                recorde.encerrar();
                let _ = tx.send(());
            });
            rx.recv_timeout(Duration::from_secs(5))
                .unwrap_or_else(|_| panic!("encerrar pendurou na volta {volta}"));
        }
    }
}
