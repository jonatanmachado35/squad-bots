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
//!   chave — o aviso diz explicitamente que a chave real pré-gravada no
//!   cofre sob a referência do projeto da suíte será usada e apagada ao
//!   fim (ou, sem entrada, uma sentinela gerada é gravada e apagada).
//!
//! ## A credencial do modo endereço e chave
//!
//! Um gateway real **valida a chave**: a sentinela fabricada falha na
//! autenticação e nenhum item corre. Por isso o operador pré-grava a
//! chave real no cofre sob a referência do projeto da suíte, com prompt
//! interativo escondido — a chave nunca passa por histórico de shell,
//! argumento de processo, variável de ambiente ou arquivo:
//!
//! ```sh
//! security add-generic-password -s squad-bots -a "chave:v1:<id-do-projeto>" -w
//! ```
//!
//! **O `--projeto` tem de começar por `conformidade-`** (trava
//! estrutural, BUG-02 do QA): o cadastro do app reserva esse prefixo,
//! então a referência `chave:v1:conformidade-*` nunca pode ser a
//! credencial de um projeto real — o executor nunca usa nem apaga a
//! chave de produção de um projeto do dono por id colidido.
//!
//! Com a entrada presente, o executor usa a chave real como credencial
//! **e** como alvo da varredura T-18/CA60, e apaga a entrada ao fim por
//! guarda RAII (cobre `panic!` e erro) — ela não sobra no cofre, e uma
//! falha de remoção é reportada, nunca engolida. Sem entrada, gera e
//! grava a sentinela falsa (cobre gateways que não validam — o caso de
//! teste) e também a apaga ao fim. Nunca: chave por argumento de CLI,
//! variável de ambiente, arquivo ou exibida em qualquer saída.
//!
//! **Resíduo em interrupção:** Ctrl-C ou kill encerram o processo sem
//! rodar o `Drop` da guarda — a entrada pode sobrar no cofre. Nesse
//! caso, remova-a manualmente:
//!
//! ```sh
//! security delete-generic-password -s squad-bots -a "chave:v1:<id-do-projeto>"
//! ```
//!
//! ## O endereço (`--endereco`) e a prova T-18
//!
//! No modo endereço e chave o executor sobe um gravador (recorde)
//! pass-through em loopback entre o harness e o gateway: ele só conta
//! quantas vezes a chave passou, sem guardar conteúdo, e é a prova de
//! que a chave chegou ao gateway.
//!
//! - **sem `--endereco`**: o gravador encaminha a um sorvedouro local
//!   (só serve a gateway que não valida a chave);
//! - **`--endereco http://` em loopback** (`localhost`, `127.0.0.1`,
//!   `::1`): o gravador encaminha ao gateway informado e a sessão recebe
//!   o endereço do gravador (mesmo caminho, query e fragmento);
//! - **qualquer outro endereço** (remoto, `https://`): nenhum gravador é
//!   montado, `chave_ate_o_gateway` fica "não aplicável" e o registro
//!   fica incompleto — o T-18 só vale no loopback; a prova do modo remoto
//!   aguarda decisão do dono.
//!
//! ## O pino de modelo (`--modelo`)
//!
//! `--modelo <nome>` informa o modelo da execução (não é segredo — pode
//! vir por argumento). O nome chega ao processo **só** pelo mecanismo
//! medido do perfil para o modo — hoje `ANTHROPIC_MODEL` no Claude Code
//! endereço e chave; nos demais modos/harnesses o campo é silenciado com
//! aviso no stderr, nunca aplicado escondido. Quando aplicado, o modelo
//! vai ao registro como parte do ambiente medido.
//! - `--confirma-loopback-amplo` (CA55/pergunta 8): exigida quando o
//!   perfil declara `loopback_amplo` (OpenCode) — a exceção medida é
//!   reconhecida pelo operador.
//!
//! Uso:
//! ```sh
//! conformidade --harness <claude|opencode|devin> --projeto conformidade-<id> \
//!     --pasta <dir> --dados-app <dir> --home <dir> \
//!     --modo <login-oficial|endereco-e-chave> [--endereco <url>] \
//!     [--modelo <nome>] [--confirma-*] [--gravar] [--raiz <repo>]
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
     [--modelo <nome>] \
     [--confirma-credenciais-no-repositorio] [--confirma-uso-da-chave] \
     [--confirma-loopback-amplo] [--gravar] [--raiz <repo>]\n\
     ou: conformidade --conferir-registros [--raiz <repo>]  (portão N1; portátil)\n\
     o --projeto TEM de começar por `conformidade-` (o prefixo é reservado \
     no cadastro do app — a referência da suíte nunca colide com a \
     credencial de um projeto real).\n\
     no modo endereço e chave, para gateway que valida a chave, pré-grave a \
     chave real no cofre (comando):\n\
       security add-generic-password -s squad-bots -a \"chave:v1:<id-do-projeto>\" -w\n\
     (o -w sem valor abre um prompt escondido — a chave não vai a shell, \
     argumento, ambiente ou arquivo; o executor a usa e a apaga ao fim. \
     Se a execução for interrompida por Ctrl-C/kill a entrada pode sobrar: \
     remova com `security delete-generic-password -s squad-bots -a \
     \"chave:v1:<id-do-projeto>\"`)"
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
    // BUG-02 (trava estrutural): o executor só toca o cofre sob ids do
    // prefixo reservado `conformidade-` — o cadastro do app recusa esse
    // prefixo, então `chave:v1:conformidade-*` jamais é a credencial de
    // um projeto real. Sem a trava, `--projeto <id-real>` faria o
    // executor usar e APAGAR a chave de produção daquele projeto.
    if !projeto
        .como_str()
        .starts_with(squad_core::projeto::PREFIXO_RESERVADO_DE_CONFORMIDADE)
    {
        return Err(format!(
            "o --projeto `{projeto}` não é um projeto da suíte: o executor só \
             aceita ids com o prefixo reservado `{}` (ex.: conformidade-{}). \
             Projetos reais nunca usam esse prefixo — é o que impede a \
             referência do cofre da suíte de colidir com a credencial de um \
             projeto do dono.",
            squad_core::projeto::PREFIXO_RESERVADO_DE_CONFORMIDADE,
            id_do_harness.como_str()
        ));
    }
    let pasta = PathBuf::from(obrigatorio(args, "--pasta")?);
    let dados_app = PathBuf::from(obrigatorio(args, "--dados-app")?);
    let home = PathBuf::from(obrigatorio(args, "--home")?);
    let modo = match obrigatorio(args, "--modo")?.as_str() {
        "login-oficial" => ModoDeAutenticacao::LoginOficial,
        "endereco-e-chave" => ModoDeAutenticacao::EnderecoEChave,
        _ => return Err(uso()),
    };
    let endereco = argumento(args, "--endereco")?;
    // `--modelo`: nome de modelo é preferência, não segredo — argumento
    // de linha de comando é o caminho aceitável. A mesma regra de forma
    // do cadastro (spec 001) vale aqui.
    let modelo = argumento(args, "--modelo")?;
    if let Some(modelo) = modelo.as_deref()
        && !squad_core::projeto::sob_demanda::modelo_e_valido(modelo)
    {
        return Err("o --modelo não pode ficar vazio nem ter caractere de controle".to_string());
    }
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

    // CA41: o modo endereço e chave toca o cofre real sob a referência
    // do projeto da suíte — a chave real pré-gravada é usada e apagada
    // ao fim (ou a sentinela gerada, sem entrada). O operador reconhece
    // explicitamente.
    let cofre: Arc<dyn squad_adapters::cofre::Cofre> = Arc::new(CofreDoSistema);
    let sentinela = if modo == ModoDeAutenticacao::EnderecoEChave {
        if !confirma_chave {
            return Err(format!(
                "o modo endereço e chave usa a chave real pré-gravada no cofre \
                 do sistema sob a referência do projeto `{projeto}` — e a apaga \
                 ao fim (sem entrada, grava e apaga uma sentinela gerada). \
                 Para pré-gravar: `security add-generic-password -s squad-bots \
                 -a \"{}\" -w` (prompt escondido). \
                 Repita com --confirma-uso-da-chave para reconhecer.",
                referencia_para(&projeto)
            ));
        }
        let referencia = referencia_para(&projeto);
        let (valor, origem) =
            squad_conformidade::credencial::resolver(&*cofre, &referencia, sentinela_da_execucao)
                .map_err(|e| format!("não resolveu a credencial no cofre: {e}"))?;
        match origem {
            squad_conformidade::credencial::OrigemDaCredencial::PreGravada => eprintln!(
                "cofre: usando a chave real pré-gravada sob `{referencia}` — \
                 apagada ao fim da execução"
            ),
            squad_conformidade::credencial::OrigemDaCredencial::SentinelaGerada => eprintln!(
                "cofre: sem chave pré-gravada sob `{referencia}` — sentinela gerada \
                 gravada e apagada ao fim (só serve a gateway que não valida)"
            ),
        }
        Some(valor)
    } else {
        None
    };
    // BUG-01: a limpeza do cofre é RAII — o `Drop` da guarda apaga a
    // referência em qualquer saída desta função (sucesso, erro, panic),
    // reporta falha no stderr e confere `EntradaInexistente`. Ctrl-C ou
    // kill não rodam `Drop`: o resíduo possível está no texto de uso.
    let _guarda_do_cofre = if sentinela.is_some() {
        Some(squad_conformidade::credencial::GuardaDeLimpeza::nova(
            Arc::clone(&cofre),
            referencia_para(&projeto),
        ))
    } else {
        None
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
        modelo,
        cofre,
        sentinela,
        aceitar_credenciais_no_repositorio: confirma_repo,
        data: data_de_hoje(),
        extras_do_falso: Vec::new(),
        driver: DriverDaSuite::Real,
    };
    let resultado = Suite::nova(&pedido)
        .and_then(|s| s.executar())
        .map_err(|e| e.to_string());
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
    for a in &resultado.avisos {
        eprintln!("aviso: {a}");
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
