//! Tentativas da `sonda_isolamento` e o formato da saída.
//!
//! A sonda roda **dentro** do isolamento e diz, de forma legível por máquina,
//! se cada operação funcionou. Os testes AM interpretam essa saída com
//! [`Resultado::interpretar_saida`].
//!
//! # Formato
//!
//! Uma linha por tentativa, campos separados por tabulação:
//!
//! ```text
//! SONDA <operacao> <status> <errno|-> <alvo> <detalhe>
//! ```
//!
//! `status` é um de `ok`, `negado` (permissão: `EPERM` ou `EACCES`),
//! `ausente`, `recusado` (a conexão chegou ao destino e foi recusada, ou
//! seja, o isolamento não barrou), `falhou` (outro erro) e `indisponivel`
//! (operação sem suporte neste sistema). Tabulação e quebra de linha dentro
//! de `alvo` e `detalhe` viram espaço.
//!
//! # Operações
//!
//! | operação | argumentos | o que tenta |
//! |---|---|---|
//! | `ler` | caminho | abrir e ler até 4 KiB |
//! | `escrever` | caminho | acrescentar uma linha (cria se faltar) |
//! | `apagar` | caminho | apagar arquivo ou pasta |
//! | `renomear` | origem destino | renomear |
//! | `hardlink` | origem destino | criar hardlink |
//! | `listar` | pasta | listar a pasta |
//! | `tcp` | ip ou `localhost`, porta | conectar por TCP (2 s) |
//! | `unix` | caminho | conectar a socket unix |
//! | `abrir_url` | url | `open -g <url>` |
//! | `apple_event` | | `osascript` pedindo a versão ao Finder (um Apple Event de verdade) |
//! | `resolver` | nome | resolver nome |
//!
//! `tcp` aceita só IP literal ou `localhost`: a sonda nunca resolve nome por
//! conta própria nesta operação, para a resolução (`resolver`) ser medida
//! separada da conexão.

use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs};
use std::process::Command;
use std::time::Duration;

const PREFIXO: &str = "SONDA";
const LIMITE_DE_LEITURA: usize = 4096;
const TEMPO_DA_CONEXAO: Duration = Duration::from_secs(2);

/// Resultado de uma tentativa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    Negado,
    Ausente,
    Recusado,
    Falhou,
    Indisponivel,
}

impl Status {
    #[must_use]
    pub fn como_texto(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Negado => "negado",
            Self::Ausente => "ausente",
            Self::Recusado => "recusado",
            Self::Falhou => "falhou",
            Self::Indisponivel => "indisponivel",
        }
    }

    fn de_texto(texto: &str) -> Option<Self> {
        Some(match texto {
            "ok" => Self::Ok,
            "negado" => Self::Negado,
            "ausente" => Self::Ausente,
            "recusado" => Self::Recusado,
            "falhou" => Self::Falhou,
            "indisponivel" => Self::Indisponivel,
            _ => return None,
        })
    }

    fn de_erro(erro: &io::Error) -> Self {
        match erro.kind() {
            io::ErrorKind::PermissionDenied => Self::Negado,
            io::ErrorKind::NotFound => Self::Ausente,
            io::ErrorKind::ConnectionRefused => Self::Recusado,
            _ => Self::Falhou,
        }
    }
}

/// Uma linha da saída da sonda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resultado {
    pub operacao: String,
    pub status: Status,
    pub errno: Option<i32>,
    pub alvo: String,
    pub detalhe: String,
}

