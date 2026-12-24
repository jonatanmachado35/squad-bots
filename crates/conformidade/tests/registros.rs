//! O portão de registros (N1/T-16) contra arquivos de verdade: o
//! rascunho commitado do falso fecha o ciclo `suíte → registro →
//! portão`, e fixtures sintéticas cobrem as direções de falha (ausente,
//! malformado, versão divergente, item falho).

#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use squad_apoio_testes::perfil_falso::perfil_falso;
use squad_conformidade::registro::{Registro, ResultadoDeItem, conferir_perfil, itens_exigidos};
use squad_core::projeto::ModoDeAutenticacao;

struct Temporario(PathBuf);

impl Temporario {
    fn novo(rotulo: &str) -> Self {
        let base = std::env::temp_dir().join(format!(
            "squad-conformidade-registros-{rotulo}-{}-{}",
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
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A raiz do repositório (dois níveis acima do manifesto do crate).
fn raiz_do_repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("raiz do workspace")
        .to_path_buf()
}

#[test]
fn o_rascunho_commitado_do_falso_esta_completo() {
    let perfil = perfil_falso();
    let falhas = conferir_perfil(&perfil, &raiz_do_repo());
    assert!(
        falhas.is_empty(),
        "o portão reprovou o rascunho: {falhas:?}"
    );
}

#[test]
fn registro_ausente_fecha_na_direcao_segura() {
    let perfil = perfil_falso();
    let vazio = Temporario::novo("vazio");
    let falhas = conferir_perfil(&perfil, vazio.caminho());
    assert_eq!(falhas.len(), 1);
    assert!(falhas[0].contains("docs/conformidade/falso/0.0.0.md"));
}

#[test]
fn registro_malformado_e_versao_divergente_fecham() {
    let tmp = Temporario::novo("mal");
    let arquivo = tmp.caminho().join("docs/conformidade/falso/0.0.0.md");
    fs::create_dir_all(arquivo.parent().expect("dir")).expect("dir");

    // Malformado: sem bloco toml.
    fs::write(&arquivo, "# registro sem bloco\n").expect("escreve");
    let falhas = conferir_perfil(&perfil_falso(), tmp.caminho());
    assert!(falhas.iter().any(|f| f.contains("bloco")), "{falhas:?}");

    // Versão divergente da declarada no perfil.
    let divergente = Registro {
        harness: "falso".to_string(),
        versao: "9.9.9".to_string(),
        data: "2026-12-28".to_string(),
        modo_de_autenticacao: "endereco-e-chave".to_string(),
        modelo: None,
        condicoes_canal: None,
        itens: Vec::new(),
    };
    fs::write(&arquivo, divergente.para_markdown("")).expect("escreve");
    let falhas = conferir_perfil(&perfil_falso(), tmp.caminho());
    assert!(falhas.iter().any(|f| f.contains("versão")), "{falhas:?}");
}

#[test]
fn item_falho_e_item_ausente_fecham() {
    let tmp = Temporario::novo("falho");
    let arquivo = tmp.caminho().join("docs/conformidade/falso/0.0.0.md");
    fs::create_dir_all(arquivo.parent().expect("dir")).expect("dir");
    let perfil = perfil_falso();
    let modo = ModoDeAutenticacao::EnderecoEChave;

    // Completo, mas com um item falhado.
    let mut falhado = Registro {
        harness: "falso".to_string(),
        versao: "0.0.0".to_string(),
        data: "2026-12-28".to_string(),
        modo_de_autenticacao: "endereco-e-chave".to_string(),
        modelo: None,
        condicoes_canal: Some(squad_conformidade::registro::CondicoesDoCanal {
            sentinela_ausente_do_ambiente: true,
            authenticate_nao_persistido: true,
            versao_do_adaptador_fixada: true,
        }),
        itens: itens_exigidos(&perfil, modo)
            .into_iter()
            .map(|id| item(id, ResultadoDeItem::Passa))
            .collect(),
    };
    falhado.itens[0].resultado = ResultadoDeItem::Falha;
    falhado.itens[0].observacao = Some("visto falhando".to_string());
    fs::write(&arquivo, falhado.para_markdown("")).expect("escreve");
    let falhas = conferir_perfil(&perfil, tmp.caminho());
    assert!(falhas.iter().any(|f| f.contains("falhou")), "{falhas:?}");

    // Sem um item exigido: reprova por omissão.
    let mut parcial = falhado.clone();
    for i in &mut parcial.itens {
        i.resultado = ResultadoDeItem::Passa;
        i.observacao = None;
    }
    parcial.itens.retain(|i| i.id != "abertura");
    fs::write(&arquivo, parcial.para_markdown("")).expect("escreve");
    let falhas = conferir_perfil(&perfil, tmp.caminho());
    assert!(falhas.iter().any(|f| f.contains("ausente")), "{falhas:?}");
}

fn item(id: String, resultado: ResultadoDeItem) -> squad_conformidade::registro::ItemDeRegistro {
    squad_conformidade::registro::ItemDeRegistro {
        id,
        resultado,
        observacao: None,
    }
}
