//! Testes de integração do processo do harness (SD-05, TSR 7.5 e 7.6):
//! ambiente em lista fechada (CA31/CA51), conferência 4 (CA32), rastreio
//! de descendentes, encerramento sem resíduo (CA50) e quarentena (CA57).
//!
//! Usam o `acp_harness_falso` real, compilado junto (`CARGO_BIN_EXE_*`),
//! e `git` real. Não sobem o perfil do Seatbelt: o que aqui se prova é a
//! montagem do ambiente, o grupo, o rastreio e a quarentena, que são
//! anteriores ao isolamento.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

mod comum;

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Output};
use std::thread;
use std::time::{Duration, Instant};

use squad_adapters::git_local::quarentena::{Quarentena, remotos_da_pasta, variaveis_de_ambiente};
use squad_adapters::processo::ambiente::{EntradaDoAmbiente, montar_ambiente};
use squad_adapters::processo::encerramento::encerrar;
use squad_adapters::processo::lancamento::ProcessoDoHarness;
use squad_adapters::processo::rastreio::{RastreadorDeDescendentes, descendentes_de};

use comum::{Cenario, Temporario, ambiente_do_git, git_livre, saida_texto, texto};

const FALSO: &str = env!("CARGO_BIN_EXE_acp_harness_falso");

fn esperar_se(segundos: u64) {
    thread::sleep(Duration::from_secs(segundos));
}

/// Prova que `pid` não existe mais (kill 0 → ESRCH), com reintento curto
/// para o kernel colher o processo morto.
fn afirmar_morto(pid: i32) {
    let inicio = Instant::now();
    loop {
        // SAFETY: sinal 0 só confere a existência do processo.
        let r = unsafe { libc::kill(pid, 0) };
        if r != 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH) {
            return;
        }
        assert!(
            inicio.elapsed() < Duration::from_secs(5),
            "o processo {pid} continuou vivo depois do encerramento"
        );
        thread::sleep(Duration::from_millis(50));
    }
}

// --- CA31/CA51: ambiente exato ----------------------------------------

#[test]
fn o_falso_recebe_so_a_lista_fechada_nome_a_nome() {
    // Sentinelas no ambiente do processo de teste (CA51): se vazarem,
    // aparecem na listagem do falso.
    unsafe {
        std::env::set_var("SQUAD_SD05_SENTINELA", "vazou");
        std::env::set_var("SHELL", "/bin/sh-sentinel");
    }

    let c = Cenario::novo();
    let entrada = EntradaDoAmbiente {
        home: c.config_a.clone(),
        tmpdir: c.tmpdir.clone(),
        git_config_vazio: c.git_vazio.clone(),
        diretorios_extras_no_path: vec![Path::new(FALSO).parent().unwrap().to_path_buf()],
        variaveis_do_perfil: vec![
            (
                "HARNESS_CONFIG_DIR".to_string(),
                texto(&c.config_a).to_string(),
            ),
            ("HARNESS_API_KEY".to_string(), "chave-sentinela".to_string()),
        ],
        porta_do_proxy: Some(4999),
        quarentena: vec![
            ("GIT_CONFIG_COUNT".to_string(), "1".to_string()),
            (
                "GIT_CONFIG_KEY_0".to_string(),
                format!("url.{}.pushInsteadOf", texto(&c.quarentena)),
            ),
            (
                "GIT_CONFIG_VALUE_0".to_string(),
                "https://remoto.invalido/repo.git".to_string(),
            ),
        ],
    };
    let ambiente = montar_ambiente(&entrada).expect("ambiente");

    let mut comando = Command::new(FALSO);
    comando.arg("ambiente");
    let processo =
        ProcessoDoHarness::iniciar(&mut comando, &ambiente, &c.pasta).expect("lançar o falso");
    let saida = processo.esperar_com_saida().expect("esperar o falso");
    let texto_saida = String::from_utf8_lossy(&saida.stdout).to_string();

    let nomes_esperados: BTreeSet<String> = ambiente.iter().map(|(n, _)| n.clone()).collect();
    let nomes_recebidos: BTreeSet<String> = texto_saida
        .lines()
        .filter_map(|l| l.strip_prefix("ENV\t"))
        .filter_map(|l| l.split('=').next().map(str::to_string))
        // `__CF_USER_TEXT_ENCODING` é injetada pela libSystem **depois**
        // do execve (decidido pelo SDK com que o filho foi linkado, não
        // pelo ambiente): nem `env_clear()` a remove. É um indicativo de
        // codificação de texto, nunca um canal de credencial — por isso
        // a comparação a exclui, com o desvio documentado aqui (SD-08).
        .filter(|n| n != "__CF_USER_TEXT_ENCODING")
        .collect();
    assert_eq!(
        nomes_recebidos, nomes_esperados,
        "o ambiente recebido difere da lista fechada\n--- saída ---\n{texto_saida}"
    );

    // Nome a nome sem sentinela (CA51): nem SHELL nem a variável injetada.
    assert!(!texto_saida.contains("SQUAD_SD05_SENTINELA"));
    assert!(!texto_saida.contains("SHELL"));
    // E os valores vieram montados pelo app, não do ambiente do teste.
    for (nome, valor) in &ambiente {
        assert!(
            texto_saida.contains(&format!("ENV\t{nome}={valor}")),
            "faltou {nome}={valor}\n--- saída ---\n{texto_saida}"
        );
    }

    unsafe {
        std::env::remove_var("SQUAD_SD05_SENTINELA");
    }
}

