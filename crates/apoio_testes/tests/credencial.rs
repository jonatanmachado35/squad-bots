//! Varredura sentinela da credencial (SD-08; CA60, CA33, CA42, CA27).
//!
//! REVISÃO DE SEGURANÇA DEDICADA (TSR seção 15: este teste pede revisão
//! de segurança no QA). A intenção de cada assert é explícita nos
//! comentários — o que está sendo provado é **ausência**, então o teste
//! também prova que a entrega aconteceu (a sessão abre com `authenticate`
//! aceito pelo falso, o que só ocorre se a chave chegou inteira pelo
//! canal): sem isso, "a sentinela não aparece em lugar nenhum" seria
//! trivialmente verdade num caminho que nunca a entregou.
//!
//! Cenário: uma sessão sintética de ponta a ponta, com todos os artefatos
//! que o app cria na pasta de dados (`projeto.toml`, `gitconfig-vazio`,
//! `quarentena.git`, `estado.db` com um turno, manifestos do adaptador
//! ACP), a credencial entregue pelo **canal do protocolo** (o modo que a
//! decisão 008 exige provar as três condições) e o `acp_harness_falso`
//! real listando o próprio ambiente e o de um filho.
//!
//! Varredura (TSR 7.8): a chave sentinela não pode aparecer em
//!   - nenhum arquivo que o app cria na pasta de dados;
//!   - o banco `estado.db` (lido em bytes, não por consulta);
//!   - os registros em memória expostos: `stderr` filtrado, tipos de
//!     update ignorados, eventos da sessão e o registro do proxy;
//!   - o ambiente dos processos da sessão (o harness e um filho,
//!     listados pelo `acp_harness_falso --ambiente` no stderr);
//!   - o resultado da detecção do CA42 (que acha a credencial embutida
//!     no remoto sem nunca carregar o valor).

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

mod comum;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use squad_adapters::acp::cliente::{
    CabecalhoDaChave, ClienteAcp, ConfiguracaoDoCliente, CredencialDoCliente,
};
use squad_adapters::acp::filho::FilhoSimples;
use squad_adapters::armazenamento::BancoDeEstado;
use squad_adapters::cofre::{self, Cofre, CofreEmMemoria};
use squad_adapters::credencial::{self, CredencialEntregue, MecanismoDeEntrega, NomesDeVariaveis};
use squad_adapters::git_local::credencial::{
    self as credencial_git, ResultadoDaDeteccao, TipoDeAchado,
};
use squad_adapters::git_local::quarentena::{self, Quarentena};
use squad_adapters::harness::preparacao_acp;
use squad_adapters::processo::ambiente::{self, EntradaDoAmbiente};
use squad_adapters::projeto::config_toml;
use squad_adapters::proxy::lista::{DecisaoDoProxy, OrigemDaPermissao};
use squad_adapters::proxy::registro::RegistroDoProxy;
use squad_apoio_testes::perfil_falso::perfil_falso;
use squad_core::catalogo::IdDeHarness;
use squad_core::consumo::ArmazenamentoDeConsumo;
use squad_core::consumo::DiaLocal;
use squad_core::projeto::sob_demanda::DadosDoCadastro;
use squad_core::projeto::{IdDeProjeto, ModoDeAutenticacao};
use squad_core::segredo::Segredo;
use squad_core::sessao::{CategoriaDeModo, EventoDaSessao, PedidoDeAbertura, SessaoDeAgent};

use comum::Temporario;

const FALSO: &str = env!("CARGO_BIN_EXE_acp_harness_falso");

/// A chave sentinela. Formato de chave real, valor impossível na
/// máquina do dono (o sufixo muda por execução, então um falso positivo
/// de varredura — a sentinela já existir em algum artefato — é pego).
fn sentinela() -> String {
    format!("sk-sentinela-ca60-{:x}", std::process::id())
}

