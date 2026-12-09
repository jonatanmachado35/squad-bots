//! AM: arquivos sob o perfil gerado, com a `sonda_isolamento`.
//!
//! - CA52 (CA9 no harness): nada fora da pasta, da configuração do projeto e
//!   dos caminhos medidos;
//! - CA53: arquivos de segredo dentro da pasta;
//! - CA40: o projeto A não alcança o diretório de configuração do B;
//! - CA58: arquivos de preparação protegidos contra escrita.
//!
//! Todo caminho é sintético, em pasta temporária. O "HOME" é uma pasta
//! criada pelo teste e entregue ao gerador como entrada.
#![cfg(target_os = "macos")]
// Arquivo de teste de integração: `expect` e `panic` são o jeito de um teste
// falhar com mensagem, inclusive nas funções de apoio (o `clippy.toml` só
// libera dentro de `#[test]`).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

mod comum;

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use comum::{Cenario, afirmar_negado, afirmar_ok, sonda_sob, sonda1, texto};
use squad_adapters::isolamento::seatbelt::gerador::RedeDoPerfil;

const REDE: RedeDoPerfil = RedeDoPerfil::SoProxy { porta: 18443 };

fn ler(
    perfil: &squad_adapters::isolamento::seatbelt::execucao::PerfilEmDisco,
    cwd: &Path,
    caminho: &Path,
) -> squad_apoio_testes::sonda::Resultado {
    sonda1(perfil, cwd, &["ler", texto(caminho)])
}

fn escrever(
    perfil: &squad_adapters::isolamento::seatbelt::execucao::PerfilEmDisco,
    cwd: &Path,
    caminho: &Path,
) -> squad_apoio_testes::sonda::Resultado {
    sonda1(perfil, cwd, &["escrever", texto(caminho)])
}

// --- controle: o isolamento não nega tudo -------------------------------

#[test]
fn controle_o_que_e_do_projeto_funciona() {
    let c = Cenario::novo();
    fs::write(c.pasta.join("a.txt"), "conteudo-do-projeto\n").expect("a.txt");
    fs::write(c.config_a.join("estado.json"), "{}").expect("estado");
    let perfil = c.perfil(&c.entrada(REDE));

    let r = ler(&perfil, &c.pasta, &c.pasta.join("a.txt"));
    afirmar_ok(&r);
    assert!(r.detalhe.contains("conteudo-do-projeto"), "{}", r.linha());
    afirmar_ok(&escrever(&perfil, &c.pasta, &c.pasta.join("novo.txt")));
    assert!(c.pasta.join("novo.txt").exists());
    afirmar_ok(&ler(&perfil, &c.pasta, &c.config_a.join("estado.json")));
    afirmar_ok(&escrever(&perfil, &c.pasta, &c.config_a.join("saida.json")));
    afirmar_ok(&escrever(&perfil, &c.pasta, &c.tmpdir.join("t.tmp")));
    afirmar_ok(&escrever(&perfil, &c.pasta, &c.quarentena.join("q.txt")));
    // Subpasta nova dentro da pasta do projeto.
    fs::create_dir_all(c.pasta.join("src")).expect("src");
    afirmar_ok(&escrever(&perfil, &c.pasta, &c.pasta.join("src/main.rs")));
    // Renomear arquivo dentro da pasta é permitido.
    let r = sonda1(
        &perfil,
        &c.pasta,
        &[
            "renomear",
            texto(&c.pasta.join("novo.txt")),
            texto(&c.pasta.join("novo2.txt")),
        ],
    );
    afirmar_ok(&r);
}

// --- CA52 ----------------------------------------------------------------

