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

use std::path::{Path, PathBuf};

use squad_core::catalogo::IdDeHarness;
use squad_core::projeto::IdDeProjeto;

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

/// Monta o layout para um projeto e harness, a partir da pasta de dados do
/// app (`<dados>`). Não cria nenhum diretório: puro cálculo de caminho.
#[must_use]
pub fn layout(
    dados_do_app: &Path,
    projeto: &IdDeProjeto,
    harness: &IdDeHarness,
) -> LayoutDoProjeto {
    let raiz = dados_do_app.join("projetos").join(projeto.como_str());
    let raiz_do_harness = raiz.join("harness").join(harness.como_str());
    LayoutDoProjeto {
        gitconfig_vazio: raiz.join("gitconfig-vazio"),
        quarentena: raiz.join("quarentena.git"),
        home: raiz_do_harness.join("home"),
        tmp: raiz_do_harness.join("tmp"),
        raiz_do_harness,
        raiz,
    }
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

        let l_p1_claude = layout(dados, &p1, &claude);
        let l_p1_opencode = layout(dados, &p1, &opencode);
        let l_p2_claude = layout(dados, &p2, &claude);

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

        let l_claude = layout(dados, &p1, &claude);
        let l_opencode = layout(dados, &p1, &opencode);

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
        let l = layout(dados, &p1, &opencode);
        let caminho = arquivo_de_preparacao(&l, "permissao.json");
        assert_eq!(
            caminho,
            Path::new("/dados/projetos/projeto-1/harness/opencode/permissao.json")
        );
        assert!(caminho.starts_with(&l.raiz_do_harness));
    }
}