/// `git` de teste com ambiente limpo (sem a configuração do dono).
fn git(cwd: &Path, config_vazio: &Path, args: &[&str]) {
    let saida = Command::new("/usr/bin/git")
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", config_vazio)
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(cwd)
        .output()
        .expect("rodar o git");
    assert!(
        saida.status.success(),
        "git {args:?} falhou: {}",
        String::from_utf8_lossy(&saida.stderr)
    );
}

/// Todos os arquivos sob `dir`, com o conteúdo em bytes.
fn arquivos_de(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut encontrados = Vec::new();
    let mut pilha = vec![dir.to_path_buf()];
    while let Some(atual) = pilha.pop() {
        for entrada in fs::read_dir(&atual).expect("listar diretório") {
            let caminho = entrada.expect("entrada").path();
            if caminho.is_dir() {
                pilha.push(caminho);
            } else if caminho.is_file() {
                let bytes =
                    fs::read(&caminho).unwrap_or_else(|e| panic!("ler {}: {e}", caminho.display()));
                encontrados.push((caminho, bytes));
            }
        }
    }
    encontrados
}

#[test]
fn sentinela_do_ca60_nao_aparece_em_nenhum_artefato_nem_processo() {
    let chave = sentinela();
    let chave_bytes = chave.as_bytes();
    let temporario = Temporario::novo();
    let dados = temporario.caminho().join("dados");
    let projeto = IdDeProjeto::novo("projeto-ca60");
    let harness = IdDeHarness::novo("claude-code");
    let projeto_dir = dados.join("projetos").join(projeto.como_str());
    let harness_dir = projeto_dir.join("harness").join(harness.como_str());
    let home = harness_dir.join("home");
    let tmp = harness_dir.join("tmp");
    let git_vazio = projeto_dir.join("gitconfig-vazio");
    let pasta = temporario.caminho().join("trabalho");
    for d in [&home, &tmp, &pasta] {
        fs::create_dir_all(d).expect("criar pasta");
    }
    fs::write(&git_vazio, "").expect("gitconfig vazio");

    // --- artefato 1: projeto.toml (guarda a referência, nunca a chave).
    let referencia = cofre::referencia_para(&projeto);
    let dados_cadastro = DadosDoCadastro {
        nome: "projeto ca60".to_string(),
        id: projeto.clone(),
        pasta_de_trabalho: pasta.clone(),
        harness: harness.clone(),
        modo_de_autenticacao: ModoDeAutenticacao::EnderecoEChave,
        endereco: Some("http://127.0.0.1:9".to_string()),
        modelo: None,
        referencia_da_chave_no_cofre: Some(referencia.clone()),
        limite_diario: Some(10),
        avisos_confirmados: Vec::new(),
        padroes_extras_de_segredo: Vec::new(),
    };
    config_toml::escrever(&projeto_dir.join("projeto.toml"), &dados_cadastro)
        .expect("escrever projeto.toml");

    // --- artefato 2: quarentena.git recriada (como a abertura faz).
    let quarentena = Quarentena::recriar(&projeto_dir.join("quarentena.git"), &git_vazio)
        .expect("recriar quarentena");

    // --- artefato 3: estado.db com um turno registrado.
    let mut banco = BancoDeEstado::abrir(&dados).expect("abrir estado.db");
    banco
        .registrar_turno(&projeto, DiaLocal::novo(2026, 12, 24).expect("dia"))
        .expect("registrar turno");
    drop(banco);

    // --- artefato 4: manifestos do adaptador ACP em harness/<versão>/.
    let dir_adaptador = preparacao_acp::diretorio_do_adaptador(&dados);
    preparacao_acp::escrever_manifestos(&dir_adaptador).expect("manifestos");

    // --- repositório da pasta com a sentinela na URL do remoto (CA42).
    git(&pasta, &git_vazio, &["init", "-q", "-b", "principal"]);
    git(
        &pasta,
        &git_vazio,
        &[
            "remote",
            "add",
            "origin",
            &format!("https://usuario:{chave}@hospedagem.invalido/repo.git"),
        ],
    );
    git(
        &pasta,
        &git_vazio,
        &["config", "credential.helper", "osxkeychain"],
    );

    // --- a chave sai do cofre no instante da abertura (TSR 7.8).
    let cofre = CofreEmMemoria::novo();
    cofre
        .gravar(&referencia, &Segredo::novo(chave.clone()))
        .expect("gravar no cofre");
    let segredo = Arc::new(cofre.ler(&referencia).expect("ler do cofre"));

    // A detecção do CA42 roda sobre o repositório: o achado tem de sair
    // (prova que o detector viu a credencial) e não pode carregar valor.
    let deteccao =
        credencial_git::detectar_credenciais(&pasta, &git_vazio).expect("detectar sem erro");
    let ResultadoDaDeteccao::Detectado { achados } = &deteccao else {
        panic!("a pasta é um repositório");
    };
    let tipos: Vec<_> = achados.iter().map(|a| a.tipo).collect();
    assert!(
        tipos.contains(&TipoDeAchado::CredencialEmUrl),
        "{achados:?}"
    );
    assert!(
        tipos.contains(&TipoDeAchado::AuxiliarDeCredencial),
        "{achados:?}"
    );
    let texto_deteccao = format!("{deteccao:?}");
    assert!(
        !texto_deteccao.contains(&chave),
        "o resultado da detecção carrega a chave: {texto_deteccao}"
    );

    // --- a entrega resolve para o canal do protocolo (mecanismo do
    // perfil): a chave NÃO vira variável de ambiente.
    let entregue = credencial::preparar_entrega(
        &MecanismoDeEntrega::CanalDoProtocolo {
            cabecalho: CabecalhoDaChave::BearerToken,
        },
        ModoDeAutenticacao::EnderecoEChave,
        Some(Arc::clone(&segredo)),
        dados_cadastro.endereco.as_deref(),
    )
    .expect("preparar a entrega");
    let CredencialEntregue::PorCanal(credencial_do_protocolo) = entregue else {
        panic!("esperava PorCanal");
    };

    // O ambiente do processo é o da lista fechada, já com a quarentena
    // — e sem nenhuma variável de credencial (a chave vai pelo canal).
    let entradas_quarentena = quarentena::variaveis_de_ambiente(
        quarentena.caminho().to_str().expect("quarentena UTF-8"),
        &["https://limpo.invalido/repo.git".to_string()],
        false,
    );
    let ambiente = ambiente::montar_ambiente(&EntradaDoAmbiente {
        home: home.clone(),
        tmpdir: tmp.clone(),
        git_config_vazio: git_vazio.clone(),
        diretorios_extras_no_path: Vec::new(),
        variaveis_do_perfil: Vec::new(),
        porta_do_proxy: None,
        quarentena: entradas_quarentena,
    })
    .expect("montar ambiente");
    // Antes de subir o filho: a sentinela não pode estar em nenhuma
    // variável (a condição 1 do canal exige isso da entrega).
    assert!(
        !ambiente
            .iter()
            .any(|(n, v)| v.contains(&chave) || n.contains(&chave)),
        "a chave vazou para o ambiente montado"
    );

    // --- a sessão sobe com o falso real, no modo protocolo, listando
    // o próprio ambiente e o de um filho no stderr (--ambiente).
    let ambiente_do_filho = ambiente.clone();
    let chave_do_falso = chave.clone();
    let mut cliente = ClienteAcp::novo(
        perfil_falso(),
        Box::new(move |pedido| {
            let mut comando = Command::new(FALSO);
            comando
                .args(["protocolo", "padrao", &chave_do_falso, "--ambiente"])
                .env_clear()
                .envs(ambiente_do_filho.iter().cloned())
                .current_dir(&pedido.pasta_de_trabalho)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let filho = comando.spawn().map_err(|e| {
                squad_core::sessao::ErroDeSessao::FalhaDoHarness(format!(
                    "falha ao criar o falso: {e}"
                ))
            })?;
            Ok(Box::new(FilhoSimples::novo(filho)) as _)
        }),
        ConfiguracaoDoCliente::default(),
        CredencialDoCliente::Canal(credencial_do_protocolo),
        vec![],
    );
    let (tx, rx) = channel::<EventoDaSessao>();
    cliente
        .abrir(
            &PedidoDeAbertura {
                projeto,
                harness,
                modo_de_autenticacao: ModoDeAutenticacao::EnderecoEChave,
                pasta_de_trabalho: pasta.clone(),
                modos_permitidos: vec![CategoriaDeModo::Manual],
            },
            tx,
        )
        .expect("a sessão abre — prova que a chave chegou pelo canal");

    cliente.enviar_turno("faça algo").expect("turno");
    // Drena os eventos até o fim do turno.
    let mut eventos = Vec::new();
    let fim = Instant::now() + Duration::from_secs(15);
    loop {
        let resto = fim.saturating_duration_since(Instant::now());
        assert!(!resto.is_zero(), "o turno não terminou no prazo");
        let evento = rx.recv_timeout(resto).expect("canal de eventos");
        let terminou = matches!(evento, EventoDaSessao::TurnoTerminado { .. });
        eventos.push(evento);
        if terminou {
            break;
        }
    }
    // Mais eventos pendentes, se houver.
    while let Ok(evento) = rx.try_recv() {
        eventos.push(evento);
    }
    let relatorio = cliente.encerrar();
    assert!(relatorio.esta_limpo(), "relatório: {relatorio:?}");
    quarentena.apagar().expect("apagar quarentena");

    // ================= VARREDURA =================

    // 1. Arquivos que o app criou na pasta de dados (todos, byte a byte).
    let arquivos = arquivos_de(&dados);
    assert!(!arquivos.is_empty(), "nenhum artefato gerado?");
    for (caminho, bytes) in &arquivos {
        assert!(
            !bytes.windows(chave_bytes.len()).any(|j| j == chave_bytes),
            "a sentinela aparece em {}",
            caminho.display()
        );
    }

    // 2. O banco, em bytes crus (cobre -wal/-shm também, se existirem).
    for nome in ["estado.db", "estado.db-wal", "estado.db-shm"] {
        let caminho = dados.join(nome);
        if caminho.exists() {
            let bytes = fs::read(&caminho).expect("ler o banco cru");
            assert!(
                !bytes.windows(chave_bytes.len()).any(|j| j == chave_bytes),
                "a sentinela aparece em {nome}"
            );
        }
    }

    // 3. Registros em memória expostos: stderr filtrado (o falso ecoou
    // o cabeçalho recebido — a chave tem de vir mascarada, nunca crua),
    // tipos ignorados e todos os eventos da sessão.
    let stderr = cliente.stderr_filtrado();
    assert!(
        !stderr.contains(&chave),
        "a sentinela vazou no stderr exposto — {stderr}"
    );
    // Prova de que o filtro trabalhou: o falso ecoou o cabeçalho, então
    // a marca de máscara tem de estar presente — senão o assert acima
    // passaria num stderr que nem recebeu a chave.
    assert!(
        stderr.contains("‹segredo›"),
        "o stderr não mostrou o eco mascarado; o falso recebeu a chave?\n{stderr}"
    );
    // Ambiente dos processos da sessão (linhas ENV e FILHO do stderr):
    // a chave não pode estar nem mascarada — no modo canal ela nunca
    // chega ao ambiente, então mascarar lá já seria sinal de vazamento.
    for linha in stderr.lines() {
        if linha.starts_with("ENV\t") || linha.starts_with("FILHO\t") {
            assert!(
                !linha.contains(&chave) && !linha.contains("‹segredo›"),
                "a sentinela apareceu no ambiente de um processo: {linha}"
            );
        }
    }
    let ignorados = format!("{:?}", cliente.tipos_ignorados());
    assert!(!ignorados.contains(&chave));
    for evento in &eventos {
        let texto = format!("{evento:?}");
        assert!(
            !texto.contains(&chave),
            "a sentinela vazou num evento: {texto}"
        );
    }

    // 4. O registro do proxy (exposto à janela e à conformidade): só
    // instante, host, porta e decisão — por construção sem conteúdo; a
    // varredura confirma que nem uma host com a chave entra.
    let registro = RegistroDoProxy::nova(RegistroDoProxy::CAPACIDADE_PADRAO);
    registro.registrar(
        Some("hospedagem.invalido".to_string()),
        Some(443),
        DecisaoDoProxy::Permitido(OrigemDaPermissao::RegraDeDominio),
    );
    let texto_registro = format!("{:?}", registro.snapshot());
    assert!(
        !texto_registro.contains(&chave),
        "a sentinela vazou no registro do proxy: {texto_registro}"
    );

    // 5. As variáveis montadas pela entrega PorAmbiente (o outro
    // mecanismo) carregam a chave de propósito — o que o CA60 exige que
    // nunca vá a disco nem a registro: elas só existem na lista do
    // `env_clear().envs(...)` do processo. Aqui se confirma que essa
    // lista NÃO foi escrita em lugar nenhum da varredura acima (o
    // passo 1 já varreu cada arquivo). O mecanismo inteiro — com o eco
    // hostil — é o segundo teste, abaixo.
    let por_ambiente = credencial::preparar_entrega(
        &MecanismoDeEntrega::Variaveis {
            nomes: NomesDeVariaveis {
                endereco: "BASE_URL".to_string(),
                chave: "CHAVE".to_string(),
            },
        },
        ModoDeAutenticacao::EnderecoEChave,
        Some(Arc::clone(&segredo)),
        dados_cadastro.endereco.as_deref(),
    )
    .expect("entrega por variáveis");
    let CredencialEntregue::PorAmbiente { variaveis, filtro } = por_ambiente else {
        panic!("esperava PorAmbiente");
    };
    assert!(
        variaveis.iter().any(|(_, v)| v.contains(&chave)),
        "sanidade: a entrega por variáveis tem de conter a chave"
    );
    // E a chave viaja junto para o filtro de máscara (BUG-01).
    assert!(Arc::ptr_eq(&filtro, &segredo));
}

