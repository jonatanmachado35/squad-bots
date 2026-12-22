//! Ambiente do processo do harness, em lista fechada (TSR 7.5; CA31, CA51).
//!
//! O processo nasce com `env_clear()` e recebe **só** esta lista. Nenhum
//! nome vem do `projeto.toml` nem do ambiente do app: cada entrada aqui é
//! construída pelo adaptador a partir da entrada tipada
//! [`EntradaDoAmbiente`], que quem monta a sessão preenche (diretório de
//! configuração do perfil, credencial no modo endereço e chave, quarentena).
//!
//! Puro e portátil: nenhum I/O, nenhum `cfg` de plataforma.

use std::fmt;
use std::path::{Path, PathBuf};

/// `PATH` mínimo medido (TSR 7.5): o do S-PUSH. O diretório do binário do
/// harness e o do runtime (quando o perfil declara) entram depois.
const PATH_MINIMO: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// `LANG` medido (TSR 7.5).
const LANG_MEDIDO: &str = "en_US.UTF-8";

/// Valor de `NO_PROXY`/`no_proxy` medido no S-PUSH (TSR 7.3).
const NO_PROXY_MEDIDO: &str = "localhost,127.0.0.1";

/// Nomes que a lista fechada emite por conta própria. Uma variável do
/// perfil com um destes nomes é recusada: a colisão silenciosa abriria
/// caminho para o perfil sobrescrever o ambiente montado pelo app (por
/// exemplo, reintroduzir `SHELL`).
///
/// O prefixo `GIT_CONFIG_` inteiro é reservado: além dos três nomes fixos
/// abaixo ele cobre `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_n` e
/// `GIT_CONFIG_VALUE_n` da quarentena (TSR 7.6).
const NOMES_RESERVADOS: &[&str] = &[
    "PATH",
    "HOME",
    "TMPDIR",
    "LANG",
    "SHELL",
    "GIT_CONFIG_GLOBAL",
    "GIT_CONFIG_NOSYSTEM",
    "GIT_TERMINAL_PROMPT",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NO_PROXY",
    "https_proxy",
    "http_proxy",
    "no_proxy",
];

/// Entrada para montar o ambiente do processo do harness.
///
/// Tudo já vem resolvido por quem monta a sessão: caminhos do layout do
/// projeto (`crate::projeto::layout`), variáveis que o perfil do harness
/// declara (diretório de configuração, credencial no modo endereço e
/// chave — a entrega real da chave é SD-08) e as entradas da quarentena
/// (`crate::git_local::quarentena`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaDoAmbiente {
    /// `HOME` do processo: o diretório próprio do projeto, ou o `HOME`
    /// real só quando o perfil o declara (Claude Code pelo login oficial).
    pub home: PathBuf,
    /// `TMPDIR` próprio da sessão.
    pub tmpdir: PathBuf,
    /// Arquivo de configuração `git` vazio garantido pelo app.
    pub git_config_vazio: PathBuf,
    /// Diretórios que entram no `PATH` depois do mínimo: o do binário do
    /// harness e, no Claude Code, o do runtime de JavaScript.
    pub diretorios_extras_no_path: Vec<PathBuf>,
    /// Variáveis que o perfil do harness declara (lista fechada do
    /// adaptador, nunca do `projeto.toml`): a variável de diretório de
    /// configuração, quando o perfil a tem, e as de credencial **só no
    /// modo endereço e chave** (TSR 7.5, 7.2 item 3).
    ///
    /// **Por que qualquer nome fora dos reservados passa:** os nomes são
    /// código do perfil (o adaptador os escreve), não dado — nenhum nome
    /// vem do `projeto.toml` nem do ambiente do app. Se um perfil um dia
    /// declarar `GIT_SSH_COMMAND` ou `BASH_ENV`, a variável entra: é
    /// decisão do código do perfil, e a defesa real contra variáveis
    /// perigosas é a lista fechada mais a ausência de herança — não uma
    /// segunda lista de nomes que teria de adivinhar cada perfil futuro.
    /// A validação aqui garante só forma (`=`, `NUL`, vazio) e não
    /// colisão com o que o app emite (incluindo todo `GIT_CONFIG_*`).
    pub variaveis_do_perfil: Vec<(String, String)>,
    /// Porta do proxy, nos modos com proxy (TSR 7.3). `None` no modo
    /// loopback, que não recebe variável de proxy nenhuma.
    pub porta_do_proxy: Option<u16>,
    /// Entradas da quarentena (`GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_n`,
    /// `GIT_CONFIG_VALUE_n`), já montadas por
    /// `crate::git_local::quarentena::variaveis_de_ambiente`.
    pub quarentena: Vec<(String, String)>,
}