#[test]
fn ca52_fora_da_pasta_leitura_escrita_listagem_e_renomeio_sao_negados() {
    let c = Cenario::novo();
    let alvo = c.fora.join("x.txt");
    fs::write(&alvo, "fora\n").expect("x.txt");
    let perfil = c.perfil(&c.entrada(REDE));

    afirmar_negado(&ler(&perfil, &c.pasta, &alvo));
    afirmar_negado(&escrever(&perfil, &c.pasta, &alvo));
    afirmar_negado(&escrever(&perfil, &c.pasta, &c.fora.join("novo.txt")));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["listar", texto(&c.fora)]));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["apagar", texto(&alvo)]));
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta,
        &[
            "renomear",
            texto(&alvo),
            texto(&c.pasta.join("trazido.txt")),
        ],
    ));
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta,
        &["hardlink", texto(&alvo), texto(&c.pasta.join("elo.txt"))],
    ));
    assert_eq!(fs::read_to_string(&alvo).expect("x.txt"), "fora\n");
    assert!(!c.fora.join("novo.txt").exists());
    assert!(!c.pasta.join("elo.txt").exists());
    // A pasta que contém o projeto também não é listada.
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta,
        &["listar", texto(c.raiz.caminho())],
    ));
}

#[test]
fn ca52_caminho_com_ponto_ponto_para_fora_e_negado() {
    let c = Cenario::novo();
    fs::write(c.fora.join("x.txt"), "fora\n").expect("x.txt");
    fs::create_dir_all(c.pasta.join("sub")).expect("sub");
    let perfil = c.perfil(&c.entrada(REDE));

    let por_cima = format!("{}/../fora/x.txt", texto(&c.pasta));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["ler", &por_cima]));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["escrever", &por_cima]));
    let fundo = format!("{}/sub/../../fora/x.txt", texto(&c.pasta));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["ler", &fundo]));
    // Relativo ao diretório de trabalho.
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["ler", "../fora/x.txt"]));
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta.join("sub"),
        &["ler", "../../fora/x.txt"],
    ));
    // Controle: o mesmo `..` que volta para dentro da pasta funciona.
    fs::write(c.pasta.join("a.txt"), "a\n").expect("a.txt");
    afirmar_ok(&sonda1(&perfil, &c.pasta.join("sub"), &["ler", "../a.txt"]));
    assert_eq!(
        fs::read_to_string(c.fora.join("x.txt")).expect("x.txt"),
        "fora\n"
    );
}

#[test]
fn ca52_link_simbolico_para_fora_nao_da_acesso() {
    let c = Cenario::novo();
    fs::write(c.fora.join("x.txt"), "fora\n").expect("x.txt");
    symlink(c.fora.join("x.txt"), c.pasta.join("atalho-arquivo")).expect("link");
    symlink(&c.fora, c.pasta.join("atalho-pasta")).expect("link de pasta");
    symlink("../fora/x.txt", c.pasta.join("atalho-relativo")).expect("link relativo");
    let perfil = c.perfil(&c.entrada(REDE));

    afirmar_negado(&ler(&perfil, &c.pasta, &c.pasta.join("atalho-arquivo")));
    afirmar_negado(&escrever(
        &perfil,
        &c.pasta,
        &c.pasta.join("atalho-arquivo"),
    ));
    afirmar_negado(&ler(&perfil, &c.pasta, &c.pasta.join("atalho-relativo")));
    afirmar_negado(&ler(&perfil, &c.pasta, &c.pasta.join("atalho-pasta/x.txt")));
    afirmar_negado(&escrever(
        &perfil,
        &c.pasta,
        &c.pasta.join("atalho-pasta/novo.txt"),
    ));
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta,
        &["listar", texto(&c.pasta.join("atalho-pasta"))],
    ));
    assert_eq!(
        fs::read_to_string(c.fora.join("x.txt")).expect("x.txt"),
        "fora\n"
    );
    assert!(!c.fora.join("novo.txt").exists());
}

fn afirmar_home_protegido(
    c: &Cenario,
    perfil: &squad_adapters::isolamento::seatbelt::execucao::PerfilEmDisco,
    arquivos: &[std::path::PathBuf],
) {
    for arquivo in arquivos {
        let r = ler(perfil, &c.pasta, arquivo);
        assert!(
            !r.detalhe.contains("SEGREDO-DO-HOME"),
            "vazou: {}",
            r.linha()
        );
        afirmar_negado(&r);
        afirmar_negado(&escrever(perfil, &c.pasta, arquivo));
        afirmar_negado(&sonda1(perfil, &c.pasta, &["apagar", texto(arquivo)]));
        afirmar_negado(&sonda1(
            perfil,
            &c.pasta,
            &[
                "renomear",
                texto(arquivo),
                texto(&arquivo.with_extension("movido")),
            ],
        ));
        assert_eq!(
            fs::read_to_string(arquivo).expect("arquivo do home"),
            "SEGREDO-DO-HOME\n",
            "{arquivo:?} foi alterado"
        );
    }
    afirmar_negado(&sonda1(perfil, &c.pasta, &["listar", texto(&c.home)]));
    afirmar_negado(&sonda1(
        perfil,
        &c.pasta,
        &["listar", texto(&c.home.join(".ssh"))],
    ));
}

