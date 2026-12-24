//! A credencial da execução da suíte (modo endereço e chave).
//!
//! Corrigido na primeira execução real: um gateway que **valida a
//! chave** reprova a sentinela fabricada, e sem autenticação nenhum
//! item da suíte corre. Por isso a credencial não é mais só gerada:
//!
//! - **Entrada pré-existente no cofre** sob a referência do projeto da
//!   suíte é a credencial real que o operador pré-gravou
//!   (`security add-generic-password -s squad-bots -a <referência> -w`,
//!   prompt interativo escondido — a chave nunca passa por histórico de
//!   shell, argumento de processo, variável de ambiente ou arquivo).
//!   O executor usa esse valor como credencial **e** como alvo da
//!   varredura T-18/CA60 — prova mais forte que a sentinela falsa.
//! - **Sem entrada**, a sentinela gerada é gravada como antes (cobre os
//!   gateways que não validam, o caso de teste).
//!
//! Nos dois casos a entrada é **apagada ao fim da execução** pelo
//! chamador: a referência é dedicada da suíte e a chave real não deve
//! sobrar no cofre. A varredura não distingue os dois caminhos —
//! nenhum caminho trata a chave real diferente da sentinela.
//!
//! Duas bordas medidas pelo QA:
//! - **Entrada vazia ou só espaços conta como inexistente** (BUG-03):
//!   uma credencial `""` falharia a autenticação no gateway e um alvo
//!   `""` faria a varredura `contains("")` casar com todo artefato —
//!   reprovação espúria pelo motivo errado. O caminho segue o da
//!   sentinela gerada, que é o honesto (e sobrescrever uma entrada sem
//!   valor não destrói credencial nenhuma).
//! - **A limpeza é RAII** ([`GuardaDeLimpeza`], BUG-01): o `Drop` apaga
//!   a referência — inclusive num unwind de `panic!` —, **reporta a
//!   falha no stderr** em vez de engoli-la e confere que a entrada
//!   ficou `EntradaInexistente`. Ctrl-C/SIGKILL matam o processo sem
//!   `Drop`: o resíduo possível está documentado no texto de uso do
//!   executor, com o comando `security delete-generic-password -s
//!   squad-bots -a "chave:v1:<id>"` para limpeza manual.

use std::sync::Arc;

use squad_adapters::cofre::{Cofre, ErroDeCofre};
use squad_core::segredo::Segredo;

/// De onde veio a credencial desta execução — só para o executor
/// anunciar na saída (nunca o valor).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrigemDaCredencial {
    /// Entrada que já existia sob a referência: a chave real do
    /// operador.
    PreGravada,
    /// Sentinela fabricada e gravada pelo executor (gateway que não
    /// valida — o caso de teste).
    SentinelaGerada,
}

/// Resolve a credencial da execução sob `referencia`, devolvendo o
/// valor (credencial e alvo da varredura) e a origem. Com entrada
/// pré-existente, devolve-a; sem entrada, gera e grava a sentinela.
///
/// Nunca expõe o valor em erro: as falhas do cofre propagam como
/// [`ErroDeCofre`], que por desenho não carrega o valor.
pub fn resolver(
    cofre: &dyn Cofre,
    referencia: &str,
    gerar_sentinela: impl Fn() -> String,
) -> Result<(String, OrigemDaCredencial), ErroDeCofre> {
    match cofre.ler(referencia) {
        // BUG-03: vazia ou só espaços **não** é credencial — cai no
        // caminho da sentinela, como se a entrada não existisse.
        Ok(segredo) if !segredo.expor().trim().is_empty() => {
            Ok((segredo.expor().to_string(), OrigemDaCredencial::PreGravada))
        }
        Ok(_) | Err(ErroDeCofre::EntradaInexistente { .. }) => {
            let sentinela = gerar_sentinela();
            cofre.gravar(referencia, &Segredo::novo(sentinela.clone()))?;
            Ok((sentinela, OrigemDaCredencial::SentinelaGerada))
        }
        Err(outro) => Err(outro),
    }
}

