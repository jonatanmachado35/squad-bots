//! Localização do binário do harness ("Mais" do item 16, TSR 7.5).
//!
//! A busca é pura de efeito colateral: percorre os
//! [`CandidatoDeBinario`] do perfil na ordem declarada e devolve o
//! primeiro que existe e é executável. Nenhum candidato encontrado é
//! falha clara — a montagem devolve `ErroDeSessao` antes de qualquer
//! processo (a sequência do TSR 7.5: localizar → conferir versão →
//! preparar → abrir).

use std::path::{Path, PathBuf};

use super::perfil::{CandidatoDeBinario, ComandoDoPerfil, ProgramaDoComando};

/// Por que a localização falhou — vira texto no `ErroDeSessao`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDeLocalizacao {
    /// Nenhum candidato do perfil existe (ou não é arquivo executável).
    NenhumCandidato { tentados: Vec<String> },
    /// `NoHomeDoDev` sem `HOME` informado (a composição não passou).
    SemHomeDoDev { relativo: String },
}

impl std::fmt::Display for ErroDeLocalizacao {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NenhumCandidato { tentados } => write!(
                f,
                "nenhuma localização candidata do perfil existe: {}",
                tentados.join(", ")
            ),
            Self::SemHomeDoDev { relativo } => write!(
                f,
                "o candidato `{relativo}` é relativo ao HOME do dev, que não foi informado"
            ),
        }
    }
}

impl std::error::Error for ErroDeLocalizacao {}

/// Resolve um [`CandidatoDeBinario`] a um caminho concreto, sem conferir
/// existência.
fn caminho_do_candidato(
    candidato: &CandidatoDeBinario,
    dados_do_app: &Path,
    home_do_dev: Option<&Path>,
) -> Result<PathBuf, ErroDeLocalizacao> {
    match candidato {
        CandidatoDeBinario::NosDadosDoApp(r) => Ok(dados_do_app.join(r)),
        CandidatoDeBinario::Absoluto(a) => Ok(PathBuf::from(a)),
        CandidatoDeBinario::NoHomeDoDev(r) => match home_do_dev {
            Some(home) => Ok(home.join(r)),
            None => Err(ErroDeLocalizacao::SemHomeDoDev {
                relativo: r.clone(),
            }),
        },
    }
}

/// Existe como arquivo **executável** — não basta existir (observação
/// do QA, rodada 1): em unix, algum bit de execução; fora de unix,
/// `is_file` é o que a plataforma oferece.
fn e_executavel(caminho: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        caminho
            .metadata()
            .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        caminho.is_file()
    }
}

/// `localizar_binario(candidatos, dados_do_app, home_do_dev)`: o primeiro
/// candidato que existe como arquivo executável. Retorna `(caminho,
/// candidato)` — a versão e os relatórios citam o candidato que venceu.
///
/// **Órfã até a fábrica de sessão (SD-10+):** nenhum caminho de produto
/// a chama ainda; só o medidor e os testes a usam.
pub fn localizar_binario(
    candidatos: &[CandidatoDeBinario],
    dados_do_app: &Path,
    home_do_dev: Option<&Path>,
) -> Result<(PathBuf, CandidatoDeBinario), ErroDeLocalizacao> {
    let mut tentados = Vec::new();
    for candidato in candidatos {
        match caminho_do_candidato(candidato, dados_do_app, home_do_dev) {
            Ok(caminho) => {
                if e_executavel(&caminho) {
                    return Ok((caminho, candidato.clone()));
                }
                tentados.push(caminho.display().to_string());
            }
            Err(e) => tentados.push(e.to_string()),
        }
    }
    Err(ErroDeLocalizacao::NenhumCandidato { tentados })
}

/// O programa concreto de um [`ComandoDoPerfil`]: o binário do perfil ou
/// um candidato próprio (o `auth login` do Claude é outro executável).
pub fn programa_do_comando(
    comando: &ComandoDoPerfil,
    binario_do_perfil: &Path,
    dados_do_app: &Path,
    home_do_dev: Option<&Path>,
) -> Result<PathBuf, ErroDeLocalizacao> {
    match &comando.programa {
        ProgramaDoComando::BinarioDoPerfil => Ok(binario_do_perfil.to_path_buf()),
        ProgramaDoComando::Outro(c) => caminho_do_candidato(c, dados_do_app, home_do_dev),
    }
}

/// `localizar_no_path(nome)`: o executável `nome` no `PATH` do processo
/// (para os `programas_do_path` do perfil — o `node` do adaptador do
/// Claude Code). Devolve o caminho do programa, não o diretório.
pub fn localizar_no_path(nome: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(nome))
        .find(|c| e_executavel(c))
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn localiza_na_ordem_e_relativa_aos_dados() {
        let dir = std::env::temp_dir().join(format!("sd07-loc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("temp");
        let bin = dir.join("h/b");
        std::fs::create_dir_all(bin.parent().expect("pai")).expect("dir");
        std::fs::write(&bin, "#!/bin/sh\n").expect("arquivo");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755))
                .expect("executável");
        }
        let candidatos = vec![
            CandidatoDeBinario::Absoluto("/nao/existe/x".to_string()),
            CandidatoDeBinario::NosDadosDoApp("h/b".to_string()),
        ];
        let (achado, _) =
            localizar_binario(&candidatos, &dir, None).expect("segundo candidato existe");
        assert_eq!(achado, bin);
        // Nenhum existe → erro lista o que tentou.
        let nada = vec![
            CandidatoDeBinario::Absoluto("/nada/a".to_string()),
            CandidatoDeBinario::NoHomeDoDev("x".to_string()),
        ];
        let erro = localizar_binario(&nada, &dir, None).expect_err("nada existe");
        match erro {
            ErroDeLocalizacao::NenhumCandidato { tentados } => {
                assert!(tentados.iter().any(|t| t.contains("/nada/a")));
                assert!(tentados.iter().any(|t| t.contains("HOME")));
            }
            _ => panic!("erro inesperado"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Observação do QA (rodada 1): arquivo sem bit de execução não é
    /// "executável localizado" — não pode virar binário do harness.
    #[test]
    #[cfg(unix)]
    fn arquivo_sem_execucao_nao_localiza() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("sd07-locnx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let bin = dir.join("nao-exec");
        std::fs::write(&bin, "#!/bin/sh\n").expect("arquivo");
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o644))
            .expect("sem execução");
        let r = localizar_binario(
            &[CandidatoDeBinario::Absoluto(bin.display().to_string())],
            &dir,
            None,
        );
        assert!(matches!(r, Err(ErroDeLocalizacao::NenhumCandidato { .. })));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn programa_do_comando_respeita_outro() {
        let comando = ComandoDoPerfil {
            programa: ProgramaDoComando::Outro(CandidatoDeBinario::Absoluto("/bin/ls".to_string())),
            argumentos: vec![],
        };
        let p = programa_do_comando(&comando, Path::new("/bin/sh"), Path::new("/dados"), None)
            .expect("outro");
        assert_eq!(p, PathBuf::from("/bin/ls"));
    }
}
