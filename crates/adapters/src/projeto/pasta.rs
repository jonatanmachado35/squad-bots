//! Canonização da pasta, posição em relação a um repositório `git` e
//! varredura de hardlink de segredo (SD-02, TSR seções 6.2, 7.4 e 12.1).
//!
//! As regras de **recusa** da pasta moram em
//! [`squad_core::projeto::pasta`], que é puro (sem I/O). Este módulo faz o
//! I/O que alimenta aquele módulo: resolve o caminho real (segue link
//! simbólico, CA37), chama `git rev-parse --show-toplevel` para descobrir a
//! posição no repositório (TSR 12.1, decisão 2) e varre a pasta por
//! arquivos de segredo com `nlink > 1` (TSR 12.1, decisão 1).
//!
//! **Portabilidade (B1, CA22/CA23): o módulo inteiro compila nos três
//! sistemas.** Só a parte que depende de `nlink` (exclusivo do Unix, via
//! `std::os::unix::fs::MetadataExt`) é isolada por `#[cfg(unix)]`, no
//! mesmo espírito de `isolamento::seatbelt::mod` (que isola `execucao`
//! inteira por depender do `sandbox-exec` do macOS):
//!
//! - [`canonizar`] e [`posicao_no_repositorio`] são portáveis (chamam só
//!   `std::fs` e o binário `git`, que existe nos três sistemas). Nenhum
//!   dos dois é gateado.
//! - [`varrer_hardlinks_de_segredo`] **tem duas implementações**: no
//!   Unix, a varredura real por `nlink`; fora do Unix, devolve
//!   [`ErroDeVarredura::NaoSuportadoNesteSistema`] — nunca uma lista
//!   vazia, que pareceria "nenhum hardlink encontrado" quando a verdade é
//!   "este sistema não foi examinado". `casa_algum_padrao_de_segredo` e
//!   `casa_glob` (o casamento de padrão em si) continuam portáveis e sem
//!   `cfg`, porque não dependem de `nlink`.

use std::fmt;
use std::fs;
use std::io;
#[cfg(unix)]
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::isolamento::seatbelt::gerador::PADROES_BASE_DE_SEGREDO;
use squad_core::projeto::pasta::PosicaoNoRepositorio;

/// `git` usado só para ler, nunca para escrever (CA42, ADR 2.1). Ambiente
/// limpo e configuração de sistema desligada, para o resultado não
/// depender do que está instalado na máquina além do `git` em si.
const GIT: &str = "/usr/bin/git";

/// Falha ao resolver a pasta. Cada variante nomeia a causa (CA1).
#[derive(Debug)]
pub enum ErroDeResolucao {
    /// A pasta não existe, ou não é possível resolver o caminho real
    /// (`std::fs::canonicalize` falhou).
    NaoEncontrada { fonte: io::Error },
    /// O caminho existe, mas não é um diretório.
    NaoEDiretorio,
}

impl fmt::Display for ErroDeResolucao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NaoEncontrada { fonte } => {
                write!(f, "a pasta não existe ou não pôde ser resolvida: {fonte}")
            }
            Self::NaoEDiretorio => f.write_str("o caminho informado não é um diretório"),
        }
    }
}

impl std::error::Error for ErroDeResolucao {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NaoEncontrada { fonte } => Some(fonte),
            Self::NaoEDiretorio => None,
        }
    }
}

/// Resolve o caminho real da pasta candidata (CA37: "guardada pelo
/// caminho real resolvido, sem link simbólico"). Falha se a pasta não
/// existir ou não for um diretório.
///
/// **Portátil** (B1): só `std::fs`, sem `cfg`. No Windows,
/// `fs::canonicalize` devolve o caminho com o prefixo de namespace
/// estendido `\\?\` (verificado na documentação da stdlib; esta fatia é
/// só macOS, CA63, então o prefixo não é tratado agora — fica para quem
/// portar o adaptador de pasta para Windows).
pub fn canonizar(candidata: &Path) -> Result<PathBuf, ErroDeResolucao> {
    let canonico =
        fs::canonicalize(candidata).map_err(|fonte| ErroDeResolucao::NaoEncontrada { fonte })?;
    if !canonico.is_dir() {
        return Err(ErroDeResolucao::NaoEDiretorio);
    }
    Ok(canonico)
}