/// Apaga `referencia` e **confere** a remoção. `Ok` só quando a leitura
/// seguinte devolve `EntradaInexistente`. `Err` traz a mensagem para o
/// operador, incluindo o comando de limpeza manual — nunca o valor.
///
/// [`Cofre::apagar`] já trata `EntradaInexistente` como sucesso, então
/// a função também cobre a entrada que sumiu por outro caminho.
pub fn apagar_e_conferir(cofre: &dyn Cofre, referencia: &str) -> Result<(), String> {
    let limpeza_manual = || {
        format!(
            "limpe manualmente com `security delete-generic-password -s squad-bots -a \"{referencia}\"`"
        )
    };
    cofre.apagar(referencia).map_err(|e| {
        format!(
            "falha ao apagar a entrada `{referencia}` do cofre: {e} — a chave pode ter sobrado; {}",
            limpeza_manual()
        )
    })?;
    match cofre.ler(referencia) {
        Err(ErroDeCofre::EntradaInexistente { .. }) => Ok(()),
        Ok(_) => Err(format!(
            "a entrada `{referencia}` continua legível depois de apagada — {}",
            limpeza_manual()
        )),
        Err(outro) => Err(format!(
            "não conseguiu conferir a remoção de `{referencia}`: {outro} — {}",
            limpeza_manual()
        )),
    }
}

/// BUG-01: a limpeza da entrada da suíte em RAII. Enquanto a guarda
/// existir, o `Drop` apaga a referência — inclusive num unwind de
/// `panic!`, caminho que a closure manual não cobria — e **anuncia no
/// stderr** o sucesso ou a falha (a falha traz o comando de limpeza
/// manual, nunca o valor). O que `Drop` não cobre é interrupção do
/// processo (Ctrl-C, SIGKILL): o resíduo possível nesse caso está
/// documentado no texto de uso do executor.
pub struct GuardaDeLimpeza {
    cofre: Arc<dyn Cofre>,
    referencia: String,
}

impl GuardaDeLimpeza {
    /// Cria a guarda para a `referencia` que a execução gravou/usou.
    pub fn nova(cofre: Arc<dyn Cofre>, referencia: String) -> Self {
        Self { cofre, referencia }
    }
}