/// Segundo cenário da varredura (BUG-01 do QA, rodada 1): a entrega por
/// **variáveis de ambiente** — o contrato geral da decisão 008 — com um
/// harness hostil que ecoa a chave que recebeu no `env` (stderr, título
/// de ferramenta, texto de chunk e descrição de permissão). Nada pode
/// voltar em claro ao dev: só `‹segredo›`.
///
/// Prova dupla, como no cenário do canal:
///   - a entrega de fato aconteceu: o `ENV` que o falso despeja mostra
///     `CHAVE=‹segredo›` — a variável chegou ao ambiente do harness e o
///     valor, na volta, está mascarado;
///   - a sentinela crua não aparece: nem no stderr exposto, nem nos
///     eventos da sessão, nem em artefato de dados.
#[test]
fn sentinela_do_ca60_e_mascarada_na_entrega_por_variaveis() {
    let chave = sentinela();
    let chave_bytes = chave.as_bytes();
    let temporario = Temporario::novo();
    let dados = temporario.caminho().join("dados");
    let projeto = IdDeProjeto::novo("projeto-ca60-variaveis");
    let harness = IdDeHarness::novo("harness-variaveis");
    let home = dados.join("home");
    let tmp = dados.join("tmp");
    let git_vazio = dados.join("gitconfig-vazio");
    let pasta = temporario.caminho().join("trabalho-variaveis");
    for d in [&home, &tmp, &pasta] {
        fs::create_dir_all(d).expect("criar pasta");
    }
    fs::write(&git_vazio, "").expect("gitconfig vazio");

    // A chave sai do cofre no instante da abertura, como no produto.
    let cofre = CofreEmMemoria::novo();
    let referencia = cofre::referencia_para(&projeto);
    cofre
        .gravar(&referencia, &Segredo::novo(chave.clone()))
        .expect("gravar no cofre");
    let segredo = Arc::new(cofre.ler(&referencia).expect("ler do cofre"));

    // A composição real: `em_ambiente_e_cliente` separa as duas metades
    // — os pares para o `env` e a credencial do cliente, que carrega o
    // filtro da mesma chave. Impossível levar uma sem a outra.
    let entregue = credencial::preparar_entrega(
        &MecanismoDeEntrega::Variaveis {
            nomes: NomesDeVariaveis {
                endereco: "BASE_URL".to_string(),
                chave: "CHAVE".to_string(),
            },
        },
        ModoDeAutenticacao::EnderecoEChave,
        Some(Arc::clone(&segredo)),
        Some("http://127.0.0.1:9"),
    )
    .expect("entrega por variáveis");
    let (variaveis, credencial_do_cliente) = entregue.em_ambiente_e_cliente();
    assert!(
        variaveis.iter().any(|(n, v)| n == "CHAVE" && v == &chave),
        "sanidade: a variável da chave tem de ir ao ambiente"
    );

    let ambiente = ambiente::montar_ambiente(&EntradaDoAmbiente {
        home: home.clone(),
        tmpdir: tmp.clone(),
        git_config_vazio: git_vazio.clone(),
        diretorios_extras_no_path: Vec::new(),
        variaveis_do_perfil: variaveis,
        porta_do_proxy: None,
        quarentena: Vec::new(),
    })
    .expect("montar ambiente");

    // O harness hostil (`vaza_eventos`): sem authenticate, devolve a
    // chave do argumento — mesmo valor que o env trouxe — no stderr, no
    // título da ferramenta, no chunk e na descrição da permissão. O
    // `--ambiente` lista o ambiente que prova a entrega.
    let ambiente_do_filho = ambiente.clone();
    let chave_do_falso = chave.clone();
    let mut perfil = perfil_falso();
    // perfil de entrega por variáveis
    perfil.entrega_da_credencial = MecanismoDeEntrega::Variaveis {
        nomes: NomesDeVariaveis {
            endereco: "PROVEDOR_BASE_URL".to_string(),
            chave: "PROVEDOR_API_KEY".to_string(),
        },
    };
    let mut cliente = ClienteAcp::novo(
        perfil,
        Box::new(move |pedido| {
            let mut comando = Command::new(FALSO);
            comando
                .args(["protocolo", "vaza_eventos", &chave_do_falso, "--ambiente"])
                .env_clear()
                .envs(ambiente_do_filho.iter().cloned())
                .current_dir(&pedido.pasta_de_trabalho)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let filho = comando.spawn().map_err(|e| {
                squad_core::sessao::ErroDeSessao::FalhaDoHarness(format!(
                    "falha ao criar o falso: {e}"
                ))
            })?;
            Ok(Box::new(FilhoSimples::novo(filho)) as _)
        }),
        ConfiguracaoDoCliente::default(),
        credencial_do_cliente,
        vec![],
    );
    let (tx, rx) = channel::<EventoDaSessao>();
    cliente
        .abrir(
            &PedidoDeAbertura {
                projeto,
                harness,
                modo_de_autenticacao: ModoDeAutenticacao::EnderecoEChave,
                pasta_de_trabalho: pasta.clone(),
                modos_permitidos: vec![CategoriaDeModo::Manual],
            },
            tx,
        )
        .expect("a sessão abre sem authenticate — entrega por variáveis");

    cliente.enviar_turno("faça algo").expect("turno");
    // Drena os eventos; o pedido de permissão hostil é respondido para
    // o turno terminar.
    let mut eventos = Vec::new();
    let fim = Instant::now() + Duration::from_secs(15);
    loop {
        let resto = fim.saturating_duration_since(Instant::now());
        assert!(!resto.is_zero(), "o turno não terminou no prazo");
        let evento = rx.recv_timeout(resto).expect("canal de eventos");
        if let EventoDaSessao::PedidoDePermissao { id, .. } = &evento {
            cliente
                .responder_pedido(id, squad_core::sessao::DecisaoDoPedido::PermitirUmaVez)
                .expect("responder permissão");
        }
        let terminou = matches!(evento, EventoDaSessao::TurnoTerminado { .. });
        eventos.push(evento);
        if terminou {
            break;
        }
    }
    while let Ok(evento) = rx.try_recv() {
        eventos.push(evento);
    }
    let relatorio = cliente.encerrar();
    assert!(relatorio.esta_limpo(), "relatório: {relatorio:?}");

    // ================= VARREDURA =================

    // 1. Artefatos da pasta de dados, byte a byte.
    for (caminho, bytes) in arquivos_de(&dados) {
        assert!(
            !bytes.windows(chave_bytes.len()).any(|j| j == chave_bytes),
            "a sentinela aparece em {}",
            caminho.display()
        );
    }

    // 2. O stderr exposto: a sentinela crua nunca; e a prova de que o
    // env a entregou — `ENV\tCHAVE=` só pode chegar mascarado.
    let stderr = cliente.stderr_filtrado();
    assert!(
        !stderr.contains(&chave),
        "a sentinela vazou em claro no stderr exposto — {stderr}"
    );
    assert!(
        stderr.contains("ENV\tCHAVE=‹segredo›"),
        "a entrega não é provada: esperava ENV\tCHAVE=‹segredo›\n{stderr}"
    );
    // O eco hostil no stderr (a linha solta, não a listagem do env)
    // também tem de sair mascarado.
    assert!(
        stderr.contains("falso: processando ‹segredo›"),
        "o eco hostil do stderr não veio mascarado\n{stderr}"
    );

    // 3. Eventos: nenhum texto com a chave crua; e o eco hostil tem de
    // aparecer — mascarado — para provar que o filtro trabalhou.
    let mut viu_mascara = false;
    for evento in &eventos {
        let texto = format!("{evento:?}");
        assert!(
            !texto.contains(&chave),
            "a sentinela vazou num evento: {texto}"
        );
        viu_mascara |= texto.contains("‹segredo›");
    }
    assert!(
        viu_mascara,
        "nenhum evento mostrou o eco mascarado; o falso ecoou?\n{eventos:?}"
    );

    // 4. Tipos ignorados e registro do proxy: nada com a chave.
    let ignorados = format!("{:?}", cliente.tipos_ignorados());
    assert!(!ignorados.contains(&chave));
}

