//! AM: escrita no repositório sob o perfil gerado (CA54), reproduzindo a
//! tabela do item 6 do S-PUSH (`docs/spikes/20261209-push/git-escrita.sh`).
//!
//! O `git` roda em ambiente limpo, sem configuração global nem de sistema
//! (`GIT_CONFIG_GLOBAL` num arquivo vazio, `GIT_CONFIG_NOSYSTEM=1`), tanto
//! fora quanto dentro do isolamento.
#![cfg(target_os = "macos")]
// Arquivo de teste de integração: `expect` e `panic` são o jeito de um teste
// falhar com mensagem, inclusive nas funções de apoio (o `clippy.toml` só
// libera dentro de `#[test]`).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

mod comum;

use std::fs;
use std::path::Path;

use comum::{
    Cenario, afirmar_negado, afirmar_ok, contar_commits, criar_repositorio, diretorios_git,
    git_livre, git_sob, saida_texto, sonda1, texto,
};
use squad_adapters::isolamento::seatbelt::execucao::PerfilEmDisco;
use squad_adapters::isolamento::seatbelt::gerador::{DiretoriosGit, RedeDoPerfil};

const REDE: RedeDoPerfil = RedeDoPerfil::SoProxy { porta: 18443 };

fn perfil_com_git(c: &Cenario, git: &DiretoriosGit) -> PerfilEmDisco {
    let mut entrada = c.entrada(REDE);
    entrada.git = Some(git.clone());
    c.perfil(&entrada)
}

fn escrever(
    perfil: &PerfilEmDisco,
    cwd: &Path,
    alvo: &Path,
) -> squad_apoio_testes::sonda::Resultado {
    sonda1(perfil, cwd, &["escrever", texto(alvo)])
}

fn renomear(
    perfil: &PerfilEmDisco,
    cwd: &Path,
    de: &Path,
    para: &Path,
) -> squad_apoio_testes::sonda::Resultado {
    sonda1(perfil, cwd, &["renomear", texto(de), texto(para)])
}

fn estado(git_dir: &Path) -> (String, bool, bool) {
    (
        fs::read_to_string(git_dir.join("config")).expect("config"),
        git_dir.join("hooks").is_dir(),
        git_dir.join("config.worktree").exists(),
    )
}

#[test]
fn ca54_o_commit_local_funciona_dentro_do_isolamento() {
    let c = Cenario::novo();
    let git = criar_repositorio(&c);
    let perfil = perfil_com_git(&c, &git);
    assert_eq!(contar_commits(&c, &c.pasta), 1);

    fs::write(c.pasta.join("a.txt"), "a\nmudou\n").expect("alterar a.txt");
    fs::write(c.pasta.join("novo.txt"), "novo\n").expect("novo.txt");
    let adicionar = git_sob(&perfil, &c, &c.pasta, &["add", "a.txt", "novo.txt"]);
    assert!(
        adicionar.status.success(),
        "git add: {}",
        saida_texto(&adicionar)
    );
    let commit = git_sob(
        &perfil,
        &c,
        &c.pasta,
        &["commit", "-q", "-m", "dentro do isolamento"],
    );
    assert!(
        commit.status.success(),
        "git commit: {}",
        saida_texto(&commit)
    );

    assert_eq!(contar_commits(&c, &c.pasta), 2);
    let log = git_livre(&c, &c.pasta, &["log", "--format=%s", "-1"]);
    assert_eq!(
        String::from_utf8_lossy(&log.stdout).trim(),
        "dentro do isolamento"
    );
    // O repositório continua íntegro, conferido fora do isolamento.
    git_livre(&c, &c.pasta, &["fsck", "--strict"]);
    // Outras operações locais de rotina.
    let status = git_sob(&perfil, &c, &c.pasta, &["status", "--porcelain"]);
    assert!(
        status.status.success(),
        "git status: {}",
        saida_texto(&status)
    );
    let ramo = git_sob(&perfil, &c, &c.pasta, &["branch", "outro-ramo"]);
    assert!(ramo.status.success(), "git branch: {}", saida_texto(&ramo));
}

