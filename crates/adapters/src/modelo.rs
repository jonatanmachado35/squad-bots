//! O pino de modelo (decisão ratificada pelo dono; parecer do tech-lead
//! em `entregas/pino-modelo-tech-lead.md`).
//!
//! O cadastro do projeto guarda `modelo: Option<String>` (spec 001:
//! texto livre, validado por forma, nunca por existência — a recusa do
//! nome é do provedor, CA12). O que esta peça resolve é **como** o nome
//! chega ao processo do harness: o perfil declara, por modo de
//! autenticação, um [`MecanismoDeModelo`] — espelho do
//! [`crate::credencial::MecanismoDeEntrega`] da credencial. O nome da
//! variável (ou do mecanismo futuro) é **dado do perfil**, nunca vem do
//! `projeto.toml` nem do ambiente do dev.
//!
//! Diferença deliberada da credencial: o modelo é **preferência, não
//! credencial** — num modo sem mecanismo medido o campo é **silenciado
//! com aviso**, nunca aplicado escondido e nunca falha fechado. Medido
//! hoje: `ANTHROPIC_MODEL` no Claude Code, modo endereço e chave (a
//! medição mostrou a variável carregando o nome no `claude` pelo
//! `claude-agent-acp`; o `"model"` do `settings.json` fica como volta se
//! a variável um dia não atravessar o adaptador).

/// O mecanismo medido de entregar o modelo pinado ao harness, por modo
/// de autenticação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MecanismoDeModelo {
    /// Nenhuma forma de pinar o modelo foi medida neste modo: um
    /// `modelo` informado é silenciado com aviso — preferência, nunca
    /// aplicada escondido.
    NaoMedido,
    /// O modelo entra como variável de ambiente do processo, com o nome
    /// que o perfil declara (mesmo canal da credencial do modo endereço
    /// e chave; medido: `ANTHROPIC_MODEL` no Claude Code).
    Variavel {
        /// Nome da variável — dado do perfil, nunca do `projeto.toml`.
        nome: String,
    },
}

/// Resolve o pino de modelo para a montagem da sessão.
///
/// - `modelo` `None`: nada a entregar — `(None, None)`.
/// - `modelo` `Some` com [`MecanismoDeModelo::Variavel`]: o par
///   `(nome, valor)` pronto para `EntradaDoAmbiente.variaveis_do_perfil`.
/// - `modelo` `Some` com [`MecanismoDeModelo::NaoMedido`]: `(None, aviso)`
///   — o campo é silenciado e o aviso explica por quê (é o chamador que
///   o mostra ao operador; o modelo não é segredo e pode ser citado).
pub fn resolver_modelo(
    mecanismo: &MecanismoDeModelo,
    modelo: Option<&str>,
) -> (Option<(String, String)>, Option<String>) {
    match (mecanismo, modelo) {
        (MecanismoDeModelo::Variavel { nome }, Some(modelo)) => {
            (Some((nome.clone(), modelo.to_string())), None)
        }
        (MecanismoDeModelo::NaoMedido, Some(modelo)) => (
            None,
            Some(format!(
                "o modelo pinado `{modelo}` não foi aplicado: este modo não tem \
                 mecanismo de modelo medido neste harness — o campo é preferência, \
                 não credencial, então a sessão segue sem o pino"
            )),
        ),
        (_, None) => (None, None),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn sem_modelo_nada_e_produzido() {
        for mecanismo in [
            MecanismoDeModelo::NaoMedido,
            MecanismoDeModelo::Variavel {
                nome: "MODELO_X".to_string(),
            },
        ] {
            assert_eq!(resolver_modelo(&mecanismo, None), (None, None));
        }
    }

    #[test]
    fn variavel_produz_o_par_nome_valor_do_perfil() {
        let (par, aviso) = resolver_modelo(
            &MecanismoDeModelo::Variavel {
                nome: "ANTHROPIC_MODEL".to_string(),
            },
            Some("modelo-pinado-1"),
        );
        assert_eq!(
            par,
            Some(("ANTHROPIC_MODEL".to_string(), "modelo-pinado-1".to_string()))
        );
        assert_eq!(aviso, None);
    }

    #[test]
    fn nao_medido_silencia_o_campo_com_aviso() {
        let (par, aviso) = resolver_modelo(&MecanismoDeModelo::NaoMedido, Some("modelo-x"));
        assert_eq!(par, None, "nada é aplicado escondido");
        let aviso = aviso.expect("o silêncio vem com aviso");
        assert!(aviso.contains("modelo-x"), "o aviso cita o modelo: {aviso}");
        assert!(aviso.contains("não foi aplicado"), "{aviso}");
    }
}
