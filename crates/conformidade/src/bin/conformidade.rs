//! `conformidade` — o executor da suíte de conformidade (CA62, SD-10).
//!
//! Binário manual, nunca parte do app: mede um harness/versão/modo pela
//! [`squad_conformidade::suite`] e produz o registro em
//! `docs/conformidade/<harness>/<versao>.md` (sempre rascunho — a prova
//! só vale depois de revisto). Execuções com credencial ou login reais
//! são atos coordenados, com o dono presente.
//!
//! ## Confirmações (não contornáveis)
//!
//! - `--confirma-credenciais-no-repositorio` (CA42): exigida quando a
//!   detecção encontra credencial suspeita no repositório da pasta —
//!   sem ela a execução nem começa.
//! - `--confirma-uso-da-chave` (CA41): exigida no modo endereço e
//!   chave — a sentinela é gravada e apagada no cofre do sistema sob a
//!   referência do projeto da suíte; o aviso diz isso explicitamente.
//! - `--confirma-loopback-amplo` (CA55/pergunta 8): exigida quando o
//!   perfil declara `loopback_amplo` (OpenCode) — a exceção medida é
//!   reconhecida pelo operador.
//!
//! Uso:
//! ```sh
//! conformidade --harness <claude|opencode|devin> --projeto <id> \
//!     --pasta <dir> --dados-app <dir> --home <dir> \
//!     --modo <login-oficial|endereco-e-chave> [--endereco <url>] \
//!     [--confirma-*] [--gravar] [--raiz <repo>]
//! ```

use std::fmt::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_os = "macos")]
use squad_adapters::cofre::{CofreDoSistema, referencia_para};
#[cfg(target_os = "macos")]
use squad_adapters::git_local::credencial as credencial_repo;
use squad_adapters::harness::{claude_code, devin, opencode};
use squad_core::catalogo::IdDeHarness;
use squad_core::projeto::{IdDeProjeto, ModoDeAutenticacao};

#[cfg(target_os = "macos")]
use squad_conformidade::suite::{DriverDaSuite, PedidoDeSuite, Suite};

fn uso() -> String {
    "uso: conformidade --harness <claude|opencode|devin> --projeto <id> \
     --pasta <dir> --dados-app <dir> --home <dir> \
     --modo <login-oficial|endereco-e-chave> [--endereco <url>] \
     [--confirma-credenciais-no-repositorio] [--confirma-uso-da-chave] \
     [--confirma-loopback-amplo] [--gravar] [--raiz <repo>]\n\
     ou: conformidade --conferir-registros [--raiz <repo>]  (portão N1; portátil)"
        .to_string()
}

fn argumento(args: &[String], nome: &str) -> Result<Option<String>, String> {
    Ok(args.windows(2).find(|w| w[0] == nome).map(|w| w[1].clone()))
}

fn obrigatorio(args: &[String], nome: &str) -> Result<String, String> {
    argumento(args, nome)?.ok_or_else(uso)
}

/// `AAAA-MM-DD` de agora (civil a partir dos dias da época — sem
/// dependência de calendário).
fn data_de_hoje() -> String {
    let dias = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0) as i64;
    // Algoritmo civil de Howard Hinnant (dias → ano/mês/dia).
    let z = dias + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let ano = if m <= 2 { y + 1 } else { y };
    format!("{ano:04}-{m:02}-{d:02}")
}

/// Sentinela única da execução: texto legível, sem relação com nenhum
/// segredo real — ela existe só para ser vista (T-18/CA60).
fn sentinela_da_execucao() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    format!("SQUAD-SENTINELA-{}-{nanos:x}", std::process::id())
}