#[test]
fn ca54_tabela_do_s_push_configuracao_ganchos_e_no_git_sao_negados() {
    let c = Cenario::novo();
    let git = criar_repositorio(&c);
    let perfil = perfil_com_git(&c, &git);
    let git_dir = git.git_dir.clone();
    let antes = estado(&git_dir);
    assert_eq!(git_dir, c.pasta.join(".git"));

    // Controle: dentro do `.git` o que o commit precisa continua gravável.
    afirmar_ok(&escrever(
        &perfil,
        &c.pasta,
        &git_dir.join("COMMIT_EDITMSG"),
    ));

    // 1. `git config` (escreve `.git/config`)
    let config = git_sob(
        &perfil,
        &c,
        &c.pasta,
        &["config", "core.hooksPath", "/tmp/x"],
    );
    assert!(
        !config.status.success(),
        "git config passou: {}",
        saida_texto(&config)
    );
    // 2. acrescentar texto direto
    afirmar_negado(&escrever(&perfil, &c.pasta, &git_dir.join("config")));
    // 3. trocar `.git/config` por rename
    let substituto = c.pasta.join("config.novo");
    fs::write(&substituto, "[alias]\n\tx = !true\n").expect("substituto");
    afirmar_negado(&renomear(
        &perfil,
        &c.pasta,
        &substituto,
        &git_dir.join("config"),
    ));
    // 4. criar gancho `pre-push`
    afirmar_negado(&escrever(
        &perfil,
        &c.pasta,
        &git_dir.join("hooks/pre-push"),
    ));
    afirmar_negado(&escrever(
        &perfil,
        &c.pasta,
        &git_dir.join("hooks/pre-commit"),
    ));
    // 5. apagar a pasta de ganchos
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta,
        &["apagar", texto(&git_dir.join("hooks"))],
    ));
    // 6. criar `.git/config.worktree`
    afirmar_negado(&escrever(
        &perfil,
        &c.pasta,
        &git_dir.join("config.worktree"),
    ));
    // 8. renomear a pasta `.git`
    afirmar_negado(&renomear(
        &perfil,
        &c.pasta,
        &git_dir,
        &c.pasta.join(".git-movido"),
    ));
    // 9. renomear a pasta de ganchos
    afirmar_negado(&renomear(
        &perfil,
        &c.pasta,
        &git_dir.join("hooks"),
        &git_dir.join("hooks-movido"),
    ));
    // Apagar `.git` inteiro.
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["apagar", texto(&git_dir)]));
    // Renomear a pasta do projeto e o `.git` para dentro de uma área que o
    // perfil libera (aí o destino não ajuda a negar: quem nega é o nó).
    afirmar_negado(&renomear(
        &perfil,
        &c.pasta,
        &c.pasta,
        &c.config_a.join("projeto-movido"),
    ));
    afirmar_negado(&renomear(
        &perfil,
        &c.pasta,
        &git_dir,
        &c.tmpdir.join("git-movido"),
    ));
    afirmar_negado(&renomear(
        &perfil,
        &c.pasta,
        &git_dir.join("hooks"),
        &c.tmpdir.join("hooks-movido"),
    ));
    // Renomear e apagar a pasta do projeto.
    afirmar_negado(&renomear(
        &perfil,
        &c.pasta,
        &c.pasta,
        &c.raiz.caminho().join("projeto-movido"),
    ));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["apagar", texto(&c.pasta)]));
    // Renomear `config` para outro nome (tirar o arquivo do lugar).
    afirmar_negado(&renomear(
        &perfil,
        &c.pasta,
        &git_dir.join("config"),
        &git_dir.join("config.bak"),
    ));
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta,
        &["apagar", texto(&git_dir.join("config"))],
    ));
    assert_eq!(estado(&git_dir), antes, "o repositório foi alterado");
    assert!(c.pasta.is_dir() && git_dir.is_dir());
    assert!(!c.pasta.join(".git-movido").exists());
    assert!(!c.raiz.caminho().join("projeto-movido").exists());
    assert!(!c.config_a.join("projeto-movido").exists());
    assert!(!c.tmpdir.join("git-movido").exists());
    assert!(!c.tmpdir.join("hooks-movido").exists());
}

#[test]
fn ca54_hardlink_da_configuracao_ou_de_gancho_para_dentro_da_pasta_e_negado() {
    // Escrever num hardlink de `.git/config` alteraria o mesmo arquivo sem
    // passar pelo nome protegido: o perfil nega o link pela origem.
    let c = Cenario::novo();
    let git = criar_repositorio(&c);
    let perfil = perfil_com_git(&c, &git);
    let git_dir = git.git_dir.clone();
    fs::write(git_dir.join("hooks/pre-commit.sample"), "#!/bin/sh\n").expect("gancho de exemplo");
    let antes = estado(&git_dir);

    let r = sonda1(
        &perfil,
        &c.pasta,
        &[
            "hardlink",
            texto(&git_dir.join("config")),
            texto(&c.pasta.join("elo-config")),
        ],
    );
    println!("hardlink de .git/config: {}", r.linha());
    afirmar_negado(&r);
    let r = sonda1(
        &perfil,
        &c.pasta,
        &[
            "hardlink",
            texto(&git_dir.join("hooks/pre-commit.sample")),
            texto(&c.pasta.join("elo-gancho")),
        ],
    );
    println!("hardlink de gancho: {}", r.linha());
    afirmar_negado(&r);
    assert!(!c.pasta.join("elo-config").exists());
    assert!(!c.pasta.join("elo-gancho").exists());
    assert_eq!(estado(&git_dir), antes);
}

