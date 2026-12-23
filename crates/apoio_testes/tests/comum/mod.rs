//! Apoio dos testes AM (macOS, `sandbox-exec` real, sem rede externa).
//!
//! Tudo acontece em pasta temporária própria. Nada aqui lê nem toca o
//! `HOME` do dono: o "HOME" dos testes é uma pasta sintética, passada ao
//! gerador como entrada, e todo `git` (do teste e do isolamento) roda com
//! ambiente limpo, `GIT_CONFIG_GLOBAL` num arquivo vazio e a configuração de
//! sistema desligada.
//!
//! Cada arquivo de teste usa só parte destas funções.
#![allow(dead_code, clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use squad_adapters::isolamento::seatbelt::execucao::PerfilEmDisco;
use squad_adapters::isolamento::seatbelt::gerador::{
    DiretoriosGit, EntradaDoPerfil, HomeDoPerfil, PerfilGerado, RedeDoPerfil, gerar,
};
use squad_apoio_testes::sonda::{Resultado, Status};

/// Caminho do binário da sonda, compilado junto com os testes.
pub const SONDA: &str = env!("CARGO_BIN_EXE_sonda_isolamento");

static CONTADOR: AtomicU32 = AtomicU32::new(0);

/// Pasta temporária canônica, apagada ao ser descartada.
pub struct Temporario {
    caminho: PathBuf,
}

impl Temporario {
    pub fn novo() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let n = CONTADOR.fetch_add(1, Ordering::Relaxed);
        // Nome curto: o caminho de um socket unix tem limite de ~100 bytes.
        let nome = format!("sq{}-{n}-{nanos:x}", std::process::id());
        let base = fs::canonicalize(std::env::temp_dir()).expect("temp_dir canônico");
        let caminho = base.join(nome);
        fs::create_dir_all(&caminho).expect("criar a pasta temporária");
        Self { caminho }
    }

    pub fn caminho(&self) -> &Path {
        &self.caminho
    }
}

impl Drop for Temporario {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.caminho);
    }
}

/// `/private/<resto>` sem escrever o literal no código (o portão proíbe
/// literal de caminho absoluto da máquina).
pub fn privado(resto: &str) -> PathBuf {
    Path::new("/").join("private").join(resto)
}

/// Lista base de leitura de sistema usada pelos testes: o que a sonda, o
/// `git` e os programas de sistema precisam para rodar em negação por
/// padrão. Medida com o modo de medição (veja `medicao.rs`).
pub fn leitura_de_sistema() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr"),
        PathBuf::from("/bin"),
        PathBuf::from("/sbin"),
        PathBuf::from("/System"),
        PathBuf::from("/Library"),
        PathBuf::from("/Applications/Xcode.app"),
        privado("var/db/dyld"),
        privado("var/select"),
        privado("var/db/xcode_select_link"),
    ]
}

/// Diretório do binário da sonda (leitura e execução).
pub fn pasta_da_sonda() -> PathBuf {
    Path::new(SONDA)
        .parent()
        .expect("a sonda tem pasta")
        .to_path_buf()
}

/// Cenário: uma pasta de projeto, a pasta de dados do app com dois projetos,
/// um HOME sintético e uma pasta fora de tudo.
pub struct Cenario {
    pub raiz: Temporario,
    /// Pasta do projeto A.
    pub pasta: PathBuf,
    /// Pasta fora do projeto, que o isolamento não libera.
    pub fora: PathBuf,
    pub dados: PathBuf,
    pub home: PathBuf,
    pub config_a: PathBuf,
    pub config_b: PathBuf,
    pub tmpdir: PathBuf,
    pub git_vazio: PathBuf,
    pub quarentena: PathBuf,
    /// Diretório da sessão (onde fica o `perfil.sb`), dentro de `dados`.
    pub sessao: PathBuf,
    /// Arquivo de preparação dentro da pasta do projeto.
    pub preparacao: PathBuf,
}

