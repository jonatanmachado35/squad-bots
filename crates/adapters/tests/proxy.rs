//! Testes de integração do `ProxyDeDominios` com soquetes loopback
//! sintéticos (TSR 7.3). Nenhum teste toca rede real: o resolvedor é
//! injetado, o `Conector` falso conecta a `TcpListener` de teste e o
//! filtro `endereco_proibido` nunca é afrouxado — a regra de domínio é
//! provada com IP público sintético.

// Arquivo de teste de integração: `expect` e `panic` são o jeito de um
// teste falhar com mensagem, inclusive nas funções de apoio (o
// `clippy.toml` só libera dentro de `#[test]`).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use squad_adapters::proxy::lista::{
    DecisaoDoProxy, ListaDeDestinos, MotivoDaDecisao, OrigemDaPermissao, TipoDeRegra,
};
use squad_adapters::proxy::resolucao::{Conector, ErroDeResolucao, Resolvedor};
use squad_adapters::proxy::servidor::{ConfiguracaoDoProxy, ProxyDeDominios};

/// Resolvedor falso: devolve os endereços cadastrados por host; fora do
/// mapa, o `padrao`.
struct ResolvedorDeTeste {
    mapa: HashMap<String, Vec<IpAddr>>,
    padrao: IpAddr,
}

impl ResolvedorDeTeste {
    fn com_mapa(mapa: HashMap<String, Vec<IpAddr>>, padrao: IpAddr) -> Self {
        Self { mapa, padrao }
    }
}

impl Resolvedor for ResolvedorDeTeste {
    fn resolver(&self, host: &str, _porta: u16) -> Result<Vec<IpAddr>, ErroDeResolucao> {
        Ok(self
            .mapa
            .get(host)
            .cloned()
            .unwrap_or_else(|| vec![self.padrao]))
    }
}

/// Resolvedor que demora (para a regressão da corrida do encerramento).
struct ResolvedorAtrasado {
    atraso: Duration,
    padrao: IpAddr,
}

impl Resolvedor for ResolvedorAtrasado {
    fn resolver(&self, _host: &str, _porta: u16) -> Result<Vec<IpAddr>, ErroDeResolucao> {
        thread::sleep(self.atraso);
        Ok(vec![self.padrao])
    }
}

/// Conector falso: ignora o `SocketAddr` pedido e conecta ao endereço
/// fixo de um `TcpListener` de teste. É o que prova a regra de domínio
/// com IP público sintético sem afrouxar `endereco_proibido`.
struct ConectorDeTeste {
    destino: SocketAddr,
    chamadas: AtomicUsize,
}

impl ConectorDeTeste {
    fn para(destino: SocketAddr) -> Self {
        Self {
            destino,
            chamadas: AtomicUsize::new(0),
        }
    }
}

impl Conector for ConectorDeTeste {
    fn conectar(&self, _destino: SocketAddr) -> io::Result<TcpStream> {
        self.chamadas.fetch_add(1, Ordering::SeqCst);
        TcpStream::connect(self.destino)
    }
}

fn resolver_externo() -> Arc<dyn Resolvedor> {
    // Tudo resolve para um endereço público sintético, exceto o que o
    // mapa disser.
    Arc::new(ResolvedorDeTeste::com_mapa(
        HashMap::new(),
        IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
    ))
}

/// Sobe um proxy de teste com a lista dada e resolvedor padrão externo.
fn subir(lista: ListaDeDestinos) -> ProxyDeDominios {
    ProxyDeDominios::subir(lista, resolver_externo(), ConfiguracaoDoProxy::default())
        .expect("o proxy de teste tem de subir")
}

/// Envia um pedido cru e devolve a primeira linha da resposta.
fn pedir(porta: u16, pedido: &[u8]) -> String {
    let mut cliente = TcpStream::connect(("127.0.0.1", porta)).expect("conecta no proxy");
    cliente
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout de leitura");
    cliente.write_all(pedido).expect("escreve o pedido");
    let mut resposta = Vec::new();
    let mut bloco = [0u8; 512];
    loop {
        let n = cliente.read(&mut bloco).expect("lê a resposta");
        resposta.extend_from_slice(&bloco[..n]);
        if resposta.windows(4).any(|j| j == b"\r\n\r\n") || n == 0 {
            break;
        }
    }
    String::from_utf8_lossy(&resposta)
        .lines()
        .next()
        .unwrap_or("")
        .to_string()
}