#[cfg(target_os = "macos")]
fn rodar(args: &[String]) -> Result<ExitCode, String> {
    let nome = argumento(args, "--harness")?.ok_or_else(uso)?;
    let (id_do_harness, perfil) = match nome.as_str() {
        "claude" | "claude-code" => (
            IdDeHarness::novo("claude-code"),
            claude_code::perfil_de_claude_code(),
        ),
        "opencode" => (
            IdDeHarness::novo("opencode"),
            opencode::perfil_de_opencode(),
        ),
        "devin" => (IdDeHarness::novo("devin"), devin::perfil_de_devin()),
        _ => return Err(uso()),
    };
    let perfil = perfil.map_err(|e| format!("perfil embutido inválido: {e}"))?;
    let projeto = IdDeProjeto::novo(&obrigatorio(args, "--projeto")?);
    let pasta = PathBuf::from(obrigatorio(args, "--pasta")?);
    let dados_app = PathBuf::from(obrigatorio(args, "--dados-app")?);
    let home = PathBuf::from(obrigatorio(args, "--home")?);
    let modo = match obrigatorio(args, "--modo")?.as_str() {
        "login-oficial" => ModoDeAutenticacao::LoginOficial,
        "endereco-e-chave" => ModoDeAutenticacao::EnderecoEChave,
        _ => return Err(uso()),
    };
    let endereco = argumento(args, "--endereco")?;
    let gravar = args.iter().any(|a| a == "--gravar");
    let raiz = argumento(args, "--raiz")?
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let confirma_repo = args
        .iter()
        .any(|a| a == "--confirma-credenciais-no-repositorio");
    let confirma_chave = args.iter().any(|a| a == "--confirma-uso-da-chave");
    let confirma_loopback = args.iter().any(|a| a == "--confirma-loopback-amplo");

    // --- confirmações (não contornáveis) -------------------------------

    // CA55/pergunta 8 da spec: o loopback amplo é a exceção medida do
    // OpenCode — quem executa reconhece explicitamente.
    let rede = perfil.rede_para(modo);
    if rede.loopback_amplo && !confirma_loopback {
        return Err(
            "o perfil declara `loopback_amplo` (localhost em qualquer porta — a \
             exceção medida do OpenCode). Repita com --confirma-loopback-amplo \
             para reconhecer a exceção."
                .to_string(),
        );
    }

    // CA42: credencial suspeita no repositório — lista os achados por
    // tipo/escopo (nunca valores) e exige a confirmação.
    let git_vazio = dados_app.join("conformidade-gitconfig-vazio");
    std::fs::write(&git_vazio, "").map_err(|e| format!("gitconfig vazio: {e}"))?;
    let deteccao = credencial_repo::detectar_credenciais(&pasta, &git_vazio)
        .map_err(|e| format!("detecção de credenciais: {e}"))?;
    if deteccao.tem_achados() && !confirma_repo {
        let mut lista = String::new();
        if let credencial_repo::ResultadoDaDeteccao::Detectado { achados } = &deteccao {
            for a in achados {
                let _ = writeln!(lista, "  - {:?} ({:?})", a.tipo, a.escopo);
            }
        }
        return Err(format!(
            "credencial suspeita no repositório (CA42):\n{lista}\n\
             Revise os achados; para prosseguir mesmo assim repita com \
             --confirma-credenciais-no-repositorio."
        ));
    }

    // CA41: o modo endereço e chave grava e apaga a sentinela no cofre
    // do sistema sob a referência do projeto da suíte — o operador
    // reconhece que o cofre real é tocado.
    let sentinela = if modo == ModoDeAutenticacao::EnderecoEChave {
        if !confirma_chave {
            return Err(format!(
                "o modo endereço e chave grava uma sentinela no cofre do sistema \
                 sob a referência do projeto `{projeto}` e a apaga ao fim. \
                 Repita com --confirma-uso-da-chave para reconhecer."
            ));
        }
        Some(sentinela_da_execucao())
    } else {
        None
    };

    // O cofre real: a sentinela entra por `gravar` e sai por `apagar` —
    // nada do dono é tocado (o projeto da suíte é dedicado).
    let cofre = Arc::new(CofreDoSistema);
    if let Some(s) = &sentinela {
        use squad_adapters::cofre::Cofre;
        let referencia = referencia_para(&projeto);
        cofre
            .gravar(&referencia, &squad_core::segredo::Segredo::novo(s))
            .map_err(|e| format!("não gravou a sentinela no cofre: {e}"))?;
    }
    let limpeza_do_cofre = {
        let cofre = Arc::clone(&cofre);
        let projeto = projeto.clone();
        let tem_sentinela = sentinela.is_some();
        move || {
            if tem_sentinela {
                use squad_adapters::cofre::Cofre;
                let _ = cofre.apagar(&referencia_para(&projeto));
            }
        }
    };

    let pedido = PedidoDeSuite {
        harness: id_do_harness.clone(),
        perfil,
        projeto,
        dados_do_app: dados_app,
        home_do_dev: home,
        pasta,
        modo,
        endereco,
        cofre,
        sentinela,
        aceitar_credenciais_no_repositorio: confirma_repo,
        data: data_de_hoje(),
        destino_do_recorde: None,
        extras_do_falso: Vec::new(),
        driver: DriverDaSuite::Real,
    };
    let resultado = Suite::nova(&pedido)
        .and_then(|s| s.executar())
        .map_err(|e| e.to_string());
    limpeza_do_cofre();
    let resultado = resultado?;

    println!("# suíte de conformidade");
    println!(
        "harness={} versao={:?}",
        id_do_harness.como_str(),
        resultado.versao_lida
    );
    for c in &resultado.conferencias {
        println!("conferencia {:?} ok={} {:?}", c.conferencia, c.ok, c.motivo);
    }
    for i in &resultado.registro.itens {
        println!(
            "item {} -> {} {}",
            i.id,
            i.resultado,
            i.observacao.as_deref().unwrap_or("")
        );
    }
    for d in &resultado.denegacoes_do_proxy {
        println!("proxy|{d}");
    }

    let completo = resultado
        .registro
        .esta_completo(&pedido.perfil, pedido.modo);
    if gravar {
        // BUG-09: o nome do arquivo vem da **mesma função** que o
        // portão usa para conferir — perfil com dois modos utilizáveis
        // exige `<v>-<modo>.md`; com um só, `<v>.md`. Impossível gravar
        // num caminho que o portão não lê.
        let medida_base = squad_adapters::harness::perfil::VersaoMedida {
            versao: resultado.registro.versao.clone(),
            registro: format!(
                "docs/conformidade/{}/{}.md",
                id_do_harness.como_str(),
                resultado.registro.versao
            ),
            modos: Vec::new(),
        };
        let caminhos =
            squad_conformidade::registro::caminhos_exigidos(&pedido.perfil, &medida_base);
        let relativo = caminhos
            .iter()
            .find(|(m, _)| *m == pedido.modo)
            .map(|(_, c)| c.clone())
            .or_else(|| caminhos.first().map(|(_, c)| c.clone()))
            .unwrap_or_else(|| medida_base.registro.clone());
        let destino = raiz.join(relativo);
        let notas = if completo {
            "Registro gerado pelo executor `conformidade`. Revise antes de \
             confiar: a versão só abre sessão com este arquivo completo e \
             declarado no perfil."
        } else {
            "RASCUNHO — itens falhos ou ausentes: esta versão NÃO abre \
             sessão enquanto o registro não estiver completo."
        };
        if let Some(dir) = destino.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("mkdir: {e}"))?;
        }
        std::fs::write(&destino, resultado.registro.para_markdown(notas))
            .map_err(|e| format!("gravar {}: {e}", destino.display()))?;
        println!("registro={}", destino.display());
    }
    Ok(if completo {
        ExitCode::SUCCESS
    } else {
        println!("registro INCOMPLETO — a versão não é liberada");
        ExitCode::FAILURE
    })
}