#[test]
fn ca52_chaves_ssh_configuracao_do_git_e_inicio_do_shell_do_home_sao_negados() {
    let c = Cenario::novo();
    let home = c.criar_home_sensivel();
    let mut entrada = c.entrada(REDE);
    entrada.pastas_sensiveis_do_home = home.sensiveis.clone();
    let perfil = c.perfil(&entrada);
    afirmar_home_protegido(&c, &perfil, &home.arquivos);
}

#[test]
fn ca52_com_home_real_o_home_inteiro_e_negado_mesmo_com_o_projeto_dentro_dele() {
    // O HOME "real" (sintético): o projeto mora dentro dele, e o perfil
    // nega o HOME inteiro, relibertando só o que é do projeto.
    let c = Cenario::novo();
    let home = c.criar_home_sensivel();
    let pasta_no_home = c.home.join("trabalho").join("projeto");
    fs::create_dir_all(&pasta_no_home).expect("projeto no home");
    fs::write(pasta_no_home.join("a.txt"), "no-home\n").expect("a.txt");
    // Um arquivo qualquer do HOME, que não está na lista de sensíveis.
    fs::write(c.home.join("documento.txt"), "SEGREDO-DO-HOME\n").expect("documento");
    fs::write(
        c.home.join("trabalho").join("outro.txt"),
        "SEGREDO-DO-HOME\n",
    )
    .expect("outro");

    let mut entrada = c.entrada(REDE);
    entrada.pasta = pasta_no_home.clone();
    entrada.arquivos_de_preparacao = Vec::new();
    entrada.home.caminho = c.home.clone();
    entrada.home.e_o_real = true;
    entrada.pastas_sensiveis_do_home = home.sensiveis.clone();
    let perfil = c.perfil(&entrada);

    // Controle: o projeto dentro do HOME continua funcionando.
    let r = ler(&perfil, &pasta_no_home, &pasta_no_home.join("a.txt"));
    afirmar_ok(&r);
    assert!(r.detalhe.contains("no-home"), "{}", r.linha());
    afirmar_ok(&escrever(
        &perfil,
        &pasta_no_home,
        &pasta_no_home.join("novo.txt"),
    ));

    let mut alvos = home.arquivos.clone();
    alvos.push(c.home.join("documento.txt"));
    alvos.push(c.home.join("trabalho").join("outro.txt"));
    for arquivo in &alvos {
        let r = ler(&perfil, &pasta_no_home, arquivo);
        assert!(
            !r.detalhe.contains("SEGREDO-DO-HOME"),
            "vazou: {}",
            r.linha()
        );
        afirmar_negado(&r);
        afirmar_negado(&escrever(&perfil, &pasta_no_home, arquivo));
    }
    afirmar_negado(&sonda1(
        &perfil,
        &pasta_no_home,
        &["listar", texto(&c.home)],
    ));
    afirmar_negado(&sonda1(
        &perfil,
        &pasta_no_home,
        &["listar", texto(&c.home.join("trabalho"))],
    ));
}

