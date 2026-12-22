//! Conferência 4 (spec 3.1, CA32): ambiente sem credencial herdada.
//!
//! O app lê **só os nomes** das variáveis do próprio ambiente — nunca um
//! valor — e recusa abrir a sessão quando encontra um nome da família de
//! credencial do perfil do harness (por exemplo, a variável de chave do
//! provedor daquele harness) **sem** um provedor do tipo endereço e chave
//! cadastrado no projeto.
//!
//! Razão: com endereço e chave cadastrado, a variável no ambiente do app
//! é a forma legítima de o dev provisionar a chave; sem o cadastro, ela
//! só poderia estar ali para vazar — e a recusa fecha também o caminho de
//! ela ser exigida pelo harness por acidente.
//!
//! Portátil: o que é lido são nomes de `std::env`, sem syscall própria.

use squad_core::projeto::ModoDeAutenticacao;

/// Nomes das variáveis do ambiente **do app**. Só os nomes (CA32); o
/// valor nunca é lido, por isso `vars_os` e não `vars`.
#[must_use]
pub fn nomes_do_ambiente_do_app() -> Vec<String> {
    std::env::vars_os()
        .map(|(nome, _)| nome.to_string_lossy().into_owned())
        .collect()
}

/// Conferência 4 sobre uma lista de nomes já lida (separada para testes
/// não dependerem de mutar o ambiente do processo de teste).
///
/// `familia_de_credencial` é a família de nomes de variável de credencial
/// do perfil do harness (TSR 7.2, "mais" do item 16) — comparação exata,
/// nome a nome. `modo` é o modo de autenticação do projeto: no
/// [`ModoDeAutenticacao::EnderecoEChave`] a presença do nome é aceitável;
/// no [`ModoDeAutenticacao::LoginOficial`], proibida.
///
/// Devolve `Err` com o **nome** encontrado (o nome não é segredo; o
/// valor jamais aparece).
pub fn conferir_nomes(
    nomes: &[String],
    familia_de_credencial: &[String],
    modo: ModoDeAutenticacao,
) -> Result<(), String> {
    if modo == ModoDeAutenticacao::EnderecoEChave {
        return Ok(());
    }
    if let Some(nome) = nomes
        .iter()
        .find(|nome| familia_de_credencial.contains(nome))
    {
        return Err(format!(
            "a variável de ambiente {nome} é da família de credencial do harness \
             e não há provedor endereço e chave cadastrado no projeto"
        ));
    }
    Ok(())
}

/// A conferência 4 sobre o ambiente real do app.
pub fn conferir(familia_de_credencial: &[String], modo: ModoDeAutenticacao) -> Result<(), String> {
    conferir_nomes(&nomes_do_ambiente_do_app(), familia_de_credencial, modo)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn familia() -> Vec<String> {
        vec!["PROVEDOR_API_KEY".to_string(), "PROVEDOR_TOKEN".to_string()]
    }

    #[test]
    fn nome_da_familia_sem_endereco_e_chave_recusa() {
        let nomes = vec!["PATH".to_string(), "PROVEDOR_API_KEY".to_string()];
        let erro = conferir_nomes(&nomes, &familia(), ModoDeAutenticacao::LoginOficial)
            .expect_err("devia recusar");
        assert!(erro.contains("PROVEDOR_API_KEY"), "{erro}");
    }

    #[test]
    fn nome_da_familia_com_endereco_e_chave_passa() {
        let nomes = vec!["PROVEDOR_API_KEY".to_string()];
        assert_eq!(
            conferir_nomes(&nomes, &familia(), ModoDeAutenticacao::EnderecoEChave),
            Ok(())
        );
    }

    #[test]
    fn nomes_fora_da_familia_passam_em_qualquer_modo() {
        let nomes = vec!["PATH".to_string(), "HOME".to_string()];
        for modo in [
            ModoDeAutenticacao::LoginOficial,
            ModoDeAutenticacao::EnderecoEChave,
        ] {
            assert_eq!(conferir_nomes(&nomes, &familia(), modo), Ok(()));
        }
    }

    #[test]
    fn a_comparacao_e_exata_nome_a_nome() {
        // Um nome parecido (prefixo) não é da família: só o nome exato.
        let nomes = vec!["PROVEDOR_API_KEY_EXTRA".to_string()];
        assert_eq!(
            conferir_nomes(&nomes, &familia(), ModoDeAutenticacao::LoginOficial),
            Ok(())
        );
    }
}
