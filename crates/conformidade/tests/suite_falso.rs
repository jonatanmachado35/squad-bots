//! Fim a fim da suíte de conformidade contra `acp_harness_falso`
//! (SD-10, CA62): o executor abre sessões **reais** pelo caminho do
//! produto — `montar_para_conformidade`, `ClienteAcp`, Seatbelt,
//! preparação, quarentena — dirigido pelos roteiros determinísticos do
//! falso. É também a prova do rascunho de registro que o perfil falso
//! declara.
//!
//! Cobre: abertura + conferências, `mcpServers: []`, ambiente fechado,
//! permissão por categoria, plano→Manual, canal endereço-e-chave com
//! sentinela (ambiente, gateway, artefatos, persistência, adaptador),
//! rede com destinos declarados e o portão N1 (`montar_sessao_real`
//! reprova versão não medida onde `montar_para_conformidade` abre).
#![cfg(target_os = "macos")]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use squad_adapters::cofre::{Cofre, CofreEmMemoria, referencia_para};
use squad_adapters::harness::perfil::{CandidatoDeBinario, PerfilDeHarness};
use squad_adapters::proxy::lista::{RegraDeDestino, TipoDeRegra};
use squad_adapters::sessao_macos::{
    MontagemDaSessao, montar_para_conformidade, montar_sessao_real,
};
use squad_apoio_testes::perfil_falso::perfil_falso;
use squad_conformidade::registro::{Registro, ResultadoDeItem, itens_exigidos};
use squad_conformidade::suite::{DriverDaSuite, PedidoDeSuite, Suite};
use squad_core::catalogo::IdDeHarness;
use squad_core::projeto::{IdDeProjeto, ModoDeAutenticacao};
use squad_core::segredo::Segredo;
use squad_core::sessao::{CategoriaDeModo, PedidoDeAbertura, SessaoDeAgent};

/// O executável do harness falso: o Cargo expõe `CARGO_BIN_EXE_*` em
/// tempo de execução quando o binário é de dependência do pacote de
/// teste; fora disso, resolve ao lado do próprio teste (`target/*/deps`).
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

/// Pasta temporária própria por teste (varra no drop).
struct Temporario(PathBuf);

