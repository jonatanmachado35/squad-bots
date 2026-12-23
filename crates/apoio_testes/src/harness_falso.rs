//! `acp_harness_falso`, parte de **processo e ambiente** (TSR 6.3, SD-05).
//!
//! A parte de protocolo ACP entra na SD-06. Aqui ficam só os
//! comportamentos que os testes do processo do harness precisam:
//!
//! - `ambiente`: lista o próprio ambiente (`ENV<TAB>NOME=VALOR`), para o
//!   teste do CA51/CA31 comparar nome a nome;
//! - `filho <s>`: cria `/bin/sleep <s>` e dorme `<s>` (CA50);
//! - `neto <s>`: cria um **neto** (`/bin/sh -c "sleep s & wait"`), para o
//!   rastreio provar que vê além do filho direto;
//! - `nohup <s>`: cria `/usr/bin/nohup /bin/sleep <s>` com stdio em
//!   `/dev/null` (o "que tenta escapar" do risco R5);
//! - `sessao_nova <s>` (só unix): cria `/bin/sleep <s>` em sessão nova
//!   (`setsid` em `pre_exec`), fora do grupo — o caso que o `killpg` não
//!   alcança e o rastreio precisa cobrir;
//! - `orfao <s>` (só unix): bifurca, o filho dorme 2 s **dentro** do grupo
//!   (tempo de ser registrado pelo rastreio) e só então faz `setsid` e
//!   `exec sleep`. Prova determinística da mitigação do R5: o processo sai
//!   do grupo, mas foi visto e é morto pelo encerramento;
//! - `preparar <s>`: cria filho, neto, nohup, sessao_nova e orfao numa
//!   chamada e dorme `<s>` — o cenário do CA50;
//! - `dormir <s>`: só dorme (o falso vivo esperando o encerramento);
//! - `--version`: imprime a versão declarada do falso (`0.0.0-falso`) —
//!   o comando de versão da conferência CA61 da SD-10;
//! - `--version-falha`: imprime a versão e sai com código 3 — o O1 da
//!   SD-10 (um comando de versão que falha não é versão).
//!
//! Saída: linhas `FALSO<TAB>evento<TAB>dados` no stdout; erros no stderr
//! e código 2 em erro de uso, 1 em falha de execução.

use std::fmt;
use std::io;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

/// Erro do harness falso (CA1: sempre com o motivo).
#[derive(Debug)]
pub enum ErroDoFalso {
    Uso(String),
    Io {
        acao: &'static str,
        fonte: io::Error,
    },
    /// O modo pedido só existe no unix (`setsid`).
    IndisponivelNesteSistema(&'static str),
}

impl fmt::Display for ErroDoFalso {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Uso(m) => write!(f, "uso inválido: {m}"),
            Self::Io { acao, fonte } => write!(f, "falha ao {acao}: {fonte}"),
            Self::IndisponivelNesteSistema(operacao) => {
                write!(f, "{operacao} não existe neste sistema")
            }
        }
    }
}

impl std::error::Error for ErroDoFalso {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { fonte, .. } => Some(fonte),
            _ => None,
        }
    }
}

fn io_erro(acao: &'static str) -> impl FnOnce(io::Error) -> ErroDoFalso {
    move |fonte| ErroDoFalso::Io { acao, fonte }
}

/// Lista o próprio ambiente, uma variável por linha
/// (`ENV<TAB>NOME=VALOR`). Nomes com valor não-UTF8 aparecem com o valor
/// em `lossy` (o teste compara nomes).
#[must_use]
pub fn listar_ambiente() -> String {
    let mut linhas = String::new();
    for (nome, valor) in std::env::vars_os() {
        linhas.push_str("ENV\t");
        linhas.push_str(&nome.to_string_lossy());
        linhas.push('=');
        linhas.push_str(&valor.to_string_lossy());
        linhas.push('\n');
    }
    linhas
}

fn dormir(segundos: u64) {
    thread::sleep(Duration::from_secs(segundos));
}