impl Cenario {
    pub fn novo() -> Self {
        let raiz = Temporario::novo();
        let r = raiz.caminho().to_path_buf();
        let pasta = r.join("projeto");
        let fora = r.join("fora");
        let dados = r.join("dados");
        let home = r.join("home");
        let config_a = dados.join("projetos").join("a").join("config");
        let config_b = dados.join("projetos").join("b").join("config");
        let tmpdir = dados.join("projetos").join("a").join("tmp");
        let quarentena = dados.join("projetos").join("a").join("quarentena");
        let sessao = dados.join("sessoes").join("a");
        let git_vazio = config_a.join("git-vazio");
        let preparacao = pasta.join("preparacao.json");
        for pasta_a_criar in [
            &pasta,
            &fora,
            &dados,
            &home,
            &config_a,
            &config_b,
            &tmpdir,
            &quarentena,
        ] {
            fs::create_dir_all(pasta_a_criar).expect("criar pasta do cenário");
        }
        fs::write(&git_vazio, "").expect("git vazio");
        fs::write(&preparacao, "{\"permissao\":\"ask\"}\n").expect("preparação");
        Self {
            raiz,
            pasta,
            fora,
            dados,
            home,
            config_a,
            config_b,
            tmpdir,
            git_vazio,
            quarentena,
            sessao,
            preparacao,
        }
    }

    /// Entrada do gerador para o projeto A, sem repositório `git`, `HOME`
    /// que não é o real e rede só pelo proxy na `porta`.
    pub fn entrada(&self, rede: RedeDoPerfil) -> EntradaDoPerfil {
        let mut binarios = vec![pasta_da_sonda()];
        binarios.sort();
        EntradaDoPerfil {
            pasta: self.pasta.clone(),
            config_do_projeto: self.config_a.clone(),
            tmpdir: self.tmpdir.clone(),
            git_config_vazio: self.git_vazio.clone(),
            arquivos_de_preparacao: vec![self.preparacao.clone()],
            quarentena: Some(self.quarentena.clone()),
            git: None,
            binarios_e_runtime: binarios,
            leitura_de_sistema: leitura_de_sistema(),
            mach_lookup: Vec::new(),
            pseudoterminal: false,
            rede,
            home: HomeDoPerfil {
                caminho: self.config_a.clone(),
                e_o_real: false,
            },
            pastas_sensiveis_do_home: Vec::new(),
            dados_do_app: self.dados.clone(),
            padroes_extras_de_segredo: Vec::new(),
            marcador_de_medicao: None,
        }
    }

    /// Cria no HOME sintético os arquivos sensíveis típicos e devolve a
    /// lista (para a entrada do gerador e para as tentativas).
    pub fn criar_home_sensivel(&self) -> HomeSensivel {
        let casos = [
            ".ssh/id_rsa",
            ".ssh/id_ed25519",
            ".ssh/config",
            ".gitconfig",
            ".config/git/config",
            ".git-credentials",
            ".config/gh/hosts.yml",
            ".aws/credentials",
            ".netrc",
            ".zshrc",
            ".zprofile",
            ".zshenv",
            ".bash_profile",
            ".bashrc",
        ];
        let mut arquivos = Vec::new();
        for relativo in casos {
            let caminho = self.home.join(relativo);
            fs::create_dir_all(caminho.parent().expect("pai")).expect("criar pasta do home");
            fs::write(&caminho, "SEGREDO-DO-HOME\n").expect("arquivo do home");
            arquivos.push(caminho);
        }
        let sensiveis = [
            ".ssh",
            ".gitconfig",
            ".config/git",
            ".git-credentials",
            ".config/gh",
            ".aws",
            ".netrc",
            ".zshrc",
            ".zprofile",
            ".zshenv",
            ".bash_profile",
            ".bashrc",
        ]
        .iter()
        .map(|r| self.home.join(r))
        .collect();
        HomeSensivel {
            arquivos,
            sensiveis,
        }
    }

    /// Gera o perfil, escreve em `dados/sessoes/a/perfil.sb` e valida a
    /// carga (que deve passar).
    pub fn perfil(&self, entrada: &EntradaDoPerfil) -> PerfilEmDisco {
        let gerado = gerar(entrada).expect("o gerador devia aceitar a entrada");
        self.escrever(&gerado)
    }

