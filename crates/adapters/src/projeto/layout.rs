//! Layout de diretórios por projeto e por harness (TSR seção 7.9, CA40).
//!
//! `<dados>/projetos/<id>/harness/<id-do-perfil>/{home,tmp}`, mais
//! `gitconfig-vazio`, arquivos de preparação e `quarentena.git`, todos
//! dentro de `<dados>/projetos/<id>/`. Um diretório de configuração por
//! projeto e por harness (CA40), nunca compartilhado entre projetos nem
//! entre harnesses do mesmo projeto.
//!
//! Este módulo só monta caminhos (puro, sem I/O): quem cria os diretórios
//! de verdade é quem chama (a fábrica da sessão, SD-05 em diante), porque
//! criar o diretório é um efeito colateral que precisa acontecer no
//! momento certo da abertura da sessão, não na hora de calcular o caminho.
//!
//! BUG-05: `IdDeProjeto` e `IdDeHarness` não validam o conteúdo no
//! construtor (a SD-01, já mergeada, usa `::novo` livremente para ids
//! sintéticos de teste). Como [`layout`] concatena os dois diretamente no
//! caminho, um id com `..`, `/`, `\` ou vazio escaparia de `<dados>`. Por
//! isso [`layout`] valida os dois ids na fronteira
//! (`squad_core::projeto::validar_segmento_de_id`) antes de montar
//! qualquer caminho, e devolve [`ErroDeLayout`] em vez de aceitar
//! qualquer id.

use std::fmt;
use std::path::{Path, PathBuf};

use squad_core::catalogo::IdDeHarness;
use squad_core::projeto::{ErroDeSegmentoDeId, IdDeProjeto, validar_segmento_de_id};

/// Caminhos do layout de um projeto, já calculados a partir da pasta de
/// dados do app e dos identificadores de projeto e de harness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LayoutDoProjeto {
    /// `<dados>/projetos/<id>/`.
    pub raiz: PathBuf,
    /// `<dados>/projetos/<id>/harness/<id-do-perfil>/`.
    pub raiz_do_harness: PathBuf,
    /// Diretório de configuração próprio do harness (`HOME` do processo,
    /// ou valor da variável de diretório de configuração, conforme o
    /// perfil). CA40: um por projeto e por harness.
    pub home: PathBuf,
    /// `TMPDIR` próprio da sessão.
    pub tmp: PathBuf,
    /// Arquivo de configuração `git` vazio (CA58: escrita negada pelo
    /// perfil).
    pub gitconfig_vazio: PathBuf,
    /// Repositório nu de quarentena de push (TSR 7.6, CA57).
    pub quarentena: PathBuf,
}

/// Qual dos dois ids falhou a validação do segmento de caminho (BUG-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoDeId {
    Projeto,
    Harness,
}

impl fmt::Display for CampoDeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Projeto => "projeto",
            Self::Harness => "harness",
        })
    }
}

/// Falha ao montar o layout: um dos ids não é um segmento de caminho
/// válido (BUG-05). Nomeia o campo e o motivo (CA1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErroDeLayout {
    pub campo: CampoDeId,
    pub motivo: ErroDeSegmentoDeId,
}

impl fmt::Display for ErroDeLayout {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "id do {} inválido: {}", self.campo, self.motivo)
    }
}

impl std::error::Error for ErroDeLayout {}

/// Monta o layout para um projeto e harness, a partir da pasta de dados do
/// app (`<dados>`). Não cria nenhum diretório: puro cálculo de caminho.
///
/// Valida os dois ids como segmentos de caminho (BUG-05) antes de montar
/// qualquer `PathBuf`: um id com `..`, `/`, `\`, vazio ou com caractere
/// fora do conjunto fechado é recusado, em vez de ser concatenado no
/// caminho e escapar de `<dados>`.
pub fn layout(
    dados_do_app: &Path,
    projeto: &IdDeProjeto,
    harness: &IdDeHarness,
) -> Result<LayoutDoProjeto, ErroDeLayout> {
    validar_segmento_de_id(projeto.como_str()).map_err(|motivo| ErroDeLayout {
        campo: CampoDeId::Projeto,
        motivo,
    })?;
    validar_segmento_de_id(harness.como_str()).map_err(|motivo| ErroDeLayout {
        campo: CampoDeId::Harness,
        motivo,
    })?;
    let raiz = dados_do_app.join("projetos").join(projeto.como_str());
    let raiz_do_harness = raiz.join("harness").join(harness.como_str());
    Ok(LayoutDoProjeto {
        gitconfig_vazio: raiz.join("gitconfig-vazio"),
        quarentena: raiz.join("quarentena.git"),
        home: raiz_do_harness.join("home"),
        tmp: raiz_do_harness.join("tmp"),
        raiz_do_harness,
        raiz,
    })
}