/// Monta o comando `git` de leitura com o ambiente que o TSR 7.5 e 7.7
/// exigem (BUG-03): ambiente limpo (sem `HOME`, inclusive — este módulo
/// nunca passa `HOME`, então o `git` não encontra `~/.gitconfig` por
/// busca padrão), configuração de sistema desligada
/// (`GIT_CONFIG_NOSYSTEM=1`), **configuração global apontando para um
/// arquivo vazio que o próprio app garante** (`GIT_CONFIG_GLOBAL`, em vez
/// de depender só da ausência de `HOME`) e sem pedir senha interativa
/// (`GIT_TERMINAL_PROMPT=0`). Com `GIT_CONFIG_GLOBAL` explícito, a
/// garantia deixa de ser acidental: mesmo que `HOME` acabasse presente
/// por algum outro caminho (por exemplo, descoberta via `getpwuid` sem
/// `HOME` no ambiente, que o `git` faz em alguns sistemas), uma
/// `safe.directory` ou `core.hooksPath` sintéticos num `~/.gitconfig` não
/// seriam lidos.
fn comando_git_de_leitura(args: &[&str], cwd: &Path, config_global_vazio: &Path) -> Command {
    let mut comando = Command::new(GIT);
    comando
        .args(args)
        .current_dir(cwd)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", config_global_vazio)
        .env("GIT_TERMINAL_PROMPT", "0");
    comando
}

/// Descobre a posição da pasta canônica em relação a um repositório `git`
/// (TSR 12.1, decisão 2): fora de qualquer repositório, raiz dele (ou de
/// um worktree), ou subpasta de um repositório maior.
///
/// Roda `git rev-parse --show-toplevel` com o ambiente de leitura do
/// TSR 7.5/7.7 (BUG-03; ver [`comando_git_de_leitura`]). `config_global_vazio`
/// é o caminho de um arquivo vazio que o chamador garante que existe (por
/// exemplo o `gitconfig-vazio` do layout do projeto, ver
/// `crate::projeto::layout`). Quando a pasta não está num repositório, o
/// `git` sai com código diferente de zero: tratado como
/// [`PosicaoNoRepositorio::ForaDeRepositorio`], nunca como erro (a
/// ausência de repositório é um caso válido e comum).
pub fn posicao_no_repositorio(
    pasta_canonica: &Path,
    config_global_vazio: &Path,
) -> PosicaoNoRepositorio {
    let saida = comando_git_de_leitura(
        &["rev-parse", "--show-toplevel"],
        pasta_canonica,
        config_global_vazio,
    )
    .output();
    let Ok(saida) = saida else {
        // `git` ausente ou não executável: trata como fora de repositório.
        // A sessão não abrirá por outra conferência (harness/binário) se
        // isso for um problema real do ambiente; este módulo não inventa.
        return PosicaoNoRepositorio::ForaDeRepositorio;
    };
    if !saida.status.success() {
        return PosicaoNoRepositorio::ForaDeRepositorio;
    }
    let topo = String::from_utf8_lossy(&saida.stdout).trim().to_string();
    if topo.is_empty() {
        return PosicaoNoRepositorio::ForaDeRepositorio;
    }
    let Ok(topo_canonico) = fs::canonicalize(&topo) else {
        return PosicaoNoRepositorio::ForaDeRepositorio;
    };
    if topo_canonico == pasta_canonica {
        PosicaoNoRepositorio::Raiz
    } else {
        PosicaoNoRepositorio::Subpasta
    }
}

