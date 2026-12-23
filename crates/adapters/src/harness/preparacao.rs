//! Preparação obrigatória (CA58, TSR 7.2 item 10).
//!
//! O app **escreve** os arquivos fixos do perfil no diretório de
//! configuração do projeto e **confere** existência e hash antes de cada
//! sessão. O perfil do Seatbelt já nega escrita nesses arquivos ao
//! harness (gerador, camada 6), então o que resta aqui é a parte do app:
//! falta ou conteúdo alterado fecha a abertura com a razão.
//!
//! Composável: [`escrever`] e [`conferir`] são funções puras de
//! diretório — a fábrica de sessão (tarefa futura) chama as duas na
//! ordem certa. Não abre processo, não monta sessão. **Órfãs até a
//! fábrica existir (SD-10+):** nenhum caminho de produto as chama
//! ainda; será declarado no corpo da PR.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::perfil::ArquivoDePreparacao;

/// Razão de uma preparação que barra a sessão.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDePreparacao {
    /// O arquivo não existe no diretório de configuração.
    Faltando { relativo: String },
    /// O conteúdo mudou (hash diferente do esperado) — o harness ou
    /// outra coisa escreveu nele; a sessão não abre sobre dado alterado.
    Alterado { relativo: String },
    /// O conteúdo declarado no perfil não bate com o `sha256` declarado —
    /// defeito do dado, falha fechada já na conferência.
    PerfilInconsistente { relativo: String },
    /// Falha de I/O real.
    Io { relativo: String, causa: String },
}

impl std::fmt::Display for ErroDePreparacao {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Faltando { relativo } => write!(
                f,
                "o arquivo de preparação `{relativo}` não existe no projeto"
            ),
            Self::Alterado { relativo } => {
                write!(f, "o arquivo de preparação `{relativo}` foi alterado")
            }
            Self::PerfilInconsistente { relativo } => write!(
                f,
                "o hash declarado para `{relativo}` não confere com o conteúdo do perfil"
            ),
            Self::Io { relativo, causa } => {
                write!(f, "falha de I/O em `{relativo}`: {causa}")
            }
        }
    }
}

impl std::error::Error for ErroDePreparacao {}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

fn caminho(diretorio: &Path, relativo: &str) -> PathBuf {
    diretorio.join(relativo)
}

/// `escrever(arquivos, diretorio_de_configuracao)`: grava o conteúdo
/// fixo de cada arquivo (criando os pais). Idempotente — gravar de novo
/// o mesmo conteúdo é o estado correto.
pub fn escrever(
    arquivos: &[ArquivoDePreparacao],
    diretorio_de_configuracao: &Path,
) -> Result<(), ErroDePreparacao> {
    for arquivo in arquivos {
        // O hash declarado tem de bater com o conteúdo declarado —
        // perfil mal-digitado não escreve nada.
        if sha256_hex(arquivo.conteudo.as_bytes()) != arquivo.sha256 {
            return Err(ErroDePreparacao::PerfilInconsistente {
                relativo: arquivo.relativo.clone(),
            });
        }
        let destino = caminho(diretorio_de_configuracao, &arquivo.relativo);
        if let Some(pai) = destino.parent() {
            std::fs::create_dir_all(pai).map_err(|e| ErroDePreparacao::Io {
                relativo: arquivo.relativo.clone(),
                causa: e.to_string(),
            })?;
        }
        std::fs::write(&destino, &arquivo.conteudo).map_err(|e| ErroDePreparacao::Io {
            relativo: arquivo.relativo.clone(),
            causa: e.to_string(),
        })?;
    }
    Ok(())
}

/// `conferir(arquivos, diretorio_de_configuracao)`: cada arquivo existe e
/// o hash do conteúdo em disco bate com o esperado. Roda **antes de
/// cada sessão** (CA58).
pub fn conferir(
    arquivos: &[ArquivoDePreparacao],
    diretorio_de_configuracao: &Path,
) -> Result<(), ErroDePreparacao> {
    for arquivo in arquivos {
        let alvo = caminho(diretorio_de_configuracao, &arquivo.relativo);
        let bytes = std::fs::read(&alvo).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ErroDePreparacao::Faltando {
                    relativo: arquivo.relativo.clone(),
                }
            } else {
                ErroDePreparacao::Io {
                    relativo: arquivo.relativo.clone(),
                    causa: e.to_string(),
                }
            }
        })?;
        if sha256_hex(&bytes) != arquivo.sha256 {
            return Err(ErroDePreparacao::Alterado {
                relativo: arquivo.relativo.clone(),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    fn arquivo(relativo: &str, conteudo: &str) -> ArquivoDePreparacao {
        ArquivoDePreparacao {
            relativo: relativo.to_string(),
            conteudo: conteudo.to_string(),
            sha256: sha256_hex(conteudo.as_bytes()),
        }
    }

    #[test]
    fn escreve_confere_e_pega_alteracao_e_falta() {
        let dir = std::env::temp_dir().join(format!("sd07-prep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let arq = arquivo("sub/opencode.json", "{\"a\":1}");
        escrever(std::slice::from_ref(&arq), &dir).expect("escreve");
        conferir(std::slice::from_ref(&arq), &dir).expect("confere");
        // Alterado: qualquer byte fora do declarado barra.
        std::fs::write(dir.join("sub/opencode.json"), "{\"a\":2}").expect("altera");
        assert_eq!(
            conferir(std::slice::from_ref(&arq), &dir),
            Err(ErroDePreparacao::Alterado {
                relativo: "sub/opencode.json".to_string()
            })
        );
        // Faltando.
        std::fs::remove_file(dir.join("sub/opencode.json")).expect("apaga");
        assert_eq!(
            conferir(&[arq], &dir),
            Err(ErroDePreparacao::Faltando {
                relativo: "sub/opencode.json".to_string()
            })
        );
        // Hash declarado que não bate com o conteúdo: PerfilInconsistente.
        let mut ruim = arquivo("x", "y");
        ruim.sha256 = "0".repeat(64);
        assert_eq!(
            escrever(&[ruim], &dir),
            Err(ErroDePreparacao::PerfilInconsistente {
                relativo: "x".to_string()
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
