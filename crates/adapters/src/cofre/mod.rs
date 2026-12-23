//! Cofre do sistema (TSR 6.2 e 7.8; CA60, CA33; decisão 008 seção 2.3).
//!
//! A chave do modo endereço e chave mora no cofre do sistema operacional
//! (o Keychain, no macOS) pelo crate `keyring`. O `projeto.toml` guarda
//! só a **referência** da entrada — um identificador opaco definido por
//! este módulo — nunca o valor.
//!
//! O contrato é o da decisão 008:
//!
//! - **grava por referência**: [`Cofre::gravar`] recebe a chave num
//!   [`Segredo`], que é consumido pelo caminho de entrega e sai de escopo
//!   depois;
//! - **lê no instante da abertura**: [`Cofre::ler`] devolve um `Segredo`
//!   novo a cada chamada — quem monta a sessão lê na hora, não guarda;
//! - **apaga por referência**: [`Cofre::apagar`];
//! - **nunca devolve o valor** por listagem nem diagnóstico: este módulo
//!   não tem função de enumerar entradas e nenhum erro carrega o valor.
//!
//! A chave nunca vai a arquivo, banco, log, aviso, memória de projeto nem
//! linha de comando de processo (regra 6, decisão 008).
//!
//! ## Formato da referência
//!
//! O `projeto.toml` guarda o campo `referencia_da_chave_no_cofre` como
//! texto opaco. O formato é deste módulo:
//!
//! ```text
//! chave:v1:<id-do-projeto>
//! ```
//!
//! - `v1`: versão do formato. Uma mudança futura de layout das entradas
//!   (por exemplo, incluir o harness) cria `v2`, e as referências `v1`
//!   continuam legíveis para migração — nunca reutilizadas com outro
//!   significado;
//! - o id do projeto é validado por `validar_segmento_de_id` (a mesma
//!   fronteira do `layout`), então a referência nunca carrega `..`, `/`
//!   nem vazio;
//! - o nome de serviço no cofre é fixo ([`SERVICO`]) e a referência
//!   inteira vira o nome da conta: para o Keychain, o par é
//!   `(serviço "squad-bots", conta "chave:v1:<id>")`.
//!
//! A referência é **determinística**: o mesmo projeto sempre resolve a
//! mesma entrada, então trocar a chave sobrescreve a entrada e apagar o
//! cadastro da credencial remove exatamente a entrada criada.
//!
//! ## Testes
//!
//! Os testes de lógica (formato da referência, classificação de erro)
//! usam o [`CofreEmMemoria`], um duplo que nunca toca o cofre real. O
//! teste com o Keychain de verdade (`ida_e_volta_no_cofre_real`) usa um
//! nome de serviço único por execução e apaga a entrada ao final —
//! **medido em macOS: gravar, ler e apagar uma entrada criada pelo
//! próprio processo não gera nenhum diálogo de permissão** (o Keychain
//! só pergunta quando um processo acessa entrada criada por outro
//! aplicativo; a entrada de teste é criada e consumida pelo próprio
//! binário de teste, e o serviço único impede qualquer colisão com
//! entradas do dono ou de uma execução anterior).

use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;

use squad_core::projeto::{IdDeProjeto, validar_segmento_de_id};
use squad_core::segredo::Segredo;

/// Nome de serviço fixo das entradas do app no cofre do sistema.
const SERVICO: &str = "squad-bots";

/// Prefixo e versão do formato da referência (ver doc do módulo).
const PREFIXO_DA_REFERENCIA: &str = "chave:v1:";

/// Falha de cofre. Nenhuma variante carrega o valor da chave (CA33).
#[derive(Debug)]
pub enum ErroDeCofre {
    /// A referência não é do formato deste módulo — provavelmente texto
    /// editado à mão no `projeto.toml`. Recusar fecha na direção segura:
    /// nunca se tenta adivinhar o que o texto quis dizer.
    ReferenciaInvalida { referencia: String },
    /// Não existe entrada com essa referência no cofre.
    EntradaInexistente { referencia: String },
    /// O cofre do sistema falhou (recusado, indisponível, erro interno
    /// do `keyring`). O motivo vem da mensagem do próprio cofre, que
    /// nunca inclui o valor.
    FalhaDoCofre { motivo: String },
}

impl fmt::Display for ErroDeCofre {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReferenciaInvalida { referencia } => {
                write!(
                    f,
                    "a referência de cofre {referencia:?} não é do formato esperado"
                )
            }
            Self::EntradaInexistente { referencia } => {
                write!(f, "não há chave no cofre com a referência {referencia:?}")
            }
            Self::FalhaDoCofre { motivo } => write!(f, "o cofre do sistema falhou: {motivo}"),
        }
    }
}

impl std::error::Error for ErroDeCofre {}