/// Casa um nome de arquivo contra os padrões base do gerador do perfil
/// (`squad_adapters::isolamento::seatbelt::gerador::PADROES_BASE_DE_SEGREDO`)
/// mais os padrões extras do projeto, com a mesma semântica de `*`/`?` e
/// sem distinção de maiúsculas (a mesma que o gerador usa para montar o
/// regex do SBPL, risco R4).
///
/// B2: fora do Unix o único chamador em produção
/// (`varrer_recursivo`, dentro de `varrer_hardlinks_de_segredo`) é
/// `#[cfg(unix)]`, então esta função fica sem uso nesse lado — mas o
/// teste portável `casa_glob_respeita_asterisco_interrogacao_e_maiusculas`
/// (sem `cfg`, roda nos três sistemas) a exercita, então o código não é
/// morto de fato, só sem chamador em produção num alvo que não compila
/// esta fatia (CA63: só macOS). `allow` em vez de `expect`: no alvo de
/// teste a função É usada, e `expect(dead_code)` viraria
/// `unfulfilled_lint_expectations` ali.
#[cfg_attr(not(unix), allow(dead_code))]
fn casa_algum_padrao_de_segredo(nome: &str, padroes_extras: &[String]) -> bool {
    PADROES_BASE_DE_SEGREDO
        .iter()
        .copied()
        .chain(padroes_extras.iter().map(String::as_str))
        .any(|padrao| casa_glob(nome, padrao))
}

/// `*` casa qualquer sequência (inclusive vazia) sem barra; `?` casa um
/// caractere; o resto casa literalmente. Sem distinção de maiúsculas.
///
/// B2: mesmo motivo de [`casa_algum_padrao_de_segredo`] — sem chamador em
/// produção fora do Unix, mas exercitada pelo teste portável.
#[cfg_attr(not(unix), allow(dead_code))]
fn casa_glob(nome: &str, padrao: &str) -> bool {
    let nome: Vec<char> = nome.chars().map(|c| c.to_ascii_lowercase()).collect();
    let padrao: Vec<char> = padrao.chars().map(|c| c.to_ascii_lowercase()).collect();
    casa_glob_rec(&nome, &padrao)
}

/// B2: mesmo motivo de [`casa_algum_padrao_de_segredo`].
#[cfg_attr(not(unix), allow(dead_code))]
fn casa_glob_rec(nome: &[char], padrao: &[char]) -> bool {
    match padrao.first() {
        None => nome.is_empty(),
        Some('*') => {
            casa_glob_rec(nome, &padrao[1..])
                || (!nome.is_empty() && casa_glob_rec(&nome[1..], padrao))
        }
        Some('?') => !nome.is_empty() && casa_glob_rec(&nome[1..], &padrao[1..]),
        Some(c) => nome.first() == Some(c) && casa_glob_rec(&nome[1..], &padrao[1..]),
    }
}

/// Falha ao varrer a pasta por hardlink de segredo (B1, CA22/CA23). Cada
/// variante nomeia o motivo (CA1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroDeVarredura {
    /// Fora do Unix, a varredura por `nlink` não está implementada. Nunca
    /// devolve lista vazia nesse caso: lista vazia significaria "nenhum
    /// hardlink encontrado", quando a verdade é "este sistema não foi
    /// examinado" — a distinção importa porque a decisão 1 do TSR 12.1 é
    /// um aviso de segurança, e um aviso ausente por omissão silenciosa
    /// seria pior do que a ausência do recurso.
    NaoSuportadoNesteSistema,
}

impl fmt::Display for ErroDeVarredura {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NaoSuportadoNesteSistema => f.write_str(
                "a varredura de hardlink de segredo (nlink) só está implementada no Unix",
            ),
        }
    }
}

impl std::error::Error for ErroDeVarredura {}

/// Varre a pasta (recursivamente, sem seguir link simbólico) por arquivos
/// cujo nome casa um padrão de segredo e cuja contagem de hardlinks
/// (`nlink`) é maior que 1 (TSR 12.1, decisão 1): um hardlink criado fora
/// da sessão para um segredo é lido pelo isolamento por outro nome, porque
/// o Seatbelt decide por caminho. Esta função só lê metadados
/// (`lstat`/`symlink_metadata`), nunca o conteúdo do arquivo.
///
/// `padroes_extras` são os padrões que o projeto acrescenta à base do
/// gerador do perfil (nunca removem a base).
///
/// **Só Unix** (B1): `nlink` não existe fora dele. Chamar esta função em
/// outro sistema devolve [`ErroDeVarredura::NaoSuportadoNesteSistema`],
/// nunca uma lista vazia (esta fatia é só macOS, CA63, mas o crate
/// continua compilando em Windows e Linux).
#[cfg(unix)]
pub fn varrer_hardlinks_de_segredo(
    pasta_canonica: &Path,
    padroes_extras: &[String],
) -> Result<Vec<PathBuf>, ErroDeVarredura> {
    let mut achados = Vec::new();
    varrer_recursivo(pasta_canonica, padroes_extras, &mut achados);
    achados.sort();
    Ok(achados)
}

