//! Texto sensível em trânsito (a chave do modo endereço e chave).
//!
//! O tipo existe para que um segredo nunca vire texto por descuido: `Debug`
//! e `Display` mostram só uma máscara de tamanho fixo (que não revela o
//! comprimento), não há `Clone` e o crate não tem `Serialize` (não depende de
//! biblioteca de serialização), então o valor não sai por um `derive`. Quem
//! precisa do conteúdo chama [`Segredo::expor`] de propósito, no ponto exato
//! de entrega.
//!
//! O valor é zerado ao sair de escopo, em regime de melhor esforço (sem
//! dependência externa): cópias que o próprio chamador fez do texto original
//! não são alcançadas.

use std::fmt;

/// Máscara fixa, igual para qualquer valor.
const MASCARA: &str = "********";

/// Segredo em memória. Ver a documentação do módulo.
pub struct Segredo(String);

impl Segredo {
    /// Guarda o valor. O texto original é consumido (movido), não copiado.
    pub fn novo(valor: impl Into<String>) -> Self {
        Self(valor.into())
    }

    /// Entrega o conteúdo em claro. Usar só no ponto de entrega ao processo
    /// do projeto, e nunca repassar o resultado a registro, evento ou erro.
    pub fn expor(&self) -> &str {
        &self.0
    }

    /// Indica se o segredo é vazio (sem expor o conteúdo).
    pub fn esta_vazio(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Debug for Segredo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Segredo({MASCARA})")
    }
}

impl fmt::Display for Segredo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(MASCARA)
    }
}

impl Drop for Segredo {
    fn drop(&mut self) {
        let mut bytes = std::mem::take(&mut self.0).into_bytes();
        bytes.fill(0);
        // Evita que o compilador elimine a escrita acima por ser "morta".
        std::hint::black_box(&bytes);
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const SENTINELA: &str = "sentinela-chave-de-teste-123";

    #[test]
    fn debug_e_display_nao_mostram_o_valor() {
        let s = Segredo::novo(SENTINELA);
        assert!(!format!("{s}").contains(SENTINELA));
        assert!(!format!("{s:?}").contains(SENTINELA));
        assert!(!format!("{s:#?}").contains(SENTINELA));
        assert_eq!(format!("{s}"), MASCARA);
    }

    #[test]
    fn mascara_nao_revela_o_tamanho() {
        let curto = Segredo::novo("a");
        let longo = Segredo::novo("a".repeat(500));
        assert_eq!(format!("{curto}"), format!("{longo}"));
        assert_eq!(format!("{curto:?}"), format!("{longo:?}"));
    }

    #[test]
    fn segredo_dentro_de_outro_tipo_continua_mascarado() {
        #[derive(Debug)]
        struct Envelope {
            #[allow(dead_code)]
            chave: Segredo,
        }
        let e = Envelope {
            chave: Segredo::novo(SENTINELA),
        };
        assert!(!format!("{e:?}").contains(SENTINELA));
        assert!(!format!("{e:#?}").contains(SENTINELA));
    }

    #[test]
    fn expor_devolve_o_conteudo_so_a_quem_pede() {
        let s = Segredo::novo(SENTINELA);
        assert_eq!(s.expor(), SENTINELA);
        assert!(!s.esta_vazio());
        assert!(Segredo::novo("").esta_vazio());
    }
}
