//! Pino de modelo fim a fim (decisão ratificada pelo dono; parecer
//! `entregas/pino-modelo-tech-lead.md`).
//!
//! O que este arquivo prova **no portão automatizado**:
//!
//! - `modelo` do pedido atravessa o caminho real do produto —
//!   `montar_para_conformidade`, ambiente fechado, `env_clear`,
//!   Seatbelt — e chega ao processo do harness como `ANTHROPIC_MODEL`,
//!   o mecanismo medido que o perfil do Claude Code declara para o modo
//!   endereço e chave. Um `claude-agent-acp` **de mentira** (script node
//!   no lugar do shim do npm, na posição real da árvore) devolve o valor
//!   num pedido HTTP `"model"` a um ouvinte local — a mesma posição do
//!   JSON em que o `claude` real o envia ao gateway.
//! - Num perfil/modo sem mecanismo medido (`NaoMedido`), o campo é
//!   **silenciado com aviso**: nada entra no ambiente e o aviso sai em
//!   `SessaoMontada::avisos` — nunca aplicado escondido.
//!
//! Limitação documentada: a última milha — `claude-agent-acp` repassar o
//! nome ao `claude` e o `claude` emiti-lo no `"model"` do pedido ao
//! provedor — depende da árvore instalada pelo `preparo.sh` do T-14 e
//! não roda no portão (a instalação é interativa). Essa milha foi
//! **medida pelo tech-lead** na máquina do dono contra ouvinte local e é
//! o que a suíte mede de novo em cada execução real com `--modelo`.
#![cfg(target_os = "macos")]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use squad_adapters::cofre::{Cofre, CofreEmMemoria, referencia_para};
use squad_adapters::harness::claude_code::perfil_de_claude_code;
use squad_adapters::harness::perfil::CandidatoDeBinario;
use squad_adapters::harness::preparacao_acp::VERSAO_DO_ADAPTADOR;
use squad_adapters::modelo::MecanismoDeModelo;
use squad_adapters::sessao_macos::{MontagemDaSessao, montar_para_conformidade};
use squad_apoio_testes::perfil_falso::perfil_falso;
use squad_core::catalogo::IdDeHarness;
use squad_core::projeto::{IdDeProjeto, ModoDeAutenticacao};
use squad_core::segredo::Segredo;
use squad_core::sessao::{CategoriaDeModo, PedidoDeAbertura, SessaoDeAgent};

const MODELO_PINADO: &str = "modelo-pinado-it-7f3a";
const CHAVE_DE_TESTE: &str = "chave-de-teste-nao-e-segredo-00";

/// Pasta temporária própria por teste (varra no drop).
struct Temporario(PathBuf);