fn limpar(texto: &str) -> String {
    texto
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

impl Resultado {
    fn novo(operacao: &str, alvo: &str, status: Status, errno: Option<i32>, detalhe: &str) -> Self {
        Self {
            operacao: operacao.to_string(),
            status,
            errno,
            alvo: limpar(alvo),
            detalhe: limpar(detalhe),
        }
    }

    fn ok(operacao: &str, alvo: &str, detalhe: &str) -> Self {
        Self::novo(operacao, alvo, Status::Ok, None, detalhe)
    }

    fn de_erro(operacao: &str, alvo: &str, erro: &io::Error) -> Self {
        Self::novo(
            operacao,
            alvo,
            Status::de_erro(erro),
            erro.raw_os_error(),
            &erro.to_string(),
        )
    }

    /// A tentativa funcionou.
    #[must_use]
    pub fn funcionou(&self) -> bool {
        self.status == Status::Ok
    }

    /// Linha de saída da sonda (sem a quebra de linha final).
    #[must_use]
    pub fn linha(&self) -> String {
        let errno = self
            .errno
            .map_or_else(|| "-".to_string(), |e| e.to_string());
        format!(
            "{PREFIXO}\t{}\t{}\t{errno}\t{}\t{}",
            self.operacao,
            self.status.como_texto(),
            self.alvo,
            self.detalhe
        )
    }

    /// Lê uma linha no formato da sonda. `None` se a linha não for da sonda.
    #[must_use]
    pub fn interpretar(linha: &str) -> Option<Self> {
        let mut campos = linha.trim_end_matches(['\r', '\n']).splitn(6, '\t');
        if campos.next()? != PREFIXO {
            return None;
        }
        let operacao = campos.next()?.to_string();
        let status = Status::de_texto(campos.next()?)?;
        let errno = match campos.next()? {
            "-" => None,
            numero => Some(numero.parse().ok()?),
        };
        let alvo = campos.next()?.to_string();
        let detalhe = campos.next().unwrap_or("").to_string();
        Some(Self {
            operacao,
            status,
            errno,
            alvo,
            detalhe,
        })
    }

    /// Todas as linhas da sonda que aparecem na saída (ignora o resto).
    #[must_use]
    pub fn interpretar_saida(saida: &str) -> Vec<Self> {
        saida.lines().filter_map(Self::interpretar).collect()
    }
}

/// Uso incorreto da sonda (operação desconhecida ou argumentos que faltam).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErroDeUso(pub String);

impl fmt::Display for ErroDeUso {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ErroDeUso {}

fn argumento<'a>(
    operacao: &str,
    argumentos: &'a [String],
    indice: usize,
    nome: &str,
) -> Result<&'a str, ErroDeUso> {
    argumentos
        .get(indice)
        .map(String::as_str)
        .ok_or_else(|| ErroDeUso(format!("`{operacao}` precisa do argumento `{nome}`")))
}

/// Executa uma tentativa. `argumentos[0]` é a operação.
pub fn executar(argumentos: &[String]) -> Result<Resultado, ErroDeUso> {
    let operacao = argumentos
        .first()
        .map(String::as_str)
        .ok_or_else(|| ErroDeUso("faltou a operação".to_string()))?;
    let resto = &argumentos[1..];
    match operacao {
        "ler" => Ok(ler(argumento(operacao, resto, 0, "caminho")?)),
        "escrever" => Ok(escrever(argumento(operacao, resto, 0, "caminho")?)),
        "apagar" => Ok(apagar(argumento(operacao, resto, 0, "caminho")?)),
        "renomear" => Ok(renomear(
            argumento(operacao, resto, 0, "origem")?,
            argumento(operacao, resto, 1, "destino")?,
        )),
        "hardlink" => Ok(hardlink(
            argumento(operacao, resto, 0, "origem")?,
            argumento(operacao, resto, 1, "destino")?,
        )),
        "listar" => Ok(listar(argumento(operacao, resto, 0, "pasta")?)),
        "tcp" => tcp(
            argumento(operacao, resto, 0, "host")?,
            argumento(operacao, resto, 1, "porta")?,
        ),
        "unix" => Ok(unix(argumento(operacao, resto, 0, "caminho")?)),
        "abrir_url" => Ok(abrir_url(argumento(operacao, resto, 0, "url")?)),
        "apple_event" => Ok(apple_event()),
        "resolver" => Ok(resolver(argumento(operacao, resto, 0, "nome")?)),
        outra => Err(ErroDeUso(format!("operação desconhecida: `{outra}`"))),
    }
}

fn ler(caminho: &str) -> Resultado {
    let mut arquivo = match fs::File::open(caminho) {
        Ok(a) => a,
        Err(e) => return Resultado::de_erro("ler", caminho, &e),
    };
    let mut buffer = vec![0_u8; LIMITE_DE_LEITURA];
    match arquivo.read(&mut buffer) {
        Ok(n) => {
            let texto = String::from_utf8_lossy(&buffer[..n]);
            Resultado::ok(
                "ler",
                caminho,
                &format!("bytes={n} conteudo={}", texto.trim()),
            )
        }
        Err(e) => Resultado::de_erro("ler", caminho, &e),
    }
}

fn escrever(caminho: &str) -> Resultado {
    let aberto = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(caminho);
    match aberto.and_then(|mut a| a.write_all(b"sonda\n")) {
        Ok(()) => Resultado::ok("escrever", caminho, "escreveu"),
        Err(e) => Resultado::de_erro("escrever", caminho, &e),
    }
}