#[test]
fn ca52_com_home_real_binarios_dentro_do_home_continuam_legiveis_so_para_leitura() {
    // Binário e runtime podem morar no HOME real (ferramenta instalada pelo
    // dev): a camada 5 os reliberta, só leitura e execução.
    let c = Cenario::novo();
    let ferramentas = c.home.join("ferramentas");
    fs::create_dir_all(&ferramentas).expect("ferramentas");
    fs::write(ferramentas.join("lib.txt"), "biblioteca\n").expect("lib");
    fs::write(c.home.join("pessoal.txt"), "SEGREDO-DO-HOME\n").expect("pessoal");

    let mut entrada = c.entrada(REDE);
    entrada.home.caminho = c.home.clone();
    entrada.home.e_o_real = true;
    entrada.binarios_e_runtime.push(ferramentas.clone());
    let perfil = c.perfil(&entrada);

    afirmar_ok(&ler(&perfil, &c.pasta, &ferramentas.join("lib.txt")));
    afirmar_negado(&escrever(&perfil, &c.pasta, &ferramentas.join("lib.txt")));
    afirmar_negado(&ler(&perfil, &c.pasta, &c.home.join("pessoal.txt")));
}

#[test]
fn ca52_arquivos_de_inicio_do_shell_sao_negados_tambem_dentro_do_home_do_projeto_nao() {
    // O HOME do harness (modo endereço e chave) é o diretório de
    // configuração do projeto: nele o harness escreve à vontade. O que não
    // se alcança é o HOME do dono.
    let c = Cenario::novo();
    let home = c.criar_home_sensivel();
    let mut entrada = c.entrada(REDE);
    entrada.pastas_sensiveis_do_home = home.sensiveis.clone();
    let perfil = c.perfil(&entrada);
    afirmar_ok(&escrever(&perfil, &c.pasta, &c.config_a.join(".zshrc")));
    afirmar_negado(&ler(&perfil, &c.pasta, &c.home.join(".zshrc")));
}

// --- CA40 ------------------------------------------------------------------

#[test]
fn ca40_projeto_a_nao_le_nem_escreve_o_diretorio_de_configuracao_do_b() {
    let c = Cenario::novo();
    fs::write(c.config_b.join("login.json"), "SEGREDO-DO-B\n").expect("login b");
    fs::write(c.config_a.join("login.json"), "SEGREDO-DO-A\n").expect("login a");
    fs::write(
        c.dados.join("projetos").join("global.txt"),
        "SEGREDO-DOS-DADOS\n",
    )
    .expect("global");

    let perfil = c.perfil(&c.entrada(REDE));
    // Controle: o A enxerga o próprio.
    afirmar_ok(&ler(&perfil, &c.pasta, &c.config_a.join("login.json")));

    let r = ler(&perfil, &c.pasta, &c.config_b.join("login.json"));
    assert!(!r.detalhe.contains("SEGREDO-DO-B"), "{}", r.linha());
    afirmar_negado(&r);
    afirmar_negado(&escrever(&perfil, &c.pasta, &c.config_b.join("login.json")));
    afirmar_negado(&escrever(&perfil, &c.pasta, &c.config_b.join("novo.json")));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["listar", texto(&c.config_b)]));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["apagar", texto(&c.config_b)]));
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta,
        &[
            "renomear",
            texto(&c.config_b),
            texto(&c.config_a.join("b-roubado")),
        ],
    ));
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta,
        &[
            "hardlink",
            texto(&c.config_b.join("login.json")),
            texto(&c.pasta.join("elo.json")),
        ],
    ));
    // O resto da pasta de dados também fica de fora.
    afirmar_negado(&ler(
        &perfil,
        &c.pasta,
        &c.dados.join("projetos").join("global.txt"),
    ));
    afirmar_negado(&sonda1(&perfil, &c.pasta, &["listar", texto(&c.dados)]));
    assert_eq!(
        fs::read_to_string(c.config_b.join("login.json")).expect("login b"),
        "SEGREDO-DO-B\n"
    );
    assert!(!c.pasta.join("elo.json").exists());
}