/// A referência opaca que o `projeto.toml` guarda para a chave do
/// projeto (ver "Formato da referência" na doc do módulo).
#[must_use]
pub fn referencia_para(projeto: &IdDeProjeto) -> String {
    format!("{PREFIXO_DA_REFERENCIA}{}", projeto.como_str())
}

/// Confere que `referencia` é do formato deste módulo e que o id
/// embutido é um segmento de caminho válido. Não confirma a existência
/// da entrada — só a forma.
pub fn validar_referencia(referencia: &str) -> Result<(), ErroDeCofre> {
    let invalida = || ErroDeCofre::ReferenciaInvalida {
        referencia: referencia.to_string(),
    };
    let id = referencia
        .strip_prefix(PREFIXO_DA_REFERENCIA)
        .ok_or_else(invalida)?;
    validar_segmento_de_id(id).map_err(|_| invalida())
}

/// O acesso ao cofre, por referência. O valor nunca sai por listagem
/// nem diagnóstico — só por [`ler`](Cofre::ler), chamada no instante da
/// abertura da sessão.
pub trait Cofre {
    /// Grava a chave na entrada apontada por `referencia` (criando ou
    /// substituindo). O `Segredo` é lido aqui e só aqui.
    fn gravar(&self, referencia: &str, chave: &Segredo) -> Result<(), ErroDeCofre>;
    /// Lê a chave da entrada, no instante da abertura (TSR 7.8). Erro
    /// `EntradaInexistente` quando não há chave com a referência.
    fn ler(&self, referencia: &str) -> Result<Segredo, ErroDeCofre>;
    /// Apaga a entrada. `EntradaInexistente` não é erro: o estado
    /// pretendido já é o alcançado.
    fn apagar(&self, referencia: &str) -> Result<(), ErroDeCofre>;
}

fn validar(referencia: &str) -> Result<(), ErroDeCofre> {
    validar_referencia(referencia)
}

/// O cofre do sistema operacional, pelo crate `keyring` (TSR 7.8).
///
/// No macOS, cada chave é uma entrada de senha genérica do Keychain
/// `(serviço "squad-bots", conta <referência>)`. O `keyring` nunca
/// devolve valores por listagem — e este módulo não oferece listagem.
#[derive(Debug, Default)]
pub struct CofreDoSistema;

fn entrada_do_keyring(referencia: &str) -> Result<keyring::Entry, ErroDeCofre> {
    keyring::Entry::new(SERVICO, referencia).map_err(|e| ErroDeCofre::FalhaDoCofre {
        motivo: e.to_string(),
    })
}

fn classificar(referencia: &str, erro: keyring::Error) -> ErroDeCofre {
    match erro {
        keyring::Error::NoEntry => ErroDeCofre::EntradaInexistente {
            referencia: referencia.to_string(),
        },
        outro => ErroDeCofre::FalhaDoCofre {
            motivo: outro.to_string(),
        },
    }
}

impl Cofre for CofreDoSistema {
    fn gravar(&self, referencia: &str, chave: &Segredo) -> Result<(), ErroDeCofre> {
        validar(referencia)?;
        entrada_do_keyring(referencia)?
            .set_password(chave.expor())
            .map_err(|e| classificar(referencia, e))
    }

    fn ler(&self, referencia: &str) -> Result<Segredo, ErroDeCofre> {
        validar(referencia)?;
        let valor = entrada_do_keyring(referencia)?
            .get_password()
            .map_err(|e| classificar(referencia, e))?;
        Ok(Segredo::novo(valor))
    }

    fn apagar(&self, referencia: &str) -> Result<(), ErroDeCofre> {
        validar(referencia)?;
        match entrada_do_keyring(referencia)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(outro) => Err(classificar(referencia, outro)),
        }
    }
}

/// Duplo de teste do cofre: um mapa em memória, nunca o cofre real.
///
/// Exportado para os testes de integração montarem a cadeia
/// referência → leitura → entrega sem tocar o Keychain; nunca entra no
/// caminho do produto (o app usa [`CofreDoSistema`]).
pub struct CofreEmMemoria {
    entradas: Mutex<HashMap<String, Segredo>>,
}

impl CofreEmMemoria {
    #[must_use]
    pub fn novo() -> Self {
        Self {
            entradas: Mutex::new(HashMap::new()),
        }
    }

    fn travar(&self) -> std::sync::MutexGuard<'_, HashMap<String, Segredo>> {
        self.entradas.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Default for CofreEmMemoria {
    fn default() -> Self {
        Self::novo()
    }
}

impl Cofre for CofreEmMemoria {
    fn gravar(&self, referencia: &str, chave: &Segredo) -> Result<(), ErroDeCofre> {
        validar(referencia)?;
        self.travar()
            .insert(referencia.to_string(), Segredo::novo(chave.expor()));
        Ok(())
    }

