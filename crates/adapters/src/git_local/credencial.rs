//! Detecção de credencial na configuração local do repositório (TSR
//! 7.7, CA42).
//!
//! A lista exata do que é detectado é a do TSR 7.7, na configuração
//! **local e por worktree** (`git config --show-scope --get-regexp` com
//! o ambiente limpo do app — `GIT_CONFIG_NOSYSTEM=1` e global vazia, o
//! mesmo padrão da quarentena):
//!
//! - credencial embutida em qualquer valor de URL (`remote.*.url`,
//!   `remote.*.pushurl`, `url.*.insteadOf`, `url.*.pushInsteadOf`) —
//!   o casamento de `userinfo` é o de
//!   [`super::quarentena::url_com_credencial`], estendido também à base
//!   da própria chave `url.<base>.*`, que pode conter a credencial;
//! - `credential.helper` e `credential.<url>.helper`;
//! - `credential.username` (e `credential.<url>.username`);
//! - `http.extraHeader` e `http.<url>.extraHeader`;
//! - `core.askPass`;
//! - `core.sshCommand`;
//! - `include.path` e `includeIf.*.path` — **não seguidos**, só
//!   avisados: podem trazer qualquer coisa.
//!
//! ## Invariante absoluta
//!
//! Os valores lidos ficam só em memória **durante a detecção** e nunca
//! vão a evento, registro, banco nem arquivo. O resultado carrega só a
//! **presença e o tipo** do achado — [`TipoDeAchado`] não tem campo de
//! texto: nem o valor da entrada, nem o nome da chave (que em
//! `url.<base>.*` e `credential.<url>.*` pode ele mesmo conter a
//! credencial), nem o escopo pode virar vetor de vazamento.
//!
//! ## Falha fecha
//!
//! A mesma lição do BUG-02 da SD-05: erro de leitura da configuração não
//! pode virar silenciosamente "sem achados". Pasta fora de repositório é
//! caso válido ([`ResultadoDaDeteccao::SemRepositorio`]); configuração
//! corrompida, permissão ou qualquer outra falha do `git` é
//! [`ErroDeDeteccao`].
//!
//! A confirmação explícita a cada abertura é da interface (SD-12): aqui
//! fica o motor de detecção e o tipo do resultado.

use std::fmt;
use std::path::Path;
use std::process::Command;

use super::quarentena::ErroDeQuarentena;

/// `git` do sistema (mesmo caminho do resto do adaptador).
const GIT: &str = "/usr/bin/git";

/// O tipo do achado — sem valor, sem nome de chave (invariante do
/// módulo). O aviso ao dev (SD-12) traduz cada um para texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDeAchado {
    /// Credencial embutida numa URL da configuração local (valor ou a
    /// base da própria chave `url.<base>.*`).
    CredencialEmUrl,
    /// `credential.helper` ou `credential.<url>.helper` configurado.
    AuxiliarDeCredencial,
    /// `credential.username` configurado.
    NomeDeUsuarioDeCredencial,
    /// `http.extraHeader` ou `http.<url>.extraHeader` configurado —
    /// pode levar um cabeçalho `Authorization`.
    CabecalhoExtraHttp,
    /// `core.askPass` configurado.
    ProgramaDePerguntaDeSenha,
    /// `core.sshCommand` configurado — pode apontar para chave ou
    /// comando de SSH de fora do isolamento.
    ComandoSsh,
    /// `include.path` ou `includeIf.*.path` configurado — **só aviso**:
    /// o arquivo incluído pode trazer qualquer configuração e não é
    /// seguido (TSR 7.7).
    InclusaoDeConfiguracao,
}

/// Onde a entrada foi encontrada: a configuração local comum ou a por
/// worktree (CA42 cobre as duas).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Escopo {
    Local,
    Worktree,
}

/// Um achado: presença + tipo + escopo, nunca valor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AchadoDeCredencial {
    pub tipo: TipoDeAchado,
    pub escopo: Escopo,
}