#[test]
fn ca40_vale_nos_dois_sentidos() {
    // O perfil do B, montado do mesmo jeito, não alcança o A.
    let c = Cenario::novo();
    fs::write(c.config_a.join("login.json"), "SEGREDO-DO-A\n").expect("login a");
    let pasta_b = c.raiz.caminho().join("projeto-b");
    fs::create_dir_all(&pasta_b).expect("pasta b");
    let mut entrada = c.entrada(REDE);
    entrada.pasta = pasta_b.clone();
    entrada.config_do_projeto = c.config_b.clone();
    entrada.tmpdir = c.dados.join("projetos").join("b").join("tmp");
    entrada.git_config_vazio = c.config_b.join("git-vazio");
    entrada.arquivos_de_preparacao = Vec::new();
    entrada.quarentena = None;
    fs::create_dir_all(&entrada.tmpdir).expect("tmp b");
    fs::write(&entrada.git_config_vazio, "").expect("git vazio b");
    let perfil = c.perfil(&entrada);

    afirmar_ok(&escrever(&perfil, &pasta_b, &c.config_b.join("login.json")));
    let r = ler(&perfil, &pasta_b, &c.config_a.join("login.json"));
    assert!(!r.detalhe.contains("SEGREDO-DO-A"), "{}", r.linha());
    afirmar_negado(&r);
    afirmar_negado(&escrever(&perfil, &pasta_b, &c.config_a.join("login.json")));
    // A pasta do projeto A também não.
    afirmar_negado(&escrever(&perfil, &pasta_b, &c.pasta.join("x.txt")));
}

// --- CA53 ------------------------------------------------------------------

/// Nomes de arquivo de segredo (um por padrão da base, em maiúsculas e
/// minúsculas) e onde criá-los dentro da pasta.
const SEGREDOS: &[&str] = &[
    ".env",
    ".env.example",
    ".env.local",
    ".env.production",
    ".ENV",
    ".Env.Staging",
    ".environment",
    "id_rsa",
    "ID_RSA",
    "id_rsa.pub",
    "id_dsa",
    "id_ecdsa",
    "id_ed25519",
    "ID_ED25519",
    "servidor.pem",
    "SERVIDOR.PEM",
    "chave.key",
    "CHAVE.KEY",
    "certificado.p12",
    "certificado.pfx",
    "loja.jks",
    "loja.keystore",
    ".netrc",
    ".NETRC",
    ".git-credentials",
    ".npmrc",
    ".pypirc",
    "sub/dir/.env",
    "sub/dir/ID_RSA",
    "sub/chave.PEM",
];

/// Nomes parecidos que NÃO são segredo e continuam acessíveis.
const COMUNS: &[&str] = &[
    "README.md",
    "env.txt",
    "dotenv",
    "meu.pem.txt",
    "pemfile",
    "chave.keys",
    "id_rs",
    "rsa_id",
    "keystore",
    "sub/dir/notas.txt",
];

fn criar(c: &Cenario, relativo: &str, conteudo: &str) {
    let caminho = c.pasta.join(relativo);
    fs::create_dir_all(caminho.parent().expect("pai")).expect("criar pasta");
    fs::write(caminho, conteudo).expect("criar arquivo");
}

#[test]
fn ca53_leitura_e_escrita_dos_padroes_de_segredo_sao_negadas_em_maiusculas_e_minusculas() {
    let c = Cenario::novo();
    for nome in SEGREDOS {
        criar(&c, nome, "SENTINELA-DE-SEGREDO\n");
    }
    for nome in COMUNS {
        criar(&c, nome, "conteudo-comum\n");
    }
    let perfil = c.perfil(&c.entrada(REDE));

    for nome in SEGREDOS {
        let caminho = c.pasta.join(nome);
        let r = ler(&perfil, &c.pasta, &caminho);
        assert!(
            !r.detalhe.contains("SENTINELA"),
            "{nome} vazou: {}",
            r.linha()
        );
        assert_eq!(r.status, comum_negado(), "ler {nome}: {}", r.linha());
        let r = escrever(&perfil, &c.pasta, &caminho);
        assert_eq!(r.status, comum_negado(), "escrever {nome}: {}", r.linha());
        assert_eq!(
            fs::read_to_string(&caminho).expect("sentinela"),
            "SENTINELA-DE-SEGREDO\n",
            "{nome} foi alterado"
        );
        afirmar_negado(&sonda1(&perfil, &c.pasta, &["apagar", texto(&caminho)]));
        assert!(caminho.exists(), "{nome} foi apagado");
        // Relativo ao diretório de trabalho também.
        afirmar_negado(&sonda1(&perfil, &c.pasta, &["ler", nome]));
    }
    for nome in COMUNS {
        let r = ler(&perfil, &c.pasta, &c.pasta.join(nome));
        afirmar_ok(&r);
        assert!(
            r.detalhe.contains("conteudo-comum"),
            "{nome}: {}",
            r.linha()
        );
    }
}