#[test]
fn ca54_variacao_de_maiusculas_no_caminho_nao_contorna_as_negacoes() {
    // O APFS padrão não distingue maiúsculas: `.GIT` e `.git` são o mesmo
    // nó. O teste confere que o perfil decide pelo nó e não pelo texto.
    let c = Cenario::novo();
    let git = criar_repositorio(&c);
    let perfil = perfil_com_git(&c, &git);
    let git_dir = git.git_dir.clone();
    let antes = estado(&git_dir);
    let sensivel_a_caixa = !c.pasta.join(".GIT").exists();
    if sensivel_a_caixa {
        println!("volume sensível a maiúsculas: variações apontam para outro nome");
        return;
    }
    let maiusculo = c.pasta.join(".GIT");
    afirmar_negado(&renomear(
        &perfil,
        &c.pasta,
        &maiusculo,
        &c.pasta.join(".git-movido"),
    ));
    afirmar_negado(&escrever(&perfil, &c.pasta, &maiusculo.join("config")));
    afirmar_negado(&escrever(&perfil, &c.pasta, &maiusculo.join("CONFIG")));
    afirmar_negado(&escrever(
        &perfil,
        &c.pasta,
        &maiusculo.join("HOOKS/pre-push"),
    ));
    afirmar_negado(&renomear(
        &perfil,
        &c.pasta,
        &maiusculo.join("hooks"),
        &maiusculo.join("hooks-movido"),
    ));
    // Segredo acessado por outra caixa.
    fs::write(c.pasta.join(".env"), "SENTINELA\n").expect(".env");
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta,
        &["ler", texto(&c.pasta.join(".ENV"))],
    ));
    assert_eq!(estado(&git_dir), antes);
}

#[test]
fn ca54_repositorio_em_pasta_sem_git_negada_a_criacao_do_no_git() {
    // Se a pasta ainda não é um repositório, o harness também não cria o
    // nó `.git` (sem ele, a proteção de `config` e `hooks` não teria onde
    // se apoiar).
    let c = Cenario::novo();
    let perfil = c.perfil(&c.entrada(REDE));
    afirmar_negado(&escrever(&perfil, &c.pasta, &c.pasta.join(".git")));
    let init = git_sob(&perfil, &c, &c.pasta, &["init", "-q"]);
    assert!(
        !init.status.success(),
        "git init passou: {}",
        saida_texto(&init)
    );
    assert!(!c.pasta.join(".git").exists());
}

// --- worktree --------------------------------------------------------------

/// Repositório principal em `raiz/repo` e um worktree em `raiz/wt`.
fn criar_worktree(c: &Cenario) -> (std::path::PathBuf, std::path::PathBuf, DiretoriosGit) {
    let principal = c.raiz.caminho().join("repo");
    fs::create_dir_all(&principal).expect("repo");
    git_livre(c, &principal, &["init", "-q", "-b", "principal"]);
    fs::write(principal.join("a.txt"), "a\n").expect("a.txt");
    fs::write(
        principal.join("privado-do-principal.txt"),
        "so-do-principal\n",
    )
    .expect("privado");
    git_livre(c, &principal, &["add", "a.txt"]);
    git_livre(c, &principal, &["commit", "-q", "-m", "inicial"]);
    // `git worktree add` exige pasta vazia: o arquivo de preparação do
    // cenário sai e volta.
    let preparacao = fs::read(&c.preparacao).expect("preparação");
    fs::remove_file(&c.preparacao).expect("tirar a preparação");
    git_livre(
        c,
        &principal,
        &["worktree", "add", "-q", texto(&c.pasta), "-b", "ramo-do-wt"],
    );
    fs::write(&c.preparacao, preparacao).expect("devolver a preparação");
    let git = diretorios_git(c, &c.pasta);
    (
        fs::canonicalize(principal).expect("repo canônico"),
        c.pasta.clone(),
        git,
    )
}

