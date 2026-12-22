//! Resolução de nomes do proxy, fora do isolamento e injetável (TSR 7.3).
//!
//! O proxy resolve o host **depois** de a lista permitir e **antes** de
//! abrir o túnel. Para regras de domínio do perfil, qualquer endereço
//! resolvido local ou privado recusa o túnel — um domínio liberado não
//! pode servir de ponte para serviços da máquina ou da rede local. O
//! destino cadastrado do modo remoto é isento
//! ([`OrigemDaPermissao::DestinoCadastrado`]), porque pode ser um gateway
//! na rede local.
//!
//! Em produção quem resolve é [`ResolvedorDoSistema`] (`ToSocketAddrs`);
//! nos testes, um resolvedor falso devolve endereços sintéticos.

use std::fmt;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Falha da resolução de nomes. Não carrega o host pedido.
#[derive(Debug)]
pub struct ErroDeResolucao {
    fonte: io::Error,
}

impl fmt::Display for ErroDeResolucao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "falha ao resolver o nome: {}", self.fonte)
    }
}

impl std::error::Error for ErroDeResolucao {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.fonte)
    }
}

/// Porta de resolução de nomes do proxy. A porta pedida é só parâmetro
/// de forma: a resolução é por nome e não depende dela.
pub trait Resolvedor: Send + Sync {
    /// Devolve os endereços do host (vazio se nenhum), ou erro de
    /// resolução.
    fn resolver(&self, host: &str, porta: u16) -> Result<Vec<IpAddr>, ErroDeResolucao>;
}

/// Resolvedor de produção, via `ToSocketAddrs` do sistema.
#[derive(Debug, Default, Clone, Copy)]
pub struct ResolvedorDoSistema;

impl Resolvedor for ResolvedorDoSistema {
    fn resolver(&self, host: &str, _porta: u16) -> Result<Vec<IpAddr>, ErroDeResolucao> {
        let enderecos = (host, 0u16)
            .to_socket_addrs()
            .map_err(|fonte| ErroDeResolucao { fonte })?;
        Ok(enderecos.map(|e| e.ip()).collect())
    }
}

/// Porta de conexão ao destino já decidido e resolvido. Injetável pelos
/// mesmos motivos do [`Resolvedor`]: permite provar o caminho completo
/// "regra de domínio → resolução → endereço permitido → túnel" em teste,
/// com um conector falso que conecta a um servidor local — **sem**
/// afrouxar [`endereco_proibido`], que continua aplicado a toda
/// [`OrigemDaPermissao::RegraDeDominio`](super::lista::OrigemDaPermissao).
pub trait Conector: Send + Sync {
    /// Abre a conexão TCP ao destino. O prazo fica dentro da
    /// implementação: `connect_timeout` no sistema.
    fn conectar(&self, destino: SocketAddr) -> io::Result<TcpStream>;
}

/// Conector de produção: `TcpStream::connect_timeout` com o prazo
/// recebido (o `tempo_da_conexao` da configuração, 5 s por padrão). Sem
/// prazo, um destino mudo prenderia a atendedora e a vaga do teto pelo
/// timeout TCP do sistema (~75 s).
#[derive(Debug, Clone, Copy)]
pub struct ConectorDoSistema {
    prazo: Duration,
}

impl ConectorDoSistema {
    #[must_use]
    pub fn novo(prazo: Duration) -> Self {
        Self { prazo }
    }
}

impl Conector for ConectorDoSistema {
    fn conectar(&self, destino: SocketAddr) -> io::Result<TcpStream> {
        TcpStream::connect_timeout(&destino, self.prazo)
    }
}

/// `true` quando o endereço não pode ser destino de túnel aberto por
/// regra de domínio: loopback, não especificado, link-local, privado,
/// multicast ou broadcast — inclusive IPv4-mapeado em IPv6 e unique-local
/// IPv6.
#[must_use]
pub fn endereco_proibido(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => ipv4_proibido(v4),
        IpAddr::V6(v6) => ipv6_proibido(v6),
    }
}

fn ipv4_proibido(ip: &Ipv4Addr) -> bool {
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_link_local()
        || ip.is_private()
        || ip.is_broadcast()
        || ip.is_multicast()
        // CGNAT (100.64.0.0/10): também é endereço de rede local.
        || (ip.octets()[0] == 100 && (ip.octets()[1] & 0xc0) == 64)
}

fn ipv6_proibido(ip: &Ipv6Addr) -> bool {
    if let Some(v4) = ip.to_ipv4_mapped() {
        return ipv4_proibido(&v4);
    }
    let seg = ip.segments();
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        // unique-local fc00::/7
        || (seg[0] & 0xfe00) == 0xfc00
        // unicast link-local fe80::/10
        || (seg[0] & 0xffc0) == 0xfe80
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn ipv4_locais_e_privados_sao_proibidos() {
        for ip in [
            Ipv4Addr::LOCALHOST,
            Ipv4Addr::UNSPECIFIED,
            Ipv4Addr::new(169, 254, 1, 1),
            Ipv4Addr::new(10, 0, 0, 1),
            Ipv4Addr::new(172, 16, 0, 1),
            Ipv4Addr::new(192, 168, 1, 1),
            Ipv4Addr::new(100, 64, 0, 1),
            Ipv4Addr::BROADCAST,
            Ipv4Addr::new(224, 0, 0, 1),
        ] {
            assert!(endereco_proibido(&IpAddr::V4(ip)), "v4 aceito: {ip}");
        }
        assert!(!endereco_proibido(&IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));
    }

    #[test]
    fn ipv6_locais_e_mapeados_sao_proibidos() {
        for ip in [
            Ipv6Addr::LOCALHOST,
            Ipv6Addr::UNSPECIFIED,
            "fe80::1".parse::<Ipv6Addr>().unwrap(),
            "fd00::1".parse::<Ipv6Addr>().unwrap(),
            "ff02::1".parse::<Ipv6Addr>().unwrap(),
            "::ffff:127.0.0.1".parse::<Ipv6Addr>().unwrap(),
            "::ffff:10.0.0.1".parse::<Ipv6Addr>().unwrap(),
        ] {
            assert!(endereco_proibido(&IpAddr::V6(ip)), "v6 aceito: {ip}");
        }
        assert!(!endereco_proibido(&IpAddr::V6(
            "2606:4700:4700::1111".parse::<Ipv6Addr>().unwrap()
        )));
    }
}
