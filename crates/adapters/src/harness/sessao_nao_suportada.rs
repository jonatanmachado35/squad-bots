//! `SessaoNaoSuportada` — o adaptador de sessão fora do macOS
//! (CA63, CA22; TSR 7.5 e ADR 3.1).
//!
//! Compila nos três sistemas, mas **nunca sobe processo**: `conferir`
//! devolve o `Sistema` reprovado com a razão, e `abrir` devolve
//! `ErroDeSessao::EstadoInvalido`. No macOS o adaptador real entra no
//! caminho `#[cfg(target_os = "macos")]` da montagem; este é o que os
//! outros sistemas recebem.
//!
//! Prova de portabilidade: o arquivo não usa nada específico de
//! plataforma. O exercício do CA22 é `cargo check` nas outras
//! plataformas sobre o conjunto — processo nenhum pode nascer fora do
//! `cfg(macos)` da montagem.

use std::sync::mpsc::Sender;

use squad_core::sessao::{
    CategoriaDeModo, Conferencia, DecisaoDoPedido, ErroDeSessao, EventoDaSessao, IdDePedido,
    PedidoDeAbertura, RelatorioDeEncerramento, ResultadoDeConferencia, SessaoDeAgent,
};

/// Adaptador de sessão para sistemas sem Seatbelt: compila, reporta o
/// motivo e nunca cria processo.
#[derive(Debug, Default)]
pub struct SessaoNaoSuportada;

fn fora_de_estado() -> ErroDeSessao {
    ErroDeSessao::EstadoInvalido(
        "a sessão sob demanda só existe no macOS: o isolamento Seatbelt \
         não tem equivalente neste sistema e nenhum harness pode subir sem ele"
            .to_string(),
    )
}

impl SessaoDeAgent for SessaoNaoSuportada {
    fn conferir(&self, _pedido: &PedidoDeAbertura) -> Vec<ResultadoDeConferencia> {
        // A primeira conferência da ordem da spec já fecha a abertura:
        // sistema sem Seatbelt não abre sessão.
        vec![ResultadoDeConferencia::reprovada(
            Conferencia::Sistema,
            "sistema sem isolamento Seatbelt — a sessão sob demanda só existe no macOS",
        )]
    }

    fn abrir(
        &mut self,
        _pedido: &PedidoDeAbertura,
        _saida: Sender<EventoDaSessao>,
    ) -> Result<(), ErroDeSessao> {
        Err(fora_de_estado())
    }

    fn fixar_modo(&mut self, _categoria: CategoriaDeModo) -> Result<(), ErroDeSessao> {
        Err(fora_de_estado())
    }

    fn enviar_turno(&mut self, _texto: &str) -> Result<(), ErroDeSessao> {
        Err(fora_de_estado())
    }

    fn cancelar_turno(&mut self) -> Result<(), ErroDeSessao> {
        Err(fora_de_estado())
    }

    fn responder_pedido(
        &mut self,
        _id: &IdDePedido,
        _decisao: DecisaoDoPedido,
    ) -> Result<(), ErroDeSessao> {
        Err(fora_de_estado())
    }

    fn responder_plano(&mut self, _id: &IdDePedido, _aprovar: bool) -> Result<(), ErroDeSessao> {
        Err(fora_de_estado())
    }

    fn encerrar(&mut self) -> RelatorioDeEncerramento {
        RelatorioDeEncerramento::default()
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use squad_core::catalogo::IdDeHarness;
    use squad_core::projeto::{IdDeProjeto, ModoDeAutenticacao};
    use std::sync::mpsc::channel;

    #[test]
    fn abrir_falha_sem_subir_nada_e_conferir_reprova_sistema() {
        let mut sessao = SessaoNaoSuportada;
        let pedido = PedidoDeAbertura {
            projeto: IdDeProjeto::novo("p"),
            harness: IdDeHarness::novo("devin"),
            modo_de_autenticacao: ModoDeAutenticacao::LoginOficial,
            pasta_de_trabalho: std::path::PathBuf::from("/tmp"),
            modos_permitidos: vec![CategoriaDeModo::Plano],
        };
        let conferencias = sessao.conferir(&pedido);
        assert_eq!(conferencias.len(), 1);
        assert_eq!(conferencias[0].conferencia, Conferencia::Sistema);
        assert!(!conferencias[0].ok);
        let (tx, _rx) = channel();
        let erro = sessao.abrir(&pedido, tx).expect_err("não abre");
        assert!(matches!(erro, ErroDeSessao::EstadoInvalido(_)));
        assert!(erro.to_string().contains("macOS"));
    }
}