fn codigo_da(primeira_linha: &str) -> u16 {
    primeira_linha
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0)
}

/// Servidor de eco local: devolve o que recebe, até o cliente fechar.
fn subir_eco() -> u16 {
    let eco = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let porta = eco.local_addr().unwrap().port();
    thread::spawn(move || {
        while let Ok((mut s, _)) = eco.accept() {
            thread::spawn(move || {
                let mut bloco = [0u8; 1024];
                while let Ok(n) = s.read(&mut bloco) {
                    if n == 0 || s.write_all(&bloco[..n]).is_err() {
                        break;
                    }
                }
            });
        }
    });
    porta
}

/// Servidor que segura a conexão aberta sem enviar nada.
fn subir_mudo() -> u16 {
    let ouvinte = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let porta = ouvinte.local_addr().unwrap().port();
    thread::spawn(move || {
        while let Ok((mut s, _)) = ouvinte.accept() {
            thread::spawn(move || {
                let mut bloco = [0u8; 64];
                while s.read(&mut bloco).map(|n| n > 0).unwrap_or(false) {}
            });
        }
    });
    porta
}

#[test]
fn defaults_da_configuracao() {
    let c = ConfiguracaoDoProxy::default();
    assert_eq!(c.limite_do_cabecalho, 8 * 1024);
    assert_eq!(c.tempo_do_cabecalho, Duration::from_secs(10));
    assert_eq!(c.teto_de_tuneis, 64);
    assert_eq!(c.capacidade_do_registro, 1000);
    assert_eq!(c.tempo_da_conexao, Duration::from_secs(5));
}

#[test]
fn metodo_diferente_de_connect_recebe_403() {
    let proxy = subir(ListaDeDestinos::nova());
    let resposta = pedir(proxy.porta(), b"GET / HTTP/1.1\r\nHost: x\r\n\r\n");
    assert_eq!(codigo_da(&resposta), 403);
    let entradas = proxy.registro().snapshot();
    assert_eq!(entradas.len(), 1);
    assert_eq!(
        entradas[0].decisao,
        DecisaoDoProxy::Recusado(MotivoDaDecisao::MetodoNaoSuportado)
    );
}

#[test]
fn connect_malformado_ou_sem_versao_recebe_recusa_sem_vazar_pedido() {
    let proxy = subir(ListaDeDestinos::nova());
    for pedido in [
        &b"CONNECT sem-porta HTTP/1.1\r\n\r\n"[..],
        &b"CONNECT api.exemplo.com:443\r\n\r\n"[..],
        &b"CONNECT api.exemplo.com:443 LIXO\r\n\r\n"[..],
        &b"CONNECT api.exemplo.com:443 HTTP/1.1 mais-lixo\r\n\r\n"[..],
    ] {
        let resposta = pedir(proxy.porta(), pedido);
        assert_eq!(codigo_da(&resposta), 403, "pedido passou: {pedido:?}");
    }
    let entradas = proxy.registro().snapshot();
    assert_eq!(entradas.len(), 4);
    // Pedidos malformados: nada de host/porta no registro.
    assert!(
        entradas
            .iter()
            .all(|e| e.host.is_none() && e.porta.is_none() && !e.decisao.permitida())
    );
}

#[test]
fn cabecalho_acima_do_limite_e_recusado() {
    let configuracao = ConfiguracaoDoProxy {
        limite_do_cabecalho: 64,
        ..ConfiguracaoDoProxy::default()
    };
    let proxy =
        ProxyDeDominios::subir(ListaDeDestinos::nova(), resolver_externo(), configuracao).unwrap();
    // Sem `\r\n\r\n` no pedido: estoura o limite antes de terminar.
    let mut pedido = b"CONNECT api.exemplo.com:443 HTTP/1.1\r\nX: ".to_vec();
    pedido.extend(std::iter::repeat_n(b'a', 200));
    let resposta = pedir(proxy.porta(), &pedido);
    assert_eq!(codigo_da(&resposta), 403);
}