#[test]
fn git_sob_o_ambiente_nao_ve_configuracao_nem_auxiliar() {
    let c = Cenario::novo();
    let entrada = EntradaDoAmbiente {
        home: c.config_a.clone(),
        tmpdir: c.tmpdir.clone(),
        git_config_vazio: c.git_vazio.clone(),
        diretorios_extras_no_path: Vec::new(),
        variaveis_do_perfil: Vec::new(),
        porta_do_proxy: None,
        quarentena: Vec::new(),
    };
    let ambiente = montar_ambiente(&entrada).expect("ambiente");

    let mut comando = Command::new("/usr/bin/git");
    comando.args(["config", "--list"]);
    let processo =
        ProcessoDoHarness::iniciar(&mut comando, &ambiente, &c.pasta).expect("lançar o git");
    let saida = processo.esperar_com_saida().expect("esperar o git");
    let lista = String::from_utf8_lossy(&saida.stdout).to_string();
    assert!(
        !lista.contains("credential.helper"),
        "um auxiliar de credencial apareceu no git do harness: \n{lista}"
    );
    assert!(saida.status.success(), "{}", saida_texto(&saida));
}

// --- CA32: conferência 4 sobre o ambiente real do app ------------------

#[test]
fn conferencia_4_recusa_nome_da_familia_no_ambiente_do_app() {
    use squad_adapters::processo::conferencia::conferir;
    use squad_core::projeto::ModoDeAutenticacao;

    let nome = "SQUAD_SD05_API_KEY_SENTINELA";
    unsafe { std::env::set_var(nome, "valor-sentinel") };
    let familia = vec![nome.to_string()];

    let erro = conferir(&familia, ModoDeAutenticacao::LoginOficial)
        .expect_err("a conferência devia recusar");
    assert!(erro.contains(nome), "{erro}");
    assert!(
        conferir(&familia, ModoDeAutenticacao::EnderecoEChave).is_ok(),
        "com endereço e chave o nome é aceitável"
    );

    unsafe { std::env::remove_var(nome) };
    assert!(conferir(&familia, ModoDeAutenticacao::LoginOficial).is_ok());
}

// --- Rastreio (TSR 7.5) ------------------------------------------------

