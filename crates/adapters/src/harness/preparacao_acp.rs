//! Preparação do adaptador ACP do Claude Code (T-14; CA27, CA61).
//!
//! O app **não distribui** o adaptador nem o binário do Claude Code
//! (TSR 2; decisão do dono na pergunta 5 do TSR, seção 14). O
//! repositório guarda um `package.json` e um `package-lock.json` fixos
//! — versões exatas e hashes de integridade, gerados com
//! `npm install --package-lock-only`, nunca à mão — em
//! `recursos/claude-code-acp/`, embutidos neste módulo por
//! `include_str!`. O que este módulo faz:
//!
//! 1. escreve os dois arquivos em `<dados>/harness/claude-code/<versão>/`
//!    (layout do TSR 7.9);
//! 2. gera `instalar.command`, um script com **ambiente limpo** que roda
//!    `npm ci --ignore-scripts` naquele diretório e o abre no Terminal
//!    do macOS (`/usr/bin/open -a Terminal`), o mesmo padrão medido para
//!    o login (pergunta 6 do TSR 14): o dev vê a instalação, o app nunca
//!    captura a saída — ela pode conter qualquer coisa que o npm imprima;
//! 3. depois da instalação, confere as versões pelos `package.json`
//!    **instalados** e falha fechado se divergirem (TSR 7.5).
//!
//! As versões fixadas são as **medidas no spike ACP** (fase 2):
//! adaptador `0.115.1` sobre `@anthropic-ai/claude-agent-sdk` `0.3.337`
//! (que traz o binário do Claude Code 2.1.337). Uma versão nova exige
//! nova medição do canal de credencial (condição 3 da emenda da
//! decisão 008) — trocar a constante sem registro de conformidade é o
//! caso que a conferência de versão existe para impedir.
//!
//! O teste de licenças do lock (CA27) mora neste módulo: reprova GPL ou
//! AGPL em qualquer pacote do lock.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Versão fixa do adaptador ACP do Claude Code (medida no spike,
/// `docs/spikes/20261208-acp/`).
pub const VERSAO_DO_ADAPTADOR: &str = "0.115.1";

/// Versão fixa do SDK que traz o binário do Claude Code (2.1.337).
pub const VERSAO_DO_SDK: &str = "0.3.337";

/// O `package.json` fixo do repositório.
pub const PACKAGE_JSON: &str = include_str!("../../../../recursos/claude-code-acp/package.json");

/// O `package-lock.json` fixo do repositório (versões e integridade).
pub const PACKAGE_LOCK: &str =
    include_str!("../../../../recursos/claude-code-acp/package-lock.json");

/// `PATH` mínimo para o script de instalação: o diretório onde `npm`
/// foi encontrado, mais as ferramentas de sistema.
const PATH_MINIMO_DO_SCRIPT: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// Falha de preparação. Sempre com o motivo (CA1).
#[derive(Debug)]
pub enum ErroDePreparacao {
    Io {
        acao: &'static str,
        fonte: io::Error,
    },
    /// `npm` não encontrado no `PATH` do app.
    NpmNaoEncontrado,
    /// Um caminho não é UTF-8 (o script é texto).
    CaminhoNaoUtf8,
    /// Um `package.json` instalado está ausente, em formato inválido ou
    /// com versão divergente da fixada — falha fechada (TSR 7.5).
    VersaoDivergente {
        pacote: &'static str,
        esperada: &'static str,
        encontrada: String,
    },
}

impl fmt::Display for ErroDePreparacao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { acao, fonte } => write!(f, "falha ao {acao}: {fonte}"),
            Self::NpmNaoEncontrado => f.write_str("o npm não foi encontrado no PATH do app"),
            Self::CaminhoNaoUtf8 => f.write_str("o caminho não é texto UTF-8"),
            Self::VersaoDivergente {
                pacote,
                esperada,
                encontrada,
            } => write!(
                f,
                "o pacote {pacote} instalado é {encontrada}, esperado {esperada}"
            ),
        }
    }
}

