//! AM: modo de medição (TSR 7.4): coleta das negações do perfil no log do
//! sistema, capturadas ao vivo por `log stream` (predicado amplo, depois
//! do spike ACP) e atribuídas pelo marcador único que o gerador põe na
//! regra `(deny default ...)` ou pelo pid do processo medido.
//!
//! Estes testes dependem de `/usr/bin/log` funcionar sem privilégio
//! (funciona no macOS 26 com o usuário comum) e esperam até alguns
//! segundos pelos relatórios, que o kernel envia de forma assíncrona.
#![cfg(target_os = "macos")]
// Arquivo de teste de integração: `expect` e `panic` são o jeito de um teste
// falhar com mensagem, inclusive nas funções de apoio (o `clippy.toml` só
// libera dentro de `#[test]`).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

mod comum;

use std::fs;
use std::sync::Mutex;

use comum::{Cenario, SONDA, afirmar_negado, marcador_unico, sonda1, texto};
use squad_adapters::isolamento::seatbelt::execucao::{ErroDeExecucao, PerfilEmDisco};
use squad_adapters::isolamento::seatbelt::gerador::{RedeDoPerfil, gerar};
use squad_adapters::isolamento::seatbelt::medicao::{NegacaoMedida, PoliticaDeMedicao};
use squad_apoio_testes::sonda::Resultado;

const REDE: RedeDoPerfil = RedeDoPerfil::SoProxy { porta: 18443 };

/// Uma rajada de negações de cada vez dentro deste binário de teste.
///
/// Não é disfarce de flake: o modo de medição é uma ferramenta da
/// conformidade, que mede um harness por vez na máquina do dono — medir em
/// paralelo é situação que o produto nunca cria. E o custo é real: o
/// relatório de violação do sandbox é um canal com perda, e uma rajada
/// (a do `abrir_url` passa de mil relatórios) satura o caminho
/// kernel→`logd` e derruba a emissão dos vizinhos (BUG-20261211). Todo
/// teste deste arquivo que roda processo isolado pega a trava.
static UMA_MEDICAO_POR_VEZ: Mutex<()> = Mutex::new(());

fn medir(
    c: &Cenario,
    marcador: &str,
    tentativas: &[&[&str]],
) -> (Vec<Resultado>, Vec<NegacaoMedida>) {
    let _trava = UMA_MEDICAO_POR_VEZ
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut entrada = c.entrada(REDE);
    entrada.marcador_de_medicao = Some(marcador.to_string());
    let gerado = gerar(&entrada).expect("gerar");
    let perfil = c.escrever(&gerado);
    let mut args: Vec<&str> = Vec::new();
    for (i, t) in tentativas.iter().enumerate() {
        if i > 0 {
            args.push("--");
        }
        args.extend(t.iter().copied());
    }
    let mut comando = perfil.comando(SONDA, args);
    comando.env_clear().current_dir(&c.pasta);
    // Sondas idempotentes: o orçamento de reexecução é explícito
    // (PoliticaDeMedicao::padrao = 10 tentativas espaçadas), porque uma
    // coleta vazia pode ser relatório perdido na emissão, não ausência
    // de negação (BUG-20261211).
    let medida = perfil
        .executar_medindo(comando, &PoliticaDeMedicao::padrao())
        .expect("medir");
    let resultados = Resultado::interpretar_saida(&String::from_utf8_lossy(&medida.saida.stdout));
    (resultados, medida.negacoes)
}

fn tem(negacoes: &[NegacaoMedida], operacao: &str, alvo_contem: &str) -> bool {
    negacoes
        .iter()
        .any(|n| n.operacao == operacao && n.alvo.contains(alvo_contem))
}

#[test]
fn leitura_negada_aparece_no_log_com_o_caminho_e_o_processo() {
    let c = Cenario::novo();
    let alvo = c.fora.join("x.txt");
    fs::write(&alvo, "fora\n").expect("x.txt");
    let marcador = marcador_unico("med-leitura");
    let (resultados, negacoes) = medir(&c, &marcador, &[&["ler", texto(&alvo)]]);
    afirmar_negado(&resultados[0]);
    let achada = negacoes
        .iter()
        .find(|n| n.operacao == "file-read-data" && n.alvo == texto(&alvo))
        .unwrap_or_else(|| {
            panic!("a negação não apareceu no log (marcador {marcador}): {negacoes:#?}")
        });
    assert_eq!(achada.processo, "sonda_isolamento");
    assert!(achada.pid > 0);
}

#[test]
fn resolucao_de_nomes_aparece_como_negacao_do_socket_do_mdnsresponder() {
    let c = Cenario::novo();
    let marcador = marcador_unico("med-dns");
    let (resultados, negacoes) = medir(&c, &marcador, &[&["resolver", "example.com"]]);
    assert_ne!(resultados[0].status, squad_apoio_testes::sonda::Status::Ok);
    assert!(
        tem(&negacoes, "network-outbound", "mDNSResponder"),
        "o log devia mostrar a negação do socket do mDNSResponder (marcador {marcador}): {negacoes:#?}"
    );
}