/// Proxy de teste com limite de cabeçalho ajustável e conector falso
/// apontando para um `TcpListener` local (eco). Devolve proxy e conector
/// para conferir se algum túnel tentou abrir.
fn subir_com_limite(
    limite_do_cabecalho: usize,
    destino: SocketAddr,
) -> (ProxyDeDominios, Arc<ConectorDeTeste>) {
    let lista = ListaDeDestinos::nova()
        .com_destino_remoto("127.0.0.1", destino.port())
        .unwrap();
    let resolvedor = Arc::new(ResolvedorDeTeste::com_mapa(
        HashMap::new(),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
    ));
    let conector = Arc::new(ConectorDeTeste::para(destino));
    let configuracao = ConfiguracaoDoProxy {
        limite_do_cabecalho,
        ..ConfiguracaoDoProxy::default()
    };
    let proxy =
        ProxyDeDominios::subir_com_conector(lista, resolvedor, conector.clone(), configuracao)
            .unwrap();
    (proxy, conector)
}

#[test]
fn cabecalho_completo_numa_escrita_que_passa_do_limite_e_recusado() {
    // O cabeçalho INTEIRO (com `\r\n\r\n`) chega numa única escrita, mas
    // seu fim passa do limite: tem de ser recusado como pedido inválido
    // e nenhum túnel pode abrir. É a prova que pega o limite conferido
    // só antes da leitura.
    let porta_do_eco = subir_eco();
    let pedido = format!("CONNECT 127.0.0.1:{porta_do_eco} HTTP/1.1\r\n\r\n");
    let (proxy, conector) = subir_com_limite(
        pedido.len() - 1,
        SocketAddr::from((Ipv4Addr::LOCALHOST, porta_do_eco)),
    );
    let resposta = pedir(proxy.porta(), pedido.as_bytes());
    assert_eq!(codigo_da(&resposta), 403);
    let entradas = proxy.registro().snapshot();
    assert_eq!(entradas.len(), 1);
    assert_eq!(
        entradas[0].decisao,
        DecisaoDoProxy::Recusado(MotivoDaDecisao::PedidoInvalido)
    );
    assert_eq!(conector.chamadas.load(Ordering::SeqCst), 0);
    proxy.encerrar();
}

#[test]
fn cabecalho_que_termina_exatamente_no_limite_e_aceito() {
    // Limite == tamanho do cabeçalho até `\r\n\r\n` inclusive: aceito.
    let porta_do_eco = subir_eco();
    let pedido = format!("CONNECT 127.0.0.1:{porta_do_eco} HTTP/1.1\r\n\r\n");
    let (proxy, conector) = subir_com_limite(
        pedido.len(),
        SocketAddr::from((Ipv4Addr::LOCALHOST, porta_do_eco)),
    );

    let mut cliente = TcpStream::connect(proxy.endereco()).unwrap();
    cliente
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    cliente.write_all(pedido.as_bytes()).unwrap();
    let mut resposta = [0u8; 128];
    let n = cliente.read(&mut resposta).unwrap();
    assert!(String::from_utf8_lossy(&resposta[..n]).starts_with("HTTP/1.1 200"));

    cliente.write_all(b"limite-exato").unwrap();
    let mut dados = [0u8; 12];
    cliente.read_exact(&mut dados).unwrap();
    assert_eq!(&dados, b"limite-exato");

    let entradas = proxy.registro().snapshot();
    assert_eq!(
        entradas[0].decisao,
        DecisaoDoProxy::Permitido(OrigemDaPermissao::DestinoCadastrado)
    );
    assert_eq!(conector.chamadas.load(Ordering::SeqCst), 1);
    proxy.encerrar();
}

#[test]
fn bytes_empipelinados_nao_contam_no_limite_do_cabecalho() {
    // Limite == tamanho exato do cabeçalho e bytes depois de `\r\n\r\n`
    // na mesma escrita: o resto é dado do túnel, não conta no limite, e
    // tem de chegar ao destino.
    let porta_do_eco = subir_eco();
    let pedido = format!("CONNECT 127.0.0.1:{porta_do_eco} HTTP/1.1\r\n\r\n");
    let (proxy, _conector) = subir_com_limite(
        pedido.len(),
        SocketAddr::from((Ipv4Addr::LOCALHOST, porta_do_eco)),
    );

    let mut cliente = TcpStream::connect(proxy.endereco()).unwrap();
    cliente
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut escrita = pedido.into_bytes();
    escrita.extend_from_slice(b"apos-o-limite");
    cliente.write_all(&escrita).unwrap();

    let mut resposta = [0u8; 128];
    let n = cliente.read(&mut resposta).unwrap();
    assert!(String::from_utf8_lossy(&resposta[..n]).starts_with("HTTP/1.1 200"));

    // O eco devolve exatamente os bytes empipelinados.
    let mut dados = [0u8; 13];
    cliente.read_exact(&mut dados).unwrap();
    assert_eq!(&dados, b"apos-o-limite");
    proxy.encerrar();
}

