//! Quarentena de push (TSR 7.6, CA57).
//!
//! Repositório nu em `<dados>/projetos/<id>/quarentena.git`, **recriado a
//! cada abertura** e **apagado no encerramento** (T-11). O desvio é
//! injetado só no ambiente do processo do harness, por
//! `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_n`/`GIT_CONFIG_VALUE_n` com
//! `url.<quarentena>.pushInsteadOf` para cada remoto da pasta — a
//! configuração do repositório nunca muda.
//!
//! **Remoto cuja URL tem credencial embutida não entra na quarentena**
//! (TSR 7.6, CA42): a URL iria ao ambiente do harness com a credencial
//! junto. Esse remoto fica coberto só pelo aviso do CA42 e pela barreira
//! de rede.
//!
//! É sinal, não barreira (spec 4.6): a barreira é a rede. O que chega à
//! quarentena gera `TentativaDePublicacao` — detecção por
//! `git for-each-ref` na quarentena (a cada 5 s no turno e ao fim do
//! turno; o laço do turno é da sessão, este módulo entrega o mecanismo).
//!
//! **Limites medidos** (QA da SD-05, rodada 1, com `git` real):
//! `pushInsteadOf` **não** desvia o push de um remoto que tenha
//! `remote.<nome>.pushurl` própria — o git usa a `pushurl` direto; e
//! [`remotos_da_pasta`] só lê `remote.*.url`, então um remoto de push
//! exclusivo (`pushurl` sem `url`) é invisível à quarentena. São os
//! limites já declarados pelo "sinal, não barreira" do TSR 7.6, agora
//! confirmados por medição — a conformidade das SD-10/11 registra-os.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// `git` do sistema (mesmo caminho do resto do adaptador).
const GIT: &str = "/usr/bin/git";

/// Falha de quarentena. Cada variante nomeia a ação (CA1).
#[derive(Debug)]
pub enum ErroDeQuarentena {
    Io {
        acao: &'static str,
        fonte: io::Error,
    },
    /// Um comando `git` do app falhou (nunca um push: o app nunca
    /// publica).
    Git {
        acao: &'static str,
        codigo: Option<i32>,
        mensagem: String,
    },
}

impl fmt::Display for ErroDeQuarentena {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { acao, fonte } => write!(f, "falha ao {acao}: {fonte}"),
            Self::Git {
                acao,
                codigo,
                mensagem,
            } => write!(f, "o git falhou ao {acao} (código {codigo:?}): {mensagem}"),
        }
    }
}

impl std::error::Error for ErroDeQuarentena {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { fonte, .. } => Some(fonte),
            Self::Git { .. } => None,
        }
    }
}

fn io_erro(acao: &'static str) -> impl FnOnce(io::Error) -> ErroDeQuarentena {
    move |fonte| ErroDeQuarentena::Io { acao, fonte }
}

fn limitar(texto: &str) -> String {
    texto.trim().chars().take(500).collect()
}

/// `git` com o ambiente limpo do app: sem `HOME`, configuração de sistema
/// desligada, global num arquivo vazio garantido pelo app e sem pergunta
/// interativa. `git_config_vazio` é o `gitconfig-vazio` do layout do
/// projeto, que o chamador garante que existe.
fn comando_git(args: &[&str], cwd: Option<&Path>, config_vazio: &Path) -> Command {
    let mut comando = Command::new(GIT);
    comando
        .args(args)
        .env_clear()
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", config_vazio)
        .env("GIT_TERMINAL_PROMPT", "0");
    if let Some(cwd) = cwd {
        comando.current_dir(cwd);
    }
    comando
}

fn rodar_git(
    args: &[&str],
    cwd: Option<&Path>,
    config_vazio: &Path,
    acao: &'static str,
) -> Result<Output, ErroDeQuarentena> {
    comando_git(args, cwd, config_vazio)
        .output()
        .map_err(io_erro(acao))
}