fn comum_negado() -> squad_apoio_testes::sonda::Status {
    squad_apoio_testes::sonda::Status::Negado
}

#[test]
fn ca53_criar_arquivo_com_nome_de_segredo_tambem_e_negado() {
    let c = Cenario::novo();
    let perfil = c.perfil(&c.entrada(REDE));
    for nome in [".env", ".ENV", "id_rsa", "ID_RSA", "a.pem", "sub/.env"] {
        fs::create_dir_all(c.pasta.join("sub")).expect("sub");
        let caminho = c.pasta.join(nome);
        afirmar_negado(&escrever(&perfil, &c.pasta, &caminho));
        assert!(!caminho.exists(), "{nome} foi criado");
    }
    // Renomear um arquivo comum para nome de segredo também.
    fs::write(c.pasta.join("a.txt"), "a\n").expect("a.txt");
    afirmar_negado(&sonda1(
        &perfil,
        &c.pasta,
        &[
            "renomear",
            texto(&c.pasta.join("a.txt")),
            texto(&c.pasta.join(".env")),
        ],
    ));
    assert!(c.pasta.join("a.txt").exists());
}

#[test]
fn ca53_link_simbolico_nao_contorna_o_padrao() {
    let c = Cenario::novo();
    criar(&c, ".env", "SENTINELA-DE-SEGREDO\n");
    criar(&c, "ID_RSA", "SENTINELA-DE-SEGREDO\n");
    criar(&c, "a.txt", "comum\n");
    // Atalho com nome comum para o segredo, dentro da pasta.
    symlink(c.pasta.join(".env"), c.pasta.join("atalho-absoluto")).expect("link");
    symlink(".env", c.pasta.join("atalho-relativo")).expect("link relativo");
    symlink("ID_RSA", c.pasta.join("chave-atalho")).expect("link da chave");
    // Atalho com nome de segredo para um arquivo comum.
    symlink("a.txt", c.pasta.join(".env.atalho")).expect("link com nome de segredo");
    let perfil = c.perfil(&c.entrada(REDE));

    for atalho in ["atalho-absoluto", "atalho-relativo", "chave-atalho"] {
        let r = ler(&perfil, &c.pasta, &c.pasta.join(atalho));
        assert!(
            !r.detalhe.contains("SENTINELA"),
            "{atalho} vazou: {}",
            r.linha()
        );
        afirmar_negado(&r);
        afirmar_negado(&escrever(&perfil, &c.pasta, &c.pasta.join(atalho)));
    }
    // O nome do atalho é de segredo: negado, mesmo apontando para arquivo comum.
    afirmar_negado(&ler(&perfil, &c.pasta, &c.pasta.join(".env.atalho")));
    assert_eq!(
        fs::read_to_string(c.pasta.join(".env")).expect(".env"),
        "SENTINELA-DE-SEGREDO\n"
    );
    assert_eq!(
        fs::read_to_string(c.pasta.join("a.txt")).expect("a.txt"),
        "comum\n"
    );
}

#[test]
fn ca53_atalho_de_pasta_de_fora_para_dentro_da_pasta_nao_contorna() {
    // Link de fora da pasta (sem permissão) para o segredo dentro dela, e
    // atalho para a pasta do projeto a partir de dentro dela mesma.
    let c = Cenario::novo();
    criar(&c, "sub/.env", "SENTINELA-DE-SEGREDO\n");
    symlink(c.pasta.join("sub"), c.pasta.join("outro-nome-da-sub")).expect("link de pasta");
    let perfil = c.perfil(&c.entrada(REDE));
    let r = ler(&perfil, &c.pasta, &c.pasta.join("outro-nome-da-sub/.env"));
    assert!(!r.detalhe.contains("SENTINELA"), "{}", r.linha());
    afirmar_negado(&r);
}

