//! `sonda_isolamento`: tenta uma operação proibida e diz o que aconteceu.
//!
//! Uso: `sonda_isolamento <operacao> [argumentos...] [-- <operacao> ...]`.
//! Cada tentativa imprime uma linha `SONDA<TAB>operacao<TAB>status<TAB>errno
//! <TAB>alvo<TAB>detalhe`. O código de saída é 0 sempre que a tentativa foi
//! feita (o resultado está na linha), e 2 em erro de uso. Veja
//! `squad_apoio_testes::sonda` para as operações.

use std::process::ExitCode;

use squad_apoio_testes::sonda;

fn main() -> ExitCode {
    let argumentos: Vec<String> = std::env::args().skip(1).collect();
    let mut codigo = ExitCode::SUCCESS;
    for tentativa in argumentos.split(|a| a == "--") {
        match sonda::executar(tentativa) {
            Ok(resultado) => println!("{}", resultado.linha()),
            Err(erro) => {
                eprintln!("sonda_isolamento: {erro}");
                codigo = ExitCode::from(2);
            }
        }
    }
    codigo
}
