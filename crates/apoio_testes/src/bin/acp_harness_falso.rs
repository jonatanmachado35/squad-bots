//! `acp_harness_falso`: harness falso dos testes de integração.
//!
//! Nesta tarefa (SD-05) só a parte de **processo e ambiente**: lista o
//! próprio ambiente, cria filho demorado, neto, filho com `nohup`, filho
//! em sessão nova e órfão que sai do grupo. O protocolo ACP entra na
//! SD-06.
//!
//! Uso: `acp_harness_falso <operacao> [segundos]`. Veja
//! `squad_apoio_testes::harness_falso`.

use std::process::ExitCode;

use squad_apoio_testes::harness_falso;

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    match harness_falso::executar(&argumentos) {
        Ok(()) => ExitCode::SUCCESS,
        Err(erro) => {
            eprintln!("acp_harness_falso: {erro}");
            match erro {
                harness_falso::ErroDoFalso::Uso(_) => ExitCode::from(2),
                _ => ExitCode::from(1),
            }
        }
    }
}