impl std::error::Error for ErroDePreparacao {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { fonte, .. } => Some(fonte),
            _ => None,
        }
    }
}

fn io_erro(acao: &'static str) -> impl FnOnce(io::Error) -> ErroDePreparacao {
    move |fonte| ErroDePreparacao::Io { acao, fonte }
}

/// `<dados>/harness/claude-code/<versão>/` (TSR 7.9).
#[must_use]
pub fn diretorio_do_adaptador(dados_do_app: &Path) -> PathBuf {
    dados_do_app
        .join("harness")
        .join("claude-code")
        .join(VERSAO_DO_ADAPTADOR)
}

/// Escreve os dois manifestos fixos no diretório do adaptador (criando
///-o). Devolve o diretório.
pub fn escrever_manifestos(dir: &Path) -> Result<(), ErroDePreparacao> {
    fs::create_dir_all(dir).map_err(io_erro("criar o diretório do adaptador"))?;
    fs::write(dir.join("package.json"), PACKAGE_JSON)
        .map_err(io_erro("escrever o package.json"))?;
    fs::write(dir.join("package-lock.json"), PACKAGE_LOCK)
        .map_err(io_erro("escrever o package-lock.json"))?;
    Ok(())
}

/// Localiza o `npm` no `PATH` do app (para montar o `PATH` do script —
/// o ambiente limpo precisa achar o npm). `None` se não houver.
#[must_use]
pub fn localizar_npm() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for nome in ["npm", "npm.cmd"] {
            let candidato = dir.join(nome);
            if candidato.is_file() {
                return Some(candidato);
            }
        }
    }
    None
}

/// Texto do `instalar.command`: `env -i` com `HOME` real e um `PATH`
/// que tem o diretório do npm mais o mínimo de sistema — **nenhum outro
/// ambiente** (nenhuma credencial do dev, nenhum `npm_config_*`). O
/// `--ignore-scripts` impede scripts de instalação dos pacotes (T-14).
///
/// O `npm` é chamado pelo nome — o `env -i` garante que só o `PATH` do
/// script o resolve.
pub fn texto_do_script(dir: &Path, npm: &Path) -> Result<String, ErroDePreparacao> {
    let dir = dir.to_str().ok_or(ErroDePreparacao::CaminhoNaoUtf8)?;
    let npm_dir = npm
        .parent()
        .and_then(Path::to_str)
        .ok_or(ErroDePreparacao::CaminhoNaoUtf8)?;
    Ok(format!(
        "#!/bin/zsh\n\
         # Gerado pelo squad-bots (T-14): instala o adaptador ACP do Claude\n\
         # Code fixado pelo lock, sem scripts de instalação, com ambiente limpo.\n\
         # O app não captura a saída: o dev acompanha no Terminal.\n\
         set -e\n\
         cd \"{dir}\"\n\
         env -i HOME=\"$HOME\" PATH=\"{npm_dir}:{PATH_MINIMO_DO_SCRIPT}\" \\\n\
         npm ci --ignore-scripts\n\
         echo \"adaptador ACP do Claude Code instalado em {dir}\"\n"
    ))
}

/// Escreve o `instalar.command` no diretório do adaptador com permissão
/// de execução e devolve o caminho.
pub fn escrever_script(dir: &Path, npm: &Path) -> Result<PathBuf, ErroDePreparacao> {
    let texto = texto_do_script(dir, npm)?;
    let caminho = dir.join("instalar.command");
    fs::write(&caminho, texto).map_err(io_erro("escrever o instalar.command"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&caminho, fs::Permissions::from_mode(0o700))
            .map_err(io_erro("dar permissão ao instalar.command"))?;
    }
    Ok(caminho)
}