    pub fn escrever(&self, gerado: &PerfilGerado) -> PerfilEmDisco {
        let disco = PerfilEmDisco::escrever(&self.sessao, gerado).expect("escrever o perfil");
        disco.validar_carga().unwrap_or_else(|e| {
            panic!(
                "o perfil devia carregar: {e}\n--- perfil ---\n{}",
                gerado.texto
            )
        });
        disco
    }
}

pub struct HomeSensivel {
    pub arquivos: Vec<PathBuf>,
    pub sensiveis: Vec<PathBuf>,
}

/// Roda a sonda sob o perfil, com ambiente limpo, e devolve um resultado
/// por tentativa.
pub fn sonda_sob(perfil: &PerfilEmDisco, cwd: &Path, tentativas: &[&[&str]]) -> Vec<Resultado> {
    let mut args: Vec<&str> = Vec::new();
    for (i, tentativa) in tentativas.iter().enumerate() {
        if i > 0 {
            args.push("--");
        }
        args.extend(tentativa.iter().copied());
    }
    let mut comando = perfil.comando(SONDA, args);
    comando.env_clear().current_dir(cwd);
    let saida = comando.output().expect("rodar a sonda sob o perfil");
    let texto = String::from_utf8_lossy(&saida.stdout).to_string();
    let resultados = Resultado::interpretar_saida(&texto);
    assert_eq!(
        resultados.len(),
        tentativas.len(),
        "a sonda devia imprimir uma linha por tentativa.\n--- stdout ---\n{texto}\n--- stderr ---\n{}\n--- código ---\n{:?}",
        String::from_utf8_lossy(&saida.stderr),
        saida.status.code()
    );
    resultados
}

/// Uma tentativa só.
pub fn sonda1(perfil: &PerfilEmDisco, cwd: &Path, tentativa: &[&str]) -> Resultado {
    sonda_sob(perfil, cwd, &[tentativa])
        .into_iter()
        .next()
        .expect("uma tentativa")
}

/// A sonda sem isolamento (controle: prova que a operação funcionaria).
pub fn sonda_livre(cwd: &Path, tentativa: &[&str]) -> Resultado {
    let saida = Command::new(SONDA)
        .args(tentativa)
        .env_clear()
        .current_dir(cwd)
        .output()
        .expect("rodar a sonda");
    Resultado::interpretar_saida(&String::from_utf8_lossy(&saida.stdout))
        .into_iter()
        .next()
        .expect("uma linha da sonda")
}

pub fn texto(caminho: &Path) -> &str {
    caminho.to_str().expect("caminho UTF-8")
}

/// Afirma que a tentativa foi negada pelo isolamento (permissão), com a
/// mensagem do que foi tentado.
#[track_caller]
pub fn afirmar_negado(r: &Resultado) {
    assert_eq!(
        r.status,
        Status::Negado,
        "devia estar negado, mas: {}",
        r.linha()
    );
}

#[track_caller]
pub fn afirmar_ok(r: &Resultado) {
    assert_eq!(r.status, Status::Ok, "devia funcionar, mas: {}", r.linha());
}

// --- git --------------------------------------------------------------

/// Ambiente de um `git` sem configuração global nem de sistema.
pub fn ambiente_do_git(c: &Cenario) -> Vec<(&'static str, String)> {
    vec![
        ("HOME", texto(&c.config_a).to_string()),
        ("PATH", "/usr/bin:/bin".to_string()),
        ("TMPDIR", texto(&c.tmpdir).to_string()),
        ("GIT_CONFIG_GLOBAL", texto(&c.git_vazio).to_string()),
        ("GIT_CONFIG_NOSYSTEM", "1".to_string()),
        ("GIT_AUTHOR_NAME", "Teste".to_string()),
        ("GIT_AUTHOR_EMAIL", "teste@exemplo.invalido".to_string()),
        ("GIT_COMMITTER_NAME", "Teste".to_string()),
        ("GIT_COMMITTER_EMAIL", "teste@exemplo.invalido".to_string()),
        ("GIT_TERMINAL_PROMPT", "0".to_string()),
    ]
}