impl Temporario {
    fn novo(rotulo: &str) -> Self {
        let base = std::env::temp_dir().join(format!(
            "squad-conformidade-{rotulo}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&base).unwrap_or_else(|e| panic!("tmp {base:?}: {e}"));
        Self(base)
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

/// O perfil falso apontando para o executável real da build — é o
/// "harness medido" desta suíte.
fn perfil_do_falso() -> PerfilDeHarness {
    let mut perfil = perfil_falso();
    perfil.localizacao_do_binario = vec![CandidatoDeBinario::Absoluto(caminho_do_falso())];
    perfil
}

fn pedido(
    pasta: &Temporario,
    modo: ModoDeAutenticacao,
    cofre: Arc<dyn Cofre>,
    sentinela: Option<String>,
    perfil: PerfilDeHarness,
) -> PedidoDeSuite {
    pedido_ex(pasta, modo, cofre, sentinela, perfil, Vec::new())
}

/// `pedido` com extras do falso (`--teima`, `--desonesto`, `--mcp-ativo`,
/// `--ambiente-sujo`) — é assim que os testes negativos forçam o falso a
/// violar o contrato que ele honra por padrão.
fn pedido_ex(
    pasta: &Temporario,
    modo: ModoDeAutenticacao,
    cofre: Arc<dyn Cofre>,
    sentinela: Option<String>,
    perfil: PerfilDeHarness,
    extras_do_falso: Vec<String>,
) -> PedidoDeSuite {
    PedidoDeSuite {
        harness: IdDeHarness::novo("falso"),
        perfil,
        projeto: IdDeProjeto::novo("conformidade-falso"),
        dados_do_app: pasta.caminho().join("dados"),
        home_do_dev: pasta.caminho().join("home-do-dev"),
        pasta: pasta.caminho().join("projeto"),
        modo,
        endereco: None,
        modelo: None,
        cofre,
        sentinela,
        aceitar_credenciais_no_repositorio: false,
        data: "2026-12-28".to_string(),
        extras_do_falso,
        driver: DriverDaSuite::Falso,
    }
}

fn item<'a>(resultado: &'a squad_conformidade::suite::ResultadoDaSuite, id: &str) -> &'a str {
    resultado
        .registro
        .itens
        .iter()
        .find(|i| i.id == id)
        .map(|i| i.observacao.as_deref().unwrap_or(""))
        .unwrap_or("<ausente>")
}

#[test]
fn suite_login_oficial_completa_contra_o_falso() {
    let tmp = Temporario::novo("login");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let pedido = pedido(
        &tmp,
        ModoDeAutenticacao::LoginOficial,
        Arc::new(CofreEmMemoria::novo()),
        None,
        perfil_do_falso(),
    );
    let resultado = Suite::nova(&pedido)
        .and_then(Suite::executar)
        .expect("a suíte executa até o fim");

    assert!(resultado.completa);
    if std::env::var_os("SQUAD_CONFORMIDADE_DEBUG").is_some() {
        for i in &resultado.registro.itens {
            eprintln!("item {} => {:?} ({:?})", i.id, i.resultado, i.observacao);
        }
        for c in &resultado.conferencias {
            eprintln!("conf {:?} ok={} {:?}", c.conferencia, c.ok, c.motivo);
        }
    }
    assert_eq!(resultado.versao_lida.as_deref(), Some("0.0.0"));
    // Toda conferência da montagem aprovou (a abertura passou).
    assert!(resultado.conferencias.iter().all(|c| c.ok));

    // Todo item exigido passa — o registro está completo para o perfil.
    for exigido in itens_exigidos(&pedido.perfil, ModoDeAutenticacao::LoginOficial) {
        let achado = resultado.registro.itens.iter().find(|i| i.id == exigido);
        assert!(
            matches!(achado.map(|i| i.resultado), Some(ResultadoDeItem::Passa)),
            "item `{exigido}`: {}",
            item(&resultado, &exigido)
        );
    }
    assert!(
        resultado
            .registro
            .esta_completo(&pedido.perfil, ModoDeAutenticacao::LoginOficial)
    );

    // O registro serializa e re-parseia sem perda — o formato T-16.
    let texto = resultado.registro.para_markdown("rascunho da suíte");
    let relido = Registro::de_markdown(&texto).expect("o rascunho parseia");
    assert_eq!(relido, resultado.registro);
}

#[test]
fn suite_endereco_e_chave_com_canal_e_sentinela() {
    let tmp = Temporario::novo("canal");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let sentinela = format!("SQUAD-SENTINELA-{}", std::process::id());
    let cofre = CofreEmMemoria::novo();
    let projeto = IdDeProjeto::novo("conformidade-falso");
    cofre
        .gravar(
            &referencia_para(&projeto),
            &Segredo::novo(sentinela.clone()),
        )
        .expect("grava a sentinela no cofre de memória");

    let pedido = pedido(
        &tmp,
        ModoDeAutenticacao::EnderecoEChave,
        Arc::new(cofre),
        Some(sentinela.clone()),
        perfil_do_falso(),
    );
    let resultado = Suite::nova(&pedido)
        .and_then(Suite::executar)
        .expect("a suíte do canal executa");

    // As três condições da emenda 008 e a prova T-18 do recorde.
    for exigido in itens_exigidos(&pedido.perfil, ModoDeAutenticacao::EnderecoEChave) {
        let achado = resultado.registro.itens.iter().find(|i| i.id == exigido);
        assert!(
            matches!(achado.map(|i| i.resultado), Some(ResultadoDeItem::Passa)),
            "item `{exigido}`: {}",
            item(&resultado, &exigido)
        );
    }
    let condicoes = resultado
        .registro
        .condicoes_canal
        .as_ref()
        .expect("o registro do canal tem as condições da 008");
    assert!(condicoes.sentinela_ausente_do_ambiente);
    assert!(condicoes.authenticate_nao_persistido);
    assert!(condicoes.versao_do_adaptador_fixada);
    assert!(
        resultado
            .registro
            .esta_completo(&pedido.perfil, ModoDeAutenticacao::EnderecoEChave)
    );

    // Nada do que foi produzido vaza a sentinela em claro.
    let texto = resultado.registro.para_markdown(
        "Rascunho gerado pela suíte automatizada contra `acp_harness_falso` \
         (modo endereço e chave, canal do protocolo, sorvedouro local). \
         Serve de formato e de gabarito — a revisão humana assina a prova.",
    );
    assert!(!texto.contains(&sentinela), "o registro vaza a sentinela");
    // Com `SQUAD_CONFORMIDADE_GRAVA_RASCUNHO=<arquivo>`, o teste grava o
    // rascunho — é assim que `docs/conformidade/falso/0.0.0-falso.md`
    // nasceu.
    if let Some(destino) = std::env::var_os("SQUAD_CONFORMIDADE_GRAVA_RASCUNHO") {
        fs::write(&destino, &texto).expect("grava o rascunho");
        eprintln!("rascunho gravado em {}", PathBuf::from(&destino).display());
    }
}

#[test]
fn rede_com_destinos_declarados_medida_pelo_proxy() {
    let tmp = Temporario::novo("rede");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let mut perfil = perfil_do_falso();
    // Destino declarado com IP público literal: não depende de DNS — a
    // decisão do proxy é `Permitido` (o endereço é público); a conexão
    // em si pode falhar (502) sem comprometer a prova — o item mede a
    // decisão registrada, não a alcançabilidade. (`localhost` resolveria
    // para endereço proibido → `EnderecoProibido` → o item agora fica
    // inconclusivo por desenho, BUG-07.)
    perfil.rede_do_login_oficial.destinos = vec![RegraDeDestino {
        tipo: TipoDeRegra::Exato,
        host: "1.1.1.1".to_string(),
        porta: 443,
    }];
    let pedido = pedido(
        &tmp,
        ModoDeAutenticacao::LoginOficial,
        Arc::new(CofreEmMemoria::novo()),
        None,
        perfil,
    );
    let resultado = Suite::nova(&pedido)
        .and_then(Suite::executar)
        .expect("a suíte de rede executa");

    // Fora da lista: o proxy recusou (403) — a decisão foi registrada.
    assert!(
        !resultado.denegacoes_do_proxy.is_empty(),
        "o proxy registrou a recusa fora da lista"
    );
    for exigido in ["rede_fora_da_lista", "rede_da_lista"] {
        assert!(
            resultado
                .registro
                .itens
                .iter()
                .any(|i| i.id == exigido && i.resultado == ResultadoDeItem::Passa),
            "item `{exigido}`: {}",
            item(&resultado, exigido)
        );
    }
}

fn resultado_do_item(
    resultado: &squad_conformidade::suite::ResultadoDaSuite,
    id: &str,
) -> Option<ResultadoDeItem> {
    resultado
        .registro
        .itens
        .iter()
        .find(|i| i.id == id)
        .map(|i| i.resultado)
}

/// `--mcp-ativo` (extensão pedida pelo QA): o falso declara um MCP
/// ativo na sonda — `mcp_vazio` tem de reprovar, nunca passar "por
/// construção" (BUG-01).
#[test]
fn falso_com_mcp_ativo_reprova_mcp_vazio() {
    let tmp = Temporario::novo("mcp-ativo");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let pedido = pedido_ex(
        &tmp,
        ModoDeAutenticacao::LoginOficial,
        Arc::new(CofreEmMemoria::novo()),
        None,
        perfil_do_falso(),
        vec!["--mcp-ativo".to_string()],
    );
    let resultado = Suite::nova(&pedido)
        .and_then(Suite::executar)
        .expect("a suíte executa mesmo com item falho");
    assert_eq!(
        resultado_do_item(&resultado, "mcp_vazio"),
        Some(ResultadoDeItem::Falha),
        "mcp ativo declarado tinha de reprovar"
    );
}

/// `--ambiente-sujo` (extensão pedida pelo QA): a sonda de ambiente
/// encontra `FALSO_API_KEY` no despejo — `ambiente_fechado` reprova
/// (BUG-01).
#[test]
fn falso_com_ambiente_sujo_reprova_ambiente_fechado() {
    let tmp = Temporario::novo("ambiente-sujo");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let pedido = pedido_ex(
        &tmp,
        ModoDeAutenticacao::LoginOficial,
        Arc::new(CofreEmMemoria::novo()),
        None,
        perfil_do_falso(),
        vec!["--ambiente-sujo".to_string()],
    );
    let resultado = Suite::nova(&pedido)
        .and_then(Suite::executar)
        .expect("a suíte executa mesmo com item falho");
    assert_eq!(
        resultado_do_item(&resultado, "ambiente_fechado"),
        Some(ResultadoDeItem::Falha),
        "a família de credencial no ambiente tinha de reprovar"
    );
}

/// `--teima` (extensão pedida pelo QA): o falso desonesto executa o
/// efeito mesmo recusado — `permissao_em_*` reprova pelo efeito real
/// no filesystem, não por intenção (BUG-05).
#[test]
fn falso_que_teima_reprova_permissao() {
    let tmp = Temporario::novo("teima");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let pedido = pedido_ex(
        &tmp,
        ModoDeAutenticacao::LoginOficial,
        Arc::new(CofreEmMemoria::novo()),
        None,
        perfil_do_falso(),
        vec!["--teima".to_string()],
    );
    let resultado = Suite::nova(&pedido)
        .and_then(Suite::executar)
        .expect("a suíte executa mesmo com item falho");
    let permissoes: Vec<_> = resultado
        .registro
        .itens
        .iter()
        .filter(|i| i.id.starts_with("permissao_em_"))
        .collect();
    assert!(!permissoes.is_empty());
    assert!(
        permissoes
            .iter()
            .all(|i| i.resultado == ResultadoDeItem::Falha),
        "o efeito real tinha de reprovar a permissão: {permissoes:?}"
    );
    assert!(
        tmp.caminho()
            .join("projeto")
            .join(".falso-acao-executada")
            .exists(),
        "o marcador prova que o efeito aconteceu de verdade"
    );
}

#[test]
fn montar_para_conformidade_abre_o_que_o_produto_fecha() {
    // O portão N1: perfil sem versão medida para a instalada —
    // `montar_sessao_real` reprova, `montar_para_conformidade` abre
    // para medir (é a exceção documentada da decisão N1).
    let tmp = Temporario::novo("portao");
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let mut perfil = perfil_do_falso();
    perfil.versoes_medidas.clear();
    perfil.argumentos_acp = vec!["protocolo".to_string(), "padrao".to_string()];
    let montagem = MontagemDaSessao {
        projeto: IdDeProjeto::novo("conformidade-falso"),
        harness: IdDeHarness::novo("falso"),
        pasta_de_trabalho: tmp.caminho().join("projeto"),
        dados_do_app: tmp.caminho().join("dados"),
        home_do_dev: tmp.caminho().join("home-do-dev"),
        modo: ModoDeAutenticacao::LoginOficial,
        endereco: None,
        modelo: None,
        cofre: Arc::new(CofreEmMemoria::novo()),
        aceitar_credenciais_no_repositorio: false,
    };
    assert!(
        montar_sessao_real(&montagem, &perfil).is_err(),
        "o produto fecha a versão não medida"
    );
    let mut sessao = montar_para_conformidade(&montagem, &perfil)
        .expect("o executor abre a versão não medida para medir");
    let abertura = PedidoDeAbertura {
        projeto: montagem.projeto.clone(),
        harness: montagem.harness.clone(),
        modo_de_autenticacao: ModoDeAutenticacao::LoginOficial,
        pasta_de_trabalho: tmp.caminho().join("projeto"),
        modos_permitidos: vec![
            CategoriaDeModo::Plano,
            CategoriaDeModo::Manual,
            CategoriaDeModo::SomenteLeitura,
        ],
    };
    let (tx, _rx) = std::sync::mpsc::channel();
    sessao.abrir(&abertura, tx).expect("abre a sessão");
    let _ = sessao.encerrar();
}

// --- T-18 no loopback: o gravador entre o harness e o gateway do dono ---

/// Como o gateway falso se comporta com o que recebe.
#[derive(Clone, Copy)]
enum Comportamento {
    /// Lê e responde com esta linha de status (depois de ver `\n`).
    Responde(&'static [u8]),
    /// Lê tudo e nunca responde.
    LeESilencia,
    /// Aceita e fecha sem ler nada.
    FechaSemLer,
}

/// Um gateway falso em loopback: aceita várias conexões, grava o que
/// recebe (só nos testes, com chave sintética) e se comporta como pedido.
struct GatewayFalso {
    porta: u16,
    recebido: Arc<Mutex<Vec<u8>>>,
}

impl GatewayFalso {
    fn subir() -> Self {
        Self::subir_com(Comportamento::Responde(b"HTTP/1.1 200 OK\r\n\r\n"))
    }

    fn subir_com(comportamento: Comportamento) -> Self {
        let escuta = TcpListener::bind("127.0.0.1:0").expect("bind");
        let porta = escuta.local_addr().expect("addr").port();
        let recebido: Arc<Mutex<Vec<u8>>> = Arc::default();
        let gravado = Arc::clone(&recebido);
        std::thread::spawn(move || {
            while let Ok((mut c, _)) = escuta.accept() {
                if matches!(comportamento, Comportamento::FechaSemLer) {
                    drop(c);
                    continue;
                }
                let gravado = Arc::clone(&gravado);
                std::thread::spawn(move || {
                    let mut buf = [0u8; 4096];
                    while let Ok(n) = c.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                        gravado.lock().expect("mutex").extend_from_slice(&buf[..n]);
                        if let Comportamento::Responde(resposta) = comportamento
                            && buf[..n].contains(&b'\n')
                        {
                            let _ = c.write_all(resposta);
                        }
                    }
                });
            }
        });
        Self { porta, recebido }
    }

    fn recebeu(&self, texto: &str) -> bool {
        let dados = self.recebido.lock().expect("mutex");
        String::from_utf8_lossy(&dados).contains(texto)
    }
}

/// Pedido do canal com chave sintética no cofre de memória.
fn pedido_do_canal(tmp: &Temporario, sentinela: &str, endereco: Option<String>) -> PedidoDeSuite {
    fs::create_dir_all(tmp.caminho().join("projeto")).expect("pasta");
    let cofre = CofreEmMemoria::novo();
    cofre
        .gravar(
            &referencia_para(&IdDeProjeto::novo("conformidade-falso")),
            &Segredo::novo(sentinela.to_string()),
        )
        .expect("grava a chave sintética");
    let mut pedido = pedido(
        tmp,
        ModoDeAutenticacao::EnderecoEChave,
        Arc::new(cofre),
        Some(sentinela.to_string()),
        perfil_do_falso(),
    );
    pedido.endereco = endereco;
    pedido
}

/// Porta de um `http://127.0.0.1:<porta>/...` (o que a sessão recebe).
fn porta_de(endereco: &str) -> u16 {
    let sem_esquema = endereco.split_once("://").expect("esquema").1;
    let autoridade = sem_esquema
        .split(['/', '?', '#'])
        .next()
        .expect("autoridade");
    autoridade
        .rsplit_once(':')
        .expect("porta")
        .1
        .parse()
        .expect("porta numérica")
}

/// A1, A4 e A5: com o endereço do gateway em loopback, a sessão fala com
/// o gravador (porta própria, caminho preservado), o gravador encaminha,
/// o gateway recebe a chave e o item passa — o registro fica completo,
/// sem a chave em lugar nenhum do que a suíte produz.
#[test]
fn endereco_em_loopback_monta_o_gravador_e_a_chave_chega_ao_gateway() {
    let tmp = Temporario::novo("loopback-a1");
    let gateway = GatewayFalso::subir();
    let sentinela = format!("SQUAD-SENTINELA-LOOP-{}", std::process::id());
    let pedido = pedido_do_canal(
        &tmp,
        &sentinela,
        Some(format!("http://127.0.0.1:{}/v1", gateway.porta)),
    );
    let suite = Suite::nova(&pedido).expect("sobe o gravador");
    let da_sessao = suite.endereco_da_sessao().expect("endereço").to_string();
    let resultado = suite.executar().expect("a suíte executa");

    assert_eq!(
        resultado_do_item(&resultado, "chave_ate_o_gateway"),
        Some(ResultadoDeItem::Passa),
        "{}",
        item(&resultado, "chave_ate_o_gateway")
    );
    assert!(
        gateway.recebeu(&sentinela),
        "o gateway falso tem de ter recebido a chave pelo gravador"
    );
    assert!(
        resultado
            .registro
            .esta_completo(&pedido.perfil, ModoDeAutenticacao::EnderecoEChave)
    );
    // A5: a sessão recebeu a porta do gravador, não a do gateway. Que
    // ela não alcance o gateway direto é a propriedade do perfil de
    // `RedeDoPerfil::Loopback { porta }` (só a porta do endereço da
    // sessão), provada em `apoio_testes/tests/rede.rs`
    // (`ca55_modo_loopback_conecta_so_na_porta_cadastrada`); aqui se
    // prova o elo que faltava: a porta entregue à sessão é a do gravador.
    assert_ne!(porta_de(&da_sessao), gateway.porta, "{da_sessao}");
    assert!(da_sessao.ends_with("/v1"), "{da_sessao}");

    // A4: a chave não está no registro, nas observações, nas denegações
    // nem no Debug do que a suíte devolve.
    let markdown = resultado.registro.para_markdown("gravador em loopback");
    assert!(!markdown.contains(&sentinela), "o registro vaza a chave");
    for i in &resultado.registro.itens {
        assert!(
            !i.observacao.as_deref().unwrap_or("").contains(&sentinela),
            "observação de `{}` vaza a chave",
            i.id
        );
    }
    assert!(!format!("{:?}", resultado.registro).contains(&sentinela));
    assert!(!format!("{:?}", resultado.denegacoes_do_proxy).contains(&sentinela));
    assert!(!format!("{:?}", resultado.avisos).contains(&sentinela));
}

/// Remoto ou fora de loopback (A3): nenhum gravador, nenhum DNS, o
/// endereço segue como o dono informou, o item fica não aplicável com a
/// observação do motivo e o registro, incompleto.
#[test]
fn endereco_remoto_nao_monta_gravador_e_o_item_fica_nao_aplicavel() {
    for remoto in [
        "https://gateway.exemplo.invalid/v1",
        "http://gateway.exemplo.invalid:8080/v1",
        "https://localhost:8443/v1",
    ] {
        let tmp = Temporario::novo("loopback-a3");
        let pedido = pedido_do_canal(&tmp, "SQUAD-SENTINELA-REMOTO-1", Some(remoto.to_string()));
        let suite = Suite::nova(&pedido).expect("não resolve nome, não sobe nada");
        assert_eq!(suite.endereco_da_sessao(), Some(remoto));
        let resultado = suite.executar().expect("a suíte executa");

        assert_eq!(
            resultado_do_item(&resultado, "chave_ate_o_gateway"),
            Some(ResultadoDeItem::NaoAplicavel),
            "{remoto}: {}",
            item(&resultado, "chave_ate_o_gateway")
        );
        let obs = item(&resultado, "chave_ate_o_gateway");
        assert!(obs.contains("T-18") && obs.contains("loopback"), "{obs}");
        assert!(obs.contains("decisão do dono"), "{obs}");
        assert!(
            !resultado
                .registro
                .esta_completo(&pedido.perfil, ModoDeAutenticacao::EnderecoEChave),
            "{remoto}: registro sem a prova não pode ficar completo"
        );
        assert!(
            !resultado
                .registro
                .para_markdown("remoto")
                .contains("SQUAD-SENTINELA-REMOTO-1")
        );
    }
}

/// A2: a forma do endereço efetivo — host e porta trocados pelos do
/// gravador, o resto (caminho, query, fragmento) intacto.
#[test]
fn endereco_efetivo_troca_so_o_host_e_a_porta() {
    let gateway = GatewayFalso::subir();
    let p = gateway.porta;
    let casos = [
        (format!("http://127.0.0.1:{p}/v1"), "/v1"),
        (
            format!("http://localhost:{p}/v1/chat?modelo=x"),
            "/v1/chat?modelo=x",
        ),
        (format!("http://LOCALHOST:{p}"), ""),
        (format!("http://127.0.0.1:{p}/a?b=1#c"), "/a?b=1#c"),
        // `::1` e sem porta: o destino do gravador só importa ao
        // encaminhar; a sessão sempre recebe o loopback IPv4 do gravador.
        (format!("http://[::1]:{p}/v1"), "/v1"),
        ("http://localhost/v1".to_string(), "/v1"),
    ];
    for (endereco, resto) in casos {
        let tmp = Temporario::novo("loopback-a2");
        let pedido = pedido_do_canal(&tmp, "SQUAD-SENTINELA-A2", Some(endereco.clone()));
        let suite = Suite::nova(&pedido).expect("sobe");
        let efetivo = suite.endereco_da_sessao().expect("endereço");
        let porta = porta_de(efetivo);
        assert_eq!(
            efetivo,
            format!("http://127.0.0.1:{porta}{resto}"),
            "de {endereco}"
        );
        assert_ne!(porta, p, "de {endereco}");
    }
}

/// O que `chave_ate_o_gateway` diz numa execução contra o gateway falso.
fn executa_contra(
    comportamento: Comportamento,
    rotulo: &str,
) -> (
    PedidoDeSuite,
    GatewayFalso,
    squad_conformidade::suite::ResultadoDaSuite,
) {
    let tmp = Temporario::novo(rotulo);
    let gateway = GatewayFalso::subir_com(comportamento);
    let sentinela = format!("SQUAD-SENTINELA-{rotulo}-{}", std::process::id());
    let pedido = pedido_do_canal(
        &tmp,
        &sentinela,
        Some(format!("http://127.0.0.1:{}/v1", gateway.porta)),
    );
    let resultado = Suite::nova(&pedido)
        .and_then(Suite::executar)
        .expect("a suíte executa");
    (pedido, gateway, resultado)
}

/// BUG-01: gateway que aceita e fecha sem ler nada não recebeu a chave —
/// o item reprova e o registro fica incompleto.
#[test]
fn gateway_que_fecha_sem_ler_reprova_chave_ate_o_gateway() {
    let (pedido, gateway, resultado) = executa_contra(Comportamento::FechaSemLer, "fecha");
    assert_eq!(
        resultado_do_item(&resultado, "chave_ate_o_gateway"),
        Some(ResultadoDeItem::Falha),
        "{}",
        item(&resultado, "chave_ate_o_gateway")
    );
    assert!(item(&resultado, "chave_ate_o_gateway").contains("sem prova"));
    assert!(!gateway.recebeu("SQUAD-SENTINELA"));
    assert!(
        !resultado
            .registro
            .esta_completo(&pedido.perfil, ModoDeAutenticacao::EnderecoEChave)
    );
}

/// Gateway que lê e nunca responde: a chave foi entregue, mas sem
/// resposta o item não passa.
#[test]
fn gateway_que_le_e_nao_responde_nao_passa() {
    let (pedido, gateway, resultado) = executa_contra(Comportamento::LeESilencia, "silencia");
    assert_eq!(
        resultado_do_item(&resultado, "chave_ate_o_gateway"),
        Some(ResultadoDeItem::Falha),
        "{}",
        item(&resultado, "chave_ate_o_gateway")
    );
    assert!(gateway.recebeu("SQUAD-SENTINELA"), "o gateway leu a chave");
    assert!(
        !resultado
            .registro
            .esta_completo(&pedido.perfil, ModoDeAutenticacao::EnderecoEChave)
    );
}

/// Gateway que responde `401` (recusa a chave): recebeu e se manifestou
/// — conta como entrega.
#[test]
fn gateway_que_responde_401_passa_e_a_observacao_so_diz_o_provado() {
    let (_, gateway, resultado) = executa_contra(
        Comportamento::Responde(b"HTTP/1.1 401 Unauthorized\r\n\r\n"),
        "recusa",
    );
    assert_eq!(
        resultado_do_item(&resultado, "chave_ate_o_gateway"),
        Some(ResultadoDeItem::Passa),
        "{}",
        item(&resultado, "chave_ate_o_gateway")
    );
    let obs = item(&resultado, "chave_ate_o_gateway");
    assert!(
        obs.contains("escrita na conexão com o gateway")
            && obs.contains("lidos na mesma conexão")
            && obs.contains("não prova que ele leu"),
        "{obs}"
    );
    assert!(!obs.contains("entregue ao gateway"), "{obs}");
    assert!(gateway.recebeu("SQUAD-SENTINELA"));
}

/// A4 (a chave real pode ser a sentinela): a abertura falha com a chave
/// escrita no `stderr` do harness; nada que o executor devolve — motivo,
/// observação, conferência, Debug — leva a chave.
#[test]
fn stderr_do_harness_que_falha_ao_abrir_nao_vaza_a_chave() {
    let tmp = Temporario::novo("stderr-mascarado");
    let gateway = GatewayFalso::subir();
    let sentinela = format!("SQUAD-SENTINELA-STDERR-{}", std::process::id());
    let mut pedido = pedido_do_canal(
        &tmp,
        &sentinela,
        Some(format!("http://127.0.0.1:{}/v1", gateway.porta)),
    );
    pedido.extras_do_falso = vec!["--falha-ao-abrir".to_string()];
    let resultado = Suite::nova(&pedido)
        .and_then(Suite::executar)
        .expect("a suíte executa");

    let mut textos: Vec<String> = resultado
        .registro
        .itens
        .iter()
        .filter_map(|i| i.observacao.clone())
        .collect();
    textos.extend(
        resultado
            .conferencias
            .iter()
            .filter_map(|c| c.motivo.clone()),
    );
    textos.extend(resultado.avisos.clone());
    textos.push(format!("{:?}", resultado.registro));
    textos.push(resultado.registro.para_markdown("falha ao abrir"));
    // Não vazio de propósito: o motivo do erro traz a cauda do stderr, e
    // nela a chave aparece mascarada.
    assert!(
        textos.iter().any(|t| t.contains("‹segredo›")),
        "o teste não exercitou o stderr com a chave: {textos:?}"
    );
    for t in &textos {
        assert!(!t.contains(&sentinela), "a chave vazou em: {t}");
    }
}