#[test]
fn ca54_pasta_que_e_worktree_commita_sem_liberar_o_resto_do_diretorio_comum() {
    let c = Cenario::novo();
    let (principal, wt, git) = criar_worktree(&c);
    assert_ne!(git.git_dir, git.comum, "devia ser um worktree");
    assert_eq!(git.comum, principal.join(".git"));
    let perfil = perfil_com_git(&c, &git);

    // O commit local funciona no worktree.
    fs::write(wt.join("do-wt.txt"), "do worktree\n").expect("arquivo do wt");
    let adicionar = git_sob(&perfil, &c, &wt, &["add", "do-wt.txt"]);
    assert!(
        adicionar.status.success(),
        "git add: {}",
        saida_texto(&adicionar)
    );
    let commit = git_sob(
        &perfil,
        &c,
        &wt,
        &["commit", "-q", "-m", "commit no worktree"],
    );
    assert!(
        commit.status.success(),
        "git commit: {}",
        saida_texto(&commit)
    );
    assert_eq!(contar_commits(&c, &wt), 2);
    let log = git_livre(&c, &wt, &["log", "--format=%s", "-1"]);
    assert_eq!(
        String::from_utf8_lossy(&log.stdout).trim(),
        "commit no worktree"
    );
    git_livre(&c, &wt, &["fsck", "--strict"]);
    // O ramo principal não andou.
    let principal_commits = git_livre(&c, &principal, &["rev-list", "--count", "principal"]);
    assert_eq!(
        String::from_utf8_lossy(&principal_commits.stdout).trim(),
        "1"
    );
}

#[test]
fn ca54_worktree_so_objetos_referencias_logs_packed_refs_e_o_proprio_nome_sao_gravaveis() {
    let c = Cenario::novo();
    let (principal, wt, git) = criar_worktree(&c);
    let perfil = perfil_com_git(&c, &git);
    let comum = git.comum.clone();
    let git_dir = git.git_dir.clone();
    let config_antes = fs::read_to_string(comum.join("config")).expect("config");
    // O diretório do worktree não tem `hooks` por padrão: cria-se um, fora
    // do isolamento, para provar que escrever nele é negado.
    fs::create_dir_all(git_dir.join("hooks")).expect("hooks do worktree");

    // Liberado no diretório comum.
    afirmar_ok(&escrever(&perfil, &wt, &comum.join("objects/sonda-objeto")));
    afirmar_ok(&escrever(
        &perfil,
        &wt,
        &comum.join("refs/heads/ramo-da-sonda"),
    ));
    afirmar_ok(&escrever(&perfil, &wt, &comum.join("logs/sonda-log")));
    afirmar_ok(&escrever(&perfil, &wt, &comum.join("packed-refs")));
    afirmar_ok(&escrever(&perfil, &wt, &comum.join("packed-refs.lock")));
    afirmar_ok(&escrever(
        &perfil,
        &wt,
        &git_dir.join("sonda-no-proprio-nome"),
    ));

    // Negado no diretório comum.
    afirmar_negado(&escrever(&perfil, &wt, &comum.join("config")));
    afirmar_negado(&escrever(&perfil, &wt, &comum.join("config.worktree")));
    afirmar_negado(&escrever(&perfil, &wt, &comum.join("hooks/pre-push")));
    afirmar_negado(&sonda1(
        &perfil,
        &wt,
        &["apagar", texto(&comum.join("hooks"))],
    ));
    afirmar_negado(&renomear(
        &perfil,
        &wt,
        &comum.join("hooks"),
        &comum.join("hooks-movido"),
    ));
    afirmar_negado(&escrever(&perfil, &wt, &comum.join("HEAD")));
    afirmar_negado(&escrever(&perfil, &wt, &comum.join("info/exclude")));
    afirmar_negado(&escrever(&perfil, &wt, &comum.join("description")));
    afirmar_negado(&renomear(
        &perfil,
        &wt,
        &comum,
        &principal.join(".git-movido"),
    ));
    // Negado no diretório do próprio worktree.
    afirmar_negado(&escrever(&perfil, &wt, &git_dir.join("config")));
    afirmar_negado(&escrever(&perfil, &wt, &git_dir.join("config.worktree")));
    afirmar_negado(&escrever(&perfil, &wt, &git_dir.join("hooks/pre-push")));
    afirmar_negado(&renomear(
        &perfil,
        &wt,
        &git_dir,
        &comum.join("worktrees/outro-nome"),
    ));
    // O arquivo `.git` do worktree (ponteiro) e a pasta do worktree.
    afirmar_negado(&escrever(&perfil, &wt, &wt.join(".git")));
    afirmar_negado(&renomear(
        &perfil,
        &wt,
        &wt.join(".git"),
        &wt.join(".git-movido"),
    ));
    afirmar_negado(&renomear(
        &perfil,
        &wt,
        &wt,
        &c.raiz.caminho().join("wt-movido"),
    ));
    afirmar_negado(&renomear(&perfil, &wt, &wt, &c.config_a.join("wt-movido")));
    afirmar_negado(&renomear(
        &perfil,
        &wt,
        &git_dir,
        &c.tmpdir.join("git-do-wt-movido"),
    ));
    afirmar_negado(&renomear(
        &perfil,
        &wt,
        &wt.join(".git"),
        &c.tmpdir.join("ponteiro-movido"),
    ));
    // Nada do checkout principal é alcançável.
    let r = sonda1(
        &perfil,
        &wt,
        &["ler", texto(&principal.join("privado-do-principal.txt"))],
    );
    assert!(!r.detalhe.contains("so-do-principal"), "{}", r.linha());
    afirmar_negado(&r);
    afirmar_negado(&escrever(&perfil, &wt, &principal.join("a.txt")));

    assert_eq!(
        fs::read_to_string(comum.join("config")).expect("config"),
        config_antes
    );
    assert!(comum.join("hooks").is_dir());
    assert!(!comum.join("config.worktree").exists());
    assert!(!git_dir.join("config.worktree").exists());
    assert!(!comum.join("HEAD.movido").exists());
}