/// Abre o script no Terminal do macOS (`/usr/bin/open -a Terminal`), o
/// padrão medido para scripts que o dev executa (TSR 7.5). O app não
/// captura a saída — só confere que o `open` foi aceito.
#[cfg(target_os = "macos")]
pub fn abrir_no_terminal(script: &Path) -> Result<(), ErroDePreparacao> {
    let saida = Command::new("/usr/bin/open")
        .args(["-a", "Terminal"])
        .arg(script)
        .env_clear()
        .output()
        .map_err(io_erro("abrir o Terminal"))?;
    if !saida.status.success() {
        return Err(ErroDePreparacao::Io {
            acao: "abrir o Terminal",
            fonte: io::Error::other(String::from_utf8_lossy(&saida.stderr).trim().to_string()),
        });
    }
    Ok(())
}

/// Versão declarada no `package.json` instalado em `dir`. `None` em
/// arquivo ausente, inválido ou sem `version` — o chamador trata como
/// divergência (falha fechada).
fn versao_instalada(dir: &Path, relativo: &str) -> Option<String> {
    let texto = fs::read_to_string(dir.join(relativo)).ok()?;
    let valor: serde_json::Value = serde_json::from_str(&texto).ok()?;
    valor.get("version")?.as_str().map(str::to_string)
}

/// A integridade **esperada** de um pacote, lida do `package-lock.json`
/// fixado no repositório e embutido no app — a fonte da verdade contra
/// a qual o lock interno é conferido (BUG-04 do QA: integrity só não
/// vazia aceitava qualquer hash forjado).
fn integridade_esperada(lock_fixo: &serde_json::Value, pacote: &str) -> Option<String> {
    lock_fixo
        .get("packages")?
        .get(format!("node_modules/{pacote}"))?
        .get("integrity")?
        .as_str()
        .map(str::to_string)
}

/// Entrada do pacote no `node_modules/.package-lock.json` — o lock
/// **interno** que o npm grava numa instalação real. Um `node_modules`
/// plantado com os `package.json` certos não o tem (BUG-02 do QA): a
/// conferência exige dele a versão fixada **e** a integridade igual à
/// do lock fixado. `None` em lock ausente/inválido ou pacote sem
/// entrada.
fn entrada_do_lock_interno(dir: &Path, pacote: &str) -> Option<(String, Option<String>)> {
    let texto = fs::read_to_string(dir.join("node_modules/.package-lock.json")).ok()?;
    let valor: serde_json::Value = serde_json::from_str(&texto).ok()?;
    let entrada = valor
        .get("packages")?
        .get(format!("node_modules/{pacote}"))?;
    let versao = entrada.get("version")?.as_str()?.to_string();
    let integridade = entrada
        .get("integrity")
        .and_then(|i| i.as_str())
        .map(str::to_string);
    Some((versao, integridade))
}

/// Confere a instalação (TSR 7.5): as versões dos `package.json`
/// **instalados** têm de ser exatamente as fixadas, **e** cada pacote
/// tem de constar no `node_modules/.package-lock.json` com a mesma
/// versão e a **mesma integridade do lock fixado no repositório** —
/// prova de que o `npm ci` de fato rodou sobre o lock oficial, não que
/// alguém plantou a árvore (um lock interno forjado com as versões
/// certas e hash inventado não passa — BUG-04 do QA). Divergência,
/// ausência ou formato inválido é `VersaoDivergente` — a preparação não
/// é considerada feita.
pub fn conferir_instalacao(dir: &Path) -> Result<(), ErroDePreparacao> {
    // O lock fixado é a fonte da verdade das integridades esperadas. Se
    // o embutido não parsear (defeito de build), tudo falha fechado.
    let lock_fixo: Option<serde_json::Value> = serde_json::from_str(PACKAGE_LOCK).ok();
    let pares = [
        (
            "node_modules/@agentclientprotocol/claude-agent-acp/package.json",
            "@agentclientprotocol/claude-agent-acp",
            VERSAO_DO_ADAPTADOR,
        ),
        (
            "node_modules/@anthropic-ai/claude-agent-sdk/package.json",
            "@anthropic-ai/claude-agent-sdk",
            VERSAO_DO_SDK,
        ),
    ];
    for (relativo, pacote, esperada) in pares {
        let encontrada = versao_instalada(dir, relativo).unwrap_or_else(|| "ausente".to_string());
        if encontrada != esperada {
            return Err(ErroDePreparacao::VersaoDivergente {
                pacote,
                esperada,
                encontrada,
            });
        }
        let entrada = entrada_do_lock_interno(dir, pacote);
        let esperada_integridade = lock_fixo
            .as_ref()
            .and_then(|lock| integridade_esperada(lock, pacote));
        let confere = matches!(
            (&entrada, esperada_integridade.as_deref()),
            (Some((versao, Some(integridade))), Some(fixada))
                if versao == esperada && integridade == fixada
        );
        if !confere {
            let encontrada = match entrada {
                Some((versao, _)) if versao != esperada => {
                    format!("{versao} no lock interno")
                }
                Some((_, None)) => format!("{esperada} sem integridade no lock interno"),
                Some((_, Some(_))) => {
                    format!("{esperada} com integridade divergente do lock fixado")
                }
                None => "sem entrada no lock interno do npm".to_string(),
            };
            return Err(ErroDePreparacao::VersaoDivergente {
                pacote,
                esperada,
                encontrada,
            });
        }
    }
    Ok(())
}