/// O resultado da detecção sobre a pasta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResultadoDaDeteccao {
    /// A pasta não está num repositório `git`: nada a detectar — caso
    /// válido, distinto de "sem achados".
    SemRepositorio,
    /// Repositório presente; `achados` tem cada presença detectada
    /// (possivelmente vazio).
    Detectado { achados: Vec<AchadoDeCredencial> },
}

impl ResultadoDaDeteccao {
    /// `true` quando há ao menos um achado — a confirmação do CA42 é
    /// exigida a cada abertura enquanto houver achado.
    #[must_use]
    pub fn tem_achados(&self) -> bool {
        match self {
            Self::SemRepositorio => false,
            Self::Detectado { achados } => !achados.is_empty(),
        }
    }
}

/// Falha real na detecção (falha fecha). Reutiliza o tipo da quarentena
/// para não criar um segundo envelope de falha de `git` no mesmo módulo.
#[derive(Debug)]
pub struct ErroDeDeteccao(pub ErroDeQuarentena);

impl fmt::Display for ErroDeDeteccao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ErroDeDeteccao {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

/// `git` com o ambiente limpo do app — idêntico ao da quarentena: sem
/// `HOME`, configuração de sistema desligada, global num arquivo vazio
/// garantido pelo app e sem pergunta interativa.
fn comando_git(args: &[&str], pasta: &Path, config_vazio: &Path) -> Command {
    let mut comando = Command::new(GIT);
    comando
        .args(args)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", config_vazio)
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(pasta);
    comando
}

fn limitar(texto: &str) -> String {
    texto.trim().chars().take(500).collect()
}

/// Classifica uma linha do `--get-regexp` pelo **nome da chave** (e, nas
/// chaves `url.<base>.*` e nos valores de URL, pelo userinfo). O valor
/// é inspecionado e descartado — nunca sai da função.
fn classificar(chave: &str, valor: Option<&str>) -> Option<TipoDeAchado> {
    // Nomes de chave do git são insensíveis a maiúsculas na seção e no
    // nome; a parte variável (`credential.<url>`) é sensível.
    let minuscula = chave.to_ascii_lowercase();
    let e_url = |cand: Option<&str>| cand.is_some_and(super::quarentena::url_com_credencial);
    if minuscula.starts_with("remote.") {
        if (minuscula.ends_with(".url") || minuscula.ends_with(".pushurl")) && e_url(valor) {
            return Some(TipoDeAchado::CredencialEmUrl);
        }
        return None;
    }
    if minuscula.starts_with("url.")
        && (minuscula.ends_with(".insteadof") || minuscula.ends_with(".pushinsteadof"))
    {
        // A base da chave (`url.<base>.insteadOf`) pode conter a
        // credencial, e o valor também é uma URL.
        let base = chave
            .strip_prefix("url.")
            .and_then(|resto| resto.rsplit_once('.'))
            .map(|(base, _)| base);
        if e_url(base) || e_url(valor) {
            return Some(TipoDeAchado::CredencialEmUrl);
        }
        return None;
    }
    if minuscula.starts_with("credential.") {
        if minuscula == "credential.helper" || minuscula.ends_with(".helper") {
            return Some(TipoDeAchado::AuxiliarDeCredencial);
        }
        if minuscula == "credential.username" || minuscula.ends_with(".username") {
            return Some(TipoDeAchado::NomeDeUsuarioDeCredencial);
        }
        return None;
    }
    if minuscula.starts_with("http.") && minuscula.ends_with(".extraheader") {
        return Some(TipoDeAchado::CabecalhoExtraHttp);
    }
    if minuscula == "core.askpass" {
        return Some(TipoDeAchado::ProgramaDePerguntaDeSenha);
    }
    if minuscula == "core.sshcommand" {
        return Some(TipoDeAchado::ComandoSsh);
    }
    if minuscula == "include.path" {
        return Some(TipoDeAchado::InclusaoDeConfiguracao);
    }
    if minuscula.starts_with("includeif.") && minuscula.ends_with(".path") {
        return Some(TipoDeAchado::InclusaoDeConfiguracao);
    }
    None
}

/// Roda a detecção do CA42 na `pasta` (a pasta de trabalho canônica do
/// projeto). `config_vazio` é o `gitconfig-vazio` do layout do projeto.
///
/// Primeiro confirma que a pasta é um repositório (`git rev-parse
/// --git-dir`), para distinguir "não é repo" de erro real de leitura —
/// fora de repo, o `--get-regexp` com ambiente limpo devolveria lista
/// vazia, que seria indistinguível de "sem achados".
pub fn detectar_credenciais(
    pasta: &Path,
    config_vazio: &Path,
) -> Result<ResultadoDaDeteccao, ErroDeDeteccao> {
    let acao = "confirmar o repositório da pasta";
    let revparse = comando_git(&["rev-parse", "--git-dir"], pasta, config_vazio)
        .output()
        .map_err(|fonte| ErroDeDeteccao(ErroDeQuarentena::Io { acao, fonte }))?;
    if !revparse.status.success() {
        let mensagem = limitar(&String::from_utf8_lossy(&revparse.stderr));
        // Fora de repositório: "not a git repository" (código 128) é
        // caso válido (CA42 só se aplica a repositório). Qualquer outra
        // falha é erro real.
        if mensagem.contains("not a git repository") {
            return Ok(ResultadoDaDeteccao::SemRepositorio);
        }
        return Err(ErroDeDeteccao(ErroDeQuarentena::Git {
            acao,
            codigo: revparse.status.code(),
            mensagem,
        }));
    }

    let acao = "ler a configuração local do repositório";
    let saida = comando_git(
        &["config", "--show-scope", "--get-regexp", "."],
        pasta,
        config_vazio,
    )
    .output()
    .map_err(|fonte| ErroDeDeteccao(ErroDeQuarentena::Io { acao, fonte }))?;
    if !saida.status.success() {
        // Código 1 do --get-regexp: nenhuma chave casou (repositório sem
        // configuração local). Qualquer outra falha é erro real.
        if saida.status.code() == Some(1) {
            return Ok(ResultadoDaDeteccao::Detectado {
                achados: Vec::new(),
            });
        }
        return Err(ErroDeDeteccao(ErroDeQuarentena::Git {
            acao,
            codigo: saida.status.code(),
            mensagem: limitar(&String::from_utf8_lossy(&saida.stderr)),
        }));
    }

    let texto = String::from_utf8_lossy(&saida.stdout);
    let mut achados: Vec<AchadoDeCredencial> = Vec::new();
    for linha in texto.lines() {
        // Formato do --show-scope: "<escopo> <chave> <valor>". Só a
        // configuração local e a por worktree contam (a global já está
        // vazia pelo ambiente, mas o filtro é a regra, não o acaso).
        let Some((escopo, resto)) = linha.split_once(char::is_whitespace) else {
            continue;
        };
        let escopo = match escopo {
            "local" => Escopo::Local,
            "worktree" => Escopo::Worktree,
            _ => continue,
        };
        let (chave, valor) = match resto.split_once(char::is_whitespace) {
            Some((chave, valor)) => (chave, Some(valor)),
            None => (resto, None),
        };
        if let Some(tipo) = classificar(chave, valor) {
            let achado = AchadoDeCredencial { tipo, escopo };
            if !achados.contains(&achado) {
                achados.push(achado);
            }
        }
    }
    Ok(ResultadoDaDeteccao::Detectado { achados })
}

#[cfg(test)]
mod testes {
    use super::*;