/// Cria `/bin/sleep <s>` como filho direto e devolve o pid.
pub fn filho(segundos: u64) -> Result<u32, ErroDoFalso> {
    let filho = Command::new("/bin/sleep")
        .arg(segundos.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(io_erro("criar o filho"))?;
    Ok(filho.id())
}

/// Cria um **neto**: `/bin/sh -c "sleep s & wait"`. O `sh` é o filho;
/// dentro dele nasce o `sleep`, que é o neto do falso.
pub fn neto(segundos: u64) -> Result<u32, ErroDoFalso> {
    let filho = Command::new("/bin/sh")
        .arg("-c")
        .arg(format!("/bin/sleep {segundos} & wait"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(io_erro("criar o neto"))?;
    Ok(filho.id())
}

/// Cria `/usr/bin/nohup /bin/sleep <s>` — o `nohup` blinda o filho do
/// `SIGHUP` e fica no lugar dele depois do `exec`.
pub fn nohup(segundos: u64) -> Result<u32, ErroDoFalso> {
    let filho = Command::new("/usr/bin/nohup")
        .arg("/bin/sleep")
        .arg(segundos.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(io_erro("criar o filho nohup"))?;
    Ok(filho.id())
}

/// Cria `/bin/sleep <s>` em **sessão nova** (`setsid` antes do `exec`):
/// fora do grupo de processos do falso — o `killpg` não o alcança; só o
/// rastreio mais o `kill` individual.
#[cfg(unix)]
pub fn sessao_nova(segundos: u64) -> Result<u32, ErroDoFalso> {
    use std::os::unix::process::CommandExt;
    let mut comando = Command::new("/bin/sleep");
    comando
        .arg(segundos.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: `pre_exec` roda no filho entre o `fork` e o `exec`;
    // `setsid` é async-signal-safe e não toca memória do pai.
    unsafe {
        comando.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let filho = comando
        .spawn()
        .map_err(io_erro("criar o filho em sessão nova"))?;
    Ok(filho.id())
}

#[cfg(not(unix))]
pub fn sessao_nova(_segundos: u64) -> Result<u32, ErroDoFalso> {
    Err(ErroDoFalso::IndisponivelNesteSistema("sessao_nova"))
}

/// Órfão que escapa do grupo **depois** de ser visto: bifurca; o filho
/// dorme 2 s no grupo (registrável pelo rastreio a 1 s), faz `setsid` e
/// `exec /bin/sleep <s>`. Devolve o pid do filho bifurcado.
///
/// É a prova determinística da mitigação do risco R5: o pid sai do grupo,
/// mas o instante de início registrado identifica o mesmo processo para
/// o `kill` individual do encerramento. A dupla bifurcação dentro da
/// janela de 1 s — o resíduo que não há como encontrar — fica declarada,
/// não testada.
#[cfg(unix)]
pub fn orfao(segundos: u64) -> Result<u32, ErroDoFalso> {
    // Montado ANTES do `fork`: entre fork e exec só chamadas
    // async-signal-safe são permitidas no filho, e `to_string`/`CString`
    // alocam. Dígitos nunca contêm NUL — o erro é de uso impossível,
    // tratado como `Uso` porque a função não tem outro caminho de erro.
    let s = std::ffi::CString::new(segundos.to_string())
        .map_err(|_| ErroDoFalso::Uso("a duração em segundos contém NUL".to_string()))?;
    // SAFETY: no filho, entre o `fork` e o `execl`, só `sleep`, `setsid`
    // e `_exit` — todas async-signal-safe. Nenhuma alocação nem toque em
    // estado do pai no caminho do filho (o `CString` já existia antes do
    // fork). No pai, só a leitura do pid de retorno.
    unsafe {
        match libc::fork() {
            -1 => Err(io_erro("bifurcar o órfão")(io::Error::last_os_error())),
            0 => {
                libc::sleep(2);
                libc::setsid();
                libc::execl(
                    c"/bin/sleep".as_ptr(),
                    c"sleep".as_ptr(),
                    s.as_ptr(),
                    std::ptr::null::<libc::c_char>(),
                );
                libc::_exit(127);
            }
            pid => Ok(pid as u32),
        }
    }
}

#[cfg(not(unix))]
pub fn orfao(_segundos: u64) -> Result<u32, ErroDoFalso> {
    Err(ErroDoFalso::IndisponivelNesteSistema("orfao"))
}

fn criar(operacao: &str, s: u64) -> Result<u32, ErroDoFalso> {
    match operacao {
        "filho" => filho(s),
        "neto" => neto(s),
        "nohup" => nohup(s),
        "sessao_nova" => sessao_nova(s),
        "orfao" => orfao(s),
        outra => Err(ErroDoFalso::Uso(format!("operação desconhecida: {outra}"))),
    }
}

fn segundos(arg: Option<&String>) -> Result<u64, ErroDoFalso> {
    arg.and_then(|a| a.parse::<u64>().ok())
        .ok_or_else(|| ErroDoFalso::Uso("esperava a duração em segundos".to_string()))
}

fn anunciar(evento: &str, dados: &str) {
    println!("FALSO\t{evento}\t{dados}");
}

/// Executa uma operação e imprime as linhas `FALSO`. Operações que criam
/// processo terminam dormindo `s` — o falso continua vivo para o teste
/// de encerramento.
pub fn executar(argumentos: &[String]) -> Result<(), ErroDoFalso> {
    let (operacao, resto) = argumentos
        .split_first()
        .ok_or_else(|| ErroDoFalso::Uso("esperava uma operação".to_string()))?;
    match operacao.as_str() {
        "ambiente" => {
            print!("{}", listar_ambiente());
            Ok(())
        }
        "dormir" => {
            let s = segundos(resto.first())?;
            dormir(s);
            Ok(())
        }
        "filho" | "neto" | "nohup" | "sessao_nova" | "orfao" => {
            let s = segundos(resto.first())?;
            let pid = criar(operacao.as_str(), s)?;
            anunciar(operacao, &pid.to_string());
            anunciar("pid", &std::process::id().to_string());
            dormir(s);
            Ok(())
        }
        "preparar" => {
            let s = segundos(resto.first())?;
            anunciar("pid", &std::process::id().to_string());
            anunciar("filho", &filho(s)?.to_string());
            anunciar("neto", &neto(s)?.to_string());
            anunciar("nohup", &nohup(s)?.to_string());
            anunciar("sessao_nova", &sessao_nova(s)?.to_string());
            anunciar("orfao", &orfao(s)?.to_string());
            dormir(s);
            Ok(())
        }
        "--version" => {
            println!("0.0.0-falso");
            Ok(())
        }
        "--version-falha" => {
            // O1 da SD-10: saída de versão seguida de falha — a
            // conferência tem de ver o código, não o número.
            println!("0.0.0-falso");
            std::process::exit(3);
        }
        "protocolo" => crate::protocolo_falso::executar(resto),
        outra => Err(ErroDoFalso::Uso(format!("operação desconhecida: {outra}"))),
    }
}