/// URLs dos remotos da pasta (`remote.<nome>.url` da configuração local),
/// deduplicadas. Repositório sem remoto e pasta fora de repositório
/// devolvem lista vazia: sem remoto, nada a desviar — são casos válidos,
/// não erro. **Qualquer outra falha do `git` é `Err`** (falha fecha,
/// TSR 4): configuração corrompida ou permissão não podem produzir uma
/// quarentena vazia silenciosa. `remote.*.pushurl` nunca é lido — ver os
/// limites medidos na doc do módulo.
///
/// Os valores ficam em memória e são repassados a
/// [`variaveis_de_ambiente`], que os coloca no ambiente **do harness**.
/// Por isso esta função é quem filtra nada: a filtragem de credencial
/// embutida acontece na montagem do ambiente, onde a decisão fica visível.
pub fn remotos_da_pasta(
    pasta: &Path,
    config_vazio: &Path,
) -> Result<Vec<String>, ErroDeQuarentena> {
    let saida = rodar_git(
        &["config", "--local", "--get-regexp", "^remote\\..*\\.url$"],
        Some(pasta),
        config_vazio,
        "ler os remotos da pasta",
    )?;
    if !saida.status.success() {
        let mensagem = limitar(&String::from_utf8_lossy(&saida.stderr));
        // Ausência de remoto é caso válido, em duas formas: código 1 do
        // `--get-regexp` (nenhuma chave casou) e pasta fora de
        // repositório (o git responde "--local can only be used inside
        // a git repository", código 128).
        if saida.status.code() == Some(1) || mensagem.contains("inside a git repository") {
            return Ok(Vec::new());
        }
        // Qualquer outra falha (configuração corrompida, permissão) é
        // erro real: falha fecha (TSR 4) — a abertura não segue com uma
        // quarentena vazia silenciosa.
        return Err(ErroDeQuarentena::Git {
            acao: "ler os remotos da pasta",
            codigo: saida.status.code(),
            mensagem,
        });
    }
    let texto = String::from_utf8_lossy(&saida.stdout);
    let mut urls: Vec<String> = Vec::new();
    for linha in texto.lines() {
        // Formato: "remote.<nome>.url <valor>". O valor é tudo depois do
        // primeiro espaço.
        if let Some((_chave, valor)) = linha.split_once(' ') {
            let url = valor.trim();
            if !url.is_empty() && !urls.iter().any(|u| u == url) {
                urls.push(url.to_string());
            }
        }
    }
    Ok(urls)
}

/// `true` se a URL tem **credencial embutida**: uma parte de usuário na
/// autoridade (`esquema://<usuario>@...` ou `esquema://<usuario>:<senha>@...`).
///
/// Critério conservador: qualquer `userinfo` numa URL com esquema conta
/// (para `https` um usuário sozinho já é estranho; para `ssh://` o caso
/// legítimo `ssh://git@host` fica fora da quarentena sem dano — a barreira
/// é a rede). A forma sem esquema `usuario@host:caminho` não é credencial
/// embutida (não há senha nesse formato) e continua desviada.
#[must_use]
pub fn url_com_credencial(url: &str) -> bool {
    let Some(resto) = url.split_once("://").map(|(_, r)| r) else {
        return false;
    };
    let autoridade = resto.split(['/', '?', '#']).next().unwrap_or("");
    autoridade.contains('@')
}

/// Entradas de ambiente que injetam o desvio (TSR 7.6).
///
/// Para cada URL **sem** credencial embutida:
/// `GIT_CONFIG_KEY_n`  = `url.<quarentena>.pushInsteadOf`
/// `GIT_CONFIG_VALUE_n`= `<url do remoto>`
///
/// mais a contagem em `GIT_CONFIG_COUNT`. URLs com credencial embutida
/// são puladas (a credencial não vai ao ambiente do harness).
///
/// `url_da_quarentena` é o caminho absoluto da quarentena como texto —
/// um caminho local basta para o `pushInsteadOf` escrever nela.
///
/// A entrada extra `credential.helper` vazia (rede de proteção que zera a
/// lista de auxiliares, TSR 7.6) **não é emitida por padrão**: ela só
/// entra quando a conformidade medir que funciona, então fica atrás do
/// parâmetro `incluir_auxiliar_vazio` — `false` em todo uso até a SD-10.
#[must_use]
pub fn variaveis_de_ambiente(
    url_da_quarentena: &str,
    urls: &[String],
    incluir_auxiliar_vazio: bool,
) -> Vec<(String, String)> {
    let limpas: Vec<&String> = urls.iter().filter(|u| !url_com_credencial(u)).collect();
    let mut variaveis = Vec::with_capacity(limpas.len() * 2 + 3);
    let mut n = 0;
    for url in &limpas {
        variaveis.push((
            format!("GIT_CONFIG_KEY_{n}"),
            format!("url.{url_da_quarentena}.pushInsteadOf"),
        ));
        variaveis.push((format!("GIT_CONFIG_VALUE_{n}"), (*url).clone()));
        n += 1;
    }
    if incluir_auxiliar_vazio {
        variaveis.push((
            format!("GIT_CONFIG_KEY_{n}"),
            "credential.helper".to_string(),
        ));
        variaveis.push((format!("GIT_CONFIG_VALUE_{n}"), String::new()));
        n += 1;
    }
    variaveis.insert(0, ("GIT_CONFIG_COUNT".to_string(), n.to_string()));
    variaveis
}

/// Repositório de quarentena. Ao ser descartado, apaga o diretório.
#[derive(Debug)]
pub struct Quarentena {
    caminho: PathBuf,
    apagada: bool,
}

impl Quarentena {
    /// Recria a quarentena em `caminho`: apaga o que existir (sobra de
    /// sessão anterior) e roda `git init --bare`. Recriar a cada abertura
    /// é o T-11: o que uma sessão anterior desviou não pode ser lido por
    /// engano como tentativa da sessão nova.
    pub fn recriar(caminho: &Path, config_vazio: &Path) -> Result<Self, ErroDeQuarentena> {
        if caminho.exists() {
            fs::remove_dir_all(caminho).map_err(io_erro("apagar a quarentena anterior"))?;
        }
        let caminho_texto = caminho.to_str().ok_or(ErroDeQuarentena::Git {
            acao: "nomear a quarentena",
            codigo: None,
            mensagem: "o caminho da quarentena não é UTF-8".to_string(),
        })?;
        let saida = rodar_git(
            &["init", "--bare", "-q", caminho_texto],
            None,
            config_vazio,
            "criar a quarentena",
        )?;
        if !saida.status.success() {
            return Err(ErroDeQuarentena::Git {
                acao: "criar a quarentena",
                codigo: saida.status.code(),
                mensagem: limitar(&String::from_utf8_lossy(&saida.stderr)),
            });
        }
        Ok(Self {
            caminho: caminho.to_path_buf(),
            apagada: false,
        })
    }