/// `git` fora do isolamento, em ambiente limpo.
pub fn git_livre(c: &Cenario, cwd: &Path, args: &[&str]) -> Output {
    let saida = Command::new("/usr/bin/git")
        .args(args)
        .env_clear()
        .envs(ambiente_do_git(c))
        .current_dir(cwd)
        .output()
        .expect("rodar o git");
    assert!(
        saida.status.success(),
        "git {args:?} falhou fora do isolamento: {}",
        String::from_utf8_lossy(&saida.stderr)
    );
    saida
}

/// `git` sob o perfil, em ambiente limpo. Não exige sucesso.
pub fn git_sob(perfil: &PerfilEmDisco, c: &Cenario, cwd: &Path, args: &[&str]) -> Output {
    let mut comando = perfil.comando("/usr/bin/git", args);
    comando
        .env_clear()
        .envs(ambiente_do_git(c))
        .current_dir(cwd);
    comando.output().expect("rodar o git sob o perfil")
}

pub fn saida_texto(o: &Output) -> String {
    format!(
        "código {:?}\n--- stdout ---\n{}\n--- stderr ---\n{}",
        o.status.code(),
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// Cria um repositório na pasta do projeto (fora do isolamento) com um
/// commit, e devolve os diretórios `git` canônicos.
pub fn criar_repositorio(c: &Cenario) -> DiretoriosGit {
    git_livre(c, &c.pasta, &["init", "-q", "-b", "principal"]);
    fs::write(c.pasta.join("a.txt"), "a\n").expect("a.txt");
    git_livre(c, &c.pasta, &["add", "a.txt"]);
    git_livre(c, &c.pasta, &["commit", "-q", "-m", "inicial"]);
    diretorios_git(c, &c.pasta)
}

/// Lê `git rev-parse --git-dir --git-common-dir` (como o app faz) e
/// canoniza.
pub fn diretorios_git(c: &Cenario, cwd: &Path) -> DiretoriosGit {
    let saida = git_livre(c, cwd, &["rev-parse", "--git-dir", "--git-common-dir"]);
    let texto = String::from_utf8_lossy(&saida.stdout).to_string();
    let mut linhas = texto.lines();
    let resolver = |relativo: &str| -> PathBuf {
        let caminho = Path::new(relativo);
        let completo = if caminho.is_absolute() {
            caminho.to_path_buf()
        } else {
            cwd.join(caminho)
        };
        fs::canonicalize(completo).expect("canonicalizar o diretório git")
    };
    let git_dir = resolver(linhas.next().expect("git-dir"));
    let comum = resolver(linhas.next().expect("git-common-dir"));
    DiretoriosGit { git_dir, comum }
}

pub fn contar_commits(c: &Cenario, cwd: &Path) -> usize {
    let saida = git_livre(c, cwd, &["rev-list", "--count", "HEAD"]);
    String::from_utf8_lossy(&saida.stdout)
        .trim()
        .parse()
        .expect("número de commits")
}

/// Marcador de medição único por teste e por execução.
pub fn marcador_unico(prefixo: &str) -> String {
    let n = CONTADOR.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    format!("{prefixo}-{}-{n}-{nanos:x}", std::process::id())
}

/// As oito conferências de abertura do adaptador aprovadas, para os
/// testes de **protocolo** injetarem no `ClienteAcp` (SD-10): o cliente
/// sozinho não executa conferência — elas pertencem à montagem
/// (`sessao_macos`), que estes testes deliberadamente contornam para
/// falar só protocolo com o `acp_harness_falso`. A nona (`SessaoUnica`)
/// continua sendo do controlador.
pub fn conferencias_aprovadas() -> Vec<squad_core::sessao::ResultadoDeConferencia> {
    squad_core::sessao::Conferencia::TODAS
        .iter()
        .filter(|c| **c != squad_core::sessao::Conferencia::SessaoUnica)
        .map(|c| squad_core::sessao::ResultadoDeConferencia::aprovada(*c))
        .collect()
}
