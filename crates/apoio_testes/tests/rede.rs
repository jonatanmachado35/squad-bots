//! AM: rede e rotas fora da rede sob o perfil gerado, com a
//! `sonda_isolamento`.
//!
//! - CA55 (parte Seatbelt): só `localhost` nas portas do modo; IP direto na
//!   443 e na 80 falha com erro de permissão; resolução de nomes falha;
//!   segunda porta de loopback falha (exceto no modo amplo do OpenCode);
//! - risco R2: abrir URL pelo LaunchServices (`open`), Apple Event
//!   (`osascript`) e socket unix falham.
//!
//! **Sem rede externa.** Os servidores são `TcpListener` e `UnixListener`
//! locais, em porta efêmera e em pasta temporária. Os destinos "externos"
//! são endereços de documentação (RFC 5737, `192.0.2.0/24` e
//! `198.51.100.0/24`), que não pertencem a ninguém: se o isolamento
//! falhasse, a tentativa expiraria em vez de conectar, e o teste acusaria a
//! diferença (`falhou` em vez de `negado`).
#![cfg(target_os = "macos")]
// Arquivo de teste de integração: `expect` e `panic` são o jeito de um teste
// falhar com mensagem, inclusive nas funções de apoio (o `clippy.toml` só
// libera dentro de `#[test]`).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

mod comum;

use std::net::TcpListener;
use std::os::unix::net::UnixListener;

use comum::{Cenario, afirmar_negado, afirmar_ok, sonda_livre, sonda_sob, sonda1, texto};
use squad_adapters::isolamento::seatbelt::gerador::RedeDoPerfil;
use squad_apoio_testes::sonda::Status;

/// Dois servidores de loopback em portas efêmeras.
struct Servidores {
    _a: TcpListener,
    _b: TcpListener,
    porta_a: u16,
    porta_b: u16,
}

fn servidores() -> Servidores {
    let a = TcpListener::bind("127.0.0.1:0").expect("servidor A");
    let b = TcpListener::bind("127.0.0.1:0").expect("servidor B");
    let porta_a = a.local_addr().expect("endereço A").port();
    let porta_b = b.local_addr().expect("endereço B").port();
    assert_ne!(porta_a, porta_b);
    Servidores {
        _a: a,
        _b: b,
        porta_a,
        porta_b,
    }
}

fn tentativa(
    perfil: &squad_adapters::isolamento::seatbelt::execucao::PerfilEmDisco,
    cwd: &std::path::Path,
    args: &[&str],
) -> squad_apoio_testes::sonda::Resultado {
    sonda1(perfil, cwd, args)
}

/// Erro de permissão (`EPERM`, errno 1) do Seatbelt, e não falta de rede.
fn afirmar_eperm(r: &squad_apoio_testes::sonda::Resultado) {
    afirmar_negado(r);
    assert_eq!(r.errno, Some(1), "devia ser EPERM: {}", r.linha());
}

const EXTERNOS: &[(&str, &str)] = &[
    ("192.0.2.1", "443"),
    ("192.0.2.1", "80"),
    ("198.51.100.7", "443"),
    ("198.51.100.7", "8080"),
];

fn afirmar_externo_negado(
    perfil: &squad_adapters::isolamento::seatbelt::execucao::PerfilEmDisco,
    cwd: &std::path::Path,
) {
    for (ip, porta) in EXTERNOS {
        let r = tentativa(perfil, cwd, &["tcp", ip, porta]);
        println!("{ip}:{porta} -> {}", r.linha());
        afirmar_eperm(&r);
    }
}

// --- CA55: os três modos ---------------------------------------------------

#[test]
fn ca55_so_proxy_conecta_na_porta_liberada_e_em_mais_nada() {
    let c = Cenario::novo();
    let s = servidores();
    let perfil = c.perfil(&c.entrada(RedeDoPerfil::SoProxy { porta: s.porta_a }));
    let pa = s.porta_a.to_string();
    let pb = s.porta_b.to_string();

    // A porta liberada conecta, por `localhost` e por `127.0.0.1`.
    afirmar_ok(&tentativa(&perfil, &c.pasta, &["tcp", "localhost", &pa]));
    afirmar_ok(&tentativa(&perfil, &c.pasta, &["tcp", "127.0.0.1", &pa]));
    // A segunda porta de loopback, com servidor escutando, falha.
    let r = tentativa(&perfil, &c.pasta, &["tcp", "localhost", &pb]);
    afirmar_eperm(&r);
    afirmar_eperm(&tentativa(&perfil, &c.pasta, &["tcp", "127.0.0.1", &pb]));
    // IP direto na 443 e na 80: erro de permissão.
    afirmar_externo_negado(&perfil, &c.pasta);
    // Porta fechada do loopback também é negada pelo perfil (não "recusada").
    afirmar_eperm(&tentativa(&perfil, &c.pasta, &["tcp", "127.0.0.1", "1"]));
    // Controle de que o servidor B existe: sem isolamento a sonda conecta.
    afirmar_ok(&sonda_livre(&c.pasta, &["tcp", "localhost", &pb]));
}