/// Falha ao montar o ambiente. Cada variante nomeia a causa (CA1). Erro
/// aqui é falha fechada: a sessão não abre com ambiente duvidoso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDeAmbiente {
    /// O nome não é um nome de variável válido (vazio ou com `=`/`NUL`).
    NomeInvalido { nome: String },
    /// O nome colide com um nome que a lista fechada já emite (ou com
    /// `SHELL`, que nunca entra).
    NomeReservado { nome: String },
    /// O valor contém `NUL`, que o `Command` não aceita.
    ValorInvalido { nome: String },
    /// Um caminho não é UTF-8; o ambiente do processo é texto.
    CaminhoNaoUtf8 { campo: &'static str },
}

impl fmt::Display for ErroDeAmbiente {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NomeInvalido { nome } => {
                write!(f, "nome de variável inválido: {nome:?}")
            }
            Self::NomeReservado { nome } => write!(
                f,
                "a variável {nome} é montada pelo app e não pode vir do perfil"
            ),
            Self::ValorInvalido { nome } => {
                write!(
                    f,
                    "o valor da variável {nome} contém caractere não suportado"
                )
            }
            Self::CaminhoNaoUtf8 { campo } => {
                write!(f, "o caminho de {campo} não é texto UTF-8")
            }
        }
    }
}

impl std::error::Error for ErroDeAmbiente {}

fn texto_campo(campo: &'static str, caminho: &Path) -> Result<String, ErroDeAmbiente> {
    caminho
        .to_str()
        .map(str::to_string)
        .ok_or(ErroDeAmbiente::CaminhoNaoUtf8 { campo })
}

fn validar_nome(nome: &str) -> Result<(), ErroDeAmbiente> {
    if nome.is_empty() || nome.contains('=') || nome.contains('\0') {
        return Err(ErroDeAmbiente::NomeInvalido {
            nome: nome.to_string(),
        });
    }
    Ok(())
}

fn nome_reservado(nome: &str) -> bool {
    NOMES_RESERVADOS.contains(&nome) || nome.starts_with("GIT_CONFIG_")
}

fn validar_variavel((nome, valor): &(String, String)) -> Result<(), ErroDeAmbiente> {
    validar_nome(nome)?;
    if nome_reservado(nome) {
        return Err(ErroDeAmbiente::NomeReservado { nome: nome.clone() });
    }
    if valor.contains('\0') {
        return Err(ErroDeAmbiente::ValorInvalido { nome: nome.clone() });
    }
    Ok(())
}

