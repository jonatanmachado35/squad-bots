//! `projeto.toml` por projeto (SD-02, TSR seção 7.9).
//!
//! Formato TOML com `serde` e `deny_unknown_fields`: um campo desconhecido
//! no arquivo é erro, não ignorado silenciosamente (uma versão nova do app
//! que renomeia um campo não lê o valor antigo por engano). A chave nunca
//! mora aqui: o arquivo guarda só `referencia_da_chave_no_cofre`, nunca o
//! valor (CA33, decisão 008 seção 2.3). Os tipos de domínio
//! (`squad_core::projeto::sob_demanda::DadosDoCadastro`) não dependem de
//! `serde`; a conversão para e a partir do DTO de arquivo é deste módulo,
//! o único lugar do adaptador que conhece o formato em disco.

use std::fmt;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use squad_core::catalogo::{AvisoObrigatorio, IdDeHarness};
use squad_core::projeto::sob_demanda::DadosDoCadastro;
use squad_core::projeto::{
    ErroDeSegmentoDeId, IdDeProjeto, ModoDeAutenticacao, validar_segmento_de_id,
};

/// Nome fixo do arquivo dentro de `<dados>/projetos/<id>/`.
pub const NOME_DO_ARQUIVO: &str = "projeto.toml";

/// Qual campo de id falhou a validação ao ler o arquivo (BUG-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoDeId {
    Projeto,
    Harness,
}

impl fmt::Display for CampoDeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Projeto => "id",
            Self::Harness => "harness",
        })
    }
}

/// Falha de leitura, escrita ou formato do `projeto.toml`. Cada variante
/// nomeia o que falhou (CA1).
#[derive(Debug)]
pub enum ErroDeConfiguracao {
    Io {
        acao: &'static str,
        fonte: io::Error,
    },
    FormatoInvalido(toml::de::Error),
    Serializacao(toml::ser::Error),
    /// A pasta de trabalho guardada não é texto UTF-8 válido.
    CaminhoNaoUtf8,
    /// O campo `id` ou `harness` do arquivo não é um segmento de caminho
    /// válido (BUG-05): o `layout` concatena os dois diretamente no
    /// caminho, e um arquivo corrompido ou editado à mão com `..`, `/` ou
    /// vazio nesses campos escaparia de `<dados>`. Recusado na leitura,
    /// antes de qualquer uso do id.
    IdInvalido {
        campo: CampoDeId,
        motivo: ErroDeSegmentoDeId,
    },
    /// O campo `id` do arquivo usa o prefixo reservado da suíte de
    /// conformidade (GAP-01): o cadastro recusa esse prefixo
    /// (`ErroDeCadastro::IdDeProjetoReservado`), e a leitura recusa igual
    /// — um TOML editado à mão não pode criar projeto cuja referência
    /// `chave:v1:conformidade-*` colida com as credenciais da suíte.
    IdReservado,
    /// O campo `modelo` do arquivo falhou a validação de forma do
    /// cadastro (spec 001: vazio ou só espaços, ou com caractere de
    /// controle/quebra de linha). Mesma regra do `validar` — a leitura
    /// não carrega o que a escrita recusaria.
    ModeloInvalido,
}

impl fmt::Display for ErroDeConfiguracao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { acao, fonte } => write!(f, "falha ao {acao}: {fonte}"),
            Self::FormatoInvalido(e) => write!(f, "projeto.toml em formato inválido: {e}"),
            Self::Serializacao(e) => write!(f, "falha ao gerar o projeto.toml: {e}"),
            Self::CaminhoNaoUtf8 => f.write_str("a pasta de trabalho não é texto UTF-8 válido"),
            Self::IdInvalido { campo, motivo } => {
                write!(f, "campo `{campo}` do projeto.toml inválido: {motivo}")
            }
            Self::IdReservado => write!(
                f,
                "campo `id` do projeto.toml usa o prefixo reservado `{}` \
                 (reservado à suíte de conformidade; o cadastro recusa)",
                squad_core::projeto::PREFIXO_RESERVADO_DE_CONFORMIDADE
            ),
            Self::ModeloInvalido => f.write_str(
                "campo `modelo` do projeto.toml inválido: vazio, só espaços \
                 ou com caractere de controle/quebra de linha",
            ),
        }
    }
}

