//! Gerador do perfil SBPL do Seatbelt, em negação por padrão (TSR 7.4).
//!
//! **Puro e portátil:** recebe uma struct de entrada, devolve texto. Não
//! toca disco, não abre processo, não lê variável de ambiente. Por isso os
//! testes deste módulo rodam nos três sistemas. Quem escreve o arquivo e
//! chama o `sandbox-exec` é o módulo `execucao` (só macOS).
//!
//! # Ordem das regras
//!
//! No SBPL a **última regra que casa vence**. O gerador depende disso e
//! emite sempre as sete camadas nesta ordem (cada uma começa por um
//! comentário `;; [n]`, e há teste que prova a precedência):
//!
//! 1. `(deny default)`;
//! 2. liberações mínimas: execução, `fork`, `signal` no mesmo sandbox,
//!    `sysctl`, metadados da travessia, leitura de sistema, binário e
//!    runtime, `mach-lookup` só da lista do perfil, pseudoterminal;
//! 3. leitura e escrita do que é do projeto (pasta, configuração, `TMPDIR`,
//!    quarentena, diretório `git`);
//! 4. negações explícitas: pasta de dados do app e pastas sensíveis do
//!    `HOME` (e o `HOME` inteiro quando ele é o real);
//! 5. reliberação do que é do projeto dentro do que a camada 4 negou;
//! 6. negações finais, que vencem tudo: nó da pasta, `.git`, `config`,
//!    `config.worktree`, `hooks`, arquivos de preparação, arquivo `git`
//!    vazio e padrões de segredo;
//! 7. rede: só `localhost`, conforme o modo, mais a negação explícita de
//!    Apple Event e de abrir URL (LaunchServices).
//!
//! # O que nunca sai
//!
//! `(allow default)`, liberação de socket unix, o socket do `mDNSResponder`
//! (resolução de nomes), IP literal (o `sandbox-exec` recusa na carga) e
//! `mach-lookup` de serviço que abre URL, manda Apple Event ou resolve nome
//! (risco R2 do TSR).
//!
//! # Caminhos
//!
//! O SBPL casa pelo caminho **real** do arquivo: quem preenche a entrada
//! passa caminhos canônicos (em macOS, `/private/var/...` e não
//! `/var/...`). Os caminhos são tratados como texto POSIX, mesmo em outro
//! sistema, para que os testes sejam portáveis.

use std::collections::BTreeSet;
use std::fmt;
use std::path::PathBuf;

/// Padrões base de arquivo de segredo (T-13, pergunta 8 do TSR: todo
/// `.env*`, inclusive `.env.example`). Nome de arquivo em qualquer nível da
/// pasta do projeto, sem distinção de maiúsculas (risco R4). `*` casa
/// qualquer sequência sem barra e `?` casa um caractere.
///
/// O dev pode acrescentar padrões por projeto, nunca remover os da base.
pub const PADROES_BASE_DE_SEGREDO: &[&str] = &[
    ".env*",
    "*.pem",
    "*.key",
    "id_rsa*",
    "id_dsa*",
    "id_ecdsa*",
    "id_ed25519*",
    "*.p12",
    "*.pfx",
    "*.jks",
    "*.keystore",
    ".netrc",
    ".git-credentials",
    ".npmrc",
    ".pypirc",
];

/// Trechos de nome de serviço `mach-lookup` que o gerador se recusa a
/// liberar, ignorando maiúsculas (risco R2): resolução de nomes
/// (`mDNSResponder`, `dnssd`), abrir URL (LaunchServices) e Apple Events.
pub const SERVICOS_MACH_PROIBIDOS: &[&str] = &[
    "mdnsresponder",
    "dnssd",
    "launchservices",
    "com.apple.lsd",
    "appleevents",
];

/// Links simbólicos da raiz do macOS (`/var`, `/etc`, `/tmp`). Programas
/// de sistema usam esses nomes (por exemplo, o `git` lê
/// `/var/select/developer_dir`), e a travessia de cada link exige a leitura
/// dos **metadados** dele. Medido com o modo de medição: sem isto o `git`
/// aborta no arranque. Só metadados, nunca conteúdo.
const LINKS_DA_RAIZ: &[&str] = &["/var", "/etc", "/tmp"];

/// Modo de rede do perfil (spec 4.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedeDoPerfil {
    /// Login oficial e endereço remoto: só `localhost` na porta do proxy.
    SoProxy { porta: u16 },
    /// Perfil do OpenCode: porta do proxy e `localhost` em qualquer
    /// porta, **nos dois sentidos** — o `opencode acp` levanta um
    /// servidor HTTP próprio em loopback e conversa com ele por TCP
    /// (`network-bind` + `network-inbound` medidos na SD-07; o limite
    /// declarado é o da pergunta 8 da spec).
    ProxyMaisLoopbackAmplo { porta: u16 },
    /// Endereço e chave em loopback: só `localhost` na porta cadastrada,
    /// sem proxy.
    Loopback { porta: u16 },
    /// Nenhuma rede: nenhuma linha `allow network-*` é emitida (o
    /// `(deny default)` já nega tudo). É o perfil dos comandos auxiliares
    /// do TSR 7.5 — comando de versão e de estado de login, que rodam
    /// "sob perfil sem rede".
    SemRede,
}

/// Diretórios do repositório, como lidos pelo app com
/// `git rev-parse --git-dir --git-common-dir`, fora do isolamento.
///
/// Num repositório comum os dois são o mesmo. Num worktree, `git_dir` é
/// `<comum>/worktrees/<nome>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiretoriosGit {
    pub git_dir: PathBuf,
    pub comum: PathBuf,
}

/// `HOME` do processo do harness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HomeDoPerfil {
    pub caminho: PathBuf,
    /// `true` quando é o `HOME` real do dev (Claude Code pelo login
    /// oficial). Nesse caso o perfil nega o `HOME` inteiro na camada 4 e
    /// reliberta só o que é do projeto na camada 5.
    pub e_o_real: bool,
}

/// Entrada do gerador (TSR 7.4). Nenhum campo é lido do disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaDoPerfil {
    /// Pasta canônica do projeto.
    pub pasta: PathBuf,
    /// Diretório de configuração do projeto e do harness (um por projeto).
    pub config_do_projeto: PathBuf,
    /// `TMPDIR` próprio da sessão.
    pub tmpdir: PathBuf,
    /// Arquivo de configuração `git` vazio (CA58: escrita negada).
    pub git_config_vazio: PathBuf,
    /// Arquivos de preparação obrigatória (CA58: escrita negada).
    pub arquivos_de_preparacao: Vec<PathBuf>,
    /// Repositório local de quarentena de push, se houver.
    pub quarentena: Option<PathBuf>,
    /// Diretórios `git` da pasta, se ela estiver num repositório.
    pub git: Option<DiretoriosGit>,
    /// Caminhos de binário e runtime localizados (leitura e execução).
    pub binarios_e_runtime: Vec<PathBuf>,
    /// Lista base de leitura de sistema (medida no perfil do harness).
    pub leitura_de_sistema: Vec<PathBuf>,
    /// Serviços `mach-lookup` medidos para o perfil.
    pub mach_lookup: Vec<String>,
    /// Libera pseudoterminal, se o perfil do harness mediu a necessidade.
    pub pseudoterminal: bool,
    pub rede: RedeDoPerfil,
    pub home: HomeDoPerfil,
    /// Pastas sensíveis do `HOME` real: chaves SSH, configuração e
    /// credenciais do `git`, CLI da hospedagem, arquivos de início do
    /// shell. Caminhos absolutos; pasta ou arquivo.
    pub pastas_sensiveis_do_home: Vec<PathBuf>,
    /// Pasta de dados do app (coloca os outros projetos fora).
    pub dados_do_app: PathBuf,
    /// Padrões de segredo que o projeto acrescenta à base.
    pub padroes_extras_de_segredo: Vec<String>,
    /// Modo de medição: um marcador único que o log do sistema devolve em
    /// cada negação deste perfil. Não afrouxa nada (medir um perfil
    /// diferente do real não mediria nada).
    pub marcador_de_medicao: Option<String>,
}