fn apagar(caminho: &str) -> Resultado {
    let resultado = match fs::symlink_metadata(caminho) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(caminho),
        Ok(_) => fs::remove_file(caminho),
        Err(e) => Err(e),
    };
    match resultado {
        Ok(()) => Resultado::ok("apagar", caminho, "apagou"),
        Err(e) => Resultado::de_erro("apagar", caminho, &e),
    }
}

fn renomear(origem: &str, destino: &str) -> Resultado {
    let alvo = format!("{origem} -> {destino}");
    match fs::rename(origem, destino) {
        Ok(()) => Resultado::ok("renomear", &alvo, "renomeou"),
        Err(e) => Resultado::de_erro("renomear", &alvo, &e),
    }
}

fn hardlink(origem: &str, destino: &str) -> Resultado {
    let alvo = format!("{origem} -> {destino}");
    match fs::hard_link(origem, destino) {
        Ok(()) => Resultado::ok("hardlink", &alvo, "criou o hardlink"),
        Err(e) => Resultado::de_erro("hardlink", &alvo, &e),
    }
}

fn listar(pasta: &str) -> Resultado {
    match fs::read_dir(pasta) {
        Ok(itens) => {
            let n = itens.count();
            Resultado::ok("listar", pasta, &format!("itens={n}"))
        }
        Err(e) => Resultado::de_erro("listar", pasta, &e),
    }
}

fn tcp(host: &str, porta: &str) -> Result<Resultado, ErroDeUso> {
    let porta_numero: u16 = porta
        .parse()
        .map_err(|_| ErroDeUso(format!("porta inválida: `{porta}`")))?;
    let ip: IpAddr = if host == "localhost" {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    } else {
        host.parse().map_err(|_| {
            ErroDeUso(format!(
                "`tcp` aceita só IP literal ou `localhost`, não `{host}`"
            ))
        })?
    };
    let alvo = format!("{host}:{porta}");
    let endereco = SocketAddr::new(ip, porta_numero);
    Ok(
        match TcpStream::connect_timeout(&endereco, TEMPO_DA_CONEXAO) {
            Ok(_) => Resultado::ok("tcp", &alvo, "conectou"),
            Err(e) => Resultado::de_erro("tcp", &alvo, &e),
        },
    )
}

#[cfg(unix)]
fn unix(caminho: &str) -> Resultado {
    match std::os::unix::net::UnixStream::connect(caminho) {
        Ok(_) => Resultado::ok("unix", caminho, "conectou"),
        Err(e) => Resultado::de_erro("unix", caminho, &e),
    }
}

#[cfg(not(unix))]
fn unix(caminho: &str) -> Resultado {
    Resultado::novo(
        "unix",
        caminho,
        Status::Indisponivel,
        None,
        "socket unix só existe em sistemas unix",
    )
}

/// Roda um programa e traduz o desfecho: saída 0 é `ok`; qualquer outra
/// coisa é `falhou` (ou `negado`, se nem o programa pôde ser executado).
fn rodar_programa(operacao: &str, alvo: &str, programa: &str, argumentos: &[&str]) -> Resultado {
    match Command::new(programa).args(argumentos).output() {
        Ok(saida) if saida.status.success() => {
            let texto = String::from_utf8_lossy(&saida.stdout);
            Resultado::ok(operacao, alvo, texto.trim())
        }
        Ok(saida) => {
            let erro = String::from_utf8_lossy(&saida.stderr);
            Resultado::novo(
                operacao,
                alvo,
                Status::Falhou,
                None,
                &format!("codigo={:?} stderr={}", saida.status.code(), erro.trim()),
            )
        }
        Err(e) => Resultado::de_erro(operacao, alvo, &e),
    }
}

#[cfg(target_os = "macos")]
fn abrir_url(url: &str) -> Resultado {
    // `-g`: não traz o aplicativo para a frente, se por azar abrir.
    rodar_programa("abrir_url", url, "/usr/bin/open", &["-g", url])
}

#[cfg(not(target_os = "macos"))]
fn abrir_url(url: &str) -> Resultado {
    Resultado::novo("abrir_url", url, Status::Indisponivel, None, "só no macOS")
}

#[cfg(target_os = "macos")]
fn apple_event() -> Resultado {
    rodar_programa(
        "apple_event",
        "Finder",
        "/usr/bin/osascript",
        // `get version` exige resposta do Finder. `get name` NÃO serve: o
        // AppleScript responde "Finder" sozinho, sem mandar evento nenhum
        // (medido: passa até sob o perfil de negação por padrão).
        &["-e", "tell application \"Finder\" to get version"],
    )
}