impl std::error::Error for ErroDeConfiguracao {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { fonte, .. } => Some(fonte),
            Self::FormatoInvalido(e) => Some(e),
            Self::Serializacao(e) => Some(e),
            Self::CaminhoNaoUtf8
            | Self::IdInvalido { .. }
            | Self::IdReservado
            | Self::ModeloInvalido => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ModoDeAutenticacaoToml {
    LoginOficial,
    EnderecoEChave,
}

impl From<ModoDeAutenticacao> for ModoDeAutenticacaoToml {
    fn from(m: ModoDeAutenticacao) -> Self {
        match m {
            ModoDeAutenticacao::LoginOficial => Self::LoginOficial,
            ModoDeAutenticacao::EnderecoEChave => Self::EnderecoEChave,
        }
    }
}

impl From<ModoDeAutenticacaoToml> for ModoDeAutenticacao {
    fn from(m: ModoDeAutenticacaoToml) -> Self {
        match m {
            ModoDeAutenticacaoToml::LoginOficial => Self::LoginOficial,
            ModoDeAutenticacaoToml::EnderecoEChave => Self::EnderecoEChave,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum AvisoObrigatorioToml {
    AcessoAoKeychain,
    ProvedorDoEnderecoEChave,
    LocalhostAmplo,
}

impl From<AvisoObrigatorio> for AvisoObrigatorioToml {
    fn from(a: AvisoObrigatorio) -> Self {
        match a {
            AvisoObrigatorio::AcessoAoKeychain => Self::AcessoAoKeychain,
            AvisoObrigatorio::ProvedorDoEnderecoEChave => Self::ProvedorDoEnderecoEChave,
            AvisoObrigatorio::LocalhostAmplo => Self::LocalhostAmplo,
        }
    }
}

impl From<AvisoObrigatorioToml> for AvisoObrigatorio {
    fn from(a: AvisoObrigatorioToml) -> Self {
        match a {
            AvisoObrigatorioToml::AcessoAoKeychain => Self::AcessoAoKeychain,
            AvisoObrigatorioToml::ProvedorDoEnderecoEChave => Self::ProvedorDoEnderecoEChave,
            AvisoObrigatorioToml::LocalhostAmplo => Self::LocalhostAmplo,
        }
    }
}

/// Forma do arquivo em disco. `deny_unknown_fields`: campo desconhecido é
/// erro de leitura, não silêncio.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct ProjetoToml {
    nome: String,
    id: String,
    pasta_de_trabalho: String,
    harness: String,
    modo_de_autenticacao: ModoDeAutenticacaoToml,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    endereco: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    referencia_da_chave_no_cofre: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    limite_diario_turnos: Option<u32>,
    /// O pino de modelo (spec 001: texto livre, opcional — nunca o nome
    /// da variável nem da opção, que são propriedade do adaptador).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    modelo: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    avisos_confirmados: Vec<AvisoObrigatorioToml>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    padroes_de_segredo_extras: Vec<String>,
}

fn para_toml(dados: &DadosDoCadastro) -> Result<ProjetoToml, ErroDeConfiguracao> {
    let pasta_de_trabalho = dados
        .pasta_de_trabalho
        .to_str()
        .ok_or(ErroDeConfiguracao::CaminhoNaoUtf8)?
        .to_string();
    Ok(ProjetoToml {
        nome: dados.nome.clone(),
        id: dados.id.como_str().to_string(),
        pasta_de_trabalho,
        harness: dados.harness.como_str().to_string(),
        modo_de_autenticacao: dados.modo_de_autenticacao.into(),
        endereco: dados.endereco.clone(),
        referencia_da_chave_no_cofre: dados.referencia_da_chave_no_cofre.clone(),
        limite_diario_turnos: dados.limite_diario,
        modelo: dados.modelo.clone(),
        avisos_confirmados: dados
            .avisos_confirmados
            .iter()
            .copied()
            .map(AvisoObrigatorioToml::from)
            .collect(),
        padroes_de_segredo_extras: dados.padroes_extras_de_segredo.clone(),
    })
}

/// BUG-05: o `id` e o `harness` lidos do arquivo são concatenados em
/// caminho por `squad_adapters::projeto::layout::layout`. Um arquivo
/// corrompido ou editado à mão com `..`, `/` ou vazio nesses dois campos
/// escaparia de `<dados>`; por isso os dois são validados aqui, na
/// leitura, antes de entrarem no `DadosDoCadastro`.
fn de_toml(t: ProjetoToml) -> Result<DadosDoCadastro, ErroDeConfiguracao> {
    validar_segmento_de_id(&t.id).map_err(|motivo| ErroDeConfiguracao::IdInvalido {
        campo: CampoDeId::Projeto,
        motivo,
    })?;
    validar_segmento_de_id(&t.harness).map_err(|motivo| ErroDeConfiguracao::IdInvalido {
        campo: CampoDeId::Harness,
        motivo,
    })?;
    // GAP-01: a leitura reaplica as invariantes do cadastro que não
    // dependem do catálogo — um TOML editado à mão não carrega o que a
    // escrita recusaria. Falha fechada NESTE projeto (`Err` por arquivo):
    // um projeto inválido não derruba a leitura dos demais.
    if t.id
        .starts_with(squad_core::projeto::PREFIXO_RESERVADO_DE_CONFORMIDADE)
    {
        return Err(ErroDeConfiguracao::IdReservado);
    }
    if let Some(modelo) = t.modelo.as_deref()
        && !squad_core::projeto::sob_demanda::modelo_e_valido(modelo)
    {
        return Err(ErroDeConfiguracao::ModeloInvalido);
    }
    Ok(DadosDoCadastro {
        nome: t.nome,
        id: IdDeProjeto::novo(t.id),
        pasta_de_trabalho: t.pasta_de_trabalho.into(),
        harness: IdDeHarness::novo(t.harness),
        modo_de_autenticacao: t.modo_de_autenticacao.into(),
        endereco: t.endereco,
        referencia_da_chave_no_cofre: t.referencia_da_chave_no_cofre,
        limite_diario: t.limite_diario_turnos,
        modelo: t.modelo,
        avisos_confirmados: t
            .avisos_confirmados
            .into_iter()
            .map(AvisoObrigatorio::from)
            .collect(),
        padroes_extras_de_segredo: t.padroes_de_segredo_extras,
    })
}

/// Escreve o `projeto.toml` no caminho dado (normalmente
/// `<layout.raiz>/projeto.toml`, ver [`crate::projeto::layout`]).
/// Substitui o conteúdo inteiro: campo omitido no `DadosDoCadastro` some
/// do arquivo, nunca fica como resíduo de uma versão anterior.
///
/// **Risco (N2, TSR pergunta P2):** essa troca integral é o que garante a
/// ausência de resíduo entre campos opcionais (ver o teste
/// `omitir_campo_opcional_remove_residuo_de_versao_anterior` neste
/// módulo), mas também significa que **salvar aqui apaga qualquer campo
/// da fatia 1** (hospedagem, repositórios, esteiras) que um
/// `projeto.toml` já tivesse e que [`DadosDoCadastro`] não conhece.
/// Quando T3/T4 da fatia 1 estenderem o cadastro para incluir esses
/// campos, quem fizer essa tarefa precisa estender o DTO
/// (`ProjetoToml`) e esta função **antes** de qualquer salvamento do sob
/// demanda poder coexistir com um projeto que também tem hospedagem e
/// esteira — nunca depois, porque aí o primeiro save do sob demanda já
/// teria apagado os campos da fatia 1.
pub fn escrever(caminho: &Path, dados: &DadosDoCadastro) -> Result<(), ErroDeConfiguracao> {
    let dto = para_toml(dados)?;
    let texto = toml::to_string_pretty(&dto).map_err(ErroDeConfiguracao::Serializacao)?;
    fs::write(caminho, texto).map_err(|fonte| ErroDeConfiguracao::Io {
        acao: "escrever o projeto.toml",
        fonte,
    })
}

/// Lê e converte o `projeto.toml`. Campo desconhecido no arquivo é erro
/// (`FormatoInvalido`), nunca ignorado.
pub fn ler(caminho: &Path) -> Result<DadosDoCadastro, ErroDeConfiguracao> {
    let texto = fs::read_to_string(caminho).map_err(|fonte| ErroDeConfiguracao::Io {
        acao: "ler o projeto.toml",
        fonte,
    })?;
    let dto: ProjetoToml = toml::from_str(&texto).map_err(ErroDeConfiguracao::FormatoInvalido)?;
    de_toml(dto)
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::path::PathBuf;

    fn arquivo_temporario(nome: &str) -> PathBuf {
        let base = std::env::temp_dir();
        base.join(format!(
            "squad-adapters-projeto-toml-{nome}-{}-{}.toml",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ))
    }

    fn dados_minimos() -> DadosDoCadastro {
        DadosDoCadastro {
            nome: "projeto de teste".to_string(),
            id: IdDeProjeto::novo("p1"),
            pasta_de_trabalho: PathBuf::from("/trabalho/projeto-de-teste"),
            harness: IdDeHarness::novo("claude-code"),
            modo_de_autenticacao: ModoDeAutenticacao::LoginOficial,
            endereco: None,
            referencia_da_chave_no_cofre: None,
            limite_diario: None,
            modelo: None,
            avisos_confirmados: vec![AvisoObrigatorio::AcessoAoKeychain],
            padroes_extras_de_segredo: Vec::new(),
        }
    }

    #[test]
    fn escrever_e_ler_sao_inversos_no_caso_minimo() {
        let caminho = arquivo_temporario("minimo");
        let dados = dados_minimos();
        escrever(&caminho, &dados).expect("escrever");
        let lido = ler(&caminho).expect("ler");
        assert_eq!(lido, dados);
        let _ = fs::remove_file(&caminho);
    }

    #[test]
    fn escrever_e_ler_sao_inversos_com_endereco_e_chave() {
        let caminho = arquivo_temporario("endereco");
        let dados = DadosDoCadastro {
            nome: "projeto remoto".to_string(),
            id: IdDeProjeto::novo("p2"),
            pasta_de_trabalho: PathBuf::from("/trabalho/outro"),
            harness: IdDeHarness::novo("opencode"),
            modo_de_autenticacao: ModoDeAutenticacao::EnderecoEChave,
            endereco: Some("https://exemplo.invalido".to_string()),
            referencia_da_chave_no_cofre: Some("referencia-no-cofre-1".to_string()),
            limite_diario: Some(42),
            modelo: Some("modelo-pinado-1".to_string()),
            avisos_confirmados: vec![
                AvisoObrigatorio::ProvedorDoEnderecoEChave,
                AvisoObrigatorio::LocalhostAmplo,
            ],
            padroes_extras_de_segredo: vec!["segredo-customizado.json".to_string()],
        };
        escrever(&caminho, &dados).expect("escrever");
        let lido = ler(&caminho).expect("ler");
        assert_eq!(lido, dados);
        let _ = fs::remove_file(&caminho);
    }

    // A chave em si NUNCA entra no arquivo: só a referência.
    #[test]
    fn chave_nunca_aparece_no_arquivo_so_a_referencia() {
        let caminho = arquivo_temporario("sem-chave");
        let mut dados = dados_minimos();
        dados.modo_de_autenticacao = ModoDeAutenticacao::EnderecoEChave;
        dados.endereco = Some("https://exemplo.invalido".to_string());
        dados.referencia_da_chave_no_cofre = Some("referencia-no-cofre-sentinela".to_string());
        dados.limite_diario = Some(10);
        escrever(&caminho, &dados).expect("escrever");
        let texto = fs::read_to_string(&caminho).expect("ler texto cru");
        assert!(texto.contains("referencia-no-cofre-sentinela"));
        // Nenhum campo de "chave" ou "segredo" (literal) aparece no arquivo.
        assert!(!texto.to_lowercase().contains("chave ="));
        let _ = fs::remove_file(&caminho);
    }

    #[test]
    fn campo_desconhecido_no_arquivo_e_erro_nao_e_ignorado() {
        let caminho = arquivo_temporario("campo-desconhecido");
        let texto = r#"
nome = "x"
id = "p1"
pasta_de_trabalho = "/trabalho/x"
harness = "claude-code"
modo_de_autenticacao = "login_oficial"
campo_que_nao_existe = "valor"
"#;
        fs::write(&caminho, texto).expect("escrever texto cru");
        assert!(matches!(
            ler(&caminho),
            Err(ErroDeConfiguracao::FormatoInvalido(_))
        ));
        let _ = fs::remove_file(&caminho);
    }

    #[test]
    fn arquivo_ausente_e_erro_de_io() {
        let caminho = arquivo_temporario("ausente");
        assert!(matches!(ler(&caminho), Err(ErroDeConfiguracao::Io { .. })));
    }

    // BUG-05: um `id` com ".." no arquivo é recusado na leitura, antes de
    // entrar em qualquer `DadosDoCadastro` que o `layout` usaria depois.
    #[test]
    fn id_com_segmento_relativo_no_arquivo_e_recusado() {
        let caminho = arquivo_temporario("id-malicioso");
        let texto = r#"
nome = "x"
id = "../../etc"
pasta_de_trabalho = "/trabalho/x"
harness = "claude-code"
modo_de_autenticacao = "login_oficial"
"#;
        fs::write(&caminho, texto).expect("escrever texto cru");
        assert!(matches!(
            ler(&caminho),
            Err(ErroDeConfiguracao::IdInvalido {
                campo: CampoDeId::Projeto,
                ..
            })
        ));
        let _ = fs::remove_file(&caminho);
    }

    #[test]
    fn harness_com_barra_no_arquivo_e_recusado() {
        let caminho = arquivo_temporario("harness-malicioso");
        let texto = r#"
nome = "x"
id = "p1"
pasta_de_trabalho = "/trabalho/x"
harness = "a/b"
modo_de_autenticacao = "login_oficial"
"#;
        fs::write(&caminho, texto).expect("escrever texto cru");
        assert!(matches!(
            ler(&caminho),
            Err(ErroDeConfiguracao::IdInvalido {
                campo: CampoDeId::Harness,
                ..
            })
        ));
        let _ = fs::remove_file(&caminho);
    }

    // GAP-01: um TOML editado à mão com `id` do prefixo reservado da
    // suíte é recusado na leitura — o cadastro recusa esse prefixo, e a
    // leitura não pode criar projeto cuja referência no cofre colida com
    // as credenciais da suíte (invariante central do BUG-02).
    #[test]
    fn id_com_prefixo_reservado_no_arquivo_e_recusado() {
        let caminho = arquivo_temporario("id-reservado");
        let texto = r#"
nome = "x"
id = "conformidade-x"
pasta_de_trabalho = "/trabalho/x"
harness = "claude-code"
modo_de_autenticacao = "login_oficial"
"#;
        fs::write(&caminho, texto).expect("escrever texto cru");
        let erro = ler(&caminho).expect_err("recusa id reservado");
        assert!(matches!(erro, ErroDeConfiguracao::IdReservado));
        assert!(erro.to_string().contains("id"), "{erro}");
        let _ = fs::remove_file(&caminho);
    }

    // GAP-01: `modelo` com quebra de linha ou caractere de controle
    // (NUL) é recusado — mesma regra de forma do cadastro (spec 001).
    #[test]
    fn modelo_com_controle_no_arquivo_e_recusado() {
        for (rotulo, modelo_toml) in [
            ("modelo-quebra", "\"modelo\\npinado\""),
            ("modelo-nul", "\"modelo\\u0000x\""),
            ("modelo-vazio", "\"   \""),
        ] {
            let caminho = arquivo_temporario(rotulo);
            let texto = format!(
                "nome = \"x\"\nid = \"p1\"\npasta_de_trabalho = \"/trabalho/x\"\n\
                 harness = \"claude-code\"\nmodo_de_autenticacao = \"login_oficial\"\n\
                 modelo = {modelo_toml}\n"
            );
            fs::write(&caminho, texto).expect("escrever texto cru");
            let erro = ler(&caminho).expect_err("recusa modelo inválido");
            assert!(
                matches!(erro, ErroDeConfiguracao::ModeloInvalido),
                "{rotulo}: {erro:?}"
            );
            assert!(erro.to_string().contains("modelo"), "{erro}");
            let _ = fs::remove_file(&caminho);
        }
    }

    // GAP-01 (compatibilidade): `projeto.toml` antigo, sem o campo
    // `modelo`, continua carregando — o campo é `Option` com default.
    #[test]
    fn projeto_antigo_sem_campo_modelo_continua_carregando() {
        let caminho = arquivo_temporario("antigo");
        let texto = r#"
nome = "x"
id = "p1"
pasta_de_trabalho = "/trabalho/x"
harness = "claude-code"
modo_de_autenticacao = "login_oficial"
"#;
        fs::write(&caminho, texto).expect("escrever texto cru");
        let lido = ler(&caminho).expect("carrega");
        assert_eq!(lido.modelo, None);
        let _ = fs::remove_file(&caminho);
    }

    #[test]
    fn omitir_campo_opcional_remove_residuo_de_versao_anterior() {
        let caminho = arquivo_temporario("sem-residuo");
        let mut com_endereco = dados_minimos();
        com_endereco.modo_de_autenticacao = ModoDeAutenticacao::EnderecoEChave;
        com_endereco.endereco = Some("https://exemplo.invalido".to_string());
        com_endereco.referencia_da_chave_no_cofre = Some("ref".to_string());
        com_endereco.limite_diario = Some(5);
        escrever(&caminho, &com_endereco).expect("escrever com endereço");

        // Agora o dev troca para login oficial, sem endereço nem chave.
        let sem_endereco = dados_minimos();
        escrever(&caminho, &sem_endereco).expect("escrever sem endereço");
        let lido = ler(&caminho).expect("ler");
        assert_eq!(lido.endereco, None);
        assert_eq!(lido.referencia_da_chave_no_cofre, None);
        assert_eq!(lido, sem_endereco);
        let _ = fs::remove_file(&caminho);
    }
}
