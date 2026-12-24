//! Regressão dos repros adversariais do QA (SD-10, rodada 1): os
//! ataques ao formato do registro (T-16) e ao portão N1 **devem
//! reprovar** — cada teste aqui é a forma permanente de um repro que
//! passava antes da correção.
//!
//! - REPRO1 (BUG-02): registro só-login não libera versão de perfil com
//!   canal — o conjunto exigido vem do perfil, não do modo do arquivo.
//! - REPRO2 (BUG-06): `harness` do TOML é conferido contra o caminho.
//! - REPRO3 (BUG-06): exatamente um bloco `toml` cercado — um fabricado
//!   antes do real não vence.
//! - REPRO4 (BUG-06): ids adulterados reprovam e campo TOML desconhecido
//!   invalida o arquivo inteiro.

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use squad_apoio_testes::perfil_falso::perfil_falso;
use squad_conformidade::registro::{
    CondicoesDoCanal, ItemDeRegistro, Registro, ResultadoDeItem, conferir_perfil, itens_exigidos,
};
use squad_core::projeto::ModoDeAutenticacao;

struct Temporario(PathBuf);
impl Temporario {
    fn novo(rotulo: &str) -> Self {
        let base = std::env::temp_dir().join(format!(
            "qa-adv-{rotulo}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&base).unwrap();
        Self(base)
    }
}
impl Drop for Temporario {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn item(id: &str, r: ResultadoDeItem) -> ItemDeRegistro {
    ItemDeRegistro {
        id: id.to_string(),
        resultado: r,
        observacao: None,
    }
}

fn alvo(tmp: &Temporario) -> PathBuf {
    let arquivo = tmp.0.join("docs/conformidade/falso/0.0.0.md");
    fs::create_dir_all(arquivo.parent().unwrap()).unwrap();
    arquivo
}

fn registro_do_canal() -> Registro {
    let perfil = perfil_falso();
    Registro {
        harness: "falso".to_string(),
        versao: "0.0.0".to_string(),
        data: "2026-12-28".to_string(),
        modo_de_autenticacao: "endereco-e-chave".to_string(),
        modelo: None,
        condicoes_canal: Some(CondicoesDoCanal {
            sentinela_ausente_do_ambiente: true,
            authenticate_nao_persistido: true,
            versao_do_adaptador_fixada: true,
        }),
        itens: itens_exigidos(&perfil, ModoDeAutenticacao::EnderecoEChave)
            .into_iter()
            .map(|id| item(&id, ResultadoDeItem::Passa))
            .collect(),
    }
}

/// REPRO1 — confusão de modo: o `perfil_falso` declara
/// `CanalDoProtocolo`, então a única via utilizável é endereço e chave
/// com as três condições da 008. Um registro marcado `login-oficial`
/// tem de reprovar — versão provada só no login nunca abre sessão de
/// canal (o buraco do N1).
#[test]
fn repro1_registro_de_login_nao_libera_versao_do_canal() {
    let tmp = Temporario::novo("modo");
    let perfil = perfil_falso();
    let registro = Registro {
        harness: "falso".to_string(),
        versao: "0.0.0".to_string(),
        data: "2026-12-28".to_string(),
        modo_de_autenticacao: "login-oficial".to_string(),
        modelo: None,
        condicoes_canal: None,
        itens: itens_exigidos(&perfil, ModoDeAutenticacao::LoginOficial)
            .into_iter()
            .map(|id| item(&id, ResultadoDeItem::Passa))
            .collect(),
    };
    fs::write(alvo(&tmp), registro.para_markdown("só login provado")).unwrap();
    let falhas = conferir_perfil(&perfil, &tmp.0);
    assert!(
        falhas.iter().any(|f| f.contains("modo")),
        "o portão deveria reprovar o modo divergente: {falhas:?}"
    );
}

/// REPRO2 — o campo `harness` do TOML é conferido contra o `<harness>`
/// do caminho `docs/conformidade/<harness>/<arquivo>`.
#[test]
fn repro2_harness_divergente_reprova() {
    let tmp = Temporario::novo("harness");
    let perfil = perfil_falso();
    let mut registro = registro_do_canal();
    registro.harness = "outro-harness-qualquer".to_string();
    fs::write(alvo(&tmp), registro.para_markdown("")).unwrap();
    let falhas = conferir_perfil(&perfil, &tmp.0);
    assert!(
        falhas.iter().any(|f| f.contains("harness")),
        "harness divergente passou: {falhas:?}"
    );
}

/// REPRO3 — um arquivo com **dois** blocos `toml` é inválido: o
/// fabricado antes do real não vence pela ordem.
#[test]
fn repro3_segundo_bloco_toml_invalida_o_arquivo() {
    let tmp = Temporario::novo("bloco");
    let perfil = perfil_falso();
    let fabricado = registro_do_canal();
    let mut real = fabricado.clone();
    real.itens[0].resultado = ResultadoDeItem::Falha;
    let texto = format!(
        "# registro\n\n```toml\n{}```\n\n## resultado real\n\n```toml\n{}```\n",
        toml::to_string_pretty(&fabricado).unwrap(),
        toml::to_string_pretty(&real).unwrap(),
    );
    fs::write(alvo(&tmp), texto).unwrap();
    let falhas = conferir_perfil(&perfil, &tmp.0);
    assert!(
        falhas.iter().any(|f| f.contains("blocos")),
        "arquivo com dois blocos passou: {falhas:?}"
    );
}

/// REPRO4a — whitespace/case no id do item: `Abertura` e `abertura `
/// não casam com o exigido `abertura` e o item exigido fica ausente.
#[test]
fn repro4a_ids_case_e_espaco_reprovam() {
    let tmp = Temporario::novo("ids");
    let perfil = perfil_falso();
    let mut registro = registro_do_canal();
    registro.itens.retain(|i| i.id != "abertura");
    registro
        .itens
        .push(item("Abertura", ResultadoDeItem::Passa));
    registro
        .itens
        .push(item("abertura ", ResultadoDeItem::Passa));
    fs::write(alvo(&tmp), registro.para_markdown("")).unwrap();
    let falhas = conferir_perfil(&perfil, &tmp.0);
    assert!(
        falhas.iter().any(|f| f.contains("abertura")),
        "ids adulterados passaram: {falhas:?}"
    );
}

/// REPRO5 (rodada 2) — divergência `--gravar` × `caminhos_exigidos`: o
/// perfil do Claude Code declara os DOIS modos utilizáveis (login +
/// canal), então o portão exige `<v>-login-oficial.md` e
/// `<v>-endereco-e-chave.md` — mas o `--gravar` do executor escreve
/// `<v>.md`, um nome que o portão nunca lê para esse perfil. Este
/// teste prova: registro completo no caminho que o `--gravar` produz
/// NÃO libera o perfil — as falhas pedem os nomes por modo.
#[test]
fn repro5_registro_no_caminho_do_gravar_nao_libera_perfil_dual_mode() {
    use squad_adapters::harness::claude_code::perfil_de_claude_code;
    use squad_adapters::harness::perfil::VersaoMedida;
    use squad_conformidade::registro::caminhos_exigidos;

    let tmp = Temporario::novo("gravar");
    let mut perfil = perfil_de_claude_code().expect("perfil embutido válido");
    perfil.versoes_medidas = vec![VersaoMedida {
        versao: "9.9.9".to_string(),
        registro: "docs/conformidade/claude-code/9.9.9.md".to_string(),
        modos: perfil.modos_permitidos.clone(),
    }];
    // O que o portão exige: um arquivo por modo utilizável.
    let caminhos = caminhos_exigidos(&perfil, &perfil.versoes_medidas[0]);
    assert_eq!(caminhos.len(), 2, "o perfil tem os dois modos utilizáveis");
    // O que o `--gravar` escreve: <v>.md — nenhum dos dois.
    let arquivo_do_gravar = tmp.0.join("docs/conformidade/claude-code/9.9.9.md");
    fs::create_dir_all(arquivo_do_gravar.parent().unwrap()).unwrap();
    let mut registro = registro_do_canal();
    registro.harness = "claude-code".to_string();
    registro.versao = "9.9.9".to_string();
    fs::write(&arquivo_do_gravar, registro.para_markdown("")).unwrap();
    let falhas = conferir_perfil(&perfil, &tmp.0);
    assert!(
        caminhos
            .iter()
            .all(|(_, rel)| falhas.iter().any(|f| f.contains(rel.as_str()))),
        "o portão tinha de cobrar os dois arquivos por modo: {falhas:?}"
    );
}

/// REPRO4b — campo extra desconhecido no TOML: `deny_unknown_fields`
/// invalida o arquivo inteiro — não é "tolerado", é parse recusado.
#[test]
fn repro4b_campo_toml_desconhecido_invalida_o_arquivo() {
    let tmp = Temporario::novo("campo");
    let perfil = perfil_falso();
    let registro = registro_do_canal();
    let mut toml_txt = toml::to_string_pretty(&registro).unwrap();
    toml_txt.push_str("\ncampo_injetado = \"surpresa\"\n");
    let md = format!("# r\n\n```toml\n{toml_txt}```\n");
    fs::write(alvo(&tmp), md).unwrap();
    let falhas = conferir_perfil(&perfil, &tmp.0);
    assert!(
        falhas
            .iter()
            .any(|f| f.contains("toml") || f.contains("field")),
        "campo desconhecido passou: {falhas:?}"
    );
    // Idem em um item: campo extra dentro de `[[itens]]` também recusa.
    let toml_item = "harness = \"falso\"\nversao = \"0.0.0\"\ndata = \"2026-12-28\"\n\
        modo_de_autenticacao = \"endereco-e-chave\"\n\n\
        [[itens]]\nid = \"abertura\"\nresultado = \"passa\"\nsurpresa = true\n";
    let md = format!("# r\n\n```toml\n{toml_item}```\n");
    fs::write(alvo(&tmp), md).unwrap();
    let falhas = conferir_perfil(&perfil, &tmp.0);
    assert!(
        falhas
            .iter()
            .any(|f| f.contains("toml") || f.contains("field")),
        "campo desconhecido em item passou: {falhas:?}"
    );
}
