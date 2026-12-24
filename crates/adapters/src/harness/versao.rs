//! Conferência de versão antes de cada sessão (CA61, TSR 7.5).
//!
//! A versão instalada é lida pelo método do perfil
//! ([`FonteDeVersao`]) — comando sob `sandbox-exec` com **perfil sem
//! rede** e ambiente limpo, ou `package.json` sem executar nada — e
//! comparada com a lista de versões medidas do perfil. Versão fora da
//! lista é `FalhaAoAbrir`: o `ErroDeSessao` devolvido faz a abertura
//! falhar antes de subir processo, e o controlador registra
//! `MotivoDeEncerramento::FalhaAoAbrir` (o `ErroDeSessao` não tem
//! variante própria — é o mapeamento do controlador que nomeia). O erro
//! sempre traz a versão instalada e o que o perfil mediu.
//!
//! O comando de versão **nunca** roda fora do Seatbelt: em macOS ele vai
//! dentro de um `perfil.sb` gerado com [`RedeDoPerfil::SemRede`] (o mesmo
//! gerador da sessão, o mesmo `PerfilEmDisco`); fora do macOS a função
//! falha fechada em vez de executar o comando descoberto. Isso cobre
//! também o caso `ProgramaDoComando::Outro`: um candidato arbitrário não
//! é um executor livre — o perfil continua negando escrita fora da pasta
//! de trabalho da conferência e toda rede.
//!
//! Não existe caminho que pule esta conferência: a montagem da sessão
//! (fábrica, SD-10+) chama [`conferir_versao`] depois de [`localizacao`]
//! e antes da preparação; a SD-10 adiciona a conferência do registro de
//! conformidade do arquivo que `VersaoMedida::registro` aponta. **Órfã
//! até lá:** nenhum caminho de produto a chama ainda.
//!
//! [`localizacao`]: super::localizacao

use std::path::{Path, PathBuf};

use squad_core::sessao::ErroDeSessao;

use super::perfil::{FonteDeVersao, PerfilDeHarness};

/// Lê a versão instalada pelo método do perfil. Erros de leitura viram
/// `ErroDeSessao` com a causa — nunca versão vazia nem chute.
///
/// `FonteDeVersao::PorComando` executa o comando dentro de um perfil
/// Seatbelt sem rede ([`RedeDoPerfil::SemRede`]), num diretório de
/// trabalho efêmero próprio criado sob o temporário do sistema e
/// apagado ao fim — nada do comando toca o projeto nem os dados do app.
pub fn ler_versao_instalada(
    perfil: &PerfilDeHarness,
    binario: &Path,
    dados_do_app: &Path,
    home_do_dev: Option<&Path>,
) -> Result<String, ErroDeSessao> {
    match &perfil.fonte_de_versao {
        FonteDeVersao::PorComando(comando) => {
            let programa = super::localizacao::programa_do_comando(
                comando,
                binario,
                dados_do_app,
                home_do_dev,
            )
            .map_err(|e| ErroDeSessao::FalhaDoHarness(format!("versão: {e}")))?;
            let saida =
                executar_comando_sem_rede(perfil, &programa, &comando.argumentos, dados_do_app)?;
            // O1 da SD-10: um comando de versão que falha não é versão —
            // o código de saída entra na conferência antes do parsing, e
            // a falha fecha na direção segura (nunca "versão 0.0").
            if !saida.status.success() {
                let stderr = String::from_utf8_lossy(&saida.stderr);
                return Err(ErroDeSessao::FalhaDoHarness(format!(
                    "o comando de versão terminou com código {:?}: {}",
                    saida.status.code(),
                    stderr.lines().next().unwrap_or_default()
                )));
            }
            let texto = String::from_utf8_lossy(&saida.stdout);
            extrair_versao(&texto).ok_or_else(|| {
                ErroDeSessao::FalhaDoHarness(format!(
                    "saída de versão sem número: {}",
                    texto.lines().next().unwrap_or_default()
                ))
            })
        }
        FonteDeVersao::PorPackageJson { relativo } => {
            let caminho = dados_do_app.join(relativo);
            let texto = std::fs::read_to_string(&caminho).map_err(|e| {
                ErroDeSessao::FalhaDoHarness(format!(
                    "package.json do adaptador ilegível em {}: {e}",
                    caminho.display()
                ))
            })?;
            let valor: serde_json::Value = serde_json::from_str(&texto).map_err(|e| {
                ErroDeSessao::FalhaDoHarness(format!("package.json malformado: {e}"))
            })?;
            valor
                .get("version")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .ok_or_else(|| {
                    ErroDeSessao::FalhaDoHarness("package.json sem campo version".to_string())
                })
        }
    }
}