/// Licenças proibidas (CA27): o produto é proprietário e não pode
/// distribuir código GPL nem AGPL. Casa qualquer campo `license` cujo
/// texto contenha "GPL" (cobre GPL, AGPL e LGPL) sem distinção de
/// maiúsculas.
fn licenca_proibida(licenca: &str) -> bool {
    licenca.to_uppercase().contains("GPL")
}

/// Junta os textos de licença de um valor de pacote, em qualquer forma
/// que o npm já emitiu (observação do QA): `license`/`licence` como
/// string, objeto `{ "type" | "name" }` ou lista — inclusive `licenses`,
/// a forma antiga. Recursivo para listas de objetos.
fn coletar_textos_de_licenca(valor: &serde_json::Value, textos: &mut Vec<String>) {
    match valor {
        serde_json::Value::String(texto) => textos.push(texto.clone()),
        serde_json::Value::Object(objeto) => {
            for chave in ["type", "name"] {
                if let Some(texto) = objeto.get(chave).and_then(|t| t.as_str()) {
                    textos.push(texto.to_string());
                }
            }
        }
        serde_json::Value::Array(itens) => {
            for item in itens {
                coletar_textos_de_licenca(item, textos);
            }
        }
        _ => {}
    }
}

/// Varre o `package-lock.json` e devolve os pacotes com licença
/// proibida (CA27). O teste do portão roda isto sobre o lock commitado
/// e exige lista vazia — se alguém atualizar o lock e entrar GPL, o
/// teste quebra antes do merge.
///
/// Falha fechada: um campo `license`/`licence`/`licenses` presente mas
/// sem texto reconhecível é reportado como "não conferido" — a trava
/// não deixa passar uma forma de licença que ela não sabe ler.
pub fn pacotes_com_licenca_proibida(lock: &str) -> Vec<String> {
    let Ok(valor) = serde_json::from_str::<serde_json::Value>(lock) else {
        return vec!["<lock inválido>".to_string()];
    };
    let mut proibidos = Vec::new();
    if let Some(pacotes) = valor.get("packages").and_then(|p| p.as_object()) {
        for (caminho, pacote) in pacotes {
            if caminho.is_empty() {
                continue; // a entrada da raiz não é pacote instalado
            }
            let mut presente = false;
            let mut textos = Vec::new();
            for chave in ["license", "licence", "licenses"] {
                if let Some(campo) = pacote.get(chave) {
                    presente = true;
                    coletar_textos_de_licenca(campo, &mut textos);
                }
            }
            if presente && textos.is_empty() {
                proibidos.push(format!("{caminho} (licença em formato não conferido)"));
                continue;
            }
            if let Some(licenca) = textos.iter().find(|t| licenca_proibida(t)) {
                proibidos.push(format!("{caminho} ({licenca})"));
            }
        }
    }
    proibidos
}

