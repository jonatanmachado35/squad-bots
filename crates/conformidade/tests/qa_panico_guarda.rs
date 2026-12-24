//! QA adversarial (rodada 2, BUG-01): a `GuardaDeLimpeza` tem de apagar
//! a referência do cofre **mesmo num unwind de `panic!`** — o caminho
//! que a closure manual da rodada 1 não cobria.
#![cfg(target_os = "macos")]
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use squad_adapters::cofre::{Cofre, CofreEmMemoria, referencia_para};
use squad_conformidade::credencial::{GuardaDeLimpeza, resolver};
use squad_core::projeto::IdDeProjeto;
use squad_core::segredo::Segredo;

const CHAVE_REAL: &str = "chave-real-do-operador-qa-panico";

/// panic! no meio da "execução" (depois da credencial resolvida e da
/// guarda criada): o unwind tem de atravessar o `Drop` e a entrada não
/// pode sobrar no cofre.
#[test]
fn panic_no_meio_da_execucao_ainda_apaga_a_entrada() {
    let cofre: Arc<dyn Cofre> = Arc::new(CofreEmMemoria::novo());
    let referencia = referencia_para(&IdDeProjeto::novo("conformidade-panico"));
    cofre
        .gravar(&referencia, &Segredo::novo(CHAVE_REAL))
        .expect("pré-grava a chave real");

    let resultado = catch_unwind(AssertUnwindSafe(|| {
        let (valor, _origem) =
            resolver(&*cofre, &referencia, || "sent".to_string()).expect("resolve");
        let _guarda = GuardaDeLimpeza::nova(Arc::clone(&cofre), referencia.clone());
        assert_eq!(valor, CHAVE_REAL);
        panic!("falha simulada no meio da suíte");
    }));
    assert!(resultado.is_err(), "o panic propagou pelo catch_unwind");

    assert!(
        matches!(
            cofre.ler(&referencia),
            Err(squad_adapters::cofre::ErroDeCofre::EntradaInexistente { .. })
        ),
        "a entrada sobreviveu ao unwind — a chave real sobraria no cofre"
    );
}