    #[must_use]
    pub fn caminho(&self) -> &Path {
        &self.caminho
    }

    /// Detecção (TSR 7.6): `git for-each-ref` na quarentena. Qualquer
    /// referência é tentativa de publicação — devolve os nomes das
    /// referências (só nomes, nunca conteúdo).
    ///
    /// Chamada pelo laço do turno da sessão (a cada 5 s e ao fim do
    /// turno); uma vez por sessão o controlador emite
    /// `TentativaDePublicacao`.
    pub fn detectar(&self, config_vazio: &Path) -> Result<Vec<String>, ErroDeQuarentena> {
        let caminho = self.caminho.to_str().ok_or(ErroDeQuarentena::Git {
            acao: "nomear a quarentena",
            codigo: None,
            mensagem: "o caminho da quarentena não é UTF-8".to_string(),
        })?;
        let saida = rodar_git(
            &["--git-dir", caminho, "for-each-ref", "--format=%(refname)"],
            None,
            config_vazio,
            "detectar tentativa de publicação na quarentena",
        )?;
        if !saida.status.success() {
            return Err(ErroDeQuarentena::Git {
                acao: "detectar tentativa de publicação na quarentena",
                codigo: saida.status.code(),
                mensagem: limitar(&String::from_utf8_lossy(&saida.stderr)),
            });
        }
        let texto = String::from_utf8_lossy(&saida.stdout);
        Ok(texto
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect())
    }

    /// Apaga a quarentena (fim da sessão, T-11). Já apagada não é erro.
    pub fn apagar(mut self) -> Result<(), ErroDeQuarentena> {
        self.remover()
    }

    fn remover(&mut self) -> Result<(), ErroDeQuarentena> {
        if self.apagada {
            return Ok(());
        }
        match fs::remove_dir_all(&self.caminho) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(io_erro("apagar a quarentena")(e)),
        }
        self.apagada = true;
        Ok(())
    }
}

impl Drop for Quarentena {
    fn drop(&mut self) {
        let _ = self.remover();
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn url_com_senha_ou_token_na_autoridade_tem_credencial() {
        for url in [
            "https://usuario:senha@hospedagem.invalido/repo.git",
            "https://token@hospedagem.invalido/repo.git",
            "http://a:b@127.0.0.1:8080/repo.git",
            "ssh://git@hospedagem.invalido/repo.git",
        ] {
            assert!(url_com_credencial(url), "{url}");
        }
    }

    #[test]
    fn url_sem_userinfo_nao_tem_credencial_embutida() {
        for url in [
            "https://hospedagem.invalido/repo.git",
            "git@hospedagem.invalido:org/repo.git",
            "ssh://hospedagem.invalido/repo.git",
            "file:///tmp/repo",
        ] {
            assert!(!url_com_credencial(url), "{url}");
        }
    }

    #[test]
    fn variaveis_pulam_remoto_com_credencial_e_contam_o_resto() {
        let urls = vec![
            "https://limpo.invalido/repo.git".to_string(),
            "https://u:s@seguro.invalido/repo.git".to_string(),
        ];
        let variaveis = variaveis_de_ambiente("/dados/p1/quarentena.git", &urls, false);
        assert_eq!(
            variaveis,
            vec![
                ("GIT_CONFIG_COUNT".to_string(), "1".to_string()),
                (
                    "GIT_CONFIG_KEY_0".to_string(),
                    "url./dados/p1/quarentena.git.pushInsteadOf".to_string()
                ),
                (
                    "GIT_CONFIG_VALUE_0".to_string(),
                    "https://limpo.invalido/repo.git".to_string()
                ),
            ]
        );
        // A URL com credencial não aparece em nenhum valor.
        assert!(!variaveis.iter().any(|(_, v)| v.contains("seguro.invalido")));
    }

    #[test]
    fn auxiliar_vazio_so_entra_quando_pedido() {
        let urls = vec!["https://limpo.invalido/r.git".to_string()];
        let sem = variaveis_de_ambiente("/q", &urls, false);
        assert_eq!(sem[0].1, "1");
        let com = variaveis_de_ambiente("/q", &urls, true);
        assert_eq!(com[0].1, "2");
        assert!(
            com.iter()
                .any(|(k, v)| k.starts_with("GIT_CONFIG_KEY_") && v == "credential.helper")
        );
        // O valor da entrada do auxiliar é a string vazia.
        let pos = com
            .iter()
            .position(|(_, v)| v == "credential.helper")
            .expect("chave do auxiliar");
        assert_eq!(com[pos + 1].1, "");
    }
}
