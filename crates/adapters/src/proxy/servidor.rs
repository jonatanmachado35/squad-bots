//! `ProxyDeDominios`: o proxy CONNECT em si (TSR 7.3).
//!
//! Escuta em `127.0.0.1:0` (porta efêmera, escolhida pelo sistema) e só
//! aceita `CONNECT`. O cabeçalho do pedido é lido até 8 KiB em no máximo
//! 10 s; a linha de pedido tem de ser `CONNECT host:porta HTTP/1.0` ou
//! `HTTP/1.1` — versão ausente ou malformada recusa (decisão: aceitar as
//! duas versões, porque o conteúdo do túnel é opaco de qualquer jeito).
//! Bytes que chegarem junto do pedido, depois de `\r\n\r\n`, são dados do
//! túnel: preservados e escritos no destino depois do `200`.
//!
//! Cada túnel aberto usa duas threads de cópia (uma por sentido); a
//! última a terminar faz a limpeza do túnel. O teto é de 64 túneis
//! simultâneos — acima disso, `503` e registro. Quando um sentido
//! termina, o túnel é derrubado nas duas pontas: a outra cópia sai e a
//! vaga do teto é devolvida sem depender de nenhum dos lados fechar por
//! vontade própria.
//!
//! # Códigos de resposta
//!
//! `200` túnel aberto; `403` qualquer recusa de decisão (método,
//! cabeçalho, lista, endereço); `502` o destino permitido não conectou
//! (timeout de 5 s do `Conector`); `503` teto de túneis.
//!
//! # Ciclo de vida
//!
//! O proxy pertence à sessão. Falha ao subir devolve [`ErroDoProxy`] e a
//! sessão não abre. Se a thread aceitadora terminar inesperadamente,
//! [`ProxyDeDominios::falha_da_aceitadora`] passa a devolver o motivo —
//! o adaptador de sessão (SD-05+) observa e emite `FalhaDeInfraestrutura`.
//! [`ProxyDeDominios::encerrar`] para de aceitar, impede túnel novo e
//! derruba os túneis ativos com melhor esforço; `Drop` faz o mesmo.
//!
//! **Corrida do encerramento:** a inserção do túnel no mapa confere
//! `parar` dentro do mesmo `Mutex` que o encerramento usa para drenar —
//! ou o túnel entra antes do dreno (e é derrubado) ou depois (e é
//! abortado). Somado à conferência de `parar` antes do `200`, nenhum
//! túnel novo existe nem encaminha bytes depois que `encerrar` retorna.

use std::collections::HashMap;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::lista::{
    DecisaoDoProxy, ListaDeDestinos, MotivoDaDecisao, OrigemDaPermissao, normalizar_host,
};
use super::registro::RegistroDoProxy;
use super::resolucao::{Conector, ConectorDoSistema, Resolvedor, endereco_proibido};

/// Limites e prazos do proxy. Os valores padrão são os do TSR 7.3; os
/// campos são públicos para testes com limites menores.
#[derive(Debug, Clone)]
pub struct ConfiguracaoDoProxy {
    /// Teto do cabeçalho do pedido (padrão 8 KiB).
    pub limite_do_cabecalho: usize,
    /// Prazo total para ler o cabeçalho (padrão 10 s).
    pub tempo_do_cabecalho: Duration,
    /// Teto de túneis simultâneos (padrão 64).
    pub teto_de_tuneis: usize,
    /// Capacidade do anel de registro (padrão 1000).
    pub capacidade_do_registro: usize,
    /// Prazo da conexão ao destino (padrão 5 s, decisão do tech-lead). Sem
    /// ele, um destino mudo prenderia a atendedora e a vaga do teto pelo
    /// timeout TCP do sistema (~75 s).
    pub tempo_da_conexao: Duration,
}