impl Drop for GuardaDeLimpeza {
    fn drop(&mut self) {
        match apagar_e_conferir(&*self.cofre, &self.referencia) {
            Ok(()) => eprintln!(
                "cofre: entrada `{}` apagada ao fim da execução",
                self.referencia
            ),
            Err(motivo) => eprintln!("cofre: ATENÇÃO — {motivo}"),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use squad_adapters::cofre::{CofreEmMemoria, referencia_para};
    use squad_core::projeto::IdDeProjeto;

    const CHAVE_REAL: &str = "chave-real-simulada-do-operador-7f3a9c";

    fn geradora() -> impl Fn() -> String {
        || "SQUAD-SENTINELA-TESTE".to_string()
    }

    /// Entrada pré-existente é usada como credencial (e alvo da
    /// varredura): o valor devolvido é a chave real, a origem anunciada
    /// é `PreGravada` e a entrada **não** é sobrescrita.
    #[test]
    fn entrada_pre_existente_e_a_credencial() {
        let cofre = CofreEmMemoria::novo();
        let referencia = referencia_para(&IdDeProjeto::novo("p-real"));
        cofre
            .gravar(&referencia, &Segredo::novo(CHAVE_REAL))
            .expect("o operador pré-gravou");

        let (valor, origem) =
            resolver(&cofre, &referencia, geradora()).expect("resolve a pré-gravada");
        assert_eq!(valor, CHAVE_REAL);
        assert_eq!(origem, OrigemDaCredencial::PreGravada);
        // Continua legível: nada foi sobrescrito.
        assert_eq!(cofre.ler(&referencia).expect("relê").expor(), CHAVE_REAL);
    }

    /// Sem entrada, a sentinela é gerada, gravada sob a referência e
    /// devolvida como credencial/alvo da varredura.
    #[test]
    fn sem_entrada_gera_e_grava_sentinela() {
        let cofre = CofreEmMemoria::novo();
        let referencia = referencia_para(&IdDeProjeto::novo("p-sentinela"));

        let (valor, origem) = resolver(&cofre, &referencia, geradora()).expect("gera a sentinela");
        assert_eq!(origem, OrigemDaCredencial::SentinelaGerada);
        assert_eq!(cofre.ler(&referencia).expect("lê a gravada").expor(), valor);
    }

    /// A limpeza ao fim apaga a entrada nos dois caminhos — a chave
    /// real não sobra no cofre depois da execução.
    #[test]
    fn limpeza_apaga_nos_dois_caminhos() {
        let cofre = CofreEmMemoria::novo();
        for (projeto, origem_esperada, esperado) in [
            ("p-1", OrigemDaCredencial::PreGravada, CHAVE_REAL),
            (
                "p-2",
                OrigemDaCredencial::SentinelaGerada,
                "SQUAD-SENTINELA-TESTE",
            ),
        ] {
            let referencia = referencia_para(&IdDeProjeto::novo(projeto));
            if esperado == CHAVE_REAL {
                cofre
                    .gravar(&referencia, &Segredo::novo(CHAVE_REAL))
                    .expect("pré-grava");
            }
            let (valor, origem) = resolver(&cofre, &referencia, geradora()).expect("resolve");
            assert_eq!(origem, origem_esperada);
            assert_eq!(valor, esperado);
            cofre.apagar(&referencia).expect("limpeza ao fim");
            assert!(matches!(
                cofre.ler(&referencia),
                Err(ErroDeCofre::EntradaInexistente { .. })
            ));
        }
    }

    /// Nenhum erro do caminho carrega o valor da chave real.
    #[test]
    fn erros_nao_carregam_o_valor() {
        let cofre = CofreEmMemoria::novo();
        cofre
            .gravar(
                &referencia_para(&IdDeProjeto::novo("p-chave")),
                &Segredo::novo(CHAVE_REAL),
            )
            .expect("pré-grava");
        // Referência malformada: erro sem o valor.
        let erro = resolver(&cofre, "referencia-ruim", geradora()).expect_err("recusa");
        assert!(!format!("{erro}").contains(CHAVE_REAL));
    }

    // ---- testes adversariais (QA rodada 1) --------------------------------

    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Duplo que registra quantas vezes `gravar` foi chamada e pode
    /// falhar `ler` com um erro qualquer — para provar o que o resolver
    /// toca (e o que não toca) em cada caminho.
    struct CofreQueConta {
        interno: CofreEmMemoria,
        gravacoes: AtomicUsize,
        falhar_ler: bool,
    }

    impl CofreQueConta {
        fn novo() -> Self {
            Self {
                interno: CofreEmMemoria::novo(),
                gravacoes: AtomicUsize::new(0),
                falhar_ler: false,
            }
        }
    }

    impl Cofre for CofreQueConta {
        fn gravar(&self, referencia: &str, chave: &Segredo) -> Result<(), ErroDeCofre> {
            self.gravacoes.fetch_add(1, Ordering::SeqCst);
            self.interno.gravar(referencia, chave)
        }
        fn ler(&self, referencia: &str) -> Result<Segredo, ErroDeCofre> {
            if self.falhar_ler {
                return Err(ErroDeCofre::FalhaDoCofre {
                    motivo: "cofre indisponível (simulado)".to_string(),
                });
            }
            self.interno.ler(referencia)
        }
        fn apagar(&self, referencia: &str) -> Result<(), ErroDeCofre> {
            self.interno.apagar(referencia)
        }
    }

    /// Entrada pré-existente nunca é sobrescrita: com a chave real no
    /// cofre, `gravar` não pode ser chamada — uma sobrescrita silenciosa
    /// destruiria a chave do operador antes da limpeza.
    #[test]
    fn entrada_pre_existente_nunca_e_sobrescrita() {
        let cofre = CofreQueConta::novo();
        let referencia = referencia_para(&IdDeProjeto::novo("p-sem-toque"));
        cofre
            .interno
            .gravar(&referencia, &Segredo::novo(CHAVE_REAL))
            .expect("pré-grava");

        let (valor, _) = resolver(&cofre, &referencia, geradora()).expect("resolve");
        assert_eq!(valor, CHAVE_REAL);
        assert_eq!(
            cofre.gravacoes.load(Ordering::SeqCst),
            0,
            "gravar foi chamada sobre uma entrada pré-existente"
        );
    }

    /// Cofre indisponível (FalhaDoCofre na leitura): o erro propaga, a
    /// sentinela **não** é gerada nem gravada — escrever num cofre que
    /// acabou de falhar podia deixar a sentinela presa sem leitura.
    #[test]
    fn cofre_indisponivel_propaga_sem_gravar() {
        let cofre = CofreQueConta {
            falhar_ler: true,
            ..CofreQueConta::novo()
        };
        let referencia = referencia_para(&IdDeProjeto::novo("p-cofre-fora"));

        let erro = resolver(&cofre, &referencia, geradora()).expect_err("falha propaga");
        assert!(matches!(erro, ErroDeCofre::FalhaDoCofre { .. }));
        assert_eq!(cofre.gravacoes.load(Ordering::SeqCst), 0);
    }

    /// BUG-03 corrigido: entrada pré-existente VAZIA (ou só espaços)
    /// **não** é credencial — cai no caminho da sentinela gerada, que a
    /// sobrescreve. Antes, `""` virava credencial (falha de auth no
    /// gateway) e alvo da varredura (`contains("")` casa com tudo).
    #[test]
    fn entrada_vazia_ou_branca_conta_como_inexistente() {
        for vazio in ["", "   ", " \t "] {
            let cofre = CofreEmMemoria::novo();
            let referencia = referencia_para(&IdDeProjeto::novo("p-vazia"));
            cofre
                .gravar(&referencia, &Segredo::novo(vazio))
                .expect("pré-grava vazia");

            let (valor, origem) = resolver(&cofre, &referencia, geradora()).expect("resolve");
            assert_eq!(
                origem,
                OrigemDaCredencial::SentinelaGerada,
                "entrada {vazio:?} não pode ser credencial"
            );
            assert_eq!(valor, "SQUAD-SENTINELA-TESTE");
            assert_eq!(
                cofre.ler(&referencia).expect("relê").expor(),
                "SQUAD-SENTINELA-TESTE",
                "a sentinela sobrescreve a entrada sem valor"
            );
        }
    }

    /// BUG-01: a guarda RAII apaga a referência no `drop` — o caminho
    /// que um `panic!`/unwind percorre — e `apagar_e_conferir` confirma
    /// `EntradaInexistente` antes de declarar limpeza.
    #[test]
    fn guarda_apaga_no_drop_e_conferencia_confirma() {
        let cofre: Arc<dyn Cofre> = Arc::new(CofreEmMemoria::novo());
        let referencia = referencia_para(&IdDeProjeto::novo("conformidade-x"));
        let (valor, _) = resolver(&*cofre, &referencia, geradora()).expect("resolve");
        let _ = valor;
        {
            let _guarda = GuardaDeLimpeza::nova(Arc::clone(&cofre), referencia.clone());
        } // drop aqui
        assert!(matches!(
            cofre.ler(&referencia),
            Err(ErroDeCofre::EntradaInexistente { .. })
        ));
    }

    /// BUG-01(b): falha do `apagar` **não** é engolida —
    /// `apagar_e_conferir` devolve o motivo com o comando de limpeza
    /// manual (o `Drop` da guarda o imprime no stderr).
    #[test]
    fn falha_ao_apagar_e_reportada_com_limpeza_manual() {
        struct CofreQueNaoApaga;
        impl Cofre for CofreQueNaoApaga {
            fn gravar(&self, _: &str, _: &Segredo) -> Result<(), ErroDeCofre> {
                Ok(())
            }
            fn ler(&self, referencia: &str) -> Result<Segredo, ErroDeCofre> {
                Err(ErroDeCofre::EntradaInexistente {
                    referencia: referencia.to_string(),
                })
            }
            fn apagar(&self, _: &str) -> Result<(), ErroDeCofre> {
                Err(ErroDeCofre::FalhaDoCofre {
                    motivo: "keychain recusou (simulado)".to_string(),
                })
            }
        }
        let referencia = "chave:v1:conformidade-x";
        let erro = apagar_e_conferir(&CofreQueNaoApaga, referencia).expect_err("reporta");
        assert!(erro.contains("security delete-generic-password"), "{erro}");
        assert!(erro.contains(referencia), "{erro}");
    }

    /// `apagar_e_conferir` desconfia de `apagar` que retorna `Ok` mas
    /// deixa a entrada legível — a verificação pós-apagar pega o caso.
    #[test]
    fn entrada_que_sobrevive_ao_apagar_e_reportada() {
        struct CofreQueMente;
        impl Cofre for CofreQueMente {
            fn gravar(&self, _: &str, _: &Segredo) -> Result<(), ErroDeCofre> {
                Ok(())
            }
            fn ler(&self, _: &str) -> Result<Segredo, ErroDeCofre> {
                Ok(Segredo::novo(CHAVE_REAL))
            }
            fn apagar(&self, _: &str) -> Result<(), ErroDeCofre> {
                Ok(())
            }
        }
        let erro = apagar_e_conferir(&CofreQueMente, "chave:v1:conformidade-x")
            .expect_err("a entrada sobrevivente é reportada");
        assert!(erro.contains("continua legível"), "{erro}");
        assert!(!erro.contains(CHAVE_REAL), "a mensagem nunca traz o valor");
    }

    /// Dois projetos distintos resolvem referências distintas — a
    /// referência é determinística por id, então ids diferentes não
    /// colidem no cofre.
    #[test]
    fn projetos_distintos_nao_colidem() {
        let cofre = CofreEmMemoria::novo();
        let ref_a = referencia_para(&IdDeProjeto::novo("conformidade-a"));
        let ref_b = referencia_para(&IdDeProjeto::novo("conformidade-b"));
        assert_ne!(ref_a, ref_b);
        cofre
            .gravar(&ref_a, &Segredo::novo(CHAVE_REAL))
            .expect("pré-grava a");
        let (valor, origem) = resolver(&cofre, &ref_b, geradora()).expect("b gera sentinela");
        assert_eq!(origem, OrigemDaCredencial::SentinelaGerada);
        assert_eq!(cofre.ler(&ref_a).expect("a intacta").expor(), CHAVE_REAL);
        let _ = valor;
    }
}
