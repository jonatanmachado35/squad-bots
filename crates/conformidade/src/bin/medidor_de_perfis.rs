//! `medidor_de_perfis` — o roteiro de medição do CA56 (SD-10), só para
//! desenvolvimento. **Nunca** entra no produto: `squad_conformidade` é
//! vetado como dependência do `app` (conferido por busca na revisão).
//!
//! Morava em `squad_apoio_testes` na SD-07 por falta de casa própria;
//! na SD-10 veio para o crate da conformidade, que é o dono de medir.
//!
//! O1 da SD-10: um comando medido que termina com código de falha faz o
//! binário **sair com falha** — uma medição quebrada não é medição e o
//! chamador precisa saber, em vez de ler um relatório de sucesso sobre
//! um filho que morreu.
//!
//! Roda o comando ACP de um perfil real sob o Seatbelt em modo de
//! medição e imprime, em stdout, as negações coletadas — nada é gravado
//! (o relatório fica na saída; a sessão de desenvolvimento o copia para
//! a página da entrega). Nenhum modelo é chamado, nenhum login é feito,
//! nenhuma credencial entra no ambiente: o `initialize` é o máximo que o
//! protocolo vê, com `mcpServers` vazio e pasta de projeto sintética.
//!
//! Uso:
//! ```sh
//! medidor_de_perfis --harness opencode --dados-app <dados> --home <home> \
//!     --projeto <pasta> [--comando acp|versao] [--loopback-amplo]
//! ```
//! `--loopback-amplo` mede com `localhost` liberado em qualquer porta
//! (para ver o que sobra quando o caso medido do OpenCode é concedido).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{ExitCode, Stdio};

use squad_adapters::harness::localizacao;
use squad_adapters::harness::perfil::{ComandoDoPerfil, FonteDeVersao, PerfilDeHarness};
use squad_adapters::harness::{claude_code, devin, opencode};
use squad_adapters::isolamento::seatbelt::execucao::PerfilEmDisco;
use squad_adapters::isolamento::seatbelt::gerador::{
    DiretoriosGit, EntradaDoPerfil, HomeDoPerfil, RedeDoPerfil,
};
use squad_adapters::isolamento::seatbelt::medicao::PoliticaDeMedicao;

fn uso() -> String {
    "uso: medidor_de_perfis --harness <claude|opencode|devin> --dados-app <d> \
     --home <h> --projeto <p> [--comando acp|versao] [--loopback-amplo]"
        .to_string()
}

fn argumento(args: &[String], nome: &str) -> Result<String, String> {
    args.windows(2)
        .find(|w| w[0] == nome)
        .map(|w| w[1].clone())
        .ok_or_else(uso)
}