impl Default for ConfiguracaoDoProxy {
    fn default() -> Self {
        Self {
            limite_do_cabecalho: 8 * 1024,
            tempo_do_cabecalho: Duration::from_secs(10),
            teto_de_tuneis: 64,
            capacidade_do_registro: RegistroDoProxy::CAPACIDADE_PADRAO,
            tempo_da_conexao: Duration::from_secs(5),
        }
    }
}

/// Falha ao subir ou encerrar o proxy. Cada uma nomeia a ação (CA1).
#[derive(Debug)]
pub enum ErroDoProxy {
    /// Falha de soquete ou de thread, com a ação que se tentava.
    Io {
        acao: &'static str,
        fonte: io::Error,
    },
}

impl fmt::Display for ErroDoProxy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { acao, fonte } => write!(f, "falha ao {acao}: {fonte}"),
        }
    }
}

impl std::error::Error for ErroDoProxy {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { fonte, .. } => Some(fonte),
        }
    }
}

fn io_erro(acao: &'static str) -> impl FnOnce(io::Error) -> ErroDoProxy {
    move |fonte| ErroDoProxy::Io { acao, fonte }
}

/// Par de pontas de um túnel vivo, guardado para o encerramento derrubar.
struct TunelVivo {
    cliente: TcpStream,
    destino: TcpStream,
}

/// Estado compartilhado entre aceitadora, atendedoras e cópias.
struct Estado {
    lista: ListaDeDestinos,
    resolvedor: Arc<dyn Resolvedor>,
    conector: Arc<dyn Conector>,
    configuracao: ConfiguracaoDoProxy,
    registro: Arc<RegistroDoProxy>,
    parar: AtomicBool,
    tuneis_ativos: AtomicUsize,
    proximo_id: AtomicU64,
    tuneis: Mutex<HashMap<u64, TunelVivo>>,
    falha_da_aceitadora: Mutex<Option<String>>,
}

/// Proxy CONNECT escutando em loopback. Dono das threads; `Drop` encerra.
pub struct ProxyDeDominios {
    endereco: SocketAddr,
    estado: Arc<Estado>,
    aceitadora: Mutex<Option<JoinHandle<()>>>,
}

impl ProxyDeDominios {
    /// Sobe o proxy em `127.0.0.1:0` com o [`ConectorDoSistema`]
    /// (`connect_timeout` de `configuracao.tempo_da_conexao`). Falha ao
    /// abrir o soquete ou a thread é erro claro e a sessão não abre.
    pub fn subir(
        lista: ListaDeDestinos,
        resolvedor: Arc<dyn Resolvedor>,
        configuracao: ConfiguracaoDoProxy,
    ) -> Result<Self, ErroDoProxy> {
        let conector = Arc::new(ConectorDoSistema::novo(configuracao.tempo_da_conexao));
        Self::subir_com_conector(lista, resolvedor, conector, configuracao)
    }

    /// Construtor completo, com `Conector` injetável: serve aos testes de
    /// integração e à suíte de conformidade (CA55), que conectam a um
    /// servidor local **sem** afrouxar `endereco_proibido`.
    pub fn subir_com_conector(
        lista: ListaDeDestinos,
        resolvedor: Arc<dyn Resolvedor>,
        conector: Arc<dyn Conector>,
        configuracao: ConfiguracaoDoProxy,
    ) -> Result<Self, ErroDoProxy> {
        let ouvinte =
            TcpListener::bind(("127.0.0.1", 0)).map_err(io_erro("abrir o soquete do proxy"))?;
        ouvinte
            .set_nonblocking(true)
            .map_err(io_erro("ajustar o soquete do proxy"))?;
        let endereco = ouvinte
            .local_addr()
            .map_err(io_erro("ler o endereço do proxy"))?;
        let estado = Arc::new(Estado {
            lista,
            resolvedor,
            conector,
            registro: Arc::new(RegistroDoProxy::nova(configuracao.capacidade_do_registro)),
            configuracao,
            parar: AtomicBool::new(false),
            tuneis_ativos: AtomicUsize::new(0),
            proximo_id: AtomicU64::new(1),
            tuneis: Mutex::new(HashMap::new()),
            falha_da_aceitadora: Mutex::new(None),
        });
        let estado_da_thread = Arc::clone(&estado);
        let aceitadora = thread::Builder::new()
            .name("proxy-aceitadora".to_string())
            .spawn(move || laco_aceitadora(ouvinte, estado_da_thread))
            .map_err(io_erro("criar a thread aceitadora do proxy"))?;
        Ok(Self {
            endereco,
            estado,
            aceitadora: Mutex::new(Some(aceitadora)),
        })
    }