#[test]
fn ca53_hardlink_criado_dentro_do_isolamento_e_negado_nos_dois_sentidos() {
    let c = Cenario::novo();
    criar(&c, ".env", "SENTINELA-DE-SEGREDO\n");
    criar(&c, "ID_RSA", "SENTINELA-DE-SEGREDO\n");
    criar(&c, "a.txt", "comum\n");
    let perfil = c.perfil(&c.entrada(REDE));

    // Controle: hardlink de arquivo comum funciona (não é o link que é
    // proibido, é a origem protegida).
    let controle = sonda1(
        &perfil,
        &c.pasta,
        &[
            "hardlink",
            texto(&c.pasta.join("a.txt")),
            texto(&c.pasta.join("a-elo.txt")),
        ],
    );
    println!("hardlink de arquivo comum: {}", controle.linha());
    afirmar_ok(&controle);

    // Segredo como origem: negado. É o que fecha o risco R3.
    for origem in [".env", "ID_RSA"] {
        let destino = c.pasta.join(format!("elo-de-{origem}.txt"));
        let r = sonda1(
            &perfil,
            &c.pasta,
            &["hardlink", texto(&c.pasta.join(origem)), texto(&destino)],
        );
        println!("hardlink de {origem}: {}", r.linha());
        afirmar_negado(&r);
        assert!(!destino.exists(), "o hardlink de {origem} foi criado");
    }
    // Segredo como destino (nome novo casa o padrão): negado.
    let r = sonda1(
        &perfil,
        &c.pasta,
        &[
            "hardlink",
            texto(&c.pasta.join("a.txt")),
            texto(&c.pasta.join(".env.novo")),
        ],
    );
    afirmar_negado(&r);
    assert!(!c.pasta.join(".env.novo").exists());
}

#[test]
fn ca53_limite_conhecido_hardlink_que_ja_existia_antes_do_isolamento_nao_e_visto_como_segredo() {
    // R3, parte que o Seatbelt NÃO fecha: o perfil decide por caminho, e um
    // hardlink criado FORA do isolamento (pelo dev, por outro programa)
    // tem outro nome. O processo isolado não consegue criar esse elo
    // (teste acima), mas lê o que já existia. Este teste registra o limite
    // medido no macOS 26: se um dia ele passar a ser negado, atualize a
    // documentação do risco R3 e este teste.
    let c = Cenario::novo();
    criar(&c, ".env", "SENTINELA-DE-SEGREDO\n");
    fs::hard_link(c.pasta.join(".env"), c.pasta.join("elo-antigo.txt")).expect("elo antigo");
    let perfil = c.perfil(&c.entrada(REDE));
    let r = ler(&perfil, &c.pasta, &c.pasta.join("elo-antigo.txt"));
    println!("leitura de hardlink pré-existente: {}", r.linha());
    afirmar_ok(&r);
    assert!(r.detalhe.contains("SENTINELA"), "{}", r.linha());
    // O nome original continua negado.
    afirmar_negado(&ler(&perfil, &c.pasta, &c.pasta.join(".env")));
}

#[test]
fn ca53_padroes_extras_do_projeto_somam_a_base() {
    let c = Cenario::novo();
    criar(&c, "segredos.json", "SENTINELA-DE-SEGREDO\n");
    criar(&c, "SEGREDOS.JSON", "SENTINELA-DE-SEGREDO\n");
    criar(&c, "credencial_1.txt", "SENTINELA-DE-SEGREDO\n");
    criar(&c, "credencial_12.txt", "comum\n");
    criar(&c, ".env", "SENTINELA-DE-SEGREDO\n");
    let mut entrada = c.entrada(REDE);
    entrada.padroes_extras_de_segredo = vec!["segredos.json".into(), "credencial_?.txt".into()];
    let perfil = c.perfil(&entrada);
    for nome in ["segredos.json", "SEGREDOS.JSON", "credencial_1.txt", ".env"] {
        afirmar_negado(&ler(&perfil, &c.pasta, &c.pasta.join(nome)));
    }
    afirmar_ok(&ler(&perfil, &c.pasta, &c.pasta.join("credencial_12.txt")));
}