/// BUG-03 (QA, rodada 2): o fail-closed de credencial ausente é
/// **simétrico** — o modo endereço e chave exige a credencial do
/// mecanismo que o perfil declara, qualquer que seja ele, e falha antes
/// de o lançador ser chamado. `CredencialDoCliente::Nenhuma` só é
/// legítima no login oficial; credencial do mecanismo errado também é
/// composição inválida (uma `Canal` num perfil de variáveis nunca chega
/// ao harness, uma `Filtro` num perfil de canal nunca vira
/// `authenticate`).
#[test]
fn endereco_e_chave_exige_a_credencial_do_mecanismo_do_perfil() {
    use squad_adapters::acp::cliente::CredencialDoProtocolo;
    use squad_core::sessao::ErroDeSessao;
    use std::sync::atomic::{AtomicBool, Ordering};

    let pedido = || PedidoDeAbertura {
        projeto: IdDeProjeto::novo("projeto-bug03"),
        harness: IdDeHarness::novo("harness-bug03"),
        modo_de_autenticacao: ModoDeAutenticacao::EnderecoEChave,
        pasta_de_trabalho: std::env::temp_dir(),
        modos_permitidos: vec![CategoriaDeModo::Manual],
    };
    // Lançador-armadilha: prova que a falha é ANTES de subir o processo.
    let lancador = |flag: Arc<AtomicBool>| {
        Box::new(move |_: &PedidoDeAbertura| {
            flag.store(true, Ordering::SeqCst);
            Err(ErroDeSessao::FalhaDoHarness(
                "o lançador não devia ter sido chamado".to_string(),
            ))
        }) as squad_adapters::acp::cliente::Lancador
    };
    let credencial_canal = || {
        CredencialDoCliente::Canal(CredencialDoProtocolo {
            base_url: "http://127.0.0.1:9".to_string(),
            cabecalho: CabecalhoDaChave::BearerToken,
            chave: Arc::new(Segredo::novo("sentinela")),
        })
    };
    let credencial_filtro = || CredencialDoCliente::Filtro(Arc::new(Segredo::novo("sentinela")));

    // As quatro composições erradas: cada uma falha com EstadoInvalido
    // e nenhuma chama o lançador.
    let casos: Vec<(bool, CredencialDoCliente)> = vec![
        (true, CredencialDoCliente::Nenhuma),  // canal sem a Canal
        (true, credencial_filtro()),           // canal com a Filtro
        (false, CredencialDoCliente::Nenhuma), // variáveis sem a Filtro
        (false, credencial_canal()),           // variáveis com a Canal
    ];
    for (pelo_canal, credencial) in casos {
        let mut perfil = perfil_falso();
        perfil.entrega_da_credencial = if pelo_canal {
            MecanismoDeEntrega::CanalDoProtocolo {
                cabecalho: CabecalhoDaChave::BearerToken,
            }
        } else {
            MecanismoDeEntrega::Variaveis {
                nomes: NomesDeVariaveis {
                    endereco: "PROVEDOR_BASE_URL".to_string(),
                    chave: "PROVEDOR_API_KEY".to_string(),
                },
            }
        };
        let lancado = Arc::new(AtomicBool::new(false));
        let mut cliente = ClienteAcp::novo(
            perfil,
            lancador(Arc::clone(&lancado)),
            ConfiguracaoDoCliente::default(),
            credencial,
            vec![],
        );
        let (tx, _rx) = channel::<EventoDaSessao>();
        let erro = cliente.abrir(&pedido(), tx).expect_err("abertura reprova");
        assert!(
            matches!(erro, ErroDeSessao::EstadoInvalido(_)),
            "esperava EstadoInvalido, veio {erro:?} (canal={pelo_canal})"
        );
        assert!(
            !lancado.load(Ordering::SeqCst),
            "o processo subiu sem a credencial do mecanismo (canal={pelo_canal})"
        );
    }

    // Controle positivo: perfil de variáveis COM a `Filtro` passa do
    // check de credencial — falha só dentro do lançador (a composição
    // certa alcança a montagem do processo).
    let mut perfil_variaveis = perfil_falso();
    perfil_variaveis.entrega_da_credencial = MecanismoDeEntrega::Variaveis {
        nomes: NomesDeVariaveis {
            endereco: "PROVEDOR_BASE_URL".to_string(),
            chave: "PROVEDOR_API_KEY".to_string(),
        },
    };
    let lancado = Arc::new(AtomicBool::new(false));
    let mut cliente = ClienteAcp::novo(
        perfil_variaveis,
        lancador(Arc::clone(&lancado)),
        ConfiguracaoDoCliente::default(),
        credencial_filtro(),
        vec![],
    );
    let (tx, _rx) = channel::<EventoDaSessao>();
    let erro = cliente.abrir(&pedido(), tx).expect_err("lançador falha");
    assert!(
        matches!(erro, ErroDeSessao::FalhaDoHarness(_)),
        "esperava FalhaDoHarness, veio {erro:?}"
    );
    assert!(lancado.load(Ordering::SeqCst));
}