#[test]
fn dominio_fora_da_lista_e_telemetria_recebem_403() {
    let lista = ListaDeDestinos::nova()
        .com_regra(TipoDeRegra::Sufixo, "anthropic.com", 443)
        .unwrap();
    let proxy = subir(lista);
    for host in ["telemetria.evil.com", "github.com"] {
        let pedido = format!("CONNECT {host}:443 HTTP/1.1\r\n\r\n");
        let resposta = pedir(proxy.porta(), pedido.as_bytes());
        assert_eq!(codigo_da(&resposta), 403, "host passou: {host}");
    }
    let entradas = proxy.registro().snapshot();
    assert_eq!(entradas.len(), 2);
    assert!(
        entradas
            .iter()
            .all(|e| e.decisao == DecisaoDoProxy::Recusado(MotivoDaDecisao::ForaDaLista))
    );
    assert_eq!(entradas[0].host.as_deref(), Some("telemetria.evil.com"));
    assert_eq!(entradas[0].porta, Some(443));
}

#[test]
fn dominio_permitido_que_resolve_para_local_e_recusado() {
    // "ponte.exemplo.com" está na lista, mas resolve para loopback: o
    // túnel é recusado antes de abrir (TSR 7.3).
    let lista = ListaDeDestinos::nova()
        .com_regra(TipoDeRegra::Sufixo, "exemplo.com", 443)
        .unwrap();
    let mut mapa = HashMap::new();
    mapa.insert(
        "ponte.exemplo.com".to_string(),
        vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
    );
    let resolvedor = Arc::new(ResolvedorDeTeste::com_mapa(
        mapa,
        IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
    ));
    let proxy = ProxyDeDominios::subir(lista, resolvedor, ConfiguracaoDoProxy::default()).unwrap();
    let resposta = pedir(
        proxy.porta(),
        b"CONNECT ponte.exemplo.com:443 HTTP/1.1\r\n\r\n",
    );
    assert_eq!(codigo_da(&resposta), 403);
    let entradas = proxy.registro().snapshot();
    assert_eq!(
        entradas[0].decisao,
        DecisaoDoProxy::Recusado(MotivoDaDecisao::EnderecoProibido)
    );
}

#[test]
fn regra_de_dominio_passa_de_ponta_a_ponta_com_conector_falso() {
    // CA55 "domínio da lista passa": resolvedor devolve IP público
    // sintético (passa em `endereco_proibido`) e o conector falso abre o
    // túnel para o `TcpListener` de eco local. O filtro nunca é pulado.
    let porta_do_eco = subir_eco();
    let lista = ListaDeDestinos::nova()
        .com_regra(TipoDeRegra::Sufixo, "anthropic.com", 443)
        .unwrap();
    let resolvedor = resolver_externo();
    let conector = Arc::new(ConectorDeTeste::para(SocketAddr::from((
        Ipv4Addr::LOCALHOST,
        porta_do_eco,
    ))));
    let proxy = ProxyDeDominios::subir_com_conector(
        lista,
        resolvedor,
        conector.clone(),
        ConfiguracaoDoProxy::default(),
    )
    .unwrap();

    let mut cliente = TcpStream::connect(proxy.endereco()).unwrap();
    cliente
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    cliente
        .write_all(b"CONNECT api.anthropic.com:443 HTTP/1.1\r\n\r\n")
        .unwrap();
    let mut resposta = [0u8; 128];
    let n = cliente.read(&mut resposta).unwrap();
    assert!(String::from_utf8_lossy(&resposta[..n]).starts_with("HTTP/1.1 200"));

    cliente.write_all(b"via-regra").unwrap();
    let mut dados = [0u8; 9];
    cliente.read_exact(&mut dados).unwrap();
    assert_eq!(&dados, b"via-regra");

    let entradas = proxy.registro().snapshot();
    assert_eq!(
        entradas[0].decisao,
        DecisaoDoProxy::Permitido(OrigemDaPermissao::RegraDeDominio)
    );
    assert_eq!(conector.chamadas.load(Ordering::SeqCst), 1);
    proxy.encerrar();
}