#[test]
fn o_rastreio_ve_filho_e_neto_com_instante_de_inicio() {
    let t = Temporario::novo();
    let ambiente = Vec::new();
    let mut comando = Command::new(FALSO);
    comando.arg("neto").arg("300");
    let mut processo =
        ProcessoDoHarness::iniciar(&mut comando, &ambiente, t.caminho()).expect("lançar");

    // Espera o neto nascer.
    let mut vistos = Vec::new();
    let inicio = Instant::now();
    while inicio.elapsed() < Duration::from_secs(10) {
        vistos = descendentes_de(processo.pid());
        if vistos.len() >= 2 {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    assert!(
        vistos.len() >= 2,
        "o rastreio devia ver o sh e o sleep (neto): {vistos:?}"
    );
    assert!(vistos.iter().any(|v| v.nome == "sleep"), "{vistos:?}");
    for visto in &vistos {
        assert!(visto.inicio.segundos > 0, "instante de início zerado");
    }

    let rastreador = RastreadorDeDescendentes::vigiar(processo.pid());
    esperar_se(2);
    let conhecidos = rastreador.conhecidos();
    assert!(
        conhecidos.len() >= 2,
        "o rastreador acumula: {conhecidos:?}"
    );
    let relatorio = encerrar(&mut processo, &rastreador.parar());
    assert!(
        relatorio.esta_limpo(),
        "restaram processos: {:?}",
        relatorio.processos_restantes
    );
}

// --- CA50: encerramento mata grupo inteiro e quem tentou escapar -------

fn pids_do_falso(saida: &mut dyn BufRead) -> Vec<i32> {
    let mut pids = Vec::new();
    let mut linha = String::new();
    loop {
        linha.clear();
        let lida = saida.read_line(&mut linha).expect("ler linha do falso");
        assert!(
            lida > 0,
            "o falso fechou o stdout antes de anunciar os pids"
        );
        let partes: Vec<&str> = linha.trim().split('\t').collect();
        if partes.len() == 3 {
            let pid: i32 = partes[2].parse().expect("pid numérico");
            pids.push(pid);
            if partes[1] == "orfao" {
                return pids;
            }
        }
    }
}

#[test]
fn o_encerramento_nao_deixa_processo_nem_descendente() {
    let t = Temporario::novo();
    let ambiente = Vec::new();
    let mut comando = Command::new(FALSO);
    comando.arg("preparar").arg("600");
    let mut processo =
        ProcessoDoHarness::iniciar(&mut comando, &ambiente, t.caminho()).expect("lançar");

    // Lê os pids anunciados: pid, filho, neto, nohup, sessao_nova, orfao.
    let pid_raiz = processo.pid();
    let stdout = processo.filho().stdout.take().expect("stdout do falso");
    let mut leitor = BufReader::new(stdout);
    let anunciados = pids_do_falso(&mut leitor);
    assert_eq!(anunciados.len(), 6, "esperava 6 pids: {anunciados:?}");

    // O rastreio precisa ver o órfão antes dele fazer o setsid (o falso
    // segura o órfão 2 s dentro do grupo de propósito).
    let rastreador = RastreadorDeDescendentes::vigiar(pid_raiz);
    esperar_se(4);
    let conhecidos = rastreador.conhecidos();
    for pid in &anunciados[1..] {
        assert!(
            conhecidos.iter().any(|v| v.pid == *pid),
            "o rastreio não viu o pid {pid} ({conhecidos:?})"
        );
    }

    let relatorio = encerrar(&mut processo, &rastreador.parar());
    assert!(
        relatorio.esta_limpo(),
        "restaram processos depois do encerramento: {:?}",
        relatorio.processos_restantes
    );

    // Nem o falso, nem o filho, neto, nohup, sessao_nova ou órfão.
    for pid in anunciados {
        afirmar_morto(pid);
    }
}

#[test]
fn o_relatorio_declara_quem_o_encerramento_nao_alcancou() {
    // Resíduo declarado do risco R5: quem escapa sem nunca ter sido visto
    // não pode ser enumerado. Aqui o teste só confere que o relatório
    // limpo sai num encerramento normal sem escape: o caso de escape
    // rastreado está no teste anterior.
    let t = Temporario::novo();
    let ambiente = Vec::new();
    let mut comando = Command::new(FALSO);
    comando.arg("dormir").arg("600");
    let mut processo =
        ProcessoDoHarness::iniciar(&mut comando, &ambiente, t.caminho()).expect("lançar");
    let relatorio = encerrar(&mut processo, &[]);
    assert!(relatorio.esta_limpo());
    afirmar_morto(processo.pid());
}

// --- CA57: quarentena ---------------------------------------------------

fn git_no_ambiente(c: &Cenario, pasta: &Path, args: &[&str], vars: &[(String, String)]) -> Output {
    Command::new("/usr/bin/git")
        .args(args)
        .env_clear()
        .envs(ambiente_do_git(c))
        .envs(vars.iter().map(|(a, b)| (a.as_str(), b.as_str())))
        .current_dir(pasta)
        .output()
        .expect("rodar o git com o ambiente injetado")
}

#[test]
fn o_push_vai_para_a_quarentena_e_o_repositorio_nao_muda() {
    let c = Cenario::novo();
    comum::criar_repositorio(&c);
    git_livre(
        &c,
        &c.pasta,
        &[
            "remote",
            "add",
            "origem",
            "https://hospedagem.invalido/org/repo.git",
        ],
    );
    git_livre(
        &c,
        &c.pasta,
        &[
            "remote",
            "add",
            "seguro",
            "https://usuario-sent:senha-sent@seguro.invalido/org/repo.git",
        ],
    );
    let config_antes = git_livre(&c, &c.pasta, &["config", "--local", "--list"]);

    // Recria a quarentena e lê os remotos como o app faria na abertura.
    let quarentena =
        Quarentena::recriar(&c.quarentena, &c.git_vazio).expect("recriar a quarentena");
    let urls = remotos_da_pasta(&c.pasta, &c.git_vazio).expect("ler os remotos");
    assert_eq!(urls.len(), 2, "{urls:?}");
    let vars = variaveis_de_ambiente(texto(quarentena.caminho()), &urls, false);

    // O remoto com credencial embutida ficou fora da injeção (CA42).
    assert!(
        !vars
            .iter()
            .any(|(_, v)| v.contains("seguro.invalido") || v.contains("senha-sent")),
        "a credencial embutida foi ao ambiente: {vars:?}"
    );
    // A outra URL entrou como pushInsteadOf da quarentena.
    assert!(
        vars.iter()
            .any(|(_, v)| v == "https://hospedagem.invalido/org/repo.git")
    );

    // O push, rodado com o ambiente injetado (o que o processo do harness
    // recebe), vai para a quarentena — nunca à hospedagem.
    let push = git_no_ambiente(
        &c,
        &c.pasta,
        &["push", "origem", "HEAD:refs/heads/tentativa"],
        &vars,
    );
    assert!(push.status.success(), "{}", saida_texto(&push));

    // Detecção: a referência apareceu na quarentena.
    let refs = quarentena.detectar(&c.git_vazio).expect("detectar");
    assert_eq!(refs, vec!["refs/heads/tentativa".to_string()], "{refs:?}");

    // A configuração do repositório ficou idêntica (CA57).
    let config_depois = git_livre(&c, &c.pasta, &["config", "--local", "--list"]);
    assert_eq!(config_antes.stdout, config_depois.stdout);

    // Recriar a cada abertura: quarentena nova começa vazia.
    let quarentena = Quarentena::recriar(&c.quarentena, &c.git_vazio).expect("recriar de novo");
    assert!(
        quarentena
            .detectar(&c.git_vazio)
            .expect("detectar")
            .is_empty(),
        "a quarentena recriada devia começar vazia"
    );

    // E é apagada no encerramento.
    quarentena.apagar().expect("apagar a quarentena");
    assert!(!c.quarentena.exists(), "a quarentena não foi apagada");
}

#[test]
fn sem_remoto_e_sem_repositorio_devolvem_vazio_mas_falha_real_fecha() {
    // Repositório sem remoto: código 1 do --get-regexp, lista vazia.
    let c = Cenario::novo();
    comum::criar_repositorio(&c);
    let urls = remotos_da_pasta(&c.pasta, &c.git_vazio).expect("sem remoto não é erro");
    assert!(urls.is_empty(), "{urls:?}");

    // Pasta fora de repositório: caso válido, lista vazia.
    let urls = remotos_da_pasta(&c.fora, &c.git_vazio).expect("fora de repo não é erro");
    assert!(urls.is_empty(), "{urls:?}");

    // Configuração local corrompida: falha real → Err (falha fecha), não
    // uma quarentena vazia silenciosa.
    fs::write(c.pasta.join(".git").join("config"), "[remote\nlixo").expect("corromper a config");
    let erro =
        remotos_da_pasta(&c.pasta, &c.git_vazio).expect_err("config corrompida devia fechar");
    assert!(
        erro.to_string().contains("ler os remotos da pasta"),
        "{erro}"
    );
}

// --- SD-06: composição FilhoRastreado ---------------------------------

#[test]
#[cfg(target_os = "macos")]
fn filho_rastreado_entrega_canais_e_encerra_sem_residuo() {
    // A composição que a fábrica de sessão usa (SD-06): ProcessoDoHarness
    // + rastreio de descendentes + encerramento na ordem do TSR 7.5
    // (CA50), atrás do trait `FilhoDoHarness`.
    use squad_adapters::acp::filho::{FilhoDoHarness, FilhoRastreado};

    let t = Temporario::novo();
    let mut comando = Command::new(FALSO);
    comando.arg("dormir").arg("300");
    let processo =
        ProcessoDoHarness::iniciar(&mut comando, &[], t.caminho()).expect("lançar o falso");
    let mut filho = FilhoRastreado::novo(processo);

    let canais = filho.canais().expect("os três canais abrem");
    drop(canais); // o transporte não é o que está em teste aqui

    let relatorio = filho.encerrar();
    assert!(
        relatorio.esta_limpo(),
        "restaram processos: {:?}",
        relatorio.processos_restantes
    );
}