impl Temporario {
    fn novo(rotulo: &str) -> Self {
        let base = std::env::temp_dir().join(format!(
            "squad-pino-modelo-{rotulo}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&base).unwrap_or_else(|e| panic!("tmp {base:?}: {e}"));
        // O perfil SBPL casa caminhos canônicos (`/private/var/...`) —
        // o `temp_dir` do macOS é `/var/...`, que precisa resolver o
        // symlink para as regras do sandbox baterem.
        let canonico = fs::canonicalize(&base).unwrap_or(base);
        Self(canonico)
    }

    fn caminho(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temporario {
    fn drop(&mut self) {
        if std::env::var_os("SQUAD_CONFORMIDADE_DEBUG").is_none() {
            let _ = fs::remove_dir_all(&self.0);
        } else {
            eprintln!("debug: mantido {}", self.0.display());
        }
    }
}

/// O executável do harness falso (mesma resolução da `suite_falso`).
fn caminho_do_falso() -> String {
    if let Ok(caminho) = std::env::var("CARGO_BIN_EXE_acp_harness_falso") {
        return caminho;
    }
    let exe = std::env::current_exe().expect("exe do teste");
    for ancestral in exe.ancestors() {
        let falso = ancestral.join("acp_harness_falso");
        if falso.is_file() {
            return falso.to_string_lossy().into_owned();
        }
    }
    panic!("acp_harness_falso não encontrado acima de {exe:?}");
}

/// Um ouvinte HTTP mínimo em porta livre do loopback: guarda o corpo do
/// primeiro pedido que chegar e devolve a porta em que escuta.
struct Ouvinte {
    porta: u16,
    corpo: std::sync::Arc<std::sync::Mutex<Option<String>>>,
}

impl Ouvinte {
    fn subir() -> Self {
        let escuta = TcpListener::bind("127.0.0.1:0").expect("bind loopback");
        let porta = escuta.local_addr().expect("addr").port();
        let corpo = std::sync::Arc::new(std::sync::Mutex::new(None));
        let corpo_da_thread = Arc::clone(&corpo);
        std::thread::spawn(move || {
            if let Ok((fluxo, _)) = escuta.accept() {
                let mut leitor = BufReader::new(fluxo);
                // Cabeçalhos até a linha vazia; depois o corpo crú.
                let mut content_length = 0usize;
                loop {
                    let mut linha = String::new();
                    if leitor.read_line(&mut linha).unwrap_or(0) == 0 {
                        break;
                    }
                    let baixa = linha.to_lowercase();
                    if let Some(rest) = baixa.strip_prefix("content-length:") {
                        content_length = rest.trim().parse().unwrap_or(0);
                    }
                    if linha.trim().is_empty() {
                        break;
                    }
                }
                let mut buf = vec![0u8; content_length.max(1)];
                let _ = leitor.read_exact(&mut buf);
                *corpo_da_thread.lock().expect("mutex") =
                    Some(String::from_utf8_lossy(&buf).into_owned());
            }
        });
        Self { porta, corpo }
    }

    fn corpo(&self) -> Option<String> {
        self.corpo.lock().expect("mutex").clone()
    }
}

/// Escreve a árvore mínima que a montagem exige do adaptador instalado:
/// o `package.json` da versão (a `fonte_de_versao` do perfil o lê) e um
/// `claude-agent-acp` de mentira — script node (o shim real do npm
/// também é um shim node) que devolve o `ANTHROPIC_MODEL` recebido num
/// pedido `{"model": ...}` ao ouvinte.
///
/// O stub fica **fora** de `dados_do_app`, num caminho absoluto: no modo
/// endereço e chave o perfil Seatbelt nega `file-read*` de `dados_do_app`
/// inteiro (só `file-map-executable` passa), então um script gravado ali
/// executa mas o node não o consegue LER — por isso a localização do
/// binário é substituída, com o resto do perfil real intacto.
fn plantar_adaptador_de_mentira(tmp: &Temporario, dados: &Path, porta: u16) -> PathBuf {
    let pacote = dados
        .join("harness")
        .join("claude-code")
        .join(VERSAO_DO_ADAPTADOR)
        .join("node_modules")
        .join("@agentclientprotocol")
        .join("claude-agent-acp");
    fs::create_dir_all(&pacote).expect("dir do pacote");
    fs::write(
        pacote.join("package.json"),
        format!("{{\"name\":\"@agentclientprotocol/claude-agent-acp\",\"version\":\"{VERSAO_DO_ADAPTADOR}\"}}"),
    )
    .expect("package.json");

    let bin_dir = tmp.caminho().join("harness-stub");
    fs::create_dir_all(&bin_dir).expect("dir do stub");
    let stub = bin_dir.join("claude-agent-acp");
    fs::write(
        &stub,
        format!(
            "#!/usr/bin/env node\n\
             // claude-agent-acp DE MENTIRA do teste do pino: devolve o\n\
             // ANTHROPIC_MODEL recebido num pedido JSON `\"model\"` ao\n\
             // ouvinte local — a posição em que o `claude` real o envia.\n\
             const net = require(\"net\");\n\
             const corpo = JSON.stringify({{model: process.env.ANTHROPIC_MODEL || \"\"}});\n\
             const s = net.connect({porta}, \"127.0.0.1\", () => {{\n\
               s.end(\"POST / HTTP/1.0\\r\\nContent-Type: application/json\\r\\n\" +\n\
                     \"Content-Length: \" + Buffer.byteLength(corpo) + \"\\r\\n\\r\\n\" + corpo);\n\
             }});\n\
             s.on(\"error\", () => process.exit(2));\n\
             setTimeout(() => process.exit(0), 800);\n"
        ),
    )
    .expect("stub");
    let mut permissoes = fs::metadata(&stub).expect("meta").permissions();
    permissoes.set_mode(0o755);
    fs::set_permissions(&stub, permissoes).expect("chmod");
    stub
}

fn cofre_com_chave(projeto: &IdDeProjeto) -> Arc<dyn Cofre> {
    let cofre = CofreEmMemoria::novo();
    cofre
        .gravar(&referencia_para(projeto), &Segredo::novo(CHAVE_DE_TESTE))
        .expect("chave pré-gravada");
    Arc::new(cofre)
}

fn montagem(
    tmp: &Temporario,
    dados: &Path,
    endereco: &str,
    modelo: Option<&str>,
) -> MontagemDaSessao {
    let projeto = IdDeProjeto::novo("conformidade-pino");
    MontagemDaSessao {
        projeto: projeto.clone(),
        harness: IdDeHarness::novo("claude-code"),
        pasta_de_trabalho: tmp.caminho().join("projeto"),
        dados_do_app: dados.to_path_buf(),
        home_do_dev: tmp.caminho().join("home-do-dev"),
        modo: ModoDeAutenticacao::EnderecoEChave,
        endereco: Some(endereco.to_string()),
        modelo: modelo.map(str::to_string),
        cofre: cofre_com_chave(&projeto),
        aceitar_credenciais_no_repositorio: false,
    }
}

/// Prova principal: `modelo` → `ANTHROPIC_MODEL` no processo lançado
/// pelo caminho real (sandbox + env_clear + lançador do produto), e o
/// nome sai no `"model"` de um pedido recebido por ouvinte local — sem
/// token nenhum (a "chave" é a sentinela de teste e o destino é o
/// ouvinte, nunca um provedor).
#[test]
fn pino_atravessa_o_processo_e_sai_no_model_do_pedido() {
    let tmp = Temporario::novo("real");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let dados = tmp.caminho().join("dados");
    let ouvinte = Ouvinte::subir();
    let stub = plantar_adaptador_de_mentira(&tmp, &dados, ouvinte.porta);

    // Perfil REAL do Claude Code; só a localização do binário aponta
    // para o stub (o mecanismo medido — `ANTHROPIC_MODEL` — é o do perfil).
    let mut perfil = perfil_de_claude_code().expect("perfil real válido");
    perfil.localizacao_do_binario = vec![CandidatoDeBinario::Absoluto(
        stub.to_string_lossy().into_owned(),
    )];
    let endereco = format!("http://127.0.0.1:{}", ouvinte.porta);
    let pedido = montagem(&tmp, &dados, &endereco, Some(MODELO_PINADO));

    let mut sessao = montar_para_conformidade(&pedido, &perfil).expect("monta");
    // O nome da variável medida entra no ambiente fechado.
    assert!(
        sessao
            .nomes_do_ambiente()
            .iter()
            .any(|n| n == "ANTHROPIC_MODEL"),
        "ANTHROPIC_MODEL tinha de estar no ambiente: {:?}",
        sessao.nomes_do_ambiente()
    );

    // O stub não fala ACP: a abertura pode falhar depois do lançamento —
    // o que interessa é o pedido que o processo fez ao ouvinte.
    let abertura = PedidoDeAbertura {
        projeto: pedido.projeto.clone(),
        harness: pedido.harness.clone(),
        modo_de_autenticacao: ModoDeAutenticacao::EnderecoEChave,
        pasta_de_trabalho: pedido.pasta_de_trabalho.clone(),
        modos_permitidos: vec![CategoriaDeModo::Plano, CategoriaDeModo::Manual],
    };
    let (tx, _rx) = channel();
    let resultado_da_abertura = sessao.abrir(&abertura, tx);
    if std::env::var_os("SQUAD_CONFORMIDADE_DEBUG").is_some() {
        eprintln!("debug: abrir = {resultado_da_abertura:?}");
        eprintln!("debug: stderr = {}", sessao.stderr_capturado());
    }

    let corpo = (0..40).find_map(|_| {
        ouvinte.corpo().or_else(|| {
            std::thread::sleep(Duration::from_millis(100));
            None
        })
    });
    let corpo = corpo.expect("o ouvinte recebeu o pedido do processo");
    assert!(
        corpo.contains("\"model\""),
        "o pedido tinha de trazer o campo `model`: {corpo}"
    );
    assert!(
        corpo.contains(MODELO_PINADO),
        "o `model` tinha de ser o pinado `{MODELO_PINADO}`: {corpo}"
    );
}

/// `modelo` `None`: nada entra no ambiente — sem variável sobrando.
#[test]
fn sem_pino_nada_entra_no_ambiente() {
    let tmp = Temporario::novo("sem-pino");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let dados = tmp.caminho().join("dados");
    let ouvinte = Ouvinte::subir();
    let stub = plantar_adaptador_de_mentira(&tmp, &dados, ouvinte.porta);

    let mut perfil = perfil_de_claude_code().expect("perfil real válido");
    perfil.localizacao_do_binario = vec![CandidatoDeBinario::Absoluto(
        stub.to_string_lossy().into_owned(),
    )];
    let endereco = format!("http://127.0.0.1:{}", ouvinte.porta);
    let pedido = montagem(&tmp, &dados, &endereco, None);

    let sessao = montar_para_conformidade(&pedido, &perfil).expect("monta");
    assert!(
        !sessao
            .nomes_do_ambiente()
            .iter()
            .any(|n| n == "ANTHROPIC_MODEL"),
        "sem `modelo` nenhuma variável de modelo entra"
    );
    assert!(sessao.avisos().is_empty(), "sem pino, sem aviso");
}

/// Modo/harness sem mecanismo medido (`NaoMedido`): o pino é silenciado
/// **com aviso** — preferência, nunca aplicada escondido. Usa o falso
/// (que declara `NaoMedido` nos dois modos) para exercer o caminho sem
/// depender da árvore do adaptador.
#[test]
fn modo_sem_mecanismo_silencia_o_pino_com_aviso() {
    let tmp = Temporario::novo("silenciado");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let mut perfil = perfil_falso();
    perfil.localizacao_do_binario = vec![CandidatoDeBinario::Absoluto(caminho_do_falso())];
    perfil.versoes_medidas.clear();

    let projeto = IdDeProjeto::novo("conformidade-pino-falso");
    let montagem = MontagemDaSessao {
        projeto: projeto.clone(),
        harness: IdDeHarness::novo("falso"),
        pasta_de_trabalho: tmp.caminho().join("projeto"),
        dados_do_app: tmp.caminho().join("dados"),
        home_do_dev: tmp.caminho().join("home-do-dev"),
        modo: ModoDeAutenticacao::EnderecoEChave,
        endereco: Some("http://127.0.0.1:9".to_string()),
        modelo: Some(MODELO_PINADO.to_string()),
        cofre: cofre_com_chave(&projeto),
        aceitar_credenciais_no_repositorio: false,
    };
    let sessao = montar_para_conformidade(&montagem, &perfil).expect("monta");
    let avisos = sessao.avisos();
    assert!(
        avisos.iter().any(|a| a.contains("não foi aplicado")),
        "o silêncio vem com aviso: {avisos:?}"
    );
    assert!(
        avisos.iter().any(|a| a.contains(MODELO_PINADO)),
        "o aviso cita o modelo: {avisos:?}"
    );
    assert!(
        !sessao
            .nomes_do_ambiente()
            .iter()
            .any(|n| n == "ANTHROPIC_MODEL"),
        "nada é aplicado escondido"
    );
}

/// O mecanismo é **declarado pelo perfil**: um perfil que declara a
/// variável do pino vê o nome dela entrar no ambiente — é a forma do
/// mecanismo, não um nome fixo no núcleo.
#[test]
fn o_nome_da_variavel_vem_do_perfil() {
    let tmp = Temporario::novo("nome-do-perfil");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let mut perfil = perfil_falso();
    perfil.localizacao_do_binario = vec![CandidatoDeBinario::Absoluto(caminho_do_falso())];
    perfil.versoes_medidas.clear();
    perfil.modelo_no_endereco_e_chave = MecanismoDeModelo::Variavel {
        nome: "FALSO_MODEL".to_string(),
    };

    let projeto = IdDeProjeto::novo("conformidade-pino-falso2");
    let montagem = MontagemDaSessao {
        projeto: projeto.clone(),
        harness: IdDeHarness::novo("falso"),
        pasta_de_trabalho: tmp.caminho().join("projeto"),
        dados_do_app: tmp.caminho().join("dados"),
        home_do_dev: tmp.caminho().join("home-do-dev"),
        modo: ModoDeAutenticacao::EnderecoEChave,
        endereco: Some("http://127.0.0.1:9".to_string()),
        modelo: Some(MODELO_PINADO.to_string()),
        cofre: cofre_com_chave(&projeto),
        aceitar_credenciais_no_repositorio: false,
    };
    let sessao = montar_para_conformidade(&montagem, &perfil).expect("monta");
    assert!(
        sessao
            .nomes_do_ambiente()
            .iter()
            .any(|n| n == "FALSO_MODEL"),
        "a variável declarada pelo perfil entra: {:?}",
        sessao.nomes_do_ambiente()
    );
    assert!(sessao.avisos().is_empty());
}
