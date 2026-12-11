//! Canonização da pasta, posição em relação a um repositório `git` e
//! varredura de hardlink de segredo (SD-02, TSR seções 6.2, 7.4 e 12.1).
//!
//! As regras de **recusa** da pasta moram em
//! [`squad_core::projeto::pasta`], que é puro (sem I/O). Este módulo faz o
//! I/O que alimenta aquele módulo: resolve o caminho real (segue link
//! simbólico, CA37), chama `git rev-parse --show-toplevel` para descobrir a
//! posição no repositório (TSR 12.1, decisão 2) e varre a pasta por
//! arquivos de segredo com `nlink > 1` (TSR 12.1, decisão 1).

use std::fmt;
use std::fs;
use std::io;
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
pub fn canonizar(candidata: &Path) -> Result<PathBuf, ErroDeResolucao> {
    let canonico =
        fs::canonicalize(candidata).map_err(|fonte| ErroDeResolucao::NaoEncontrada { fonte })?;
    if !canonico.is_dir() {
        return Err(ErroDeResolucao::NaoEDiretorio);
    }
    Ok(canonico)
}

/// Descobre a posição da pasta canônica em relação a um repositório `git`
/// (TSR 12.1, decisão 2): fora de qualquer repositório, raiz dele (ou de
/// um worktree), ou subpasta de um repositório maior.
///
/// Roda `git rev-parse --show-toplevel` com ambiente limpo (leitura
/// apenas, CA42). Quando a pasta não está num repositório, o `git` sai com
/// código diferente de zero: tratado como [`PosicaoNoRepositorio::ForaDeRepositorio`],
/// nunca como erro (a ausência de repositório é um caso válido e comum).
pub fn posicao_no_repositorio(pasta_canonica: &Path) -> PosicaoNoRepositorio {
    let saida = Command::new(GIT)
        .args(["rev-parse", "--show-toplevel"])
        .current_dir(pasta_canonica)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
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
fn casa_algum_padrao_de_segredo(nome: &str, padroes_extras: &[String]) -> bool {
    PADROES_BASE_DE_SEGREDO
        .iter()
        .copied()
        .chain(padroes_extras.iter().map(String::as_str))
        .any(|padrao| casa_glob(nome, padrao))
}

/// `*` casa qualquer sequência (inclusive vazia) sem barra; `?` casa um
/// caractere; o resto casa literalmente. Sem distinção de maiúsculas.
fn casa_glob(nome: &str, padrao: &str) -> bool {
    let nome: Vec<char> = nome.chars().map(|c| c.to_ascii_lowercase()).collect();
    let padrao: Vec<char> = padrao.chars().map(|c| c.to_ascii_lowercase()).collect();
    casa_glob_rec(&nome, &padrao)
}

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

/// Varre a pasta (recursivamente, sem seguir link simbólico) por arquivos
/// cujo nome casa um padrão de segredo e cuja contagem de hardlinks
/// (`nlink`) é maior que 1 (TSR 12.1, decisão 1): um hardlink criado fora
/// da sessão para um segredo é lido pelo isolamento por outro nome, porque
/// o Seatbelt decide por caminho. Esta função só lê metadados
/// (`lstat`/`symlink_metadata`), nunca o conteúdo do arquivo.
///
/// `padroes_extras` são os padrões que o projeto acrescenta à base do
/// gerador do perfil (nunca removem a base).
pub fn varrer_hardlinks_de_segredo(
    pasta_canonica: &Path,
    padroes_extras: &[String],
) -> Vec<PathBuf> {
    let mut achados = Vec::new();
    varrer_recursivo(pasta_canonica, padroes_extras, &mut achados);
    achados.sort();
    achados
}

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
        assert_eq!(
            posicao_no_repositorio(&base),
            PosicaoNoRepositorio::ForaDeRepositorio
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn pasta_raiz_de_repositorio_git() {
        let base = pasta_temporaria("raiz-git");
        git(&base, &["init", "-q", "-b", "principal"]);
        let canonico = canonizar(&base).expect("canonizar");
        assert_eq!(
            posicao_no_repositorio(&canonico),
            PosicaoNoRepositorio::Raiz
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn pasta_subpasta_de_repositorio_git() {
        let base = pasta_temporaria("subpasta-git");
        git(&base, &["init", "-q", "-b", "principal"]);
        let sub = base.join("sub/dentro");
        fs::create_dir_all(&sub).expect("criar subpasta");
        let canonico = canonizar(&sub).expect("canonizar");
        assert_eq!(
            posicao_no_repositorio(&canonico),
            PosicaoNoRepositorio::Subpasta
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn hardlink_de_segredo_e_detectado_mas_simbolico_e_arquivo_normal_nao() {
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

        let achados = varrer_hardlinks_de_segredo(&base, &[]);
        assert!(
            achados.contains(&env_original) || achados.contains(&env_hardlink),
            "{achados:?}"
        );
        assert!(
            !achados.iter().any(|a| a == &env_normal.join(".env.local")),
            "{achados:?}"
        );
        assert!(!achados.iter().any(|a| a == &env_simbolico), "{achados:?}");

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn padrao_extra_do_projeto_tambem_e_varrido() {
        let base = pasta_temporaria("hardlink-extra");
        let original = base.join("segredo-customizado.json");
        fs::write(&original, "{}").expect("escrever");
        let outro_nome = base.join("outro-nome.json");
        fs::hard_link(&original, &outro_nome).expect("criar hardlink");

        let padroes_extras = vec!["segredo-customizado.json".to_string()];
        let achados = varrer_hardlinks_de_segredo(&base, &padroes_extras);
        assert!(
            achados.contains(&original) || achados.contains(&outro_nome),
            "{achados:?}"
        );

        // Sem o padrão extra, o arquivo não casa nenhum padrão base.
        let sem_extra = varrer_hardlinks_de_segredo(&base, &[]);
        assert!(sem_extra.is_empty(), "{sem_extra:?}");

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

    fn git(pasta: &Path, args: &[&str]) {
        fs::create_dir_all(pasta).expect("criar pasta para o git");
        let saida = Command::new(GIT)
            .args(args)
            .current_dir(pasta)
            .env_clear()
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("rodar o git");
        assert!(
            saida.status.success(),
            "git {args:?} falhou: {}",
            String::from_utf8_lossy(&saida.stderr)
        );
    }
}