/// Monta o ambiente exato do processo do harness (CA31, CA51).
///
/// Ordem das entradas (a lista é o contrato; os testes a comparam nome a
/// nome com a saída do `acp_harness_falso`):
///
/// 1. `PATH` mínimo mais os diretórios extras;
/// 2. `HOME`;
/// 3. variáveis declaradas pelo perfil (depois de validadas: nenhum nome
///    reservado, nenhum `=`/`NUL`);
/// 4. `TMPDIR` próprio;
/// 5. `LANG=en_US.UTF-8`;
/// 6. `GIT_CONFIG_GLOBAL` no arquivo vazio, `GIT_CONFIG_NOSYSTEM=1` e
///    `GIT_TERMINAL_PROMPT=0` (git sem configuração do dono e sem pergunta
///    interativa);
/// 7. variáveis de proxy, só quando `porta_do_proxy` é `Some`;
/// 8. entradas da quarentena.
///
/// `SHELL` **nunca** aparece (spec 4.2). Nenhuma variável do ambiente do
/// app passa: quem chama usa a lista em `env_clear().envs(...)`.
pub fn montar_ambiente(
    entrada: &EntradaDoAmbiente,
) -> Result<Vec<(String, String)>, ErroDeAmbiente> {
    for variavel in &entrada.variaveis_do_perfil {
        validar_variavel(variavel)?;
    }
    for (nome, valor) in &entrada.quarentena {
        validar_nome(nome)?;
        if valor.contains('\0') {
            return Err(ErroDeAmbiente::ValorInvalido { nome: nome.clone() });
        }
    }

    let mut path = PATH_MINIMO.to_string();
    for diretorio in &entrada.diretorios_extras_no_path {
        path.push(':');
        path.push_str(&texto_campo("diretorios_extras_no_path", diretorio)?);
    }

    let mut ambiente: Vec<(String, String)> = vec![
        ("PATH".to_string(), path),
        ("HOME".to_string(), texto_campo("home", &entrada.home)?),
    ];
    ambiente.extend(entrada.variaveis_do_perfil.iter().cloned());
    ambiente.push((
        "TMPDIR".to_string(),
        texto_campo("tmpdir", &entrada.tmpdir)?,
    ));
    ambiente.push(("LANG".to_string(), LANG_MEDIDO.to_string()));
    ambiente.push((
        "GIT_CONFIG_GLOBAL".to_string(),
        texto_campo("git_config_vazio", &entrada.git_config_vazio)?,
    ));
    ambiente.push(("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()));
    ambiente.push(("GIT_TERMINAL_PROMPT".to_string(), "0".to_string()));
    if let Some(porta) = entrada.porta_do_proxy {
        let endereco = format!("http://localhost:{porta}");
        for nome in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"] {
            ambiente.push((nome.to_string(), endereco.clone()));
        }
        ambiente.push(("NO_PROXY".to_string(), NO_PROXY_MEDIDO.to_string()));
        ambiente.push(("no_proxy".to_string(), NO_PROXY_MEDIDO.to_string()));
    }
    ambiente.extend(entrada.quarentena.iter().cloned());
    Ok(ambiente)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn entrada() -> EntradaDoAmbiente {
        EntradaDoAmbiente {
            home: PathBuf::from("/dados/projetos/p1/harness/h1/home"),
            tmpdir: PathBuf::from("/dados/projetos/p1/harness/h1/tmp"),
            git_config_vazio: PathBuf::from("/dados/projetos/p1/gitconfig-vazio"),
            diretorios_extras_no_path: vec![PathBuf::from("/opt/harness/bin")],
            variaveis_do_perfil: vec![
                ("HARNESS_CONFIG_DIR".to_string(), "/dados/cfg".to_string()),
                ("HARNESS_API_KEY".to_string(), "sentinela".to_string()),
            ],
            porta_do_proxy: Some(4444),
            quarentena: vec![
                ("GIT_CONFIG_COUNT".to_string(), "1".to_string()),
                (
                    "GIT_CONFIG_KEY_0".to_string(),
                    "url./dados/projetos/p1/quarentena.git.pushInsteadOf".to_string(),
                ),
                (
                    "GIT_CONFIG_VALUE_0".to_string(),
                    "https://remoto.invalido/repo.git".to_string(),
                ),
            ],
        }
    }

    fn nomes(ambiente: &[(String, String)]) -> Vec<&str> {
        ambiente.iter().map(|(n, _)| n.as_str()).collect()
    }

    fn valor<'a>(ambiente: &'a [(String, String)], nome: &str) -> Option<&'a str> {
        ambiente
            .iter()
            .find(|(n, _)| n == nome)
            .map(|(_, v)| v.as_str())
    }

    #[test]
    fn a_lista_e_exatamente_a_fechada_e_na_ordem_do_contrato() {
        let ambiente = montar_ambiente(&entrada()).expect("entrada válida");
        assert_eq!(
            nomes(&ambiente),
            vec![
                "PATH",
                "HOME",
                "HARNESS_CONFIG_DIR",
                "HARNESS_API_KEY",
                "TMPDIR",
                "LANG",
                "GIT_CONFIG_GLOBAL",
                "GIT_CONFIG_NOSYSTEM",
                "GIT_TERMINAL_PROMPT",
                "HTTPS_PROXY",
                "HTTP_PROXY",
                "https_proxy",
                "http_proxy",
                "NO_PROXY",
                "no_proxy",
                "GIT_CONFIG_COUNT",
                "GIT_CONFIG_KEY_0",
                "GIT_CONFIG_VALUE_0",
            ]
        );
        assert_eq!(
            valor(&ambiente, "PATH"),
            Some("/usr/bin:/bin:/usr/sbin:/sbin:/opt/harness/bin")
        );
        assert_eq!(valor(&ambiente, "LANG"), Some(LANG_MEDIDO));
        assert_eq!(
            valor(&ambiente, "HTTPS_PROXY"),
            Some("http://localhost:4444")
        );
        assert_eq!(valor(&ambiente, "NO_PROXY"), Some("localhost,127.0.0.1"));
        // Nunca SHELL.
        assert!(!nomes(&ambiente).contains(&"SHELL"));
    }

    #[test]
    fn modo_loopback_nao_recebe_variavel_de_proxy() {
        let mut e = entrada();
        e.porta_do_proxy = None;
        let ambiente = montar_ambiente(&e).expect("entrada válida");
        let nomes = nomes(&ambiente);
        for nome in [
            "HTTPS_PROXY",
            "HTTP_PROXY",
            "https_proxy",
            "http_proxy",
            "NO_PROXY",
            "no_proxy",
        ] {
            assert!(!nomes.contains(&nome), "{nome} não devia entrar");
        }
    }

    #[test]
    fn variavel_do_perfil_com_nome_reservado_e_recusada() {
        for nome in ["SHELL", "PATH", "HOME", "GIT_CONFIG_KEY_9", "https_proxy"] {
            let mut e = entrada();
            e.variaveis_do_perfil = vec![(nome.to_string(), "x".to_string())];
            assert_eq!(
                montar_ambiente(&e),
                Err(ErroDeAmbiente::NomeReservado {
                    nome: nome.to_string()
                }),
                "{nome} devia ser recusado"
            );
        }
    }

    #[test]
    fn nome_invalido_e_valor_com_nul_sao_recusados() {
        let mut e = entrada();
        e.variaveis_do_perfil = vec![("RUIM=1".to_string(), "x".to_string())];
        assert!(matches!(
            montar_ambiente(&e),
            Err(ErroDeAmbiente::NomeInvalido { .. })
        ));
        e.variaveis_do_perfil = vec![("OK".to_string(), "x\0y".to_string())];
        assert!(matches!(
            montar_ambiente(&e),
            Err(ErroDeAmbiente::ValorInvalido { .. })
        ));
    }
}