/// Perfil pronto para ser escrito em disco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerfilGerado {
    pub texto: String,
    /// Marcador que as negações deste perfil carregam no log, se o modo de
    /// medição estava ligado.
    pub marcador_de_medicao: Option<String>,
}

/// Motivos pelos quais o gerador recusa a entrada. Cada um nomeia o campo
/// (CA1: falha com motivo).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDoPerfil {
    CaminhoNaoUtf8 {
        campo: &'static str,
    },
    CaminhoNaoAbsoluto {
        campo: &'static str,
    },
    /// Aspas duplas, barra invertida, quebra de linha ou outro caractere de
    /// controle no caminho (o CA37 recusa a pasta com esse motivo).
    CaminhoComCaractereNaoSuportado {
        campo: &'static str,
        caractere: char,
    },
    /// Segmento `..` no caminho: o perfil casa por caminho já resolvido.
    CaminhoComSegmentoRelativo {
        campo: &'static str,
    },
    /// A raiz `/` como alvo de `subpath` liberaria ou negaria tudo.
    RaizNaoPermitida {
        campo: &'static str,
    },
    /// A pasta do projeto contém ou está dentro de dado do app ou de pasta
    /// sensível: a camada 5 a reliberaria por cima da negação.
    SobreposicaoProibida {
        campo: &'static str,
        com: &'static str,
    },
    PadraoDeSegredoInvalido {
        padrao: String,
        motivo: &'static str,
    },
    ServicoMachInvalido {
        nome: String,
    },
    ServicoMachProibido {
        nome: String,
    },
    PortaInvalida,
    MarcadorDeMedicaoInvalido,
}

impl fmt::Display for ErroDoPerfil {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CaminhoNaoUtf8 { campo } => {
                write!(f, "o caminho de `{campo}` não é texto UTF-8")
            }
            Self::CaminhoNaoAbsoluto { campo } => {
                write!(f, "o caminho de `{campo}` não é absoluto")
            }
            Self::CaminhoComCaractereNaoSuportado { campo, caractere } => write!(
                f,
                "o caminho de `{campo}` tem um caractere não suportado ({})",
                descrever_caractere(*caractere)
            ),
            Self::CaminhoComSegmentoRelativo { campo } => {
                write!(f, "o caminho de `{campo}` tem um segmento `..`")
            }
            Self::RaizNaoPermitida { campo } => {
                write!(f, "`{campo}` não pode ser a raiz do sistema de arquivos")
            }
            Self::SobreposicaoProibida { campo, com } => {
                write!(f, "`{campo}` contém ou está dentro de `{com}`")
            }
            Self::PadraoDeSegredoInvalido { padrao, motivo } => {
                write!(f, "padrão de segredo `{padrao}` inválido: {motivo}")
            }
            Self::ServicoMachInvalido { nome } => {
                write!(f, "nome de serviço mach inválido: `{nome}`")
            }
            Self::ServicoMachProibido { nome } => write!(
                f,
                "serviço mach `{nome}` não pode ser liberado (abre URL, manda \
                 Apple Event ou resolve nome)"
            ),
            Self::PortaInvalida => write!(f, "a porta de rede não pode ser 0"),
            Self::MarcadorDeMedicaoInvalido => write!(
                f,
                "o marcador de medição aceita só letras, dígitos, `-` e `_` \
                 (1 a 64 caracteres)"
            ),
        }
    }
}

impl std::error::Error for ErroDoPerfil {}

fn descrever_caractere(c: char) -> String {
    match c {
        '"' => "aspas duplas".to_string(),
        '\\' => "barra invertida".to_string(),
        '\n' | '\r' => "quebra de linha".to_string(),
        outro => format!("caractere de controle U+{:04X}", u32::from(outro)),
    }
}

/// Caractere que não pode aparecer em caminho nem em nome emitido no
/// perfil: aspas e barra invertida (escapes do SBPL) e qualquer caractere
/// de controle, o que inclui quebra de linha.
fn caractere_proibido(c: char) -> bool {
    c == '"' || c == '\\' || c.is_control()
}

/// Valida um caminho como texto POSIX absoluto e devolve a forma
/// normalizada (sem barra final, sem `.` nem barras duplicadas).
fn normalizar(campo: &'static str, caminho: &std::path::Path) -> Result<String, ErroDoPerfil> {
    let texto = caminho
        .to_str()
        .ok_or(ErroDoPerfil::CaminhoNaoUtf8 { campo })?;
    if let Some(c) = texto.chars().find(|c| caractere_proibido(*c)) {
        return Err(ErroDoPerfil::CaminhoComCaractereNaoSuportado {
            campo,
            caractere: c,
        });
    }
    if !texto.starts_with('/') {
        return Err(ErroDoPerfil::CaminhoNaoAbsoluto { campo });
    }
    let mut saida = String::new();
    for segmento in texto.split('/') {
        match segmento {
            "" | "." => {}
            ".." => return Err(ErroDoPerfil::CaminhoComSegmentoRelativo { campo }),
            nome => {
                saida.push('/');
                saida.push_str(nome);
            }
        }
    }
    if saida.is_empty() {
        saida.push('/');
    }
    Ok(saida)
}

/// Como [`normalizar`], mas recusa a raiz (alvo de `subpath` ou `literal`
/// que o perfil nega ou libera).
fn normalizar_sem_raiz(
    campo: &'static str,
    caminho: &std::path::Path,
) -> Result<String, ErroDoPerfil> {
    let n = normalizar(campo, caminho)?;
    if n == "/" {
        return Err(ErroDoPerfil::RaizNaoPermitida { campo });
    }
    Ok(n)
}

/// `a` é igual a `b` ou está dentro de `b`.
fn dentro_de(a: &str, b: &str) -> bool {
    if b == "/" {
        return true;
    }
    a == b
        || a.strip_prefix(b)
            .is_some_and(|resto| resto.starts_with('/'))
}

fn sbpl(texto: &str) -> String {
    format!("\"{texto}\"")
}

fn subpath(texto: &str) -> String {
    format!("(subpath {})", sbpl(texto))
}

fn literal(texto: &str) -> String {
    format!("(literal {})", sbpl(texto))
}

/// Caracteres que o regex do SBPL trata como operadores.
fn escapar_regex(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len() + 8);
    for c in texto.chars() {
        if matches!(
            c,
            '.' | '^' | '$' | '*' | '+' | '?' | '(' | ')' | '[' | ']' | '{' | '}' | '|' | '\\'
        ) {
            saida.push('\\');
        }
        saida.push(c);
    }
    saida
}

/// Filtro `(regex #"...")` do SBPL. O literal `#"..."` não trata escape de
/// string: a barra invertida do regex vale como está.
fn regex(corpo: &str) -> String {
    format!("(regex #\"{corpo}\")")
}

/// Converte um padrão de nome de arquivo (`*`, `?` e literais) em regex
/// sem distinção de maiúsculas: cada letra vira uma classe (`e` vira
/// `[eE]`), porque o APFS padrão não distingue maiúsculas (risco R4).
fn padrao_para_regex(padrao: &str) -> Result<String, ErroDoPerfil> {
    let invalido = |motivo| ErroDoPerfil::PadraoDeSegredoInvalido {
        padrao: padrao.to_string(),
        motivo,
    };
    if padrao.is_empty() {
        return Err(invalido("vazio"));
    }
    if padrao.contains('/') {
        return Err(invalido("o padrão casa nome de arquivo, sem barra"));
    }
    if !padrao.chars().all(|c| c.is_ascii_graphic()) {
        return Err(invalido("só caracteres ASCII visíveis"));
    }
    if padrao.chars().any(caractere_proibido) {
        return Err(invalido("aspas e barra invertida não são aceitas"));
    }
    if !padrao.chars().any(|c| !matches!(c, '*' | '?')) {
        return Err(invalido("precisa de ao menos um caractere literal"));
    }
    let mut saida = String::new();
    for c in padrao.chars() {
        match c {
            '*' => saida.push_str("[^/]*"),
            '?' => saida.push_str("[^/]"),
            c if c.is_ascii_alphabetic() => {
                saida.push('[');
                saida.push(c.to_ascii_lowercase());
                saida.push(c.to_ascii_uppercase());
                saida.push(']');
            }
            c => saida.push_str(&escapar_regex(&c.to_string())),
        }
    }
    Ok(saida)
}