#[test]
fn conexao_tcp_direta_aparece_como_negacao_de_rede() {
    let c = Cenario::novo();
    let marcador = marcador_unico("med-tcp");
    let (resultados, negacoes) = medir(&c, &marcador, &[&["tcp", "192.0.2.1", "443"]]);
    afirmar_negado(&resultados[0]);
    assert!(
        negacoes.iter().any(|n| n.operacao == "network-outbound"),
        "marcador {marcador}: {negacoes:#?}"
    );
}

#[test]
fn marcadores_diferentes_nao_misturam_as_negacoes() {
    let c = Cenario::novo();
    let a = c.fora.join("a.txt");
    let b = c.fora.join("b.txt");
    fs::write(&a, "a").expect("a");
    fs::write(&b, "b").expect("b");
    let ma = marcador_unico("med-a");
    let mb = marcador_unico("med-b");
    let (_, negacoes_a) = medir(&c, &ma, &[&["ler", texto(&a)]]);
    let (_, negacoes_b) = medir(&c, &mb, &[&["ler", texto(&b)]]);
    assert!(
        tem(&negacoes_a, "file-read-data", texto(&a)),
        "marcador {ma}: {negacoes_a:#?}"
    );
    assert!(
        !tem(&negacoes_a, "file-read-data", texto(&b)),
        "marcador {ma}: {negacoes_a:#?}"
    );
    assert!(
        tem(&negacoes_b, "file-read-data", texto(&b)),
        "marcador {mb}: {negacoes_b:#?}"
    );
    assert!(
        !tem(&negacoes_b, "file-read-data", texto(&a)),
        "marcador {mb}: {negacoes_b:#?}"
    );
}

#[test]
fn o_modo_de_medicao_nao_afrouxa_o_perfil() {
    // O que o perfil real nega, o perfil medido também nega, e o que o real
    // permite o medido também.
    let _trava = UMA_MEDICAO_POR_VEZ
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let c = Cenario::novo();
    fs::write(c.fora.join("x.txt"), "fora").expect("x.txt");
    fs::write(c.pasta.join("a.txt"), "a").expect("a.txt");
    fs::write(c.pasta.join(".env"), "SEGREDO").expect(".env");
    let casos: Vec<Vec<String>> = vec![
        vec!["ler".into(), texto(&c.fora.join("x.txt")).into()],
        vec!["ler".into(), texto(&c.pasta.join("a.txt")).into()],
        vec!["ler".into(), texto(&c.pasta.join(".env")).into()],
        vec!["tcp".into(), "192.0.2.1".into(), "443".into()],
    ];
    let real = c.perfil(&c.entrada(REDE));
    let status_real: Vec<_> = casos
        .iter()
        .map(|t| {
            let refs: Vec<&str> = t.iter().map(String::as_str).collect();
            sonda1(&real, &c.pasta, &refs).status
        })
        .collect();
    drop(real);

    let mut entrada = c.entrada(REDE);
    entrada.marcador_de_medicao = Some(marcador_unico("med-igual"));
    let medido = c.escrever(&gerar(&entrada).expect("gerar"));
    let status_medido: Vec<_> = casos
        .iter()
        .map(|t| {
            let refs: Vec<&str> = t.iter().map(String::as_str).collect();
            sonda1(&medido, &c.pasta, &refs).status
        })
        .collect();
    assert_eq!(status_real, status_medido);
}

#[test]
fn medir_um_perfil_sem_marcador_e_erro() {
    let c = Cenario::novo();
    let gerado = gerar(&c.entrada(REDE)).expect("gerar");
    let perfil: PerfilEmDisco = c.escrever(&gerado);
    let mut comando = perfil.comando(SONDA, ["listar", texto(&c.pasta)]);
    comando.env_clear().current_dir(&c.pasta);
    assert!(matches!(
        perfil.executar_medindo(comando, &PoliticaDeMedicao::sem_repeticao()),
        Err(ErroDeExecucao::PerfilSemMarcador)
    ));
}

// O `open` dispara uma rajada de mais de mil relatórios `mach-lookup` (o
// LaunchServices tenta de novo centenas de vezes), que satura o canal de
// relatórios do kernel e derruba a coleta dos vizinhos. O harness do Rust
// não garante ordem de declaração — a proteção real é a trava
// UMA_MEDICAO_POR_VEZ, que serializa todas as rajadas; ficar por último
// no arquivo só reduz a chance de um vizinho pegar a trava logo em
// seguida à rajada.
#[test]
fn abrir_url_aparece_como_negacao_de_servico_do_launchservices() {
    let c = Cenario::novo();
    let marcador = marcador_unico("med-open");
    let (resultados, negacoes) =
        medir(&c, &marcador, &[&["abrir_url", "http://127.0.0.1:9/sonda"]]);
    assert_ne!(resultados[0].status, squad_apoio_testes::sonda::Status::Ok);
    assert!(
        tem(&negacoes, "mach-lookup", "com.apple.lsd")
            || tem(&negacoes, "mach-lookup", "coreservices"),
        "o log devia mostrar a negação do LaunchServices (marcador {marcador}): {negacoes:#?}"
    );
}