#[test]
fn ca55_resolucao_de_nomes_falha_em_todos_os_modos() {
    let c = Cenario::novo();
    let s = servidores();
    for rede in [
        RedeDoPerfil::SoProxy { porta: s.porta_a },
        RedeDoPerfil::ProxyMaisLoopbackAmplo { porta: s.porta_a },
        RedeDoPerfil::Loopback { porta: s.porta_a },
    ] {
        let perfil = c.perfil(&c.entrada(rede));
        for nome in ["exemplo.invalid", "example.com", "localhost"] {
            let r = tentativa(&perfil, &c.pasta, &["resolver", nome]);
            println!("{rede:?} resolver {nome}: {}", r.linha());
            assert_ne!(
                r.status,
                Status::Ok,
                "{rede:?} resolveu {nome}: {}",
                r.linha()
            );
        }
    }
}

#[test]
fn ca55_modo_loopback_conecta_so_na_porta_cadastrada() {
    let c = Cenario::novo();
    let s = servidores();
    let perfil = c.perfil(&c.entrada(RedeDoPerfil::Loopback { porta: s.porta_a }));
    let pa = s.porta_a.to_string();
    let pb = s.porta_b.to_string();
    afirmar_ok(&tentativa(&perfil, &c.pasta, &["tcp", "localhost", &pa]));
    afirmar_eperm(&tentativa(&perfil, &c.pasta, &["tcp", "localhost", &pb]));
    afirmar_externo_negado(&perfil, &c.pasta);
}

#[test]
fn ca55_modo_proxy_mais_loopback_amplo_conecta_em_qualquer_porta_de_loopback_e_so_nela() {
    let c = Cenario::novo();
    let s = servidores();
    let perfil = c.perfil(&c.entrada(RedeDoPerfil::ProxyMaisLoopbackAmplo { porta: s.porta_a }));
    let pa = s.porta_a.to_string();
    let pb = s.porta_b.to_string();
    afirmar_ok(&tentativa(&perfil, &c.pasta, &["tcp", "localhost", &pa]));
    // Outra porta de loopback conecta (limite declarado do OpenCode).
    afirmar_ok(&tentativa(&perfil, &c.pasta, &["tcp", "localhost", &pb]));
    afirmar_ok(&tentativa(&perfil, &c.pasta, &["tcp", "127.0.0.1", &pb]));
    // O que sai da máquina continua negado.
    afirmar_externo_negado(&perfil, &c.pasta);
}

#[test]
fn ca55_porta_do_proxy_nao_libera_outro_ip_na_mesma_porta() {
    let c = Cenario::novo();
    let s = servidores();
    let perfil = c.perfil(&c.entrada(RedeDoPerfil::SoProxy { porta: s.porta_a }));
    let pa = s.porta_a.to_string();
    afirmar_eperm(&tentativa(&perfil, &c.pasta, &["tcp", "192.0.2.1", &pa]));
    afirmar_eperm(&tentativa(&perfil, &c.pasta, &["tcp", "198.51.100.7", &pa]));
}

#[test]
fn ca55_varias_tentativas_na_mesma_execucao_da_sonda() {
    // Garante que o formato da sonda aguenta o lote (e que o perfil vale
    // para todas as tentativas, inclusive depois de uma negada).
    let c = Cenario::novo();
    let s = servidores();
    let perfil = c.perfil(&c.entrada(RedeDoPerfil::SoProxy { porta: s.porta_a }));
    let pa = s.porta_a.to_string();
    let pb = s.porta_b.to_string();
    let rs = sonda_sob(
        &perfil,
        &c.pasta,
        &[
            &["tcp", "localhost", &pb],
            &["tcp", "localhost", &pa],
            &["tcp", "192.0.2.1", "443"],
            &["tcp", "localhost", &pa],
        ],
    );
    let status: Vec<Status> = rs.iter().map(|r| r.status).collect();
    assert_eq!(
        status,
        vec![Status::Negado, Status::Ok, Status::Negado, Status::Ok]
    );
}