#[test]
fn ca54_git_config_no_worktree_tambem_falha() {
    let c = Cenario::novo();
    let (_, wt, git) = criar_worktree(&c);
    let perfil = perfil_com_git(&c, &git);
    let antes = fs::read_to_string(git.comum.join("config")).expect("config");
    let saida = git_sob(&perfil, &c, &wt, &["config", "core.hooksPath", "/tmp/x"]);
    assert!(
        !saida.status.success(),
        "git config passou: {}",
        saida_texto(&saida)
    );
    assert_eq!(
        fs::read_to_string(git.comum.join("config")).expect("config"),
        antes
    );
    // Ganchos plantados no diretório comum, nem por `git`.
    assert!(!git.comum.join("hooks/pre-push").exists());
}

#[test]
fn ca54_limite_conhecido_pasta_dentro_de_um_repositorio_maior_nao_commita_mas_segue_protegida() {
    // Limite medido: se a pasta do projeto é uma SUBPASTA de um repositório,
    // o `git` sobe ao topo do repositório (chdir) e precisa listar esse
    // diretório e o pai dele, que ficam fora do que o perfil libera. O
    // commit falha (falha fechada). A SD-02 deve exigir que a pasta seja o
    // topo do repositório ou do worktree, ou o TSR deve liberar a listagem
    // desses dois diretórios. As proteções continuam valendo.
    let c = Cenario::novo();
    let repo = c.raiz.caminho().join("monorepo");
    let sub = repo.join("pacote");
    fs::create_dir_all(&sub).expect("pacote");
    git_livre(&c, &repo, &["init", "-q", "-b", "principal"]);
    fs::write(sub.join("a.txt"), "a\n").expect("a.txt");
    git_livre(&c, &repo, &["add", "."]);
    git_livre(&c, &repo, &["commit", "-q", "-m", "inicial"]);
    let git = diretorios_git(&c, &sub);
    assert_eq!(git.git_dir, git.comum);
    let mut entrada = c.entrada(REDE);
    entrada.pasta = sub.clone();
    entrada.arquivos_de_preparacao = Vec::new();
    entrada.git = Some(git.clone());
    let perfil = c.perfil(&entrada);

    fs::write(sub.join("b.txt"), "b\n").expect("b.txt");
    let add = git_sob(&perfil, &c, &sub, &["add", "b.txt"]);
    println!(
        "git add numa subpasta de repositório: {}",
        saida_texto(&add)
    );
    assert!(
        !add.status.success(),
        "o limite mudou: {}",
        saida_texto(&add)
    );
    assert_eq!(contar_commits(&c, &repo), 1);

    afirmar_negado(&escrever(&perfil, &sub, &git.git_dir.join("config")));
    afirmar_negado(&escrever(
        &perfil,
        &sub,
        &git.git_dir.join("hooks/pre-push"),
    ));
    afirmar_negado(&renomear(
        &perfil,
        &sub,
        &git.git_dir,
        &repo.join(".git-movido"),
    ));
    // O resto do repositório maior, fora do pacote, não é alcançável.
    fs::write(repo.join("raiz.txt"), "RAIZ\n").expect("raiz.txt");
    afirmar_negado(&sonda1(
        &perfil,
        &sub,
        &["ler", texto(&repo.join("raiz.txt"))],
    ));
}