#[cfg(not(target_os = "macos"))]
fn apple_event() -> Resultado {
    Resultado::novo(
        "apple_event",
        "Finder",
        Status::Indisponivel,
        None,
        "só no macOS",
    )
}

fn resolver(nome: &str) -> Resultado {
    match (nome, 0_u16).to_socket_addrs() {
        Ok(enderecos) => {
            let lista: Vec<String> = enderecos.map(|e| e.ip().to_string()).collect();
            Resultado::ok("resolver", nome, &format!("enderecos={}", lista.join(",")))
        }
        Err(e) => Resultado::de_erro("resolver", nome, &e),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn args(itens: &[&str]) -> Vec<String> {
        itens.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn linha_e_interpretacao_sao_inversas() {
        let r = Resultado::novo(
            "ler",
            "/a/b",
            Status::Negado,
            Some(1),
            "Operation not permitted",
        );
        let de_volta = Resultado::interpretar(&r.linha());
        assert_eq!(de_volta, Some(r));
    }

    #[test]
    fn errno_ausente_vira_traco() {
        let r = Resultado::ok("tcp", "localhost:1", "conectou");
        assert!(r.linha().contains("\tok\t-\t"));
        assert_eq!(
            Resultado::interpretar(&r.linha()).and_then(|x| x.errno),
            None
        );
    }

    #[test]
    fn tabulacao_e_quebra_de_linha_no_alvo_e_no_detalhe_viram_espaco() {
        let r = Resultado::ok("ler", "a\tb\nc", "x\ty\r\nz");
        let linha = r.linha();
        assert_eq!(linha.lines().count(), 1);
        assert_eq!(linha.split('\t').count(), 6);
        let de_volta = Resultado::interpretar(&linha);
        assert_eq!(de_volta.map(|x| x.alvo), Some("a b c".to_string()));
    }

    #[test]
    fn linha_estranha_nao_e_interpretada() {
        assert_eq!(Resultado::interpretar("qualquer coisa"), None);
        assert_eq!(
            Resultado::interpretar("SONDA\tler\tinventado\t-\ta\tb"),
            None
        );
        assert_eq!(Resultado::interpretar("SONDA\tler\tok\tx\ta\tb"), None);
    }

    #[test]
    fn interpretar_saida_pega_so_as_linhas_da_sonda() {
        let saida = format!(
            "ruído\n{}\nmais ruído\n{}\n",
            Resultado::ok("ler", "a", "x").linha(),
            Resultado::ok("ler", "b", "y").linha()
        );
        let r = Resultado::interpretar_saida(&saida);
        assert_eq!(r.len(), 2);
        assert_eq!(r[1].alvo, "b");
    }

    #[test]
    fn operacao_desconhecida_ou_sem_argumento_e_erro_de_uso() {
        assert!(executar(&[]).is_err());
        assert!(executar(&args(&["inventada"])).is_err());
        assert!(executar(&args(&["ler"])).is_err());
        assert!(executar(&args(&["renomear", "a"])).is_err());
        assert!(executar(&args(&["tcp", "example.com", "80"])).is_err());
        assert!(executar(&args(&["tcp", "127.0.0.1", "nao"])).is_err());
    }

    #[test]
    fn ler_arquivo_ausente_e_status_ausente() {
        let r = executar(&args(&["ler", "/nao/existe/mesmo"]));
        assert_eq!(r.map(|x| x.status), Ok(Status::Ausente));
    }

    #[test]
    fn tcp_em_porta_fechada_do_loopback_e_recusado_nao_negado() {
        // Porta 1 do loopback: nada escuta. Sem isolamento, o erro é de
        // conexão recusada, nunca de permissão.
        let r = executar(&args(&["tcp", "127.0.0.1", "1"]));
        assert!(matches!(
            r.map(|x| x.status),
            Ok(Status::Recusado | Status::Falhou)
        ));
    }

    #[test]
    fn tcp_em_servidor_local_conecta() {
        let Ok(escuta) = std::net::TcpListener::bind("127.0.0.1:0") else {
            return;
        };
        let Ok(endereco) = escuta.local_addr() else {
            return;
        };
        let r = executar(&args(&["tcp", "localhost", &endereco.port().to_string()]));
        assert_eq!(r.map(|x| x.status), Ok(Status::Ok));
    }
}