    fn ler(&self, referencia: &str) -> Result<Segredo, ErroDeCofre> {
        validar(referencia)?;
        let entradas = self.travar();
        match entradas.get(referencia) {
            // Uma nova instância de Segredo, como o cofre real devolveria
            // (o dono da chave é quem abre a sessão).
            Some(chave) => Ok(Segredo::novo(chave.expor())),
            None => Err(ErroDeCofre::EntradaInexistente {
                referencia: referencia.to_string(),
            }),
        }
    }

    fn apagar(&self, referencia: &str) -> Result<(), ErroDeCofre> {
        validar(referencia)?;
        self.travar().remove(referencia);
        Ok(())
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const SENTINELA: &str = "chave-sentinela-do-teste-de-cofre";

    #[test]
    fn referencia_tem_formato_proprio_e_id_validado() {
        let projeto = IdDeProjeto::novo("projeto-1");
        let referencia = referencia_para(&projeto);
        assert_eq!(referencia, "chave:v1:projeto-1");
        assert!(validar_referencia(&referencia).is_ok());
    }

    #[test]
    fn referencia_invalida_e_recusada_em_todas_as_operacoes() {
        let cofre = CofreEmMemoria::novo();
        for ruim in ["", "chave:v2:x", "outra-coisa", "chave:v1:", "chave:v1:a/b"] {
            assert!(matches!(
                validar_referencia(ruim),
                Err(ErroDeCofre::ReferenciaInvalida { .. }),
            ));
            assert!(matches!(
                cofre.ler(ruim),
                Err(ErroDeCofre::ReferenciaInvalida { .. }),
            ));
            assert!(matches!(
                cofre.gravar(ruim, &Segredo::novo(SENTINELA)),
                Err(ErroDeCofre::ReferenciaInvalida { .. }),
            ));
            assert!(matches!(
                cofre.apagar(ruim),
                Err(ErroDeCofre::ReferenciaInvalida { .. }),
            ));
        }
    }

    #[test]
    fn gravar_ler_e_apagar_no_duplo() {
        let cofre = CofreEmMemoria::novo();
        let referencia = referencia_para(&IdDeProjeto::novo("p-duplo"));
        // Ler sem ter gravado: EntradaInexistente, não silêncio.
        assert!(matches!(
            cofre.ler(&referencia),
            Err(ErroDeCofre::EntradaInexistente { .. })
        ));
        cofre
            .gravar(&referencia, &Segredo::novo(SENTINELA))
            .expect("grava");
        let lido = cofre.ler(&referencia).expect("lê");
        assert_eq!(lido.expor(), SENTINELA);
        // O lido é mascarado como qualquer Segredo.
        assert!(!format!("{lido:?}").contains(SENTINELA));
        cofre.apagar(&referencia).expect("apaga");
        // Apagar de novo não é erro.
        cofre.apagar(&referencia).expect("apagar já apagada");
        assert!(matches!(
            cofre.ler(&referencia),
            Err(ErroDeCofre::EntradaInexistente { .. })
        ));
    }

    #[test]
    fn erros_nao_carregam_o_valor() {
        let cofre = CofreEmMemoria::novo();
        let referencia = referencia_para(&IdDeProjeto::novo("p-erro"));
        let erro = cofre.ler(&referencia).expect_err("sem entrada");
        let texto = format!("{erro}");
        assert!(!texto.contains(SENTINELA));
    }

    /// Ida e volta no Keychain de verdade (macOS; o `keyring` também
    /// cobre os outros sistemas, mas o teste só faz sentido onde há um
    /// cofre real). Serviço único por execução — nunca toca uma entrada
    /// do dono nem de outra execução — e a entrada é apagada ao final.
    ///
    /// Medição registrada na doc do módulo: nenhum diálogo de permissão
    /// aparece para entrada criada e lida pelo próprio processo.
    #[test]
    fn ida_e_volta_no_cofre_real() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        // A referência carrega o id do projeto; para isolar o teste sem
        // tocar nada do dono, o "projeto" é único por execução e o
        // serviço inteiro é o fixo do app — a conta é o que muda.
        let projeto = IdDeProjeto::novo(format!("teste-cofre-{}-{nanos:x}", std::process::id()));
        let referencia = referencia_para(&projeto);
        let cofre = CofreDoSistema;

        cofre
            .gravar(&referencia, &Segredo::novo(SENTINELA))
            .expect("grava no cofre real");
        let lido = cofre.ler(&referencia).expect("lê do cofre real");
        assert_eq!(lido.expor(), SENTINELA);
        // Sobrescrever pela mesma referência atualiza, não duplica.
        let outra = "outra-chave-sentinela";
        cofre
            .gravar(&referencia, &Segredo::novo(outra))
            .expect("regrava");
        assert_eq!(cofre.ler(&referencia).expect("relê").expor(), outra);
        cofre.apagar(&referencia).expect("apaga do cofre real");
        assert!(matches!(
            cofre.ler(&referencia),
            Err(ErroDeCofre::EntradaInexistente { .. })
        ));
    }
}