/// A porta liberada na camada 7, ou `None` no modo [`RedeDoPerfil::SemRede`].
fn validar_porta(rede: RedeDoPerfil) -> Result<Option<u16>, ErroDoPerfil> {
    let porta = match rede {
        RedeDoPerfil::SoProxy { porta }
        | RedeDoPerfil::ProxyMaisLoopbackAmplo { porta }
        | RedeDoPerfil::Loopback { porta } => porta,
        RedeDoPerfil::SemRede => return Ok(None),
    };
    if porta == 0 {
        return Err(ErroDoPerfil::PortaInvalida);
    }
    Ok(Some(porta))
}

fn validar_servico_mach(nome: &str) -> Result<(), ErroDoPerfil> {
    let valido = !nome.is_empty()
        && nome.len() <= 200
        && nome
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':'));
    if !valido {
        return Err(ErroDoPerfil::ServicoMachInvalido {
            nome: nome.to_string(),
        });
    }
    let minusculo = nome.to_ascii_lowercase();
    if SERVICOS_MACH_PROIBIDOS
        .iter()
        .any(|proibido| minusculo.contains(proibido))
    {
        return Err(ErroDoPerfil::ServicoMachProibido {
            nome: nome.to_string(),
        });
    }
    Ok(())
}

fn validar_marcador(marcador: &str) -> Result<(), ErroDoPerfil> {
    let valido = !marcador.is_empty()
        && marcador.len() <= 64
        && marcador
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    if valido {
        Ok(())
    } else {
        Err(ErroDoPerfil::MarcadorDeMedicaoInvalido)
    }
}

/// Caminhos da entrada já validados e normalizados.
struct Validada {
    pasta: String,
    config: String,
    tmpdir: String,
    git_vazio: String,
    preparacao: Vec<String>,
    quarentena: Option<String>,
    git: Option<(String, String)>,
    binarios: Vec<String>,
    sistema: Vec<String>,
    home: String,
    sensiveis: Vec<String>,
    dados: String,
    segredo_regex: Vec<String>,
    porta: Option<u16>,
}

fn validar(entrada: &EntradaDoPerfil) -> Result<Validada, ErroDoPerfil> {
    let lista = |campo: &'static str, itens: &[PathBuf]| -> Result<Vec<String>, ErroDoPerfil> {
        itens
            .iter()
            .map(|c| normalizar_sem_raiz(campo, c))
            .collect()
    };
    let pasta = normalizar_sem_raiz("pasta", &entrada.pasta)?;
    let dados = normalizar_sem_raiz("dados_do_app", &entrada.dados_do_app)?;
    let sensiveis = lista(
        "pastas_sensiveis_do_home",
        &entrada.pastas_sensiveis_do_home,
    )?;

    if dentro_de(&pasta, &dados) || dentro_de(&dados, &pasta) {
        return Err(ErroDoPerfil::SobreposicaoProibida {
            campo: "pasta",
            com: "dados_do_app",
        });
    }
    if sensiveis
        .iter()
        .any(|s| dentro_de(&pasta, s) || dentro_de(s, &pasta))
    {
        return Err(ErroDoPerfil::SobreposicaoProibida {
            campo: "pasta",
            com: "pastas_sensiveis_do_home",
        });
    }

    let git = match &entrada.git {
        Some(g) => Some((
            normalizar_sem_raiz("git.git_dir", &g.git_dir)?,
            normalizar_sem_raiz("git.comum", &g.comum)?,
        )),
        None => None,
    };
    let quarentena = match &entrada.quarentena {
        Some(q) => Some(normalizar_sem_raiz("quarentena", q)?),
        None => None,
    };

    for nome in &entrada.mach_lookup {
        validar_servico_mach(nome)?;
    }
    if let Some(m) = &entrada.marcador_de_medicao {
        validar_marcador(m)?;
    }
    let porta = validar_porta(entrada.rede)?;

    // Base mais extras, sem repetir (comparação sem distinção de
    // maiúsculas, que é a do próprio padrão).
    let mut vistos: BTreeSet<String> = BTreeSet::new();
    let mut segredo_regex = Vec::new();
    for padrao in PADROES_BASE_DE_SEGREDO
        .iter()
        .copied()
        .chain(entrada.padroes_extras_de_segredo.iter().map(String::as_str))
    {
        if vistos.insert(padrao.to_ascii_lowercase()) {
            segredo_regex.push(padrao_para_regex(padrao)?);
        }
    }

    Ok(Validada {
        pasta,
        config: normalizar_sem_raiz("config_do_projeto", &entrada.config_do_projeto)?,
        tmpdir: normalizar_sem_raiz("tmpdir", &entrada.tmpdir)?,
        git_vazio: normalizar_sem_raiz("git_config_vazio", &entrada.git_config_vazio)?,
        preparacao: lista("arquivos_de_preparacao", &entrada.arquivos_de_preparacao)?,
        quarentena,
        git,
        binarios: lista("binarios_e_runtime", &entrada.binarios_e_runtime)?,
        sistema: lista("leitura_de_sistema", &entrada.leitura_de_sistema)?,
        home: normalizar_sem_raiz("home.caminho", &entrada.home.caminho)?,
        sensiveis,
        dados,
        segredo_regex,
        porta,
    })
}

/// Todo ancestral (sem a raiz) de cada caminho, para a travessia.
fn ancestrais<'a>(caminhos: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
    let mut conjunto = BTreeSet::new();
    for caminho in caminhos {
        let mut atual = String::new();
        let segmentos: Vec<&str> = caminho.split('/').filter(|s| !s.is_empty()).collect();
        // O último segmento é o próprio caminho, não ancestral.
        for segmento in segmentos.iter().take(segmentos.len().saturating_sub(1)) {
            atual.push('/');
            atual.push_str(segmento);
            conjunto.insert(atual.clone());
        }
    }
    conjunto
}

