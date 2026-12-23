//! Teste de integração do CA64 pela porta real: `ControleDeConsumo`
//! (domínio, SD-01) sobre `BancoDeEstado` (SQLite, SD-09) com
//! `RelogioFalso` para controlar a virada do dia.
//!
//! Prova o trecho do plano de testes "reinício preserva a contagem
//! (SQLite)": a pausa por limite atingido sobrevive a fechar e reabrir o
//! banco, e a meia-noite local a libera pela chave `(projeto, dia)`.

// Arquivo de teste de integração: `expect` e `panic` são o jeito de um
// teste falhar com mensagem, inclusive nas funções de apoio (o
// `clippy.toml` só libera dentro de `#[test]`).
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use squad_adapters::armazenamento::BancoDeEstado;
use squad_core::consumo::{
    ConfiguracaoDeConsumo, ControleDeConsumo, DiaLocal, ErroDeConsumo, InstanteLocal,
    LIMITE_DIARIO_PADRAO,
};
use squad_core::falsos::RelogioFalso;
use squad_core::projeto::{IdDeProjeto, ModoDeAutenticacao};

fn pasta_temporaria(nome: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "squad-adapters-consumo-{nome}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ))
}

fn dia(ano: i32, mes: u8, d: u8) -> DiaLocal {
    DiaLocal::novo(ano, mes, d).expect("dia válido")
}

fn instante(ano: i32, mes: u8, d: u8, h: u8, m: u8, s: u8) -> InstanteLocal {
    InstanteLocal::novo(dia(ano, mes, d), h, m, s).expect("instante válido")
}

fn controle(pasta: &std::path::Path, relogio: &RelogioFalso, limite: u32) -> ControleDeConsumo {
    ControleDeConsumo::novo(
        IdDeProjeto::novo("p1"),
        ConfiguracaoDeConsumo::validar(ModoDeAutenticacao::EnderecoEChave, Some(limite))
            .expect("configuração válida"),
        Box::new(BancoDeEstado::abrir(pasta).expect("abre banco")),
        Arc::new(relogio.clone()),
    )
}

// CA64: 100 turnos passam, o 101º bloqueia com retomada à meia-noite; o
// "reinício" (banco fechado e reaberto) preserva a pausa; a virada do dia
// local zera a contagem.
#[test]
fn limite_pausa_e_retomada_sobrevivem_ao_reinicio() {
    let pasta = pasta_temporaria("ca64");
    let relogio = RelogioFalso::em(instante(2026, 12, 22, 20, 0, 0));

    {
        let mut c = controle(&pasta, &relogio, LIMITE_DIARIO_PADRAO);
        for i in 1..=LIMITE_DIARIO_PADRAO {
            c.registrar_turno()
                .unwrap_or_else(|e| panic!("turno {i} falhou: {e}"));
        }
        let retomada = instante(2026, 12, 23, 0, 0, 0);
        assert_eq!(
            c.registrar_turno(),
            Err(ErroDeConsumo::LimiteAtingido { retomada })
        );
    }

    // "Reinício do app": banco fechado com o `drop` acima, reaberto aqui.
    {
        let mut c = controle(&pasta, &relogio, LIMITE_DIARIO_PADRAO);
        let estado = c.estado().expect("estado");
        assert_eq!(estado.turnos_hoje, LIMITE_DIARIO_PADRAO);
        assert!(estado.pausa.is_some());
        // A pausa persiste: a mensagem continua bloqueada.
        assert!(matches!(
            c.registrar_turno(),
            Err(ErroDeConsumo::LimiteAtingido { .. })
        ));
    }

    // Meia-noite local: a chave (projeto, dia) muda e a contagem zera.
    relogio.avancar(Duration::from_secs(4 * 3600));
    let mut c = controle(&pasta, &relogio, LIMITE_DIARIO_PADRAO);
    let estado = c.registrar_turno().expect("novo dia");
    assert_eq!(estado.turnos_hoje, 1);
    assert_eq!(estado.dia, dia(2026, 12, 23));
    assert!(estado.pausa.is_none());

    let _ = std::fs::remove_dir_all(&pasta);
}