/// Ver a documentação da versão Unix: fora dele, a varredura por `nlink`
/// não está implementada, e isso é reportado como erro, não como lista
/// vazia.
#[cfg(not(unix))]
pub fn varrer_hardlinks_de_segredo(
    _pasta_canonica: &Path,
    _padroes_extras: &[String],
) -> Result<Vec<PathBuf>, ErroDeVarredura> {
    Err(ErroDeVarredura::NaoSuportadoNesteSistema)
}

#[cfg(unix)]
fn varrer_recursivo(dir: &Path, padroes_extras: &[String], achados: &mut Vec<PathBuf>) {
    let Ok(entradas) = fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let caminho = entrada.path();
        let Ok(meta) = fs::symlink_metadata(&caminho) else {
            continue;
        };
        if meta.is_symlink() {
            // Um link simbólico não é hardlink: não é esta varredura.
            continue;
        }
        let Some(nome) = caminho.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if meta.is_dir() {
            // `.git` tem o próprio layout e não é a pasta do dev; evita
            // trabalho e falso positivo em objeto do git (que legitimamente
            // usa hardlink em alguns sistemas de arquivo e não é segredo
            // de projeto).
            if nome != ".git" {
                varrer_recursivo(&caminho, padroes_extras, achados);
            }
            continue;
        }
        if casa_algum_padrao_de_segredo(nome, padroes_extras) && meta.nlink() > 1 {
            achados.push(caminho);
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::fs;

    fn pasta_temporaria(nome: &str) -> PathBuf {
        let base = std::env::temp_dir();
        let caminho = base.join(format!(
            "squad-adapters-teste-pasta-{nome}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&caminho).expect("criar pasta temporária de teste");
        caminho
    }

    /// Cria o `gitconfig-vazio` que o chamador (SD-05 em diante) garante
    /// existir antes de chamar `posicao_no_repositorio` (BUG-03). Aqui é
    /// só um arquivo vazio dentro da própria pasta temporária do teste.
    fn git_config_vazio(base: &Path) -> PathBuf {
        let caminho = base.join("gitconfig-vazio-do-teste");
        fs::write(&caminho, "").expect("criar o gitconfig vazio de teste");
        caminho
    }

    // Link simbólico é um conceito de Unix (Windows usa junction point ou
    // exige privilégio para symlink); o teste em si não é da parte
    // gateada por `cfg(unix)` desta correção (B1 cuida só do `nlink`),
    // mas a chamada a `std::os::unix::fs::symlink` só compila em Unix.
    #[cfg(unix)]
    #[test]
    fn canonizar_resolve_link_simbolico() {
        let base = pasta_temporaria("canoniza");
        let real = base.join("real");
        fs::create_dir_all(&real).expect("criar pasta real");
        let link = base.join("link");
        std::os::unix::fs::symlink(&real, &link).expect("criar link");

        let resolvido = canonizar(&link).expect("canonizar o link");
        let esperado = fs::canonicalize(&real).expect("canonicalizar a pasta real de controle");
        assert_eq!(resolvido, esperado);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn canonizar_pasta_ausente_e_erro() {
        let base = pasta_temporaria("ausente");
        let ausente = base.join("nao-existe");
        assert!(matches!(
            canonizar(&ausente),
            Err(ErroDeResolucao::NaoEncontrada { .. })
        ));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn canonizar_arquivo_nao_e_diretorio() {
        let base = pasta_temporaria("arquivo");
        let arquivo = base.join("x.txt");
        fs::write(&arquivo, "x").expect("escrever arquivo");
        assert!(matches!(
            canonizar(&arquivo),
            Err(ErroDeResolucao::NaoEDiretorio)
        ));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn pasta_fora_de_qualquer_repositorio() {
        let base = pasta_temporaria("fora-git");
        let config_vazio = git_config_vazio(&base);
        assert_eq!(
            posicao_no_repositorio(&base, &config_vazio),
            PosicaoNoRepositorio::ForaDeRepositorio
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn pasta_raiz_de_repositorio_git() {
        let base = pasta_temporaria("raiz-git");
        let config_vazio = git_config_vazio(&base);
        git(&base, &config_vazio, &["init", "-q", "-b", "principal"]);
        let canonico = canonizar(&base).expect("canonizar");
        assert_eq!(
            posicao_no_repositorio(&canonico, &config_vazio),
            PosicaoNoRepositorio::Raiz
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn pasta_subpasta_de_repositorio_git() {
        let base = pasta_temporaria("subpasta-git");
        let config_vazio = git_config_vazio(&base);
        git(&base, &config_vazio, &["init", "-q", "-b", "principal"]);
        let sub = base.join("sub/dentro");
        fs::create_dir_all(&sub).expect("criar subpasta");
        let canonico = canonizar(&sub).expect("canonizar");
        assert_eq!(
            posicao_no_repositorio(&canonico, &config_vazio),
            PosicaoNoRepositorio::Subpasta
        );
        let _ = fs::remove_dir_all(&base);
    }

    // BUG-02: pasta que é a RAIZ de um worktree (`.git` é arquivo apontando
    // para o repositório principal) é aceita como `Raiz`; uma subpasta do
    // worktree continua recusada como `Subpasta`.
    #[test]
    fn pasta_raiz_de_worktree_e_aceita_e_subpasta_dele_e_recusada() {
        let base = pasta_temporaria("worktree");
        let config_vazio = git_config_vazio(&base);
        let principal = base.join("principal");
        git(
            &principal,
            &config_vazio,
            &["init", "-q", "-b", "principal"],
        );
        // Precisa de um commit para `git worktree add` aceitar a branch.
        fs::write(principal.join("a.txt"), "a\n").expect("escrever a.txt");
        git(&principal, &config_vazio, &["add", "a.txt"]);
        git(
            &principal,
            &config_vazio,
            &[
                "-c",
                "user.name=Teste",
                "-c",
                "user.email=teste@exemplo.invalido",
                "commit",
                "-q",
                "-m",
                "inicial",
            ],
        );

        let worktree = base.join("worktree-um");
        git(
            &principal,
            &config_vazio,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "branch-do-worktree",
                worktree.to_str().expect("caminho UTF-8"),
            ],
        );
        // `.git` do worktree é um ARQUIVO (gitdir: <...>), não uma pasta.
        let git_do_worktree = worktree.join(".git");
        assert!(
            fs::symlink_metadata(&git_do_worktree)
                .expect("metadados do .git do worktree")
                .is_file(),
            "o .git do worktree devia ser um arquivo, não uma pasta"
        );

        let canonico_worktree = canonizar(&worktree).expect("canonizar o worktree");
        assert_eq!(
            posicao_no_repositorio(&canonico_worktree, &config_vazio),
            PosicaoNoRepositorio::Raiz,
            "a raiz do worktree devia ser aceita como Raiz"
        );

        let sub_do_worktree = worktree.join("sub");
        fs::create_dir_all(&sub_do_worktree).expect("criar subpasta do worktree");
        let canonico_sub = canonizar(&sub_do_worktree).expect("canonizar a subpasta");
        assert_eq!(
            posicao_no_repositorio(&canonico_sub, &config_vazio),
            PosicaoNoRepositorio::Subpasta,
            "uma subpasta do worktree devia ser recusada como Subpasta"
        );

        let _ = fs::remove_dir_all(&base);
    }

    // A1 (correção do QA, rodada 2): o teste anterior usava
    // `core.bare = true` na configuração global sintética, achando que
    // isso faria `git rev-parse --show-toplevel` falhar se a global fosse
    // lida. Medido e CONFIRMADO FALSO: `bare = true` por `GIT_CONFIG_GLOBAL`
    // (ou mesmo por `~/.gitconfig` descoberto por `HOME`) não altera o
    // resultado de `rev-parse --show-toplevel` dentro de uma árvore de
    // trabalho existente — o git usa o `.git` do próprio repositório para
    // decidir isso, não a configuração global. O teste antigo passava
    // igual com ou sem `GIT_CONFIG_GLOBAL`, ou seja, não provava nada.
    //
    // Sinal que de fato distingue (medido): `git config --get user.name`.
    // Com uma sentinela em `[user] name = ...` na global sintética, SEM
    // `GIT_CONFIG_GLOBAL` o comando devolve a sentinela (código 0, stdout
    // com o valor); COM `GIT_CONFIG_GLOBAL` apontando para o arquivo
    // vazio, o git não acha a chave (código 1, stdout vazio). Isso dá um
    // teste que falha de verdade se a proteção for removida — ver a
    // seção "prova" no checkpoint do ciclo desta correção, que mostra o
    // teste falhando com `comando_git_de_leitura` temporariamente editado
    // para não definir `GIT_CONFIG_GLOBAL`.
    #[test]
    fn configuracao_global_sintetica_nao_e_lida() {
        let base = pasta_temporaria("sem-global");
        let config_vazio = git_config_vazio(&base);
        git(&base, &config_vazio, &["init", "-q", "-b", "principal"]);

        const SENTINELA: &str = "sentinela-configuracao-global-nao-deve-aparecer";
        let home_sintetico = base.join("home-sintetico");
        fs::create_dir_all(&home_sintetico).expect("criar HOME sintético");
        fs::write(
            home_sintetico.join(".gitconfig"),
            format!("[user]\n\tname = {SENTINELA}\n"),
        )
        .expect("escrever .gitconfig sintético");

        // `comando_git_de_leitura` nunca define HOME; aqui simulamos o
        // caso em que o ambiente de quem chama ainda tivesse HOME
        // definido por engano, provando que o GIT_CONFIG_GLOBAL vazio
        // vence mesmo assim.
        let mut comando =
            comando_git_de_leitura(&["config", "--get", "user.name"], &base, &config_vazio);
        comando.env("HOME", &home_sintetico);
        let saida = comando.output().expect("rodar o git");

        // Sem a chave `user.name` em nenhuma configuração lida, `git
        // config --get` sai com código 1 e stdout vazio — é exatamente
        // esse o resultado esperado quando a global sintética é ignorada.
        assert!(
            !saida.status.success(),
            "a sentinela da configuração global sintética apareceu: {}",
            String::from_utf8_lossy(&saida.stdout)
        );
        let stdout = String::from_utf8_lossy(&saida.stdout);
        assert!(
            !stdout.contains(SENTINELA),
            "a sentinela da configuração global sintética não devia aparecer: {stdout}"
        );

        let _ = fs::remove_dir_all(&base);
    }

    // BUG-04: o assert fixa o comportamento real e documenta por quê.
    //
    // `varrer_hardlinks_de_segredo` casa o PADRÃO contra o nome de cada
    // arquivo encontrado e checa `nlink > 1` NESSE arquivo — ela não
    // percorre os demais nomes que apontam para o mesmo inode (isso
    // exigiria indexar por número de inode, o que a função não faz). O
    // sinal que ela dá é "este arquivo, que casa um padrão de segredo,
    // tem outro link em algum lugar" (TSR 12.1, decisão 1: aviso, não
    // localização do outro nome). Por isso, com um hardlink
    // `.env` -> `copia-com-outro-nome.txt`:
    // - `env_original` (`.env`) ESTÁ em `achados`: o nome casa `.env*` e
    //   `nlink()` é 2 (as duas entradas do diretório apontam para o
    //   mesmo inode).
    // - `env_hardlink` (`copia-com-outro-nome.txt`) NÃO está em
    //   `achados`: o nome dela não casa nenhum padrão de segredo, então a
    //   varredura nunca a avalia por `nlink`, mesmo sendo o mesmo inode.
    #[cfg(unix)]
    #[test]
    fn hardlink_de_segredo_e_detectado_pelo_nome_que_casa_o_padrao() {
        let base = pasta_temporaria("hardlink");
        let env_original = base.join(".env");
        fs::write(&env_original, "SEGREDO=1\n").expect("escrever .env");
        let env_hardlink = base.join("copia-com-outro-nome.txt");
        fs::hard_link(&env_original, &env_hardlink).expect("criar hardlink");

        // Um .env sem hardlink (nlink == 1) não é achado.
        let env_normal = base.join("subpasta");
        fs::create_dir_all(&env_normal).expect("criar subpasta");
        fs::write(env_normal.join(".env.local"), "X=1\n").expect("env normal");

        // Um link simbólico não conta como hardlink.
        let env_simbolico = base.join(".env.link");
        std::os::unix::fs::symlink(&env_original, &env_simbolico).expect("link simbólico");

        let achados = varrer_hardlinks_de_segredo(&base, &[]).expect("varredura em Unix");
        assert_eq!(
            achados,
            vec![env_original.clone()],
            "só o arquivo cujo NOME casa um padrão de segredo e tem nlink > 1 \
             devia aparecer; o outro nome do mesmo inode, o .env sem \
             hardlink e o link simbólico não"
        );
        assert!(
            !achados.contains(&env_hardlink),
            "o outro nome do mesmo inode não casa padrão de segredo, \
             então não é avaliado por nlink: {achados:?}"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn padrao_extra_do_projeto_tambem_e_varrido() {
        let base = pasta_temporaria("hardlink-extra");
        let original = base.join("segredo-customizado.json");
        fs::write(&original, "{}").expect("escrever");
        let outro_nome = base.join("outro-nome.json");
        fs::hard_link(&original, &outro_nome).expect("criar hardlink");

        let padroes_extras = vec!["segredo-customizado.json".to_string()];
        let achados =
            varrer_hardlinks_de_segredo(&base, &padroes_extras).expect("varredura em Unix");
        // Só `original` casa o padrão extra; `outro_nome` tem outro nome
        // e não é avaliado por nlink (mesmo raciocínio do teste acima).
        assert_eq!(
            achados,
            vec![original.clone()],
            "só o arquivo cujo nome casa o padrão extra devia aparecer"
        );
        assert!(!achados.contains(&outro_nome), "{achados:?}");

        // Sem o padrão extra, o arquivo não casa nenhum padrão base.
        let sem_extra = varrer_hardlinks_de_segredo(&base, &[]).expect("varredura em Unix");
        assert!(sem_extra.is_empty(), "{sem_extra:?}");

        let _ = fs::remove_dir_all(&base);
    }

    // B1: fora do Unix, a varredura nunca devolve lista vazia por padrão —
    // ela devolve erro tipado, para não parecer "nenhum hardlink
    // encontrado" quando a verdade é "este sistema não foi examinado".
    #[cfg(not(unix))]
    #[test]
    fn fora_do_unix_a_varredura_devolve_erro_tipado_nunca_lista_vazia() {
        let base = pasta_temporaria("nao-unix");
        assert_eq!(
            varrer_hardlinks_de_segredo(&base, &[]),
            Err(ErroDeVarredura::NaoSuportadoNesteSistema)
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn casa_glob_respeita_asterisco_interrogacao_e_maiusculas() {
        assert!(casa_algum_padrao_de_segredo(".env", &[]));
        assert!(casa_algum_padrao_de_segredo(".ENV", &[]));
        assert!(casa_algum_padrao_de_segredo(".env.local", &[]));
        assert!(casa_algum_padrao_de_segredo("ID_RSA", &[]));
        assert!(casa_algum_padrao_de_segredo("id_rsa.pub", &[]));
        assert!(!casa_algum_padrao_de_segredo("leia-me.txt", &[]));
        assert!(casa_algum_padrao_de_segredo(
            "credencial_1.txt",
            &["credencial_?.txt".to_string()]
        ));
        assert!(!casa_algum_padrao_de_segredo(
            "credencial_ab.txt",
            &["credencial_?.txt".to_string()]
        ));
    }

    // N6: o conjunto de caracteres não suportados é definido duas vezes de
    // forma independente — `squad_core::projeto::pasta::caractere_nao_suportado`
    // (privada) e `crate::isolamento::seatbelt::gerador::caractere_proibido`
    // (privada, SD-03) — e o CA37 só é consistente se as duas cópias
    // concordarem. Este teste não altera o gerador (proibido nesta
    // rodada): exercita as duas só pela API pública, sobre o mesmo
    // conjunto de caracteres, e exige o mesmo veredito.
    #[test]
    fn conjunto_de_caractere_nao_suportado_do_nucleo_concorda_com_o_do_gerador_sbpl() {
        use crate::isolamento::seatbelt::gerador::{
            EntradaDoPerfil, ErroDoPerfil, HomeDoPerfil, RedeDoPerfil, gerar,
        };
        use squad_core::projeto::pasta::{ContextoDaPasta, ErroDePasta};

        // Contexto/entrada mínimos que não disparam nenhum outro motivo de
        // recusa (raiz, pasta pessoal, sobreposição, subpasta de
        // repositório, ou outro erro do gerador) — só o caractere embutido
        // no nome do segmento pode fazer alguma das duas falhar.
        let ctx_base = |pasta: PathBuf| ContextoDaPasta {
            pasta,
            home_do_usuario: PathBuf::from("/casa/outra-pessoa"),
            dados_do_app: PathBuf::from("/dados"),
            pastas_sensiveis: Vec::new(),
            outros_projetos: Vec::new(),
            posicao_no_repositorio:
                squad_core::projeto::pasta::PosicaoNoRepositorio::ForaDeRepositorio,
        };
        let entrada_base = |pasta: PathBuf| EntradaDoPerfil {
            pasta,
            config_do_projeto: PathBuf::from("/dados/projetos/a/config"),
            tmpdir: PathBuf::from("/dados/projetos/a/tmp"),
            git_config_vazio: PathBuf::from("/dados/projetos/a/git-vazio"),
            arquivos_de_preparacao: Vec::new(),
            quarentena: None,
            git: None,
            binarios_e_runtime: Vec::new(),
            leitura_de_sistema: Vec::new(),
            mach_lookup: Vec::new(),
            pseudoterminal: false,
            rede: RedeDoPerfil::SoProxy { porta: 18443 },
            home: HomeDoPerfil {
                caminho: PathBuf::from("/pessoa"),
                e_o_real: false,
            },
            pastas_sensiveis_do_home: Vec::new(),
            dados_do_app: PathBuf::from("/dados"),
            padroes_extras_de_segredo: Vec::new(),
            marcador_de_medicao: None,
        };

        // Todo o intervalo ASCII (0x00..=0x7F), menos `/` (separador de
        // caminho: embuti-lo criaria outro segmento, não o cenário "um
        // caractere dentro de um segmento" que este teste quer comparar).
        for ponto in 0u32..=0x7F {
            if ponto == u32::from('/') {
                continue;
            }
            let c = char::from_u32(ponto).expect("todo ponto ASCII é um char válido");
            let caminho = format!("/trabalho/pro{c}jeto");

            let recusado_pelo_nucleo = matches!(
                squad_core::projeto::pasta::validar(&ctx_base(PathBuf::from(&caminho))),
                Err(ErroDePasta::CaractereNaoSuportado { caractere }) if caractere == c
            );
            let recusado_pelo_gerador = matches!(
                gerar(&entrada_base(PathBuf::from(&caminho))),
                Err(ErroDoPerfil::CaminhoComCaractereNaoSuportado { caractere, .. }) if caractere == c
            );
            assert_eq!(
                recusado_pelo_nucleo, recusado_pelo_gerador,
                "núcleo e gerador SBPL divergem sobre o caractere U+{ponto:04X} \
                 ({c:?}): núcleo recusou = {recusado_pelo_nucleo}, \
                 gerador recusou = {recusado_pelo_gerador}"
            );
        }
    }

    /// Roda um `git` de ESCRITA (init, add, commit, worktree) para montar
    /// o cenário do teste. Usa o mesmo ambiente de leitura
    /// (`GIT_CONFIG_GLOBAL` no arquivo vazio, sem `HOME`): escrever
    /// também não deve depender de configuração pessoal de quem roda o
    /// teste.
    fn git(pasta: &Path, config_global_vazio: &Path, args: &[&str]) {
        fs::create_dir_all(pasta).expect("criar pasta para o git");
        let saida = comando_git_de_leitura(args, pasta, config_global_vazio)
            .output()
            .expect("rodar o git");
        assert!(
            saida.status.success(),
            "git {args:?} falhou: {}",
            String::from_utf8_lossy(&saida.stderr)
        );
    }
}