    /// Porta efêmera em que o proxy escuta (vai para o perfil SBPL e para
    /// as variáveis `HTTP(S)_PROXY`).
    #[must_use]
    pub fn porta(&self) -> u16 {
        self.endereco.port()
    }

    /// Endereço completo (`127.0.0.1:<porta>`).
    #[must_use]
    pub fn endereco(&self) -> SocketAddr {
        self.endereco
    }

    /// Registro de decisões em memória (snapshot thread-safe).
    #[must_use]
    pub fn registro(&self) -> Arc<RegistroDoProxy> {
        Arc::clone(&self.estado.registro)
    }

    /// Motivo da morte da thread aceitadora, se ela terminou sem ter sido
    /// pedido o encerramento. `None` no caminho normal.
    #[must_use]
    pub fn falha_da_aceitadora(&self) -> Option<String> {
        self.estado
            .falha_da_aceitadora
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Para de aceitar e derruba os túneis ativos com melhor esforço.
    /// Depois que retorna, nenhum túnel novo existe nem encaminha bytes
    /// (ver "Corrida do encerramento" na doc do módulo). Idempotente;
    /// `Drop` chama o mesmo caminho.
    pub fn encerrar(self) {
        self.parar_tudo();
    }

    fn parar_tudo(&self) {
        self.estado.parar.store(true, Ordering::SeqCst);
        // Acorda o `accept` não bloqueante sem esperar o próximo ciclo.
        let _ = TcpStream::connect(self.endereco);
        if let Ok(mut guarda) = self.aceitadora.lock()
            && let Some(aceitadora) = guarda.take()
        {
            let _ = aceitadora.join();
        }
        // O dreno acontece com o mutex tomado: uma inserção de túnel ou já
        // aconteceu (e é derrubada aqui) ou vai conferir `parar` dentro do
        // mesmo mutex e se abortar.
        let mut tuneis = self.estado.tuneis.lock().unwrap_or_else(|e| e.into_inner());
        for (_, tunel) in tuneis.drain() {
            let _ = tunel.cliente.shutdown(Shutdown::Both);
            let _ = tunel.destino.shutdown(Shutdown::Both);
        }
    }
}

impl Drop for ProxyDeDominios {
    fn drop(&mut self) {
        self.parar_tudo();
    }
}

/// Laço da thread aceitadora: soquete não bloqueante, varre `parar` e
/// registra a própria morte para quem observa (CA55).
fn laco_aceitadora(ouvinte: TcpListener, estado: Arc<Estado>) {
    loop {
        if estado.parar.load(Ordering::SeqCst) {
            return;
        }
        match ouvinte.accept() {
            Ok((cliente, _)) => {
                // Em alguns sistemas o soquete aceito herda o modo não
                // bloqueante do ouvinte: as cópias do túnel são
                // bloqueantes.
                let _ = cliente.set_nonblocking(false);
                let estado = Arc::clone(&estado);
                let _ = thread::Builder::new()
                    .name("proxy-atendimento".to_string())
                    .spawn(move || atender(cliente, estado));
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => {
                *estado
                    .falha_da_aceitadora
                    .lock()
                    .unwrap_or_else(|e| e.into_inner()) =
                    Some(format!("a thread aceitadora do proxy terminou: {e}"));
                return;
            }
        }
    }
}

/// Pedido CONNECT analisado: host normalizado e porta.
struct Pedido {
    host: String,
    porta: u16,
}

/// Resultado da leitura do cabeçalho: os bytes até `\r\n\r\n` inclusive e
/// o que veio a mais na mesma leitura (dados do túnel empipelinados).
struct LeituraDoCabecalho {
    cabecalho: Vec<u8>,
    resto: Vec<u8>,
}

/// Lê até o fim do cabeçalho (`\r\n\r\n`), dentro do limite de bytes e
/// do prazo total. O limite conta os bytes do cabeçalho **até o fim do
/// terminador, inclusive**: um cabeçalho que termina exatamente no
/// limite é aceito; um que só terminaria depois é recusado, mesmo que
/// chegue inteiro numa única leitura. Bytes depois do terminador são
/// dados do túnel empipelinados — não contam no limite, não são
/// validados como texto nem descartados.
fn ler_cabecalho(
    cliente: &mut TcpStream,
    configuracao: &ConfiguracaoDoProxy,
) -> Option<LeituraDoCabecalho> {
    let _ = cliente.set_read_timeout(Some(Duration::from_millis(200)));
    let _ = cliente.set_nodelay(true);
    let inicio = Instant::now();
    let mut dados = Vec::with_capacity(1024);
    let mut bloco = [0u8; 1024];
    loop {
        if inicio.elapsed() >= configuracao.tempo_do_cabecalho {
            return None;
        }
        match cliente.read(&mut bloco) {
            Ok(0) => return None,
            Ok(n) => {
                dados.extend_from_slice(&bloco[..n]);
                // O terminador manda: o que conta no limite é o
                // cabeçalho até `\r\n\r\n`, não o buffer inteiro (que
                // pode incluir resto empipelinado).
                if let Some(fim) = dados.windows(4).position(|j| j == b"\r\n\r\n") {
                    if fim + 4 > configuracao.limite_do_cabecalho {
                        return None;
                    }
                    let resto = dados.split_off(fim + 4);
                    return Some(LeituraDoCabecalho {
                        cabecalho: dados,
                        resto,
                    });
                }
                if dados.len() >= configuracao.limite_do_cabecalho {
                    return None;
                }
            }
            Err(e)
                if e.kind() == io::ErrorKind::WouldBlock || e.kind() == io::ErrorKind::TimedOut => {
            }
            Err(_) => return None,
        }
    }
}

/// Analisa `CONNECT host:porta HTTP/1.x` na fatia do cabeçalho (nunca no
/// resto, que pode não ser UTF-8). A linha de pedido tem de trazer
/// exatamente método, alvo e versão; versão aceita: `HTTP/1.0` ou
/// `HTTP/1.1`. Os demais cabeçalhos são ignorados e nunca registrados.
fn analisar_pedido(cabecalho: &[u8]) -> Result<Pedido, MotivoDaDecisao> {
    let texto = std::str::from_utf8(cabecalho).map_err(|_| MotivoDaDecisao::PedidoInvalido)?;
    let linha = texto
        .lines()
        .next()
        .ok_or(MotivoDaDecisao::PedidoInvalido)?
        .trim_end();
    let mut partes = linha.split_whitespace();
    let metodo = partes.next().ok_or(MotivoDaDecisao::PedidoInvalido)?;
    if metodo != "CONNECT" {
        return Err(MotivoDaDecisao::MetodoNaoSuportado);
    }
    let alvo = partes.next().ok_or(MotivoDaDecisao::PedidoInvalido)?;
    let versao = partes.next().ok_or(MotivoDaDecisao::PedidoInvalido)?;
    if partes.next().is_some() || !matches!(versao, "HTTP/1.0" | "HTTP/1.1") {
        return Err(MotivoDaDecisao::PedidoInvalido);
    }
    let (host, porta) = alvo
        .rsplit_once(':')
        .ok_or(MotivoDaDecisao::PedidoInvalido)?;
    let porta: u16 = porta
        .parse()
        .ok()
        .filter(|p| *p > 0)
        .ok_or(MotivoDaDecisao::PortaInvalida)?;
    // A validação fina do host é da lista (`decidir`); aqui só se rejeita
    // o que nem nome pode ser, para o registro não guardar lixo.
    let host = normalizar_host(host).map_err(|_| MotivoDaDecisao::HostInvalido)?;
    Ok(Pedido { host, porta })
}

/// Resposta HTTP mínima ao cliente (nunca carrega conteúdo do pedido).
fn responder(cliente: &mut TcpStream, codigo: u16, texto: &str) -> io::Result<()> {
    cliente.write_all(format!("HTTP/1.1 {codigo} {texto}\r\nContent-Length: 0\r\n\r\n").as_bytes())
}

/// Atende uma conexão aceita: cabeçalho, decisão, resolução e túnel.
fn atender(mut cliente: TcpStream, estado: Arc<Estado>) {
    let resultado = ler_cabecalho(&mut cliente, &estado.configuracao)
        .ok_or(MotivoDaDecisao::PedidoInvalido)
        .and_then(|leitura| analisar_pedido(&leitura.cabecalho).map(|p| (p, leitura.resto)));

    let (pedido, resto) = match resultado {
        Ok(par) => par,
        Err(motivo) => {
            estado
                .registro
                .registrar(None, None, DecisaoDoProxy::Recusado(motivo));
            let _ = responder(&mut cliente, 403, "Forbidden");
            return;
        }
    };

    // Decisão da lista, depois resolução (só quando permitido por regra
    // de domínio; o destino cadastrado é isento do teste de endereço).
    let mut decisao = estado.lista.decidir(&pedido.host, pedido.porta);
    let mut destino: Option<SocketAddr> = None;
    if let DecisaoDoProxy::Permitido(origem) = decisao {
        match estado.resolvedor.resolver(&pedido.host, pedido.porta) {
            Err(_) => decisao = DecisaoDoProxy::Recusado(MotivoDaDecisao::SemResolucao),
            Ok(enderecos) => match origem {
                OrigemDaPermissao::DestinoCadastrado => {
                    destino = enderecos
                        .first()
                        .map(|ip| SocketAddr::new(*ip, pedido.porta));
                    if destino.is_none() {
                        decisao = DecisaoDoProxy::Recusado(MotivoDaDecisao::SemResolucao);
                    }
                }
                OrigemDaPermissao::RegraDeDominio => {
                    if enderecos.is_empty() {
                        decisao = DecisaoDoProxy::Recusado(MotivoDaDecisao::SemResolucao);
                    } else if enderecos.iter().any(endereco_proibido) {
                        decisao = DecisaoDoProxy::Recusado(MotivoDaDecisao::EnderecoProibido);
                    } else {
                        destino = enderecos
                            .first()
                            .map(|ip| SocketAddr::new(*ip, pedido.porta));
                    }
                }
            },
        }
    }
    // O lugar do túnel é reservado na decisão, antes do 200: um pedido
    // que chegasse no intervalo entre a resposta e a contagem furiaria o
    // teto.
    if decisao.permitida()
        && estado.tuneis_ativos.fetch_add(1, Ordering::SeqCst) >= estado.configuracao.teto_de_tuneis
    {
        estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
        decisao = DecisaoDoProxy::Recusado(MotivoDaDecisao::TetoDeTuneis);
    }

    estado
        .registro
        .registrar(Some(pedido.host.clone()), Some(pedido.porta), decisao);

    let DecisaoDoProxy::Permitido(_) = decisao else {
        let codigo = if decisao == DecisaoDoProxy::Recusado(MotivoDaDecisao::TetoDeTuneis) {
            503
        } else {
            403
        };
        let _ = responder(
            &mut cliente,
            codigo,
            if codigo == 503 {
                "Service Unavailable"
            } else {
                "Forbidden"
            },
        );
        return;
    };

    let Some(destino_addr) = destino else {
        estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
        let _ = responder(&mut cliente, 403, "Forbidden");
        return;
    };
    // Falha de conexão ao destino já decidido e resolvido: 502 "Bad
    // Gateway", distinto do 403 de decisão e do 503 de teto.
    let destino = match estado.conector.conectar(destino_addr) {
        Ok(d) => d,
        Err(_) => {
            estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
            let _ = responder(&mut cliente, 502, "Bad Gateway");
            return;
        }
    };
    // Pedido em vóo enquanto o encerramento drenou o mapa: sem 200, sem
    // túnel. A última trava está na inserção do mapa (ver `abrir_tunel`).
    if estado.parar.load(Ordering::SeqCst) {
        estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
        let _ = destino.shutdown(Shutdown::Both);
        return;
    }
    let _ = cliente.set_read_timeout(None);
    if responder(&mut cliente, 200, "Connection Established").is_err() {
        estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
        return;
    }
    abrir_tunel(cliente, destino, resto, estado);
}

/// Abre o túnel: insere no mapa (conferindo `parar`), repassa os bytes
/// empipelinados ao destino e dispara as duas cópias (uma por sentido);
/// a última a terminar limpa o túnel.
///
/// A escrita do `resto` fica **depois** da inserção e **antes** das
/// cópias: se o túnel entrou antes do dreno do encerramento, as pontas
/// foram derrubadas e a escrita falha; se entrou depois, a conferência
/// de `parar` já abortou — nenhum byte empipelinado vai ao destino depois
/// que `encerrar` retorna.
fn abrir_tunel(cliente: TcpStream, mut destino: TcpStream, resto: Vec<u8>, estado: Arc<Estado>) {
    // O teto já foi reservado em `atender`: qualquer saída daqui sem as
    // cópias vivas devolve a reserva.
    let (Ok(cliente_b), Ok(destino_b)) = (cliente.try_clone(), destino.try_clone()) else {
        estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
        return;
    };
    let (Ok(mut cliente_c), Ok(mut destino_c), Ok(mut destino_w), Ok(mut cliente_w)) = (
        cliente.try_clone(),
        destino.try_clone(),
        destino.try_clone(),
        cliente.try_clone(),
    ) else {
        estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
        return;
    };
    let id = estado.proximo_id.fetch_add(1, Ordering::SeqCst);
    // Inserção e conferência de `parar` no mesmo mutex que o encerramento
    // usa para drenar: ou entra antes do dreno (e é derrubado) ou depois
    // (e é abortado aqui). Nunca vira túnel órfão.
    {
        let mut tuneis = estado.tuneis.lock().unwrap_or_else(|e| e.into_inner());
        if estado.parar.load(Ordering::SeqCst) {
            drop(tuneis);
            estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
            let _ = cliente.shutdown(Shutdown::Both);
            let _ = destino.shutdown(Shutdown::Both);
            return;
        }
        tuneis.insert(
            id,
            TunelVivo {
                cliente: cliente_b,
                destino: destino_b,
            },
        );
    }

    // Bytes empipelinados depois do cabeçalho já são dados do túnel: vão
    // ao destino aqui, depois da inserção e antes das cópias. Na falha,
    // limpa tudo sem vazar thread nem vaga.
    if !resto.is_empty() && destino.write_all(&resto).is_err() {
        let _ = estado
            .tuneis
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
        let _ = cliente.shutdown(Shutdown::Both);
        let _ = destino.shutdown(Shutdown::Both);
        return;
    }

    // Sem supervisora: a limpeza mora nas próprias cópias — a última a
    // terminar remove o túnel do mapa e devolve a vaga. Uma thread a
    // menos por túnel e um ponto de falha a menos (o TSR a torna
    // opcional: "as duas cópias precisam existir").
    let concluidas = Arc::new(AtomicUsize::new(0));
    let estado_ida = Arc::clone(&estado);
    let concluidas_ida = Arc::clone(&concluidas);
    // Sentido cliente → destino. Ao terminar, derruba as duas pontas para
    // a outra cópia sair e a vaga voltar (não depende de ninguém fechar).
    let ida = thread::Builder::new()
        .name("proxy-tunel-ida".to_string())
        .spawn(move || {
            let _ = io::copy(&mut cliente_c, &mut destino_w);
            let _ = cliente_c.shutdown(Shutdown::Both);
            let _ = destino_w.shutdown(Shutdown::Both);
            ao_terminar_copia(&estado_ida, &concluidas_ida, id);
        });
    // Sentido destino → cliente, mesma regra de derrubada.
    let estado_volta = Arc::clone(&estado);
    let concluidas_volta = Arc::clone(&concluidas);
    let volta = thread::Builder::new()
        .name("proxy-tunel-volta".to_string())
        .spawn(move || {
            let _ = io::copy(&mut destino_c, &mut cliente_w);
            let _ = destino_c.shutdown(Shutdown::Both);
            let _ = cliente_w.shutdown(Shutdown::Both);
            ao_terminar_copia(&estado_volta, &concluidas_volta, id);
        });

    // Falha ao criar uma cópia: derruba as pontas (a cópia que existir
    // sai por conta do shutdown), faz join nela aqui, remove o id e
    // devolve a vaga — sem thread solta nem vaga presa.
    if ida.is_err() || volta.is_err() {
        let _ = cliente.shutdown(Shutdown::Both);
        let _ = destino.shutdown(Shutdown::Both);
        if let Ok(t) = ida {
            let _ = t.join();
        }
        if let Ok(t) = volta {
            let _ = t.join();
        }
        estado
            .tuneis
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Chamada ao fim de cada cópia: a última a terminar faz a limpeza do
/// túnel (mapa e vaga). Idempotente por construção — só dispara quando o
/// contador passa de 1 para 2.
fn ao_terminar_copia(estado: &Arc<Estado>, concluidas: &AtomicUsize, id: u64) {
    if concluidas.fetch_add(1, Ordering::SeqCst) == 1 {
        estado
            .tuneis
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        estado.tuneis_ativos.fetch_sub(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn aceita_so_connect_com_host_porta_e_versao() {
        for pedido in [
            &b"CONNECT api.exemplo.com:443 HTTP/1.1\r\n\r\n"[..],
            &b"CONNECT api.exemplo.com:443 HTTP/1.0\r\n\r\n"[..],
        ] {
            assert!(
                analisar_pedido(pedido).is_ok(),
                "pedido recusado: {pedido:?}"
            );
        }
        for pedido in [
            &b"GET / HTTP/1.1\r\n\r\n"[..],
            &b"CONNECT api.exemplo.com HTTP/1.1\r\n\r\n"[..],
            &b"CONNECT api.exemplo.com:0 HTTP/1.1\r\n\r\n"[..],
            &b"CONNECT :443 HTTP/1.1\r\n\r\n"[..],
            &b"CONNECT [::1]:443 HTTP/1.1\r\n\r\n"[..],
            &b"CONNECT api.exemplo.com:443\r\n\r\n"[..],
            &b"CONNECT api.exemplo.com:443 LIXO\r\n\r\n"[..],
            &b"CONNECT api.exemplo.com:443 HTTP/1.1 extra\r\n\r\n"[..],
            &b"\r\n\r\n"[..],
        ] {
            assert!(
                analisar_pedido(pedido).is_err(),
                "pedido aceito: {pedido:?}"
            );
        }
    }

    #[test]
    fn cabecalho_com_resto_nao_utf8_nao_quebra_o_parse() {
        // O parse opera só na fatia do cabeçalho: bytes depois de
        // `\r\n\r\n` são dado do túnel, não texto.
        let cabecalho = b"CONNECT api.exemplo.com:443 HTTP/1.1\r\n\r\n";
        let mut buffer = cabecalho.to_vec();
        buffer.extend_from_slice(&[0xff, 0x00, 0x80]);
        let fim = buffer.windows(4).position(|j| j == b"\r\n\r\n").unwrap();
        let resto = buffer.split_off(fim + 4);
        assert_eq!(resto, vec![0xff, 0x00, 0x80]);
        assert!(analisar_pedido(&buffer).is_ok());
    }
}