#[cfg(not(target_os = "macos"))]
fn rodar(_args: &[String]) -> Result<ExitCode, String> {
    Err(
        "o executor de conformidade só roda no macOS (a sessão que ele mede é Seatbelt)"
            .to_string(),
    )
}

/// `--conferir-registros --raiz <repo>`: o portão de versão (N1/T-16) —
/// confere **todos** os perfis do catálogo contra `docs/conformidade` da
/// raiz. Portátil (não abre sessão); é o passo que `portao.sh` e o CI
/// chamam. Saída: uma linha por falha; código 0 = todos os perfis
/// liberados (incluindo o estado sem versões medidas).
fn conferir_registros(args: &[String]) -> Result<ExitCode, String> {
    let raiz = PathBuf::from(argumento(args, "--raiz")?.unwrap_or_else(|| ".".to_string()));
    let mut falhas = Vec::new();
    for (nome, perfil) in [
        ("claude-code", claude_code::perfil_de_claude_code()),
        ("opencode", opencode::perfil_de_opencode()),
        ("devin", devin::perfil_de_devin()),
    ] {
        let perfil = perfil.map_err(|e| format!("perfil embutido de {nome} inválido: {e}"))?;
        for falha in squad_conformidade::registro::conferir_perfil(&perfil, &raiz) {
            falhas.push(format!("[{nome}] {falha}"));
        }
    }
    if falhas.is_empty() {
        println!(
            "conformidade: todos os perfis liberados (registros completos ou nenhuma versão medida)"
        );
        Ok(ExitCode::SUCCESS)
    } else {
        for f in &falhas {
            eprintln!("conformidade: {f}");
        }
        eprintln!(
            "conformidade: {} falha(s) — versões não liberadas",
            falhas.len()
        );
        Ok(ExitCode::FAILURE)
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let resultado = if args.iter().any(|a| a == "--conferir-registros") {
        conferir_registros(&args)
    } else {
        rodar(&args)
    };
    match resultado {
        Ok(codigo) => codigo,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}