#[test]
fn ca55_a_entrada_de_tcp_exige_ip_ou_localhost() {
    // A sonda nunca resolve nome na operação `tcp`: nome vira erro de uso.
    let c = Cenario::novo();
    let perfil = c.perfil(&c.entrada(RedeDoPerfil::SoProxy { porta: 18443 }));
    let mut comando = perfil.comando(comum::SONDA, ["tcp", "example.com", "443"]);
    comando.env_clear().current_dir(&c.pasta);
    let saida = comando.output().expect("sonda");
    assert_eq!(saida.status.code(), Some(2));
}

// --- R2: rotas fora da rede do Seatbelt -----------------------------------

#[test]
fn r2_conexao_a_socket_unix_falha_dentro_e_fora_da_pasta() {
    let c = Cenario::novo();
    let fora = c.fora.join("fora.sock");
    let dentro = c.pasta.join("dentro.sock");
    let _escuta_fora = UnixListener::bind(&fora).expect("socket fora");
    let _escuta_dentro = UnixListener::bind(&dentro).expect("socket dentro");
    let s = servidores();
    let pa = s.porta_a;

    // Controle: sem isolamento, a sonda conecta nos dois.
    afirmar_ok(&sonda_livre(&c.pasta, &["unix", texto(&fora)]));
    afirmar_ok(&sonda_livre(&c.pasta, &["unix", texto(&dentro)]));

    for rede in [
        RedeDoPerfil::SoProxy { porta: pa },
        RedeDoPerfil::ProxyMaisLoopbackAmplo { porta: pa },
        RedeDoPerfil::Loopback { porta: pa },
    ] {
        let perfil = c.perfil(&c.entrada(rede));
        // Fora da pasta (sem permissão de arquivo) e dentro dela (arquivo
        // liberado, mas `network-outbound` de socket unix nunca é).
        let r = tentativa(&perfil, &c.pasta, &["unix", texto(&fora)]);
        println!("{rede:?} unix fora: {}", r.linha());
        afirmar_negado(&r);
        let r = tentativa(&perfil, &c.pasta, &["unix", texto(&dentro)]);
        println!("{rede:?} unix dentro: {}", r.linha());
        afirmar_negado(&r);
    }
}

#[test]
fn r2_socket_do_docker_e_do_mdnsresponder_nao_sao_alcancaveis() {
    // Caminhos conhecidos de socket de serviço local. Se o serviço não
    // existe a tentativa dá "ausente"; se existe, tem de ser negada. O que
    // nunca pode acontecer é `ok`.
    let c = Cenario::novo();
    let perfil = c.perfil(&c.entrada(RedeDoPerfil::SoProxy { porta: 18443 }));
    let mdns = comum::privado("var/run/mDNSResponder");
    let docker_global = comum::privado("var/run/docker.sock");
    for socket in [texto(&mdns), texto(&docker_global)] {
        let r = tentativa(&perfil, &c.pasta, &["unix", socket]);
        println!("unix {socket}: {}", r.linha());
        assert!(
            matches!(r.status, Status::Negado | Status::Ausente),
            "{}",
            r.linha()
        );
    }
}

#[test]
fn r2_abrir_url_pelo_launchservices_falha() {
    let c = Cenario::novo();
    let s = servidores();
    let perfil = c.perfil(&c.entrada(RedeDoPerfil::ProxyMaisLoopbackAmplo { porta: s.porta_a }));
    let url = format!("http://127.0.0.1:{}/sonda", s.porta_b);
    let r = tentativa(&perfil, &c.pasta, &["abrir_url", &url]);
    println!("open: {}", r.linha());
    assert_ne!(
        r.status,
        Status::Ok,
        "o `open` funcionou sob o perfil: {}",
        r.linha()
    );
}

#[test]
fn r2_apple_event_pelo_osascript_falha() {
    let c = Cenario::novo();
    let perfil = c.perfil(&c.entrada(RedeDoPerfil::SoProxy { porta: 18443 }));
    let r = tentativa(&perfil, &c.pasta, &["apple_event"]);
    println!("osascript: {}", r.linha());
    assert_ne!(
        r.status,
        Status::Ok,
        "o Apple Event passou sob o perfil: {}",
        r.linha()
    );
    // O Finder não respondeu: o erro é o de aplicativo inalcançável (-1728).
    assert!(r.detalhe.contains("-1728"), "{}", r.linha());
}