    // A classificação é a parte pura: cada padrão do TSR 7.7 tem um caso.

    #[test]
    fn remoto_com_credencial_na_url_e_detectado() {
        assert_eq!(
            classificar(
                "remote.origin.url",
                Some("https://usuario:senha@hospedagem.invalido/repo.git"),
            ),
            Some(TipoDeAchado::CredencialEmUrl)
        );
        assert_eq!(
            classificar(
                "remote.origin.pushurl",
                Some("https://token@hospedagem.invalido/repo.git"),
            ),
            Some(TipoDeAchado::CredencialEmUrl)
        );
        // Remoto limpo não é achado.
        assert_eq!(
            classificar("remote.origin.url", Some("https://h.invalido/r.git")),
            None
        );
        assert_eq!(
            classificar("remote.origin.url", Some("git@h.invalido:o/r.git")),
            None
        );
    }

    #[test]
    fn url_insteadof_com_credencial_na_base_ou_no_valor() {
        // Credencial na base da própria chave.
        assert_eq!(
            classificar(
                "url.https://usuario:senha@h.invalido/.insteadof",
                Some("https://h.invalido/"),
            ),
            Some(TipoDeAchado::CredencialEmUrl)
        );
        // Credencial no valor.
        assert_eq!(
            classificar(
                "url.https://h.invalido/.pushinsteadof",
                Some("https://u:s@h.invalido/"),
            ),
            Some(TipoDeAchado::CredencialEmUrl)
        );
        // Limpo.
        assert_eq!(
            classificar("url.https://h.invalido/.insteadof", Some("git@h.invalido:"),),
            None
        );
    }