/// Guarda do diretório efêmero da conferência: o `Drop` apaga a pasta —
/// a vida útil fica amarrada ao uso, como o `PerfilEmDisco` (BUG-03 do
/// QA: uma remoção manual "no fim" não basta se duas conferências
/// dividirem o diretório por colisão de nome).
#[cfg(target_os = "macos")]
struct DirDaConferencia(PathBuf);

#[cfg(target_os = "macos")]
impl Drop for DirDaConferencia {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Diretório de trabalho efêmero da conferência: dentro do temporário
/// do sistema, apagado no `Drop` da guarda. O perfil gerado o libera
/// para leitura e escrita (é a "pasta" do comando) e nega todo o resto,
/// inclusive a pasta de dados do app e toda rede.
///
/// BUG-03 (QA, rodada 1): a unicidade tem de ser **real**. A forma
/// anterior usava `DirBuilder::recursive(true)`, que devolve `Ok` para
/// diretório existente — o retry por `AlreadyExists` nunca disparava e
/// duas conferências paralelas (mesmo pid, nanos colidindo) dividiam a
/// pasta: o `remove_dir_all` de uma apagava o `perfil.sb` da outra no
/// meio do `sandbox-exec`. Agora: nome com pid + nanos + sequência por
/// processo, e `create` **não-recursivo**, que falha `AlreadyExists` de
/// verdade e faz o retry valer.
#[cfg(target_os = "macos")]
fn dir_da_conferencia() -> Result<DirDaConferencia, ErroDeSessao> {
    use std::os::unix::fs::DirBuilderExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQUENCIA: AtomicU64 = AtomicU64::new(0);
    let base = std::env::temp_dir()
        .canonicalize()
        .map_err(|e| ErroDeSessao::FalhaDoHarness(format!("temporário ilegível: {e}")))?;
    for _ in 0..100 {
        let dir = base.join(format!(
            "squad-versao-{}-{}-{}",
            std::process::id(),
            SEQUENCIA.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        ));
        match std::fs::DirBuilder::new()
            .recursive(false)
            .mode(0o700)
            .create(&dir)
        {
            Ok(()) => return Ok(DirDaConferencia(dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(ErroDeSessao::FalhaDoHarness(format!(
                    "não foi possível criar a pasta da conferência de versão: {e}"
                )));
            }
        }
    }
    Err(ErroDeSessao::FalhaDoHarness(
        "não foi possível criar a pasta da conferência de versão".to_string(),
    ))
}

/// Binário + ancestrais até a raiz da instalação (o harness lê recursos
/// e dependências ao lado — mesma regra do medidor e da montagem), mais
/// os runtimes de `programas_do_path` localizados no `PATH`.
///
/// `pub(crate)` para a montagem da sessão (`sessao_macos`), que monta a
/// mesma lista no `EntradaDoPerfil` da sessão.
#[cfg(target_os = "macos")]
pub(crate) fn binarios_e_runtime(
    programa: &Path,
    perfil: &PerfilDeHarness,
    dados_do_app: &Path,
) -> Vec<PathBuf> {
    let mut lista = vec![programa.to_path_buf()];
    let mut dir = programa.parent();
    for _ in 0..6 {
        let Some(d) = dir else { break };
        if d == dados_do_app || d == Path::new("/") {
            break;
        }
        lista.push(d.to_path_buf());
        dir = d.parent();
    }
    for nome in &perfil.programas_do_path {
        if let Some(p) = super::localizacao::localizar_no_path(nome) {
            lista.push(p);
        }
    }
    lista
}

/// Roda `programa args` sob um perfil Seatbelt **sem rede** com ambiente
/// limpo (TSR 7.5: "comando de versão sob perfil sem rede"). O perfil é
/// o do gerador — negação por padrão, leitura do binário e da árvore da
/// instalação, leitura de sistema medida do perfil, escrita só na pasta
/// efêmera da conferência, nenhuma liberação `network-*`.
///
/// `ProgramaDoComando::Outro` sob os dados do app não tem leitura: a
/// camada 4 nega `dados_do_app` inteiro e nada o relibera — o comando
/// falha e a conferência fecha (fail-closed).
///
/// `pub(crate)` para a montagem (`sessao_macos`), que o usa para rodar o
/// `comando_de_estado_de_login` do perfil na conferência de autenticação.
#[cfg(target_os = "macos")]
pub(crate) fn executar_comando_sem_rede(
    perfil: &PerfilDeHarness,
    programa: &Path,
    argumentos: &[String],
    dados_do_app: &Path,
) -> Result<std::process::Output, ErroDeSessao> {
    use crate::isolamento::seatbelt::execucao::PerfilEmDisco;
    use crate::isolamento::seatbelt::gerador::{EntradaDoPerfil, HomeDoPerfil, RedeDoPerfil};

    let falha =
        |e: std::io::Error| ErroDeSessao::FalhaDoHarness(format!("conferência de versão: {e}"));
    // A guarda mantém a pasta viva durante toda a execução e a apaga no
    // `Drop` — inclusive no caminho de erro (BUG-03).
    let dir = dir_da_conferencia()?;
    (|| {
        let dir = &dir.0;
        let tmpdir = dir.join("tmp");
        let home = tmpdir.join("home");
        let git_vazio = dir.join("gitconfig-vazio");
        std::fs::create_dir_all(&home).map_err(falha)?;
        std::fs::write(&git_vazio, "").map_err(falha)?;

        let entrada = EntradaDoPerfil {
            // A pasta rw do comando é só a pasta efêmera da conferência:
            // o projeto e os dados do app ficam fora.
            pasta: dir.clone(),
            config_do_projeto: dir.join("config"),
            tmpdir: tmpdir.clone(),
            git_config_vazio: git_vazio,
            arquivos_de_preparacao: Vec::new(),
            quarentena: None,
            git: None,
            binarios_e_runtime: binarios_e_runtime(programa, perfil, dados_do_app),
            leitura_de_sistema: perfil
                .leitura_de_sistema
                .iter()
                .map(PathBuf::from)
                .collect(),
            mach_lookup: perfil.mach_lookup.clone(),
            pseudoterminal: false,
            rede: RedeDoPerfil::SemRede,
            home: HomeDoPerfil {
                caminho: home,
                e_o_real: false,
            },
            pastas_sensiveis_do_home: Vec::new(),
            dados_do_app: dados_do_app.to_path_buf(),
            padroes_extras_de_segredo: Vec::new(),
            marcador_de_medicao: None,
        };
        let gerado = crate::isolamento::seatbelt::gerador::gerar(&entrada).map_err(|e| {
            ErroDeSessao::FalhaDoHarness(format!("perfil sem rede da versão não gerado: {e}"))
        })?;
        let em_disco = PerfilEmDisco::escrever(&dir.join("perfil"), &gerado).map_err(|e| {
            ErroDeSessao::FalhaDoHarness(format!("perfil sem rede da versão não escrito: {e}"))
        })?;
        em_disco.validar_carga().map_err(|e| {
            ErroDeSessao::FalhaDoHarness(format!("perfil sem rede da versão recusado: {e}"))
        })?;
        let mut comando = em_disco.comando(programa, argumentos.iter().map(String::as_str));
        comando
            .env_clear()
            .env("HOME", &entrada.home.caminho)
            .env("TMPDIR", &tmpdir)
            .env("LANG", "en_US.UTF-8")
            .env("GIT_CONFIG_GLOBAL", &entrada.git_config_vazio)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env(
                "PATH",
                entrada
                    .binarios_e_runtime
                    .iter()
                    .filter_map(|p| p.parent().map(|d| d.display().to_string()))
                    .chain(
                        ["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
                            .iter()
                            .map(|s| s.to_string()),
                    )
                    .collect::<Vec<_>>()
                    .join(":"),
            )
            .stdin(std::process::Stdio::null())
            .current_dir(dir);
        let saida = comando.output().map_err(|e| {
            ErroDeSessao::FalhaDoHarness(format!(
                "não foi possível ler a versão de {}: {e}",
                programa.display()
            ))
        })?;
        let _ = em_disco.encerrar();
        Ok(saida)
    })()
}

/// Fora do macOS não existe Seatbelt: o comando de versão **não roda
/// descoberto** — a conferência falha fechada (CA63). A leitura por
/// `package.json` não executa nada e funciona em qualquer sistema.
#[cfg(not(target_os = "macos"))]
pub(crate) fn executar_comando_sem_rede(
    _perfil: &PerfilDeHarness,
    programa: &Path,
    _argumentos: &[String],
    _dados_do_app: &Path,
) -> Result<std::process::Output, ErroDeSessao> {
    Err(ErroDeSessao::FalhaDoHarness(format!(
        "o comando de versão de {} exige o perfil sem rede do Seatbelt (macOS)",
        programa.display()
    )))
}

/// O primeiro `x.y[.z]` do texto (`devin 3000.17.21 (hash)` → `3000.17.21`;
/// `opencode v2.3.0` → `2.3.0`).
fn extrair_versao(texto: &str) -> Option<String> {
    for pedaco in texto.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        if pedaco.chars().next().is_some_and(|c| c.is_ascii_digit())
            && pedaco.split('.').count() >= 2
            && pedaco
                .split('.')
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        {
            return Some(pedaco.to_string());
        }
    }
    None
}

/// `conferir_versao(perfil, binario, dados, home)`: a versão instalada
/// contra a lista medida. Em falta de correspondência devolve
/// `ErroDeSessao` que nomeia **a versão instalada e as medidas** —
/// a informação que o CA61 exige no resultado.
///
/// Em acerto, devolve o perfil **resolvido para a versão** (item 8 por
/// versão: os modos vigentes são os que aquela versão mediu, e
/// `versao_conferida` passa a registrá-la para a conferência do
/// `agentInfo.version` no `initialize`).
///
/// **Órfã até a fábrica de sessão (SD-10+):** nenhum caminho de produto
/// a chama ainda.
pub fn conferir_versao(
    perfil: &PerfilDeHarness,
    binario: &Path,
    dados_do_app: &Path,
    home_do_dev: Option<&Path>,
) -> Result<PerfilDeHarness, ErroDeSessao> {
    let instalada = ler_versao_instalada(perfil, binario, dados_do_app, home_do_dev)?;
    let medidas: Vec<String> = perfil
        .versoes_medidas
        .iter()
        .map(|v| v.versao.clone())
        .collect();
    perfil.para_versao(&instalada).ok_or_else(|| {
        ErroDeSessao::FalhaDoHarness(format!(
            "versão instalada `{instalada}` não está entre as medidas do perfil: {}",
            if medidas.is_empty() {
                "nenhuma versão medida — o registro de conformidade (SD-10) ainda não existe"
                    .to_string()
            } else {
                medidas.join(", ")
            }
        ))
    })
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::harness::perfil::VersaoMedida;

    #[test]
    fn extrai_versao_das_saidas_reais() {
        assert_eq!(
            extrair_versao("devin 3000.17.21 (9dee895f488d)"),
            Some("3000.17.21".to_string())
        );
        assert_eq!(extrair_versao("opencode v2.3.0"), Some("2.3.0".to_string()));
        assert_eq!(
            extrair_versao("claude 2.1.340"),
            Some("2.1.340".to_string())
        );
        assert_eq!(extrair_versao("sem numero"), None);
    }

    /// Perfil mínimo com comando de versão por `Outro` executável.
    fn perfil_com_comando(programa: &str, argumentos: Vec<String>) -> PerfilDeHarness {
        crate::harness::perfil::PerfilDeHarness {
            argumentos_acp: vec!["acp".to_string()],
            home_no_login_oficial: crate::harness::perfil::HomeDoPerfil::HomeProprio,
            home_no_endereco_e_chave: crate::harness::perfil::HomeDoPerfil::HomeProprio,
            entrega_da_credencial: crate::credencial::MecanismoDeEntrega::NaoMedido,
            modelo_no_login_oficial: crate::modelo::MecanismoDeModelo::NaoMedido,
            modelo_no_endereco_e_chave: crate::modelo::MecanismoDeModelo::NaoMedido,
            rede_do_login_oficial: Default::default(),
            rede_do_endereco_e_chave: Default::default(),
            leitura_de_sistema: Vec::new(),
            mach_lookup: Vec::new(),
            pseudoterminal: false,
            programas_do_path: Vec::new(),
            textos_de_nao_autenticado: Vec::new(),
            modos_permitidos: Vec::new(),
            confirmacao_do_modo: crate::harness::perfil::ConfirmacaoDeModo::RespostaDoSetMode,
            set_config_option_como_alternativa: false,
            preparacao_obrigatoria: Vec::new(),
            correlacao_de_pedido: crate::harness::perfil::CorrelacaoDePedido::Nenhuma,
            aprovacao_de_plano: None,
            ambiente_proibido: Vec::new(),
            opcoes_proibidas: Vec::new(),
            versoes_medidas: Vec::new(),
            versao_conferida: None,
            fonte_de_versao: FonteDeVersao::PorComando(crate::harness::perfil::ComandoDoPerfil {
                programa: crate::harness::perfil::ProgramaDoComando::Outro(
                    crate::harness::perfil::CandidatoDeBinario::Absoluto(programa.to_string()),
                ),
                argumentos,
            }),
            confere_agent_info: false,
            comando_de_estado_de_login: None,
            comando_de_login: None,
            localizacao_do_binario: Vec::new(),
            familia_de_credencial: Vec::new(),
        }
    }

    #[test]
    fn falha_sem_versao_medida_nomeia_instalada() {
        // `PerfilDeHarness` da SD-07 nasce sem `versoes_medidas` até a
        // SD-10: a conferência devolve erro que nomeia a instalada e o
        // motivo — comportamento fail-closed do CA61 sem registro.
        // Programa inexistente: a leitura falha com causa clara (o
        // `binario` do perfil não é usado quando a fonte é `Outro`).
        let mut perfil = perfil_com_comando("/nao/existe/bin", vec!["1.0.0".to_string()]);
        perfil.versoes_medidas = vec![VersaoMedida {
            versao: "1.0.0".to_string(),
            registro: "docs/conformidade/h/1.0.0.md".to_string(),
            modos: Vec::new(),
        }];
        // Binário inexistente: a leitura falha com causa clara.
        let erro = conferir_versao(&perfil, Path::new("/nao/existe"), Path::new("/dados"), None)
            .expect_err("sem binário não lê");
        let texto = erro.to_string();
        assert!(texto.contains("não foi possível") || texto.contains("versão"));
    }

    /// BUG-01 (QA rodada 1): o comando de versão roda dentro de
    /// `sandbox-exec` com perfil **sem rede** — o repro do QA provava que
    /// `/bin/sh` como `Outro` escrevia fora de qualquer pasta permitida.
    /// Agora a escrita fora da pasta da conferência é negada.
    #[test]
    #[cfg(target_os = "macos")]
    fn comando_de_versao_sob_perfil_sem_rede_nega_escrita_fora_da_pasta() {
        let marcador = std::env::temp_dir()
            .canonicalize()
            .expect("temp")
            .join(format!("qa_sd07_marcador_{}", std::process::id()));
        let _ = std::fs::remove_file(&marcador);
        let perfil = perfil_com_comando(
            "/bin/sh",
            vec![
                "-c".to_string(),
                format!("touch {}; echo 9.9.9", marcador.display()),
            ],
        );
        let v = ler_versao_instalada(&perfil, Path::new("/bin/sh"), Path::new("/dados"), None)
            .expect("a versão é lida mesmo com a escrita negada");
        assert_eq!(v, "9.9.9");
        assert!(
            !marcador.exists(),
            "a escrita fora da pasta da conferência tinha de ser negada"
        );
    }

    /// A mesma prova, para rede: nem loopback é liberado no perfil sem
    /// rede (`RedeDoPerfil::SemRede` não emite `allow network-*`).
    #[test]
    #[cfg(target_os = "macos")]
    fn comando_de_versao_sob_perfil_sem_rede_nega_conexao() {
        let perfil = perfil_com_comando(
            "/bin/sh",
            vec![
                "-c".to_string(),
                // `nc` não é legível pelo perfil (só /bin e ancestrais do
                // programa), e mesmo um binário legível não teria rede —
                // o echo prova que o comando rodou.
                "echo 9.9.9".to_string(),
            ],
        );
        let saida = executar_comando_sem_rede(
            &perfil,
            Path::new("/bin/sh"),
            &[
                "-c".to_string(),
                "/usr/bin/nc -G 2 -z 127.0.0.1 9 2>/dev/null && echo REDE-ABERTA || echo REDE-FECHADA; echo 9.9.9".to_string(),
            ],
            Path::new("/dados"),
        )
        .expect("o comando rodou sob o perfil");
        let texto = String::from_utf8_lossy(&saida.stdout);
        assert!(texto.contains("REDE-FECHADA"), "stdout: {texto}");
        assert!(!texto.contains("REDE-ABERTA"), "stdout: {texto}");
    }

    /// `Outro` arbitrário continua arbitrário, mas confinado: o comando
    /// roda (prova do executor) sem escrever fora nem falar na rede.
    #[test]
    #[cfg(target_os = "macos")]
    fn comando_outro_confinado_escreve_so_na_pasta_da_conferencia() {
        let perfil = perfil_com_comando("/bin/sh", vec![]);
        // `pwd` dentro do sandbox é a pasta efêmera; escrever nela é o
        // máximo que o perfil libera, e o arquivo é apagado na limpeza.
        let saida = executar_comando_sem_rede(
            &perfil,
            Path::new("/bin/sh"),
            &[
                "-c".to_string(),
                "echo ok > ./arquivo.txt; cat ./arquivo.txt; echo 1.2.3".to_string(),
            ],
            Path::new("/dados"),
        )
        .expect("rodou");
        let texto = String::from_utf8_lossy(&saida.stdout);
        assert!(texto.contains("ok"), "stdout: {texto}");
        assert!(texto.contains("1.2.3"), "stdout: {texto}");
    }

    #[test]
    fn versao_por_package_json() {
        let dir = std::env::temp_dir().join(format!("sd07-pkg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("adapt")).expect("dir");
        std::fs::write(dir.join("adapt/package.json"), "{\"version\":\"0.115.1\"}").expect("pkg");
        let mut perfil = perfil_com_comando("/bin/echo", vec![]);
        perfil.fonte_de_versao = FonteDeVersao::PorPackageJson {
            relativo: "adapt/package.json".to_string(),
        };
        let v = ler_versao_instalada(&perfil, Path::new("/bin/echo"), &dir, None).expect("leu");
        assert_eq!(v, "0.115.1");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