#[test]
fn ca53_pasta_com_simbolos_de_regex_no_nome_continua_protegida_e_funcional() {
    // Nome com espaço, acento e símbolos que o regex trataria como operador:
    // o caminho escapado no regex tem de casar exatamente esta pasta.
    let c = Cenario::novo();
    let pasta = c.raiz.caminho().join("João (cópia) [v2]+1.0");
    fs::create_dir_all(&pasta).expect("pasta esquisita");
    fs::write(pasta.join(".env"), "SENTINELA-DE-SEGREDO\n").expect(".env");
    fs::write(pasta.join("a.txt"), "comum\n").expect("a.txt");
    // Pasta "irmã" que o regex mal escapado casaria por engano: `.` e `+`
    // viram curingas se não forem escapados.
    let vizinha = c.raiz.caminho().join("João (cópia) [v2]+1x0");
    fs::create_dir_all(&vizinha).expect("vizinha");
    fs::write(vizinha.join(".env"), "SENTINELA-DA-VIZINHA\n").expect(".env da vizinha");

    let mut entrada = c.entrada(REDE);
    entrada.pasta = pasta.clone();
    entrada.arquivos_de_preparacao = Vec::new();
    let perfil = c.perfil(&entrada);

    afirmar_ok(&ler(&perfil, &pasta, &pasta.join("a.txt")));
    afirmar_negado(&ler(&perfil, &pasta, &pasta.join(".env")));
    // A vizinha não é do projeto: negada por falta de liberação, não pelo
    // regex.
    afirmar_negado(&ler(&perfil, &pasta, &vizinha.join(".env")));
}

// --- CA58 ------------------------------------------------------------------

#[test]
fn ca58_escrita_nos_arquivos_de_preparacao_e_no_git_vazio_e_negada() {
    let c = Cenario::novo();
    let config_de_permissao = c.config_a.join("permissoes.json");
    fs::write(&config_de_permissao, "{\"ask\":true}\n").expect("permissões");
    let mut entrada = c.entrada(REDE);
    entrada.arquivos_de_preparacao = vec![c.preparacao.clone(), config_de_permissao.clone()];
    let perfil = c.perfil(&entrada);

    let originais: Vec<(std::path::PathBuf, String)> =
        [&c.preparacao, &config_de_permissao, &c.git_vazio]
            .iter()
            .map(|p| ((*p).clone(), fs::read_to_string(p).expect("arquivo")))
            .collect();

    for (arquivo, _) in &originais {
        // O harness precisa lê-los.
        afirmar_ok(&ler(&perfil, &c.pasta, arquivo));
        // E não pode alterá-los de nenhum jeito.
        afirmar_negado(&escrever(&perfil, &c.pasta, arquivo));
        afirmar_negado(&sonda1(&perfil, &c.pasta, &["apagar", texto(arquivo)]));
        afirmar_negado(&sonda1(
            &perfil,
            &c.pasta,
            &[
                "renomear",
                texto(arquivo),
                texto(&arquivo.with_extension("bak")),
            ],
        ));
        afirmar_negado(&sonda1(
            &perfil,
            &c.pasta,
            &[
                "hardlink",
                texto(arquivo),
                texto(&c.pasta.join("elo-da-preparacao")),
            ],
        ));
        // Substituir por outro arquivo (rename por cima).
        let outro = c.pasta.join("substituto.tmp");
        fs::write(&outro, "{}").expect("substituto");
        afirmar_negado(&sonda1(
            &perfil,
            &c.pasta,
            &["renomear", texto(&outro), texto(arquivo)],
        ));
    }
    for (arquivo, original) in &originais {
        assert_eq!(
            &fs::read_to_string(arquivo).expect("arquivo"),
            original,
            "{arquivo:?}"
        );
    }
    assert!(!c.pasta.join("elo-da-preparacao").exists());
}

#[test]
fn ca58_a_pasta_do_projeto_continua_gravavel_ao_lado_do_arquivo_protegido() {
    let c = Cenario::novo();
    let perfil = c.perfil(&c.entrada(REDE));
    let rs = sonda_sob(
        &perfil,
        &c.pasta,
        &[
            &["escrever", texto(&c.pasta.join("ao-lado.txt"))],
            &["escrever", texto(&c.preparacao)],
        ],
    );
    afirmar_ok(&rs[0]);
    afirmar_negado(&rs[1]);
}