#[cfg(test)]
mod testes {
    use super::*;

    fn pasta_temporaria(nome: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "squad-adapters-prep-acp-{nome}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ))
    }

    #[test]
    fn manifestos_sao_os_do_repositorio_e_o_lock_fixa_as_versoes() {
        let dir = pasta_temporaria("manifestos");
        escrever_manifestos(&dir).expect("escreve");
        let package = fs::read_to_string(dir.join("package.json")).expect("package.json");
        assert!(package.contains("@agentclientprotocol/claude-agent-acp"));
        assert!(package.contains(VERSAO_DO_ADAPTADOR));
        let lock = fs::read_to_string(dir.join("package-lock.json")).expect("lock");
        assert!(lock.contains("\"integrity\""));
        assert!(lock.contains(VERSAO_DO_SDK));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn layout_do_diretorio_e_o_do_tsr() {
        let dados = Path::new("/dados");
        assert_eq!(
            diretorio_do_adaptador(dados),
            Path::new("/dados/harness/claude-code/0.115.1")
        );
    }

    #[test]
    fn script_tem_ambiente_limpo_e_ignore_scripts() {
        let dir = Path::new("/dados/harness/claude-code/0.115.1");
        let npm = Path::new("/opt/node/bin/npm");
        let texto = texto_do_script(dir, npm).expect("script");
        // env -i: nada do ambiente do dev passa; PATH traz o npm.
        assert!(texto.contains("env -i"));
        assert!(texto.contains("PATH=\"/opt/node/bin:/usr/bin:/bin:/usr/sbin:/sbin\""));
        assert!(texto.contains("npm ci --ignore-scripts"));
        // Nenhuma variável de credencial é montada pelo script.
        for nome in ["API_KEY", "TOKEN", "SECRET"] {
            assert!(!texto.contains(nome), "{nome} não devia estar no script");
        }
    }

    /// A integridade que o lock fixado do repositório registra para o
    /// pacote — a mesma que uma instalação real grava no lock interno.
    fn integridade_fixa(pacote: &str) -> String {
        let lock: serde_json::Value = serde_json::from_str(PACKAGE_LOCK).expect("lock fixo");
        integridade_esperada(&lock, pacote).expect("integridade do pacote no lock fixo")
    }

    /// O `node_modules` de uma instalação real: package.json dos dois
    /// pacotes mais o lock interno que só o `npm ci` grava — com as
    /// integridades que o lock fixado registra (BUG-04).
    fn plantar_instalacao(dir: &Path, versao_adaptador: &str, versao_sdk: &str, com_lock: bool) {
        let adaptador = dir.join("node_modules/@agentclientprotocol/claude-agent-acp");
        let sdk = dir.join("node_modules/@anthropic-ai/claude-agent-sdk");
        fs::create_dir_all(&adaptador).expect("cria adaptador");
        fs::create_dir_all(&sdk).expect("cria sdk");
        fs::write(
            adaptador.join("package.json"),
            format!("{{\"version\":\"{versao_adaptador}\"}}"),
        )
        .expect("package do adaptador");
        fs::write(
            sdk.join("package.json"),
            format!("{{\"version\":\"{versao_sdk}\"}}"),
        )
        .expect("package do sdk");
        if com_lock {
            escrever_lock_interno(
                dir,
                versao_adaptador,
                &integridade_fixa("@agentclientprotocol/claude-agent-acp"),
                versao_sdk,
                &integridade_fixa("@anthropic-ai/claude-agent-sdk"),
            );
        }
    }

    /// Grava o `node_modules/.package-lock.json` com versões e
    /// integridades arbitrárias — para os testes de forja.
    fn escrever_lock_interno(
        dir: &Path,
        versao_adaptador: &str,
        integridade_adaptador: &str,
        versao_sdk: &str,
        integridade_sdk: &str,
    ) {
        fs::write(
            dir.join("node_modules/.package-lock.json"),
            format!(
                "{{\"lockfileVersion\":3,\"packages\":{{\
                 \"node_modules/@agentclientprotocol/claude-agent-acp\":\
                 {{\"version\":\"{versao_adaptador}\",\"integrity\":\"{integridade_adaptador}\"}},\
                 \"node_modules/@anthropic-ai/claude-agent-sdk\":\
                 {{\"version\":\"{versao_sdk}\",\"integrity\":\"{integridade_sdk}\"}}}}}}"
            ),
        )
        .expect("lock interno");
    }

    #[test]
    fn conferir_instalacao_aprova_versoes_instaladas_exatas() {
        let dir = pasta_temporaria("confere-ok");
        plantar_instalacao(&dir, VERSAO_DO_ADAPTADOR, VERSAO_DO_SDK, true);
        conferir_instalacao(&dir).expect("confere");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn conferir_instalacao_reprova_node_modules_plantado_sem_lock_interno() {
        // BUG-02 (QA): package.json com as versões certas, mas sem o
        // `.package-lock.json` que só o npm grava — falha fechada.
        let dir = pasta_temporaria("confere-plantado");
        plantar_instalacao(&dir, VERSAO_DO_ADAPTADOR, VERSAO_DO_SDK, false);
        let erro = conferir_instalacao(&dir).expect_err("plantado reprova");
        let ErroDePreparacao::VersaoDivergente { encontrada, .. } = &erro else {
            panic!("esperava VersaoDivergente");
        };
        assert_eq!(encontrada, "sem entrada no lock interno do npm");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn conferir_instalacao_reprova_lock_interno_sem_integridade_ou_divergente() {
        let dir = pasta_temporaria("confere-lock-diverge");
        plantar_instalacao(&dir, VERSAO_DO_ADAPTADOR, VERSAO_DO_SDK, true);
        let integ_adaptador = integridade_fixa("@agentclientprotocol/claude-agent-acp");
        let integ_sdk = integridade_fixa("@anthropic-ai/claude-agent-sdk");

        // Versão divergente no lock interno.
        escrever_lock_interno(
            &dir,
            VERSAO_DO_ADAPTADOR,
            &integ_adaptador,
            "0.0.0",
            &integ_sdk,
        );
        assert!(matches!(
            conferir_instalacao(&dir),
            Err(ErroDePreparacao::VersaoDivergente { .. })
        ));
        // Entrada sem `integrity`.
        fs::write(
            dir.join("node_modules/.package-lock.json"),
            format!(
                "{{\"lockfileVersion\":3,\"packages\":{{\
                 \"node_modules/@agentclientprotocol/claude-agent-acp\":\
                 {{\"version\":\"{VERSAO_DO_ADAPTADOR}\"}},\
                 \"node_modules/@anthropic-ai/claude-agent-sdk\":\
                 {{\"version\":\"{VERSAO_DO_SDK}\",\"integrity\":\"{integ_sdk}\"}}}}}}"
            ),
        )
        .expect("lock interno");
        assert!(matches!(
            conferir_instalacao(&dir),
            Err(ErroDePreparacao::VersaoDivergente { .. })
        ));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn conferir_instalacao_reprova_integridade_forjada_no_lock_interno() {
        // BUG-04 (QA): versões certas, `integrity` inventada — antes
        // passava só por não ser vazia. Agora é comparada à do lock
        // fixado e falha fechado.
        let dir = pasta_temporaria("confere-lock-forjado");
        plantar_instalacao(&dir, VERSAO_DO_ADAPTADOR, VERSAO_DO_SDK, true);
        escrever_lock_interno(
            &dir,
            VERSAO_DO_ADAPTADOR,
            "sha512-FORJADO",
            VERSAO_DO_SDK,
            &integridade_fixa("@anthropic-ai/claude-agent-sdk"),
        );
        let erro = conferir_instalacao(&dir).expect_err("forjado reprova");
        let ErroDePreparacao::VersaoDivergente {
            pacote, encontrada, ..
        } = &erro
        else {
            panic!("esperava VersaoDivergente");
        };
        assert_eq!(*pacote, "@agentclientprotocol/claude-agent-acp");
        assert!(
            encontrada.contains("integridade divergente"),
            "{encontrada}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn conferir_instalacao_falha_fechada_em_divergencia_ou_ausencia() {
        // Sem nada instalado.
        let dir = pasta_temporaria("confere-ausente");
        fs::create_dir_all(&dir).expect("cria");
        assert!(matches!(
            conferir_instalacao(&dir),
            Err(ErroDePreparacao::VersaoDivergente { .. })
        ));
        // Adaptador certo, SDK divergente (com lock interno válido: a
        // divergência tem de ser apontada no package.json mesmo).
        plantar_instalacao(&dir, VERSAO_DO_ADAPTADOR, "0.3.999", true);
        let erro = conferir_instalacao(&dir).expect_err("diverge");
        let ErroDePreparacao::VersaoDivergente {
            pacote, encontrada, ..
        } = &erro
        else {
            panic!("esperava VersaoDivergente");
        };
        assert_eq!(*pacote, "@anthropic-ai/claude-agent-sdk");
        assert_eq!(encontrada, "0.3.999");
        let _ = fs::remove_dir_all(&dir);
    }

    // CA27 (T-14): o portão reprova GPL/AGPL no lock commitado. Este
    // teste é a regra — rodado por `cargo test` no portão.
    #[test]
    fn o_lock_commitado_nao_tem_licenca_gpl_nem_agpl() {
        let proibidos = pacotes_com_licenca_proibida(PACKAGE_LOCK);
        assert!(
            proibidos.is_empty(),
            "pacotes com licença proibida no lock: {proibidos:?}"
        );
    }

    #[test]
    fn a_varredura_reprova_gpl_agpl_e_lgpl() {
        let lock = r#"{"packages":{
            "node_modules/a": {"version":"1","license":"GPL-3.0"},
            "node_modules/b": {"version":"1","license":"AGPL-3.0-only"},
            "node_modules/c": {"version":"1","license":"LGPL-2.1"},
            "node_modules/d": {"version":"1","license":"MIT"},
            "node_modules/e": {"version":"1","license":"SEE LICENSE IN README.md"}
        }}"#;
        let proibidos = pacotes_com_licenca_proibida(lock);
        assert_eq!(proibidos.len(), 3, "{proibidos:?}");
        assert!(proibidos.iter().all(|p| !p.starts_with("node_modules/d")));
        assert!(proibidos.iter().all(|p| !p.starts_with("node_modules/e")));
    }

    #[test]
    fn a_varredura_reconhece_outras_formas_de_licenca_e_fecha_no_incerto() {
        // Observação do QA: `licence` (grafia), objeto e lista passavam.
        let lock = r#"{"packages":{
            "node_modules/a": {"version":"1","licence":"GPL-3.0"},
            "node_modules/b": {"version":"1","license":{"type":"AGPL-3.0"}},
            "node_modules/c": {"version":"1","licenses":[{"type":"MIT"},{"type":"LGPL-2.1"}]},
            "node_modules/d": {"version":"1","license":[{"name":"MIT"}]},
            "node_modules/e": {"version":"1","licenses":[{"type":"MIT"}]},
            "node_modules/f": {"version":"1","license":42}
        }}"#;
        let proibidos = pacotes_com_licenca_proibida(lock);
        assert!(
            proibidos.iter().any(|p| p.starts_with("node_modules/a")),
            "{proibidos:?}"
        );
        assert!(
            proibidos.iter().any(|p| p.starts_with("node_modules/b")),
            "{proibidos:?}"
        );
        assert!(
            proibidos.iter().any(|p| p.starts_with("node_modules/c")),
            "{proibidos:?}"
        );
        // Forma presente mas sem texto: falha fechada, não silêncio.
        assert!(
            proibidos
                .iter()
                .any(|p| p.contains("formato não conferido")),
            "{proibidos:?}"
        );
        assert_eq!(proibidos.len(), 4, "{proibidos:?}");
    }
}