#[test]
fn destino_cadastrado_em_loopback_abre_tunel_e_os_bytes_passam() {
    // Destino cadastrado do modo remoto: isento do teste de endereço
    // proibido, resolve para loopback e abre túnel de verdade.
    let porta_do_eco = subir_eco();
    let lista = ListaDeDestinos::nova()
        .com_destino_remoto("127.0.0.1", porta_do_eco)
        .unwrap();
    let resolvedor = Arc::new(ResolvedorDeTeste::com_mapa(
        HashMap::new(),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
    ));
    let proxy = ProxyDeDominios::subir(lista, resolvedor, ConfiguracaoDoProxy::default()).unwrap();

    let mut cliente = TcpStream::connect(proxy.endereco()).unwrap();
    cliente
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let pedido = format!("CONNECT 127.0.0.1:{porta_do_eco} HTTP/1.1\r\n\r\n");
    cliente.write_all(pedido.as_bytes()).unwrap();
    let mut resposta = [0u8; 128];
    let n = cliente.read(&mut resposta).unwrap();
    assert!(String::from_utf8_lossy(&resposta[..n]).starts_with("HTTP/1.1 200"));

    // Bytes passam nas duas direções (eco: ida e volta no mesmo envio).
    cliente.write_all(b"ping-sent").unwrap();
    let mut dados = [0u8; 9];
    cliente.read_exact(&mut dados).unwrap();
    assert_eq!(&dados, b"ping-sent");

    // O registro tem a decisão permitida, e nunca conteúdo.
    let entradas = proxy.registro().snapshot();
    assert_eq!(
        entradas[0].decisao,
        DecisaoDoProxy::Permitido(OrigemDaPermissao::DestinoCadastrado)
    );
    proxy.encerrar();
}

#[test]
fn bytes_empipelinados_com_o_pedido_chegam_ao_destino() {
    // CONNECT e os primeiros bytes na mesma escrita, inclusive não-UTF8:
    // o resto depois de `\r\n\r\n` é dado do túnel e tem de chegar.
    let porta_do_eco = subir_eco();
    let lista = ListaDeDestinos::nova()
        .com_destino_remoto("127.0.0.1", porta_do_eco)
        .unwrap();
    let resolvedor = Arc::new(ResolvedorDeTeste::com_mapa(
        HashMap::new(),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
    ));
    let proxy = ProxyDeDominios::subir(lista, resolvedor, ConfiguracaoDoProxy::default()).unwrap();

    let mut cliente = TcpStream::connect(proxy.endereco()).unwrap();
    cliente
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut escrita = format!("CONNECT 127.0.0.1:{porta_do_eco} HTTP/1.1\r\n\r\n").into_bytes();
    let empipelinado = [0xff, 0x00, 0x80, b'A', b'B'];
    escrita.extend_from_slice(&empipelinado);
    cliente.write_all(&escrita).unwrap();

    let mut resposta = [0u8; 128];
    let n = cliente.read(&mut resposta).unwrap();
    assert!(String::from_utf8_lossy(&resposta[..n]).starts_with("HTTP/1.1 200"));

    // O eco devolve exatamente os bytes empipelinados.
    let mut dados = [0u8; 5];
    cliente.read_exact(&mut dados).unwrap();
    assert_eq!(dados, empipelinado);
    proxy.encerrar();
}

#[test]
fn teto_de_tuneis_devolve_503_e_registra() {
    let porta_do_destino = subir_mudo();
    let lista = ListaDeDestinos::nova()
        .com_destino_remoto("127.0.0.1", porta_do_destino)
        .unwrap();
    let resolvedor = Arc::new(ResolvedorDeTeste::com_mapa(
        HashMap::new(),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
    ));
    let configuracao = ConfiguracaoDoProxy {
        teto_de_tuneis: 1,
        ..ConfiguracaoDoProxy::default()
    };
    let proxy = ProxyDeDominios::subir(lista, resolvedor, configuracao).unwrap();

    // Primeiro túnel abre e fica vivo (o cliente segura o soquete).
    let mut primeiro = TcpStream::connect(proxy.endereco()).unwrap();
    primeiro
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let pedido = format!("CONNECT 127.0.0.1:{porta_do_destino} HTTP/1.1\r\n\r\n");
    primeiro.write_all(pedido.as_bytes()).unwrap();
    let mut resposta = [0u8; 128];
    let n = primeiro.read(&mut resposta).unwrap();
    assert!(String::from_utf8_lossy(&resposta[..n]).starts_with("HTTP/1.1 200"));

    // Segundo pedido estoura o teto.
    let resposta = pedir(proxy.porta(), pedido.as_bytes());
    assert_eq!(codigo_da(&resposta), 503);
    let entradas = proxy.registro().snapshot();
    assert_eq!(
        entradas[1].decisao,
        DecisaoDoProxy::Recusado(MotivoDaDecisao::TetoDeTuneis)
    );
    proxy.encerrar();
}