fn rodar(args: &[String]) -> Result<(), String> {
    let nome = argumento(args, "--harness")?;
    let dados_app = PathBuf::from(argumento(args, "--dados-app")?)
        .canonicalize()
        .map_err(|e| format!("dados-app não existe: {e}"))?;
    let home = PathBuf::from(argumento(args, "--home")?)
        .canonicalize()
        .map_err(|e| format!("home não existe: {e}"))?;
    let projeto = PathBuf::from(argumento(args, "--projeto")?);
    let comando = argumento(args, "--comando").unwrap_or_else(|_| "acp".to_string());
    let loopback_amplo = args.iter().any(|a| a == "--loopback-amplo");

    // A fábrica de cada perfil já valida na construção e devolve
    // `Result` — um perfil embutido inválido falha aqui, fechado.
    // O3 da SD-10: alias curtos aceitos além dos nomes do catálogo —
    // quem mede repete o comando dezenas de vezes por sessão.
    let perfil: PerfilDeHarness = match nome.as_str() {
        "claude" | "claude-code" | "cc" => claude_code::perfil_de_claude_code(),
        "opencode" | "oc" => opencode::perfil_de_opencode(),
        "devin" | "dv" => devin::perfil_de_devin(),
        _ => return Err(uso()),
    }
    .map_err(|e| format!("perfil embutido inválido: {e}"))?;

    // Binário e runtime pelos candidatos do perfil.
    let (binario, candidato) =
        localizacao::localizar_binario(&perfil.localizacao_do_binario, &dados_app, Some(&home))
            .map_err(|e| format!("localização falhou: {e}"))?;
    // O caminho executado é o resolvido — o que o kernel reporta.
    let binario = binario.canonicalize().unwrap_or(binario);
    let mut binarios_e_runtime = vec![binario.clone()];
    // Ancestrais do binário até a raiz da instalação: o harness lê
    // recursos e dependências ao lado (medido: `~/.opencode/package.json`;
    // a árvore `node_modules` inteira do adaptador do Claude Code — o
    // `node` resolve cada pacote a partir dela). No produto a montagem
    // declara a raiz do adaptador do mesmo jeito.
    let mut dir = binario.parent();
    for _ in 0..6 {
        let Some(d) = dir else { break };
        if d == dados_app || d == home || d == Path::new("/") {
            break;
        }
        binarios_e_runtime.push(d.to_path_buf());
        dir = d.parent();
    }
    for programa in &perfil.programas_do_path {
        if let Some(p) = localizacao::localizar_no_path(programa) {
            binarios_e_runtime.push(p);
        }
    }

    // Pasta de medição sintética: projeto, config do projeto, tmpdir,
    // git vazio — tudo efêmero e descartável, nada do dev. Canonizado:
    // o kernel reporta o caminho resolvido (`/private/tmp/...`) e a
    // canonização da pasta é do adaptador no produto também.
    let projeto = projeto
        .canonicalize()
        .map_err(|e| format!("a pasta do projeto não existe: {e}"))?;
    let base = projeto.join(".medicao-sd07");
    let config = base.join("config");
    // HOME próprio fora do diretório de configuração — como no produto
    // (`<dados>/projetos/<id>/harness/<perfil>/home` não é filho do
    // diretório de config; o gerador distingue os dois).
    let home_dir = base.join("home");
    let tmpdir = base.join("tmp");
    let git_vazio = base.join("gitconfig-vazio");
    fs::create_dir_all(&config).map_err(|e| format!("config: {e}"))?;
    fs::create_dir_all(&tmpdir).map_err(|e| format!("tmp: {e}"))?;
    fs::write(&git_vazio, "").map_err(|e| format!("git vazio: {e}"))?;
    let _ = squad_adapters::harness::preparacao::escrever(&perfil.preparacao_obrigatoria, &config);

    let rede = if loopback_amplo {
        RedeDoPerfil::ProxyMaisLoopbackAmplo { porta: 9 }
    } else {
        RedeDoPerfil::SoProxy { porta: 9 }
    };
    let entrada = EntradaDoPerfil {
        pasta: projeto.clone(),
        config_do_projeto: config.clone(),
        tmpdir: tmpdir.clone(),
        git_config_vazio: git_vazio,
        arquivos_de_preparacao: perfil
            .preparacao_obrigatoria
            .iter()
            .map(|a| config.join(&a.relativo))
            .collect(),
        quarentena: None,
        git: Some(DiretoriosGit {
            git_dir: projeto.join(".git"),
            comum: projeto.join(".git"),
        }),
        binarios_e_runtime: binarios_e_runtime.clone(),
        leitura_de_sistema: perfil
            .leitura_de_sistema
            .iter()
            .map(PathBuf::from)
            .collect(),
        mach_lookup: perfil.mach_lookup.clone(),
        pseudoterminal: perfil.pseudoterminal,
        rede,
        home: HomeDoPerfil {
            caminho: home_dir.clone(),
            e_o_real: false,
        },
        pastas_sensiveis_do_home: Vec::new(),
        dados_do_app: dados_app.clone(),
        padroes_extras_de_segredo: Vec::new(),
        marcador_de_medicao: Some(format!("sd07-{nome}")),
    };
    fs::create_dir_all(&home_dir).map_err(|e| format!("home: {e}"))?;
    let gerado = squad_adapters::isolamento::seatbelt::gerador::gerar(&entrada)
        .map_err(|e| format!("perfil não gerado: {e}"))?;
    let em_disco =
        PerfilEmDisco::escrever(&base, &gerado).map_err(|e| format!("perfil em disco: {e}"))?;
    em_disco
        .validar_carga()
        .map_err(|e| format!("o seatbelt não carrega: {e}"))?;

    // O comando medido: `versao` roda o comando de versão do perfil;
    // `acp` sobe o ACP, manda só `initialize` (mcpServers vazio,
    // protocolo 1) e fecha o stdin — nada de sessão nem modelo.
    let mut cmd = if comando == "versao" {
        let c: &ComandoDoPerfil = match &perfil.fonte_de_versao {
            FonteDeVersao::PorComando(c) => c,
            FonteDeVersao::PorPackageJson { .. } => {
                return Err("a versão deste perfil é lida de package.json".to_string());
            }
        };
        let programa = localizacao::programa_do_comando(c, &binario, &dados_app, Some(&home))
            .map_err(|e| format!("programa da versão: {e}"))?;
        em_disco.comando(programa, c.argumentos.iter().map(String::as_str))
    } else {
        let inicializacao = concat!(
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","#,
            r#""params":{"protocolVersion":1,"clientCapabilities":{},"#,
            r#""clientInfo":{"name":"medidor-sd07","version":"0.0.0"}}}"#,
        );
        // `sh -c 'printf … | exec binario acp'`: o EOF no stdin encerra o
        // ACP depois do handshake — medida sem sessão.
        let script = format!(
            "printf '%s' \"$0\" | exec \"$1\" {}",
            perfil.argumentos_acp.join(" ")
        );
        em_disco.comando(
            "/bin/sh",
            vec![
                "-c".to_string(),
                script,
                inicializacao.to_string(),
                binario.display().to_string(),
            ],
        )
    };
    cmd.stdin(Stdio::null())
        .env_clear()
        .env("HOME", &home_dir)
        .env("TMPDIR", &tmpdir)
        .env(
            "PATH",
            binarios_e_runtime
                .iter()
                .filter_map(|p| p.parent().map(|d| d.display().to_string()))
                .chain(["/usr/bin".to_string(), "/bin".to_string()])
                .collect::<Vec<_>>()
                .join(":"),
        )
        .current_dir(&projeto);

    println!("# medicao sd-07");
    println!("harness={nome} candidato={candidato:?} comando={comando}");
    let medida = em_disco
        .executar_medindo(cmd, &PoliticaDeMedicao::padrao())
        .map_err(|e| format!("medicao falhou: {e}"))?;
    println!("saida.status={:?}", medida.saida.status.code());
    let stderr = String::from_utf8_lossy(&medida.saida.stderr);
    for linha in stderr.lines().take(20) {
        println!("stderr|{linha}");
    }
    let stdout = String::from_utf8_lossy(&medida.saida.stdout);
    for linha in stdout.lines().take(10) {
        println!("stdout|{linha}");
    }
    for n in &medida.negacoes {
        println!(
            "negacao processo={} pid={} op={} alvo={} x{}",
            n.processo, n.pid, n.operacao, n.alvo, n.ocorrencias
        );
    }
    println!("total={}", medida.negacoes.len());
    // O1: o código de saída do filho medido manda no do medidor.
    if !medida.saida.status.success() {
        return Err(format!(
            "o comando medido terminou com código {:?}",
            medida.saida.status.code()
        ));
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match rodar(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}