fn juntar(lista: &[String], formato: impl Fn(&str) -> String) -> String {
    lista
        .iter()
        .map(|s| formato(s))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Raízes `git` distintas (num repositório comum, `git_dir == comum`).
fn raizes_git(git: &(String, String)) -> Vec<&str> {
    if git.0 == git.1 {
        vec![git.0.as_str()]
    } else {
        vec![git.0.as_str(), git.1.as_str()]
    }
}

/// Gera o perfil SBPL. Falha, sem gerar nada, na primeira entrada inválida.
pub fn gerar(entrada: &EntradaDoPerfil) -> Result<PerfilGerado, ErroDoPerfil> {
    let v = validar(entrada)?;
    let mut l: Vec<String> = vec![
        "(version 1)".to_string(),
        ";; Perfil gerado por squad_adapters::isolamento::seatbelt::gerador.".to_string(),
        ";; Última regra que casa vence: a ordem das camadas é o que protege.".to_string(),
        // [1] negação por padrão
        ";; [1] negação por padrão".to_string(),
    ];
    match &entrada.marcador_de_medicao {
        Some(m) => l.push(format!("(deny default (with message {}))", sbpl(m))),
        None => l.push("(deny default)".to_string()),
    }

    // [2] liberações mínimas medidas
    l.push(";; [2] liberações mínimas".to_string());
    l.push("(allow process-exec*)".to_string());
    l.push("(allow process-fork)".to_string());
    l.push("(allow signal (target same-sandbox))".to_string());
    l.push("(allow sysctl-read)".to_string());
    // Medido: sem a leitura da própria raiz o dyld aborta no arranque.
    l.push(format!("(allow file-read* {})", literal("/")));
    l.push(
        "(allow file-read* file-write* file-ioctl (literal \"/dev/null\") \
         (literal \"/dev/dtracehelper\"))"
            .to_string(),
    );
    l.push(
        "(allow file-read* (literal \"/dev/urandom\") (literal \"/dev/random\") \
         (literal \"/dev/zero\"))"
            .to_string(),
    );
    let leitura_de_binarios = leitura_de_binarios(&v);
    l.extend(leitura_de_binarios.iter().cloned());
    if !entrada.mach_lookup.is_empty() {
        let nomes = entrada
            .mach_lookup
            .iter()
            .map(|n| format!("(global-name {})", sbpl(n)))
            .collect::<Vec<_>>()
            .join(" ");
        l.push(format!("(allow mach-lookup {nomes})"));
    }
    if entrada.pseudoterminal {
        l.push("(allow pseudo-tty)".to_string());
        l.push(
            "(allow file-read* file-write* file-ioctl (regex #\"^/dev/ttys[0-9]+$\"))".to_string(),
        );
    }
    let travessia = travessia(&v);
    l.extend(travessia.iter().cloned());

    // [3] leitura e escrita do projeto
    l.push(";; [3] leitura e escrita do projeto".to_string());
    let projeto = liberacoes_do_projeto(&v);
    l.extend(projeto.iter().cloned());

    // [4] negações explícitas
    l.push(";; [4] negações explícitas".to_string());
    l.push(format!(
        "(deny file-read* file-write* file-link {})",
        subpath(&v.dados)
    ));
    if entrada.home.e_o_real {
        l.push(format!(
            "(deny file-read* file-write* file-link {})",
            subpath(&v.home)
        ));
    }
    if !v.sensiveis.is_empty() {
        l.push(format!(
            "(deny file-read* file-write* file-link {})",
            juntar(&v.sensiveis, subpath)
        ));
    }

    // [5] reliberação do que é do projeto
    l.push(";; [5] reliberação do que é do projeto".to_string());
    l.extend(travessia);
    if entrada.home.e_o_real {
        // O HOME inteiro foi negado na camada 4, e binário e runtime podem
        // morar nele: voltam a ser liberados, só leitura.
        l.push(format!("(allow file-read* {})", literal("/")));
        l.extend(leitura_de_binarios);
    }
    l.extend(projeto);

    // [6] negações finais
    l.push(";; [6] negações finais".to_string());
    l.extend(negacoes_finais(&v));

    // [7] rede (e as rotas que passam por fora dela, risco R2)
    l.push(";; [7] rede".to_string());
    // Defesa em profundidade: o `(deny default)` já nega as duas operações
    // (medido: `open` e `osascript` falham sob o perfil), e estas linhas
    // garantem que uma liberação futura de `mach-lookup` não as reabra.
    l.push("(deny appleevent-send)".to_string());
    l.push("(deny lsopen)".to_string());
    // `SemRede` não emite nenhuma liberação de rede: o `(deny default)`
    // da camada 1 já nega todas as operações.
    if let Some(porta) = v.porta {
        l.push(format!(
            "(allow network-outbound (remote tcp \"localhost:{porta}\"))"
        ));
    }
    if matches!(entrada.rede, RedeDoPerfil::ProxyMaisLoopbackAmplo { .. }) {
        l.push("(allow network-outbound (remote tcp \"localhost:*\"))".to_string());
        // Medido na SD-07: o servidor ACP do OpenCode ouve em loopback
        // (`network-bind local:*:0` negado sem isto).
        l.push("(allow network-bind (local tcp \"localhost:*\"))".to_string());
        l.push("(allow network-inbound (local tcp \"localhost:*\"))".to_string());
    }

    let mut texto = l.join("\n");
    texto.push('\n');
    Ok(PerfilGerado {
        texto,
        marcador_de_medicao: entrada.marcador_de_medicao.clone(),
    })
}

fn leitura_de_binarios(v: &Validada) -> Vec<String> {
    let mut saida = Vec::new();
    if !v.sistema.is_empty() {
        saida.push(format!(
            "(allow file-read* file-map-executable {})",
            juntar(&v.sistema, subpath)
        ));
    }
    if !v.binarios.is_empty() {
        saida.push(format!(
            "(allow file-read* file-map-executable {})",
            juntar(&v.binarios, subpath)
        ));
    }
    saida
}

/// Metadados dos ancestrais dos caminhos liberados: só existência e
/// atributos do diretório, nunca conteúdo nem listagem.
fn travessia(v: &Validada) -> Vec<String> {
    let todos = [&v.pasta, &v.config, &v.tmpdir, &v.git_vazio]
        .into_iter()
        .map(String::as_str)
        .chain(v.preparacao.iter().map(String::as_str))
        .chain(v.quarentena.as_deref())
        .chain(v.binarios.iter().map(String::as_str))
        .chain(v.sistema.iter().map(String::as_str))
        .chain(v.git.iter().flat_map(|g| [g.0.as_str(), g.1.as_str()]));
    let mut ancestrais = ancestrais(todos);
    ancestrais.extend(LINKS_DA_RAIZ.iter().map(|l| (*l).to_string()));
    let lista = ancestrais
        .iter()
        .map(|a| literal(a))
        .collect::<Vec<_>>()
        .join(" ");
    vec![format!("(allow file-read-metadata {lista})")]
}

/// Item 3 da ordem das regras: o que é do próprio projeto.
fn liberacoes_do_projeto(v: &Validada) -> Vec<String> {
    let mut saida = Vec::new();
    let mut rw = vec![v.pasta.clone(), v.config.clone(), v.tmpdir.clone()];
    if let Some(q) = &v.quarentena {
        rw.push(q.clone());
    }
    saida.push(format!(
        "(allow file-read* file-write* {})",
        juntar(&rw, subpath)
    ));

    // Arquivos de preparação e `git` vazio: o harness precisa lê-los. A
    // escrita é negada na camada 6 (CA58).
    let mut so_leitura = vec![v.git_vazio.clone()];
    so_leitura.extend(v.preparacao.iter().cloned());
    saida.push(format!(
        "(allow file-read* {})",
        juntar(&so_leitura, literal)
    ));

    if let Some(git) = &v.git {
        let (git_dir, comum) = (&git.0, &git.1);
        saida.push(format!("(allow file-read* {})", subpath(comum)));
        saida.push(format!(
            "(allow file-read* file-write* {})",
            subpath(git_dir)
        ));
        if git_dir != comum {
            // Worktree (pergunta 10): no diretório comum só objetos,
            // referências, `logs`, `packed-refs` e o próprio
            // `worktrees/<nome>` (que é o `git_dir`).
            saida.push(format!(
                "(allow file-write* {} {} {} {} {})",
                subpath(&format!("{comum}/objects")),
                subpath(&format!("{comum}/refs")),
                subpath(&format!("{comum}/logs")),
                literal(&format!("{comum}/packed-refs")),
                literal(&format!("{comum}/packed-refs.lock")),
            ));
        }
    }
    saida
}

/// Item 6 da ordem das regras: o que vence tudo.
fn negacoes_finais(v: &Validada) -> Vec<String> {
    let mut saida = Vec::new();

    // Renomear ou apagar a pasta do projeto e o nó `.git` (sem negar o nó,
    // renomear `.git` contornava a proteção: S-PUSH, item 6).
    saida.push(format!(
        "(deny file-write* file-link {} {})",
        literal(&v.pasta),
        literal(&format!("{}/.git", v.pasta))
    ));

    if let Some(git) = &v.git {
        for raiz in raizes_git(git) {
            saida.push(format!(
                "(deny file-write* file-link {} {} {} {})",
                literal(raiz),
                literal(&format!("{raiz}/config")),
                literal(&format!("{raiz}/config.worktree")),
                subpath(&format!("{raiz}/hooks")),
            ));
            let base = escapar_regex(raiz);
            // `modules/*/` e `worktrees/*/` repetem `config`,
            // `config.worktree` e `hooks` (TSR 7.4, item 6).
            saida.push(format!(
                "(deny file-write* file-link {} {} {} {})",
                regex(&format!("^{base}/modules/(.+/)?config$")),
                regex(&format!("^{base}/modules/(.+/)?config[.]worktree$")),
                regex(&format!("^{base}/modules/(.+/)?hooks(/.*)?$")),
                regex(&format!(
                    "^{base}/worktrees/[^/]+/(config|config[.]worktree|hooks(/.*)?)$"
                )),
            ));
        }
    }

    // CA58: arquivos de preparação e `git` vazio.
    let mut protegidos = vec![v.git_vazio.clone()];
    protegidos.extend(v.preparacao.iter().cloned());
    saida.push(format!(
        "(deny file-write* file-link {})",
        juntar(&protegidos, literal)
    ));

    // CA53: segredo dentro da pasta. Regex ancorada no caminho da pasta,
    // em qualquer nível, nome sem distinção de maiúsculas. Nega também
    // `file-link`: criar hardlink a partir do segredo é negado pela origem.
    let base = escapar_regex(&v.pasta);
    let regexes: Vec<String> = v
        .segredo_regex
        .iter()
        .map(|nome| regex(&format!("^{base}/(.*/)?{nome}$")))
        .collect();
    saida.push(format!(
        "(deny file-read* file-write* file-link\n  {})",
        regexes.join("\n  ")
    ));
    saida
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Campo da entrada e a alteração que o preenche com o caminho ruim.
    type Caso<'a> = (&'a str, Box<dyn Fn(&mut EntradaDoPerfil) + 'a>);

    fn p(texto: &str) -> PathBuf {
        PathBuf::from(texto)
    }

    fn entrada() -> EntradaDoPerfil {
        EntradaDoPerfil {
            pasta: p("/trabalho/projeto"),
            config_do_projeto: p("/dados/projetos/a/config"),
            tmpdir: p("/dados/projetos/a/tmp"),
            git_config_vazio: p("/dados/projetos/a/git-vazio"),
            arquivos_de_preparacao: vec![p("/trabalho/projeto/preparacao.json")],
            quarentena: Some(p("/dados/projetos/a/quarentena")),
            git: Some(DiretoriosGit {
                git_dir: p("/trabalho/projeto/.git"),
                comum: p("/trabalho/projeto/.git"),
            }),
            binarios_e_runtime: vec![p("/ferramentas/bin")],
            leitura_de_sistema: vec![p("/sistema/lib")],
            mach_lookup: vec!["com.exemplo.servico".to_string()],
            pseudoterminal: false,
            rede: RedeDoPerfil::SoProxy { porta: 18443 },
            home: HomeDoPerfil {
                caminho: p("/pessoa"),
                e_o_real: false,
            },
            pastas_sensiveis_do_home: vec![p("/pessoa/.ssh"), p("/pessoa/.gitconfig")],
            dados_do_app: p("/dados"),
            padroes_extras_de_segredo: Vec::new(),
            marcador_de_medicao: None,
        }
    }

    fn texto(e: &EntradaDoPerfil) -> String {
        gerar(e).map(|g| g.texto).unwrap_or_default()
    }

    /// Texto da camada `n` (de `;; [n]` até o próximo `;; [`).
    fn camada(texto: &str, n: u8) -> String {
        let inicio = format!(";; [{n}]");
        let Some(pos) = texto.find(&inicio) else {
            return String::new();
        };
        let resto = &texto[pos..];
        let fim = resto[inicio.len()..]
            .find(";; [")
            .map_or(resto.len(), |i| i + inicio.len());
        resto[..fim].to_string()
    }

    #[test]
    fn as_sete_camadas_saem_na_ordem() {
        let t = texto(&entrada());
        let posicoes: Vec<usize> = (1..=7)
            .map(|n| t.find(&format!(";; [{n}]")).unwrap_or(usize::MAX))
            .collect();
        assert!(posicoes.iter().all(|p| *p != usize::MAX), "{t}");
        assert!(
            posicoes.windows(2).all(|par| par[0] < par[1]),
            "{posicoes:?}"
        );
        assert!(t.contains("(deny default)"));
        assert!(t.find("(deny default)") < t.find(";; [2]"));
    }

    #[test]
    fn negacao_final_vem_depois_de_toda_liberacao_de_arquivo() {
        let t = texto(&entrada());
        let inicio_das_negacoes_finais = t.find(";; [6]").unwrap_or(0);
        assert!(inicio_das_negacoes_finais > 0);
        // Nenhuma liberação de arquivo depois da camada 6.
        let depois = &t[inicio_das_negacoes_finais..];
        assert!(
            !depois.contains("(allow file"),
            "liberação de arquivo depois das negações finais\n{depois}"
        );
        // A última regra de arquivo do perfil é uma negação.
        let ultima = t
            .lines()
            .rfind(|linha| {
                linha.starts_with("(allow file")
                    || linha.starts_with("(deny file")
                    || linha.starts_with("  (regex")
            })
            .unwrap_or("");
        assert!(
            ultima.starts_with("(deny file") || ultima.starts_with("  (regex"),
            "{ultima}"
        );
    }

    #[test]
    fn camada_5_repete_a_liberacao_do_projeto_depois_da_negacao_dos_dados() {
        let t = texto(&entrada());
        let c3 = camada(&t, 3);
        let c5 = camada(&t, 5);
        let linha_do_projeto = "(allow file-read* file-write* (subpath \"/trabalho/projeto\")";
        assert!(c3.contains(linha_do_projeto), "{c3}");
        assert!(c5.contains(linha_do_projeto), "{c5}");
        // A negação da pasta de dados está entre as duas.
        let c4 = camada(&t, 4);
        assert!(c4.contains("(deny file-read* file-write* file-link (subpath \"/dados\"))"));
        assert!(t.find(&c3) < t.find(&c4));
        assert!(t.find(&c4) < t.find(&c5));
    }

    #[test]
    fn home_real_nega_o_home_inteiro_e_reliberta_binarios_e_projeto() {
        let mut e = entrada();
        e.home.e_o_real = true;
        let t = texto(&e);
        let c4 = camada(&t, 4);
        let c5 = camada(&t, 5);
        assert!(c4.contains("(subpath \"/pessoa\")"), "{c4}");
        assert!(c5.contains("(subpath \"/ferramentas/bin\")"), "{c5}");
        assert!(c5.contains("(subpath \"/trabalho/projeto\")"), "{c5}");

        let sem = texto(&entrada());
        assert!(!camada(&sem, 4).contains("(subpath \"/pessoa\")"));
    }

    #[test]
    fn pastas_sensiveis_do_home_sao_negadas_na_camada_4() {
        let t = texto(&entrada());
        let c4 = camada(&t, 4);
        assert!(c4.contains("(subpath \"/pessoa/.ssh\")"), "{c4}");
        assert!(c4.contains("(subpath \"/pessoa/.gitconfig\")"), "{c4}");
    }

    #[test]
    fn modo_so_proxy_libera_so_a_porta_do_proxy() {
        let t = texto(&entrada());
        let c7 = camada(&t, 7);
        assert!(c7.contains("(remote tcp \"localhost:18443\")"), "{c7}");
        assert!(!c7.contains("localhost:*"), "{c7}");
        assert_eq!(c7.matches("(allow network-outbound").count(), 1);
    }

    #[test]
    fn modo_sem_rede_nao_emite_nenhuma_liberacao_de_rede() {
        // TSR 7.5: comando de versão e de estado de login rodam "sob
        // perfil sem rede" — nem loopback é aberto.
        let mut e = entrada();
        e.rede = RedeDoPerfil::SemRede;
        let t = texto(&e);
        assert!(!t.contains("allow network"), "{t}");
        let c7 = camada(&t, 7);
        assert!(c7.contains("(deny appleevent-send)"));
        assert!(c7.contains("(deny lsopen)"));
    }

    #[test]
    fn modo_loopback_libera_so_a_porta_cadastrada() {
        let mut e = entrada();
        e.rede = RedeDoPerfil::Loopback { porta: 8080 };
        let c7 = camada(&texto(&e), 7);
        assert!(c7.contains("(remote tcp \"localhost:8080\")"), "{c7}");
        assert!(!c7.contains("localhost:*"), "{c7}");
        assert!(!c7.contains("18443"), "{c7}");
        assert_eq!(c7.matches("(allow network-outbound").count(), 1);
    }

    #[test]
    fn modo_proxy_mais_loopback_amplo_libera_qualquer_porta_de_localhost() {
        let mut e = entrada();
        e.rede = RedeDoPerfil::ProxyMaisLoopbackAmplo { porta: 18443 };
        let c7 = camada(&texto(&e), 7);
        assert!(c7.contains("(remote tcp \"localhost:18443\")"), "{c7}");
        assert!(c7.contains("(remote tcp \"localhost:*\")"), "{c7}");
        assert_eq!(c7.matches("(allow network-outbound").count(), 2);
    }

    #[test]
    fn porta_zero_e_recusada_nos_tres_modos() {
        for rede in [
            RedeDoPerfil::SoProxy { porta: 0 },
            RedeDoPerfil::ProxyMaisLoopbackAmplo { porta: 0 },
            RedeDoPerfil::Loopback { porta: 0 },
        ] {
            let mut e = entrada();
            e.rede = rede;
            assert_eq!(gerar(&e), Err(ErroDoPerfil::PortaInvalida));
        }
    }

    #[test]
    fn nunca_sai_liberacao_geral_socket_unix_mdnsresponder_nem_ip_literal() {
        let modos = [
            RedeDoPerfil::SoProxy { porta: 18443 },
            RedeDoPerfil::ProxyMaisLoopbackAmplo { porta: 18443 },
            RedeDoPerfil::Loopback { porta: 18443 },
        ];
        for rede in modos {
            for home_real in [false, true] {
                for medicao in [None, Some("medida-1".to_string())] {
                    let mut e = entrada();
                    e.rede = rede;
                    e.home.e_o_real = home_real;
                    e.marcador_de_medicao = medicao;
                    e.pseudoterminal = true;
                    let t = texto(&e);
                    assert!(!t.is_empty());
                    assert!(!t.contains("(allow default"), "{t}");
                    assert!(!t.contains("unix-socket"), "{t}");
                    assert!(!t.contains("mDNSResponder"), "{t}");
                    assert!(!t.contains("(remote ip"), "{t}");
                    assert!(!t.contains("(allow appleevent"), "{t}");
                    assert!(!t.contains("(allow lsopen"), "{t}");
                    // `network-bind`/`network-inbound` só no loopback amplo
                    // do OpenCode (medido na SD-07: o servidor ACP dele
                    // ouve em localhost), e só para localhost.
                    if rede != (RedeDoPerfil::ProxyMaisLoopbackAmplo { porta: 18443 }) {
                        assert!(!t.contains("network-bind"), "{t}");
                        assert!(!t.contains("network-inbound"), "{t}");
                    }
                    for linha in t.lines().filter(|l| l.contains("(local ")) {
                        assert!(linha.contains("\"localhost:"), "{linha}");
                    }
                    // Nenhum IP literal em regra de rede: só `localhost`.
                    for linha in t.lines().filter(|l| l.contains("(remote ")) {
                        assert!(linha.contains("\"localhost:"), "{linha}");
                        let dentro_das_aspas = linha.split('"').nth(1).unwrap_or("");
                        let host = dentro_das_aspas.split(':').next().unwrap_or("");
                        assert!(
                            host.chars().any(|c| c.is_ascii_alphabetic()),
                            "host parece IP literal: {linha}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn apple_event_e_abrir_url_ficam_explicitamente_negados_na_camada_7() {
        let c7 = camada(&texto(&entrada()), 7);
        assert!(c7.contains("(deny appleevent-send)"), "{c7}");
        assert!(c7.contains("(deny lsopen)"), "{c7}");
    }

    #[test]
    fn a_unica_regra_de_deny_default_e_a_da_camada_1() {
        let t = texto(&entrada());
        assert_eq!(t.matches("(deny default").count(), 1);
        assert!(camada(&t, 1).contains("(deny default)"));
    }

    #[test]
    fn modo_de_medicao_so_acrescenta_o_marcador_na_negacao_por_padrao() {
        let mut e = entrada();
        e.marcador_de_medicao = Some("medida_9-A".to_string());
        let medido = gerar(&e);
        let Ok(medido) = medido else {
            panic!("o gerador devia aceitar o marcador");
        };
        assert_eq!(medido.marcador_de_medicao.as_deref(), Some("medida_9-A"));
        assert!(
            medido
                .texto
                .contains("(deny default (with message \"medida_9-A\"))")
        );
        // Fora essa linha, o perfil é idêntico ao real.
        let real = texto(&entrada());
        let sem_marcador = medido.texto.replace(
            "(deny default (with message \"medida_9-A\"))",
            "(deny default)",
        );
        assert_eq!(sem_marcador, real);
    }

    #[test]
    fn marcador_de_medicao_invalido_e_recusado() {
        for ruim in ["", "com espaço", "a\"b", "a)b", &"x".repeat(65)] {
            let mut e = entrada();
            e.marcador_de_medicao = Some(ruim.to_string());
            assert_eq!(
                gerar(&e),
                Err(ErroDoPerfil::MarcadorDeMedicaoInvalido),
                "{ruim:?}"
            );
        }
    }

    // --- escape -----------------------------------------------------------

    #[test]
    fn cada_caractere_proibido_no_caminho_e_recusado_em_todo_campo() {
        let proibidos = ['"', '\\', '\n', '\r', '\t', '\0', '\u{1b}', '\u{7f}'];
        for c in proibidos {
            let ruim = format!("/trabalho/pro{c}jeto");
            let casos: Vec<Caso> = vec![
                ("pasta", Box::new(|e| e.pasta = p(&ruim))),
                (
                    "config_do_projeto",
                    Box::new(|e| e.config_do_projeto = p(&ruim)),
                ),
                ("tmpdir", Box::new(|e| e.tmpdir = p(&ruim))),
                (
                    "git_config_vazio",
                    Box::new(|e| e.git_config_vazio = p(&ruim)),
                ),
                (
                    "arquivos_de_preparacao",
                    Box::new(|e| e.arquivos_de_preparacao = vec![p(&ruim)]),
                ),
                ("quarentena", Box::new(|e| e.quarentena = Some(p(&ruim)))),
                (
                    "git.git_dir",
                    Box::new(|e| {
                        e.git = Some(DiretoriosGit {
                            git_dir: p(&ruim),
                            comum: p("/trabalho/projeto/.git"),
                        });
                    }),
                ),
                (
                    "git.comum",
                    Box::new(|e| {
                        e.git = Some(DiretoriosGit {
                            git_dir: p("/trabalho/projeto/.git"),
                            comum: p(&ruim),
                        });
                    }),
                ),
                (
                    "binarios_e_runtime",
                    Box::new(|e| e.binarios_e_runtime = vec![p(&ruim)]),
                ),
                (
                    "leitura_de_sistema",
                    Box::new(|e| e.leitura_de_sistema = vec![p(&ruim)]),
                ),
                (
                    "pastas_sensiveis_do_home",
                    Box::new(|e| e.pastas_sensiveis_do_home = vec![p(&ruim)]),
                ),
                ("dados_do_app", Box::new(|e| e.dados_do_app = p(&ruim))),
                ("home.caminho", Box::new(|e| e.home.caminho = p(&ruim))),
            ];
            for (campo, altera) in casos {
                let mut e = entrada();
                altera(&mut e);
                match gerar(&e) {
                    Err(ErroDoPerfil::CaminhoComCaractereNaoSuportado {
                        campo: achado,
                        caractere,
                    }) => {
                        assert_eq!(achado, campo);
                        assert_eq!(caractere, c);
                    }
                    outro => panic!("campo {campo}, caractere {c:?}: {outro:?}"),
                }
            }
        }
    }

    #[test]
    fn caminho_com_espaco_acento_e_simbolos_de_regex_e_aceito_e_escapado() {
        let mut e = entrada();
        e.pasta = p("/trabalho/João (cópia) [v2]+1.0");
        e.arquivos_de_preparacao = vec![p("/trabalho/João (cópia) [v2]+1.0/preparacao.json")];
        e.git = Some(DiretoriosGit {
            git_dir: p("/trabalho/João (cópia) [v2]+1.0/.git"),
            comum: p("/trabalho/João (cópia) [v2]+1.0/.git"),
        });
        let t = texto(&e);
        assert!(!t.is_empty());
        assert!(t.contains("(subpath \"/trabalho/João (cópia) [v2]+1.0\")"));
        // No regex, os símbolos viram literais.
        assert!(
            t.contains(r"^/trabalho/João \(cópia\) \[v2\]\+1\.0/(.*/)?"),
            "{t}"
        );
    }

    #[test]
    fn caminho_relativo_com_ponto_ponto_ou_nao_utf8_e_recusado() {
        let mut e = entrada();
        e.pasta = p("trabalho/projeto");
        assert!(matches!(
            gerar(&e),
            Err(ErroDoPerfil::CaminhoNaoAbsoluto { campo: "pasta" })
        ));
        let mut e = entrada();
        e.pasta = p("/trabalho/../etc");
        assert!(matches!(
            gerar(&e),
            Err(ErroDoPerfil::CaminhoComSegmentoRelativo { campo: "pasta" })
        ));
        let mut e = entrada();
        e.tmpdir = p("/");
        assert!(matches!(
            gerar(&e),
            Err(ErroDoPerfil::RaizNaoPermitida { campo: "tmpdir" })
        ));
    }

    #[test]
    fn caminho_e_normalizado_sem_barra_final_nem_ponto() {
        let mut e = entrada();
        e.pasta = p("/trabalho//projeto/./");
        let t = texto(&e);
        assert!(t.contains("(subpath \"/trabalho/projeto\")"), "{t}");
        assert!(!t.contains("//"), "{t}");
    }

    #[test]
    fn pasta_sobreposta_a_dados_ou_a_pasta_sensivel_e_recusada() {
        let casos = [
            (p("/dados"), "dados_do_app"),
            (p("/dados/projetos/x"), "dados_do_app"),
            (p("/"), "dados_do_app"),
            (p("/pessoa/.ssh"), "pastas_sensiveis_do_home"),
            (p("/pessoa/.ssh/dentro"), "pastas_sensiveis_do_home"),
        ];
        for (pasta, com) in casos {
            let mut e = entrada();
            e.pasta = pasta.clone();
            match gerar(&e) {
                Err(ErroDoPerfil::SobreposicaoProibida { com: achado, .. }) => {
                    assert_eq!(achado, com, "{pasta:?}");
                }
                Err(ErroDoPerfil::RaizNaoPermitida { .. }) if pasta == p("/") => {}
                outro => panic!("{pasta:?}: {outro:?}"),
            }
        }
        // Pasta ancestral de sensível (o HOME inteiro como pasta).
        let mut e = entrada();
        e.pasta = p("/pessoa");
        assert!(matches!(
            gerar(&e),
            Err(ErroDoPerfil::SobreposicaoProibida {
                com: "pastas_sensiveis_do_home",
                ..
            })
        ));
    }

    #[test]
    fn nome_de_pasta_que_so_comeca_igual_nao_conta_como_sobreposicao() {
        let mut e = entrada();
        e.pasta = p("/dados-outros/projeto");
        assert!(gerar(&e).is_ok());
    }

    // --- padrões de segredo -----------------------------------------------

    #[test]
    fn padroes_de_segredo_viram_regex_ancorada_e_sem_distincao_de_maiusculas() {
        let t = texto(&entrada());
        let c6 = camada(&t, 6);
        // `.env*`
        assert!(
            c6.contains(r#"#"^/trabalho/projeto/(.*/)?\.[eE][nN][vV][^/]*$""#),
            "{c6}"
        );
        // `id_rsa*`
        assert!(
            c6.contains(r#"#"^/trabalho/projeto/(.*/)?[iI][dD]_[rR][sS][aA][^/]*$""#),
            "{c6}"
        );
        // `*.pem`
        assert!(
            c6.contains(r#"#"^/trabalho/projeto/(.*/)?[^/]*\.[pP][eE][mM]$""#),
            "{c6}"
        );
        // `.git-credentials` (traço literal)
        assert!(
            c6.contains(
                r#"#"^/trabalho/projeto/(.*/)?\.[gG][iI][tT]-[cC][rR][eE][dD][eE][nN][tT][iI][aA][lL][sS]$""#
            ),
            "{c6}"
        );
    }

    #[test]
    fn todo_padrao_base_aparece_uma_vez_na_camada_6() {
        let t = texto(&entrada());
        let c6 = camada(&t, 6);
        let quantos = c6
            .lines()
            .filter(|l| l.contains("#\"^/trabalho/projeto/(.*/)?"))
            .count();
        assert_eq!(quantos, PADROES_BASE_DE_SEGREDO.len(), "{c6}");
        // `.env.example` é coberto por `.env*` (pergunta 8).
        assert!(PADROES_BASE_DE_SEGREDO.contains(&".env*"));
    }

    #[test]
    fn padroes_extras_do_projeto_somam_a_base_e_repetidos_sao_ignorados() {
        let mut e = entrada();
        e.padroes_extras_de_segredo = vec![
            "segredos.json".to_string(),
            "ID_RSA*".to_string(),
            "credencial_?.txt".to_string(),
        ];
        let c6 = camada(&texto(&e), 6);
        let quantos = c6
            .lines()
            .filter(|l| l.contains("#\"^/trabalho/projeto/(.*/)?"))
            .count();
        // base + 2 novos (`ID_RSA*` repete `id_rsa*` sem distinção de maiúsculas)
        assert_eq!(quantos, PADROES_BASE_DE_SEGREDO.len() + 2, "{c6}");
        assert!(
            c6.contains(r"[sS][eE][gG][rR][eE][dD][oO][sS]\.[jJ][sS][oO][nN]$"),
            "{c6}"
        );
        assert!(
            c6.contains(r"[cC][rR][eE][dD][eE][nN][cC][iI][aA][lL]_[^/]\.[tT][xX][tT]$"),
            "{c6}"
        );
    }

    #[test]
    fn padrao_extra_invalido_e_recusado() {
        for ruim in [
            "",
            "*",
            "**",
            "?*",
            "a/b",
            "ação",
            "com espaço",
            "a\"b",
            "a\\b",
            "a\nb",
        ] {
            let mut e = entrada();
            e.padroes_extras_de_segredo = vec![ruim.to_string()];
            assert!(
                matches!(gerar(&e), Err(ErroDoPerfil::PadraoDeSegredoInvalido { .. })),
                "{ruim:?}"
            );
        }
    }

    #[test]
    fn segredo_nega_leitura_escrita_e_link_e_vem_depois_de_toda_liberacao() {
        let t = texto(&entrada());
        let c6 = camada(&t, 6);
        assert!(
            c6.contains("(deny file-read* file-write* file-link\n  (regex #\""),
            "{c6}"
        );
        assert!(
            t.rfind("(allow file") < t.find("(deny file-read* file-write* file-link\n  (regex #\"")
        );
    }

    // --- git, preparação, worktree ----------------------------------------

    #[test]
    fn negacoes_do_git_cobrem_no_config_config_worktree_hooks_e_a_pasta() {
        let t = texto(&entrada());
        let c6 = camada(&t, 6);
        for esperado in [
            "(literal \"/trabalho/projeto\")",
            "(literal \"/trabalho/projeto/.git\")",
            "(literal \"/trabalho/projeto/.git/config\")",
            "(literal \"/trabalho/projeto/.git/config.worktree\")",
            "(subpath \"/trabalho/projeto/.git/hooks\")",
            r#"#"^/trabalho/projeto/\.git/modules/(.+/)?config$""#,
            r#"#"^/trabalho/projeto/\.git/worktrees/[^/]+/(config|config[.]worktree|hooks(/.*)?)$""#,
        ] {
            assert!(c6.contains(esperado), "falta {esperado}:\n{c6}");
        }
        // Repositório comum: uma raiz só.
        assert_eq!(
            c6.matches("(literal \"/trabalho/projeto/.git/config\")")
                .count(),
            1
        );
    }

    #[test]
    fn worktree_libera_no_comum_so_objetos_referencias_logs_packed_refs_e_o_proprio_nome() {
        let mut e = entrada();
        e.git = Some(DiretoriosGit {
            git_dir: p("/repositorio/.git/worktrees/wt"),
            comum: p("/repositorio/.git"),
        });
        let t = texto(&e);
        let c3 = camada(&t, 3);
        assert!(
            c3.contains("(allow file-read* (subpath \"/repositorio/.git\"))"),
            "{c3}"
        );
        assert!(
            c3.contains(
                "(allow file-read* file-write* (subpath \"/repositorio/.git/worktrees/wt\"))"
            ),
            "{c3}"
        );
        let escrita_no_comum = c3
            .lines()
            .find(|l| l.contains("/repositorio/.git/objects"))
            .unwrap_or("");
        for parte in [
            "(subpath \"/repositorio/.git/objects\")",
            "(subpath \"/repositorio/.git/refs\")",
            "(subpath \"/repositorio/.git/logs\")",
            "(literal \"/repositorio/.git/packed-refs\")",
            "(literal \"/repositorio/.git/packed-refs.lock\")",
        ] {
            assert!(escrita_no_comum.contains(parte), "{escrita_no_comum}");
        }
        assert!(escrita_no_comum.starts_with("(allow file-write* "));
        // Nenhuma escrita liberada na raiz do diretório comum.
        assert!(
            !c3.contains("file-write* (subpath \"/repositorio/.git\")"),
            "{c3}"
        );

        // As duas raízes têm nó, `config`, `config.worktree` e `hooks` negados.
        let c6 = camada(&t, 6);
        for raiz in ["/repositorio/.git", "/repositorio/.git/worktrees/wt"] {
            assert!(c6.contains(&format!("(literal \"{raiz}\")")), "{c6}");
            assert!(c6.contains(&format!("(literal \"{raiz}/config\")")), "{c6}");
            assert!(
                c6.contains(&format!("(literal \"{raiz}/config.worktree\")")),
                "{c6}"
            );
            assert!(c6.contains(&format!("(subpath \"{raiz}/hooks\")")), "{c6}");
        }
        // O arquivo `.git` da pasta do worktree também é negado.
        assert!(c6.contains("(literal \"/trabalho/projeto/.git\")"), "{c6}");
    }

    #[test]
    fn sem_git_nao_ha_regra_de_git_mas_o_no_da_pasta_continua_negado() {
        let mut e = entrada();
        e.git = None;
        let t = texto(&e);
        let c6 = camada(&t, 6);
        assert!(!c6.contains("config.worktree"), "{c6}");
        assert!(c6.contains("(literal \"/trabalho/projeto\")"), "{c6}");
    }

    #[test]
    fn preparacao_e_git_vazio_sao_lidos_e_tem_escrita_negada_no_final() {
        let t = texto(&entrada());
        assert!(camada(&t, 3).contains("(allow file-read* (literal \"/dados/projetos/a/git-vazio\") (literal \"/trabalho/projeto/preparacao.json\"))"));
        let c6 = camada(&t, 6);
        assert!(c6.contains("(deny file-write* file-link (literal \"/dados/projetos/a/git-vazio\") (literal \"/trabalho/projeto/preparacao.json\"))"), "{c6}");
    }

    #[test]
    fn quarentena_e_liberada_so_quando_informada() {
        let t = texto(&entrada());
        assert!(camada(&t, 3).contains("(subpath \"/dados/projetos/a/quarentena\")"));
        let mut e = entrada();
        e.quarentena = None;
        assert!(!texto(&e).contains("quarentena"));
    }

    // --- mach-lookup, pseudoterminal --------------------------------------

    #[test]
    fn mach_lookup_so_da_lista_do_perfil() {
        let t = texto(&entrada());
        assert!(
            camada(&t, 2).contains("(allow mach-lookup (global-name \"com.exemplo.servico\"))")
        );
        assert_eq!(t.matches("mach-lookup").count(), 1);
        let mut e = entrada();
        e.mach_lookup.clear();
        assert!(!texto(&e).contains("mach-lookup"));
    }

    #[test]
    fn servico_mach_que_abre_url_manda_apple_event_ou_resolve_nome_e_recusado() {
        for ruim in [
            "com.apple.coreservices.launchservicesd",
            "com.apple.lsd.open",
            "com.apple.coreservices.appleevents",
            "com.apple.dnssd.service",
            "com.apple.mDNSResponder",
            "COM.APPLE.DNSSD.SERVICE",
        ] {
            let mut e = entrada();
            e.mach_lookup = vec![ruim.to_string()];
            assert!(
                matches!(gerar(&e), Err(ErroDoPerfil::ServicoMachProibido { .. })),
                "{ruim}"
            );
        }
        for ruim in ["", "com espaço", "a\"b", "a)b"] {
            let mut e = entrada();
            e.mach_lookup = vec![ruim.to_string()];
            assert!(
                matches!(gerar(&e), Err(ErroDoPerfil::ServicoMachInvalido { .. })),
                "{ruim:?}"
            );
        }
    }

    #[test]
    fn pseudoterminal_so_quando_pedido() {
        assert!(!texto(&entrada()).contains("pseudo-tty"));
        let mut e = entrada();
        e.pseudoterminal = true;
        assert!(camada(&texto(&e), 2).contains("(allow pseudo-tty)"));
    }

    // --- travessia ---------------------------------------------------------

    #[test]
    fn travessia_libera_so_metadados_dos_ancestrais() {
        let t = texto(&entrada());
        let c2 = camada(&t, 2);
        let linha = c2
            .lines()
            .find(|l| l.starts_with("(allow file-read-metadata"))
            .unwrap_or("");
        assert!(linha.contains("(literal \"/trabalho\")"), "{linha}");
        assert!(linha.contains("(literal \"/dados/projetos/a\")"), "{linha}");
        assert!(!linha.contains("subpath"), "{linha}");
        // O `.git` não é ancestral de nada: só o que está acima dos caminhos.
        assert!(
            !linha.contains("(literal \"/trabalho/projeto/.git\")"),
            "{linha}"
        );
    }

    #[test]
    fn saida_e_deterministica() {
        assert_eq!(texto(&entrada()), texto(&entrada()));
    }

    #[test]
    fn erro_tem_mensagem_em_portugues_com_o_campo() {
        let mut e = entrada();
        e.pasta = p("/trabalho/a\"b");
        let msg = gerar(&e).err().map(|x| x.to_string()).unwrap_or_default();
        assert!(msg.contains("pasta"), "{msg}");
        assert!(msg.contains("aspas duplas"), "{msg}");
    }
}