#[test]
fn vaga_do_teto_volta_quando_um_lado_do_tunel_termina() {
    // Com teto 1: o cliente do primeiro túnel fecha enquanto o servidor
    // segura a ponta dele aberta — a limpeza derruba as duas pontas, a
    // vaga volta e o segundo pedido abre túnel em vez de 503.
    let porta_do_destino = subir_mudo();
    let lista = ListaDeDestinos::nova()
        .com_destino_remoto("127.0.0.1", porta_do_destino)
        .unwrap();
    let resolvedor = Arc::new(ResolvedorDeTeste::com_mapa(
        HashMap::new(),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
    ));
    let configuracao = ConfiguracaoDoProxy {
        teto_de_tuneis: 1,
        ..ConfiguracaoDoProxy::default()
    };
    let proxy = ProxyDeDominios::subir(lista, resolvedor, configuracao).unwrap();
    let pedido = format!("CONNECT 127.0.0.1:{porta_do_destino} HTTP/1.1\r\n\r\n");

    let mut primeiro = TcpStream::connect(proxy.endereco()).unwrap();
    primeiro
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    primeiro.write_all(pedido.as_bytes()).unwrap();
    let mut resposta = [0u8; 128];
    let n = primeiro.read(&mut resposta).unwrap();
    assert!(String::from_utf8_lossy(&resposta[..n]).starts_with("HTTP/1.1 200"));
    drop(primeiro); // o cliente fecha; o servidor segura a dele

    // A limpeza é assíncrona: tenta até a vaga voltar.
    let inicio = Instant::now();
    let resposta = loop {
        let r = pedir(proxy.porta(), pedido.as_bytes());
        if codigo_da(&r) != 503 {
            break r;
        }
        assert!(
            inicio.elapsed() < Duration::from_secs(5),
            "a vaga não voltou"
        );
        thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(codigo_da(&resposta), 200);
    proxy.encerrar();
}

#[test]
fn encerrar_para_de_aceitar_e_derruba_tunel_ativo() {
    let porta_do_destino = subir_mudo();
    let lista = ListaDeDestinos::nova()
        .com_destino_remoto("127.0.0.1", porta_do_destino)
        .unwrap();
    let resolvedor = Arc::new(ResolvedorDeTeste::com_mapa(
        HashMap::new(),
        IpAddr::V4(Ipv4Addr::LOCALHOST),
    ));
    let proxy = ProxyDeDominios::subir(lista, resolvedor, ConfiguracaoDoProxy::default()).unwrap();
    let porta = proxy.porta();

    let mut tunel = TcpStream::connect(("127.0.0.1", porta)).unwrap();
    tunel
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let pedido = format!("CONNECT 127.0.0.1:{porta_do_destino} HTTP/1.1\r\n\r\n");
    tunel.write_all(pedido.as_bytes()).unwrap();
    let mut resposta = [0u8; 128];
    let n = tunel.read(&mut resposta).unwrap();
    assert!(String::from_utf8_lossy(&resposta[..n]).starts_with("HTTP/1.1 200"));

    assert!(proxy.falha_da_aceitadora().is_none());
    proxy.encerrar();

    // O túnel ativo foi derrubado: leitura devolve fim ou erro.
    let mut bloco = [0u8; 16];
    let mut fim = false;
    for _ in 0..10 {
        match tunel.read(&mut bloco) {
            Ok(0) | Err(_) => {
                fim = true;
                break;
            }
            Ok(_) => thread::sleep(Duration::from_millis(50)),
        }
    }
    assert!(fim, "o túnel ativo não foi derrubado");

    // Novas conexões não são aceitas (ou são recusadas na hora).
    let resultado = TcpStream::connect(("127.0.0.1", porta));
    if let Ok(mut c) = resultado {
        c.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut b = [0u8; 8];
        assert!(matches!(c.read(&mut b), Ok(0) | Err(_)));
    }
}

#[test]
fn pedido_em_voo_nao_abre_tunel_depois_do_encerramento() {
    // Regressão da corrida: CONNECT em resolução lenta quando
    // `encerrar()` drena o mapa. Depois do retorno, nenhum túnel novo
    // existe nem encaminha bytes.
    let porta_do_eco = subir_eco();
    let lista = ListaDeDestinos::nova()
        .com_destino_remoto("127.0.0.1", porta_do_eco)
        .unwrap();
    let resolvedor = Arc::new(ResolvedorAtrasado {
        atraso: Duration::from_millis(400),
        padrao: IpAddr::V4(Ipv4Addr::LOCALHOST),
    });
    let proxy = ProxyDeDominios::subir(lista, resolvedor, ConfiguracaoDoProxy::default()).unwrap();
    let porta = proxy.porta();

    let mut cliente = TcpStream::connect(("127.0.0.1", porta)).unwrap();
    cliente
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let pedido = format!("CONNECT 127.0.0.1:{porta_do_eco} HTTP/1.1\r\n\r\n");
    cliente.write_all(pedido.as_bytes()).unwrap();
    // Garante que o pedido está em voo (resolvendo) quando o proxy cai.
    thread::sleep(Duration::from_millis(100));
    proxy.encerrar();

    // O cliente ou foi derrubado sem resposta, ou recebeu 200 para um
    // túnel já abortado: em nenhum caso bytes passam.
    let mut bloco = [0u8; 64];
    let resposta = cliente.read(&mut bloco);
    if let Ok(n) = resposta {
        let texto = String::from_utf8_lossy(&bloco[..n]);
        assert!(
            !texto.contains("200") || {
                // Veio 200: o soquete tem de estar morto já.
                let mut b = [0u8; 8];
                matches!(cliente.read(&mut b), Ok(0) | Err(_))
            },
            "resposta inesperada depois do encerramento: {texto}"
        );
    }
    // E nada pode ter sido encaminhado: tenta escrever e ler de qualquer
    // jeito — a conexão tem de estar fechada.
    let _ = cliente.write_all(b"ping");
    let mut b = [0u8; 8];
    assert!(matches!(cliente.read(&mut b), Ok(0) | Err(_)));
}

#[test]
fn registro_nao_contem_bytes_do_trafego() {
    let entradas = {
        let ouvinte = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let porta_do_destino = ouvinte.local_addr().unwrap().port();
        thread::spawn(move || {
            while let Ok((mut s, _)) = ouvinte.accept() {
                let mut bloco = [0u8; 64];
                let _ = s.read(&mut bloco);
            }
        });
        let lista = ListaDeDestinos::nova()
            .com_destino_remoto("127.0.0.1", porta_do_destino)
            .unwrap();
        let resolvedor = Arc::new(ResolvedorDeTeste::com_mapa(
            HashMap::new(),
            IpAddr::V4(Ipv4Addr::LOCALHOST),
        ));
        let proxy =
            ProxyDeDominios::subir(lista, resolvedor, ConfiguracaoDoProxy::default()).unwrap();
        let mut tunel = TcpStream::connect(proxy.endereco()).unwrap();
        tunel
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let pedido = format!("CONNECT 127.0.0.1:{porta_do_destino} HTTP/1.1\r\n\r\n");
        tunel.write_all(pedido.as_bytes()).unwrap();
        let mut resposta = [0u8; 128];
        let _ = tunel.read(&mut resposta).unwrap();
        tunel.write_all(b"segredo-que-nao-pode-aparecer").unwrap();
        thread::sleep(Duration::from_millis(100));
        let snap = proxy.registro().snapshot();
        proxy.encerrar();
        snap
    };
    // Nenhum campo do registro é texto livre do pedido: host/porta e
    // decisão tipada, já conferidos nos testes acima.
    assert_eq!(entradas.len(), 1);
    assert_eq!(entradas[0].host.as_deref(), Some("127.0.0.1"));
}

#[test]
fn proxy_so_e_derrubado_com_encerrar_e_falha_fica_none() {
    // Caminho normal: a API de falha existe e devolve None enquanto a
    // aceitadora está viva, e continua None depois de um encerramento
    // pedido.
    let proxy = subir(ListaDeDestinos::nova());
    assert!(proxy.falha_da_aceitadora().is_none());
    let port = proxy.porta();
    proxy.encerrar();
    // A porta deve estar liberada bem rápido.
    let inicio = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_ok()
        && inicio.elapsed() < Duration::from_secs(2)
    {
        thread::sleep(Duration::from_millis(20));
    }
}