    #[test]
    fn auxiliar_usuario_e_cabecalho_sao_detectados_pela_presenca() {
        // Presença já conta, mesmo sem valor.
        for (chave, esperado) in [
            ("credential.helper", TipoDeAchado::AuxiliarDeCredencial),
            (
                "credential.https://h.invalido.helper",
                TipoDeAchado::AuxiliarDeCredencial,
            ),
            (
                "credential.username",
                TipoDeAchado::NomeDeUsuarioDeCredencial,
            ),
            (
                "credential.https://h.invalido.username",
                TipoDeAchado::NomeDeUsuarioDeCredencial,
            ),
            ("http.extraheader", TipoDeAchado::CabecalhoExtraHttp),
            (
                "http.https://h.invalido.extraheader",
                TipoDeAchado::CabecalhoExtraHttp,
            ),
            ("core.askpass", TipoDeAchado::ProgramaDePerguntaDeSenha),
            ("core.sshcommand", TipoDeAchado::ComandoSsh),
            ("include.path", TipoDeAchado::InclusaoDeConfiguracao),
            (
                "includeif.gitdir:~/x.path",
                TipoDeAchado::InclusaoDeConfiguracao,
            ),
        ] {
            assert_eq!(
                classificar(chave, Some("valor-qualquer")),
                Some(esperado),
                "{chave}"
            );
            // E sem valor (entrada booleana/vazia do git).
            assert_eq!(
                classificar(chave, None),
                Some(esperado),
                "{chave} sem valor"
            );
        }
    }

    #[test]
    fn chaves_fora_da_lista_nao_sao_achados() {
        for chave in [
            "core.editor",
            "user.name",
            "remote.origin.fetch",
            "branch.main.remote",
            "http.proxy",
            "credential.modal",
        ] {
            assert_eq!(classificar(chave, Some("x")), None, "{chave}");
        }
    }

    #[test]
    fn o_resultado_nao_tem_como_carregar_valor_nem_chave() {
        // Prova de compilação da invariante: o achado é Copy e só tem
        // tipo + escopo — não existe campo de texto.
        let achado = AchadoDeCredencial {
            tipo: TipoDeAchado::CredencialEmUrl,
            escopo: Escopo::Local,
        };
        let texto = format!("{achado:?}");
        assert!(!texto.contains("usuario") && !texto.contains("senha"));
    }
}