/// Um arquivo de preparação do harness, dentro do seu próprio diretório de
/// configuração (ex.: a configuração de permissão `ask` do OpenCode,
/// TSR 7.2 item 10).
#[must_use]
pub fn arquivo_de_preparacao(layout: &LayoutDoProjeto, nome_do_arquivo: &str) -> PathBuf {
    layout.raiz_do_harness.join(nome_do_arquivo)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn layout_e_um_por_projeto_e_por_harness() {
        let dados = Path::new("/dados");
        let p1 = IdDeProjeto::novo("projeto-1");
        let p2 = IdDeProjeto::novo("projeto-2");
        let claude = IdDeHarness::novo("claude-code");
        let opencode = IdDeHarness::novo("opencode");

        let l_p1_claude = layout(dados, &p1, &claude).expect("id válido");
        let l_p1_opencode = layout(dados, &p1, &opencode).expect("id válido");
        let l_p2_claude = layout(dados, &p2, &claude).expect("id válido");

        // Mesmo projeto, harnesses diferentes: diretórios diferentes.
        assert_ne!(l_p1_claude.home, l_p1_opencode.home);
        // Projetos diferentes, mesmo harness: diretórios diferentes.
        assert_ne!(l_p1_claude.home, l_p2_claude.home);

        assert_eq!(
            l_p1_claude.home,
            Path::new("/dados/projetos/projeto-1/harness/claude-code/home")
        );
        assert_eq!(
            l_p1_claude.tmp,
            Path::new("/dados/projetos/projeto-1/harness/claude-code/tmp")
        );
        assert_eq!(
            l_p1_claude.gitconfig_vazio,
            Path::new("/dados/projetos/projeto-1/gitconfig-vazio")
        );
        assert_eq!(
            l_p1_claude.quarentena,
            Path::new("/dados/projetos/projeto-1/quarentena.git")
        );
    }

    #[test]
    fn gitconfig_vazio_e_quarentena_sao_por_projeto_nao_por_harness() {
        let dados = Path::new("/dados");
        let p1 = IdDeProjeto::novo("projeto-1");
        let claude = IdDeHarness::novo("claude-code");
        let opencode = IdDeHarness::novo("opencode");

        let l_claude = layout(dados, &p1, &claude).expect("id válido");
        let l_opencode = layout(dados, &p1, &opencode).expect("id válido");

        // O arquivo git vazio e a quarentena são do projeto, não do
        // harness: um commit sintético não deve mudar de destino se o
        // dev trocar de harness no mesmo projeto.
        assert_eq!(l_claude.gitconfig_vazio, l_opencode.gitconfig_vazio);
        assert_eq!(l_claude.quarentena, l_opencode.quarentena);
    }

    #[test]
    fn arquivo_de_preparacao_fica_dentro_do_diretorio_do_harness() {
        let dados = Path::new("/dados");
        let p1 = IdDeProjeto::novo("projeto-1");
        let opencode = IdDeHarness::novo("opencode");
        let l = layout(dados, &p1, &opencode).expect("id válido");
        let caminho = arquivo_de_preparacao(&l, "permissao.json");
        assert_eq!(
            caminho,
            Path::new("/dados/projetos/projeto-1/harness/opencode/permissao.json")
        );
        assert!(caminho.starts_with(&l.raiz_do_harness));
    }

    // BUG-05: um id de projeto com ".." é recusado ANTES de qualquer
    // caminho ser montado — não escapa de `<dados>`.
    #[test]
    fn id_de_projeto_com_segmento_relativo_e_recusado() {
        let dados = Path::new("/dados");
        let malicioso = IdDeProjeto::novo("../../etc");
        let claude = IdDeHarness::novo("claude-code");
        assert_eq!(
            layout(dados, &malicioso, &claude),
            Err(ErroDeLayout {
                campo: CampoDeId::Projeto,
                motivo: squad_core::projeto::ErroDeSegmentoDeId::CaractereInvalido {
                    caractere: '.'
                },
            })
        );
    }

    #[test]
    fn id_de_harness_com_barra_e_recusado() {
        let dados = Path::new("/dados");
        let p1 = IdDeProjeto::novo("projeto-1");
        let malicioso = IdDeHarness::novo("a/../b");
        assert_eq!(
            layout(dados, &p1, &malicioso),
            Err(ErroDeLayout {
                campo: CampoDeId::Harness,
                motivo: squad_core::projeto::ErroDeSegmentoDeId::CaractereInvalido {
                    caractere: '/'
                },
            })
        );
    }

    #[test]
    fn id_vazio_e_recusado() {
        let dados = Path::new("/dados");
        let vazio = IdDeProjeto::novo("");
        let claude = IdDeHarness::novo("claude-code");
        assert_eq!(
            layout(dados, &vazio, &claude),
            Err(ErroDeLayout {
                campo: CampoDeId::Projeto,
                motivo: squad_core::projeto::ErroDeSegmentoDeId::Vazio,
            })
        );
    }
}
