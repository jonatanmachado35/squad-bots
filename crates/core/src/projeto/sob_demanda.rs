//! Cadastro do projeto sob demanda (spec 002 seção 1, TSR seção 7.9).
//!
//! Os campos aqui são **só os que o cadastro mínimo exige** (nome, pasta,
//! harness, modo de autenticação) mais o que o modo escolhido obriga
//! (endereço e referência da chave no cofre, limite diário, avisos
//! confirmados). O que não é campo — diretório de configuração do harness,
//! lista de domínios do proxy, nome de variável ou de opção de linha de
//! comando — é propriedade do adaptador (spec seção 1, "O que não é campo").
//!
//! A validação da pasta em si (CA37: raiz, pasta pessoal, sobreposição,
//! caractere, posição no repositório) é do módulo [`crate::projeto::pasta`],
//! porque depende de um contexto do sistema de arquivos que este módulo não
//! tem. Este módulo valida o resto do cadastro: nome, disponibilidade do
//! harness e do modo de autenticação (CA38, CA39), campos obrigatórios do
//! modo endereço e chave, avisos que precisam estar confirmados antes de
//! salvar (CA41, CA34) e o limite diário de turnos (delegado a
//! [`crate::consumo::ConfiguracaoDeConsumo`], que já aplica o CA64).

use std::fmt;
use std::path::PathBuf;

use crate::catalogo::{AvisoObrigatorio, DescricaoDeHarness, IdDeHarness};
use crate::consumo::{ConfiguracaoDeConsumo, ErroDeConsumo};
use crate::projeto::{IdDeProjeto, ModoDeAutenticacao};

/// Dados do cadastro, como o app recebeu da tela (ou do arquivo). A pasta
/// já chega canônica e já passou por [`crate::projeto::pasta::validar`]:
/// este módulo não repete aquela validação, só guarda o caminho.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DadosDoCadastro {
    pub nome: String,
    pub id: IdDeProjeto,
    /// Pasta de trabalho, já canônica (CA37; validada por
    /// [`crate::projeto::pasta::validar`] antes de chegar aqui).
    pub pasta_de_trabalho: PathBuf,
    pub harness: IdDeHarness,
    pub modo_de_autenticacao: ModoDeAutenticacao,
    /// Só no modo endereço e chave (decisão 008).
    pub endereco: Option<String>,
    /// Só no modo endereço e chave: referência à entrada no cofre, nunca o
    /// valor da chave (que não é tipo deste módulo — ver [`crate::segredo`]).
    pub referencia_da_chave_no_cofre: Option<String>,
    /// `None` só é aceito no login oficial (o dev pode remover o limite).
    pub limite_diario: Option<u32>,
    /// Avisos que o dev já confirmou nesta sessão de cadastro (CA41, CA34).
    pub avisos_confirmados: Vec<AvisoObrigatorio>,
    /// Padrões de segredo que o projeto acrescenta à base (nunca remove;
    /// a base é do gerador do perfil, em `squad_adapters`).
    pub padroes_extras_de_segredo: Vec<String>,
}

/// Falha de validação do cadastro. Cada variante nomeia o motivo (CA1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDeCadastro {
    NomeVazio,
    /// O harness não está no catálogo com este id.
    HarnessDesconhecido,
    /// O modo de autenticação não está disponível para este harness (o
    /// perfil não declara o mecanismo de entrega medido; CA39).
    ModoDeAutenticacaoIndisponivel,
    /// Modo endereço e chave sem endereço informado.
    EnderecoObrigatorio,
    /// Modo endereço e chave sem referência de chave no cofre.
    ReferenciaDaChaveObrigatoria,
    /// Um aviso obrigatório para esta combinação de harness e modo ainda
    /// não foi confirmado: sem a confirmação, nada é salvo (CA41, CA34).
    AvisoNaoConfirmado(AvisoObrigatorio),
    /// O limite diário de turnos é inválido para o modo (CA64, delegado a
    /// `consumo::ConfiguracaoDeConsumo`).
    Consumo(ErroDeConsumo),
}

impl fmt::Display for ErroDeCadastro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NomeVazio => f.write_str("o nome do projeto não pode ficar vazio"),
            Self::HarnessDesconhecido => f.write_str("este harness não está no catálogo"),
            Self::ModoDeAutenticacaoIndisponivel => {
                f.write_str("este modo de autenticação não está disponível para este harness")
            }
            Self::EnderecoObrigatorio => f.write_str("o modo endereço e chave exige um endereço"),
            Self::ReferenciaDaChaveObrigatoria => {
                f.write_str("o modo endereço e chave exige a referência da chave no cofre")
            }
            Self::AvisoNaoConfirmado(aviso) => {
                write!(
                    f,
                    "o aviso {} precisa ser confirmado antes de salvar",
                    nome_do_aviso(*aviso)
                )
            }
            Self::Consumo(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for ErroDeCadastro {}

fn nome_do_aviso(aviso: AvisoObrigatorio) -> &'static str {
    match aviso {
        AvisoObrigatorio::AcessoAoKeychain => "de acesso ao Keychain",
        AvisoObrigatorio::ProvedorDoEnderecoEChave => "do provedor de endereço e chave",
        AvisoObrigatorio::LocalhostAmplo => "de localhost amplo",
    }
}

/// Se um aviso obrigatório do harness se aplica a este modo concreto de
/// autenticação. `DescricaoDeHarness::avisos_obrigatorios` lista os avisos
/// que **podem** existir para aquele harness (para a tela mostrar); esta
/// função decide quais valem **agora**, para o modo escolhido.
///
/// - [`AvisoObrigatorio::AcessoAoKeychain`]: só no login oficial (CA41).
/// - [`AvisoObrigatorio::ProvedorDoEnderecoEChave`]: só no endereço e chave
///   (CA34).
/// - [`AvisoObrigatorio::LocalhostAmplo`]: propriedade do perfil de rede do
///   harness (por exemplo, OpenCode), independe do modo de autenticação.
fn aviso_se_aplica(aviso: AvisoObrigatorio, modo: ModoDeAutenticacao) -> bool {
    match aviso {
        AvisoObrigatorio::AcessoAoKeychain => modo == ModoDeAutenticacao::LoginOficial,
        AvisoObrigatorio::ProvedorDoEnderecoEChave => modo == ModoDeAutenticacao::EnderecoEChave,
        AvisoObrigatorio::LocalhostAmplo => true,
    }
}

/// Os avisos que precisam estar confirmados para esta combinação concreta
/// de harness e modo, na ordem em que o catálogo os declarou.
pub fn avisos_aplicaveis(
    harness: &DescricaoDeHarness,
    modo: ModoDeAutenticacao,
) -> Vec<AvisoObrigatorio> {
    harness
        .avisos_obrigatorios
        .iter()
        .copied()
        .filter(|aviso| aviso_se_aplica(*aviso, modo))
        .collect()
}

/// Valida o cadastro contra o catálogo. Devolve a configuração de consumo
/// já validada (CA64), que é o que o chamador precisa para montar o
/// `ControleDeConsumo`.
///
/// Não valida a pasta: isso é [`crate::projeto::pasta::validar`], chamado
/// separadamente com o contexto do sistema de arquivos.
pub fn validar(
    dados: &DadosDoCadastro,
    harness: &DescricaoDeHarness,
) -> Result<ConfiguracaoDeConsumo, ErroDeCadastro> {
    if dados.nome.trim().is_empty() {
        return Err(ErroDeCadastro::NomeVazio);
    }
    if harness.id != dados.harness {
        return Err(ErroDeCadastro::HarnessDesconhecido);
    }
    if !harness.modo_utilizavel(dados.modo_de_autenticacao) {
        return Err(ErroDeCadastro::ModoDeAutenticacaoIndisponivel);
    }
    if dados.modo_de_autenticacao == ModoDeAutenticacao::EnderecoEChave {
        let vazio = |campo: &Option<String>| {
            campo
                .as_deref()
                .map(str::trim)
                .unwrap_or_default()
                .is_empty()
        };
        if vazio(&dados.endereco) {
            return Err(ErroDeCadastro::EnderecoObrigatorio);
        }
        if vazio(&dados.referencia_da_chave_no_cofre) {
            return Err(ErroDeCadastro::ReferenciaDaChaveObrigatoria);
        }
    }
    for aviso in avisos_aplicaveis(harness, dados.modo_de_autenticacao) {
        if !dados.avisos_confirmados.contains(&aviso) {
            return Err(ErroDeCadastro::AvisoNaoConfirmado(aviso));
        }
    }
    ConfiguracaoDeConsumo::validar(dados.modo_de_autenticacao, dados.limite_diario)
        .map_err(ErroDeCadastro::Consumo)
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::catalogo::{Disponibilidade, ModoDeAutenticacaoOferecido};
    use crate::sessao::CategoriaDeModo;

    fn harness_claude_code_login_oficial() -> DescricaoDeHarness {
        DescricaoDeHarness {
            id: IdDeHarness::novo("claude-code"),
            rotulo: "Claude Code".to_string(),
            disponibilidade: Disponibilidade::Disponivel,
            categorias: vec![CategoriaDeModo::Plano, CategoriaDeModo::Manual],
            modos_de_autenticacao: vec![
                ModoDeAutenticacaoOferecido {
                    modo: ModoDeAutenticacao::LoginOficial,
                    disponibilidade: Disponibilidade::Disponivel,
                },
                ModoDeAutenticacaoOferecido {
                    modo: ModoDeAutenticacao::EnderecoEChave,
                    disponibilidade: Disponibilidade::Indisponivel {
                        motivo: "três condições da emenda não medidas".to_string(),
                    },
                },
            ],
            avisos_obrigatorios: vec![
                AvisoObrigatorio::AcessoAoKeychain,
                AvisoObrigatorio::ProvedorDoEnderecoEChave,
            ],
        }
    }

    fn harness_opencode_endereco_e_chave() -> DescricaoDeHarness {
        DescricaoDeHarness {
            id: IdDeHarness::novo("opencode"),
            rotulo: "OpenCode".to_string(),
            disponibilidade: Disponibilidade::Disponivel,
            categorias: vec![CategoriaDeModo::Manual],
            modos_de_autenticacao: vec![ModoDeAutenticacaoOferecido {
                modo: ModoDeAutenticacao::EnderecoEChave,
                disponibilidade: Disponibilidade::Disponivel,
            }],
            avisos_obrigatorios: vec![
                AvisoObrigatorio::ProvedorDoEnderecoEChave,
                AvisoObrigatorio::LocalhostAmplo,
            ],
        }
    }

    fn dados_minimos(harness: &IdDeHarness, modo: ModoDeAutenticacao) -> DadosDoCadastro {
        DadosDoCadastro {
            nome: "projeto de teste".to_string(),
            id: IdDeProjeto::novo("p1"),
            pasta_de_trabalho: PathBuf::from("/trabalho/projeto-de-teste"),
            harness: harness.clone(),
            modo_de_autenticacao: modo,
            endereco: None,
            referencia_da_chave_no_cofre: None,
            limite_diario: None,
            avisos_confirmados: Vec::new(),
            padroes_extras_de_segredo: Vec::new(),
        }
    }

    // CA37 (parte do cadastro mínimo): nome, pasta, harness e modo bastam;
    // o resto é opcional. A pasta em si é validada por `projeto::pasta`.
    #[test]
    fn cadastro_minimo_de_login_oficial_com_avisos_confirmados_e_aceito() {
        let h = harness_claude_code_login_oficial();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
        dados.avisos_confirmados = vec![AvisoObrigatorio::AcessoAoKeychain];
        assert!(validar(&dados, &h).is_ok());
    }

    #[test]
    fn nome_vazio_ou_so_espaco_e_recusado() {
        let h = harness_claude_code_login_oficial();
        for nome in ["", "   ", "\t\n"] {
            let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
            dados.nome = nome.to_string();
            dados.avisos_confirmados = vec![AvisoObrigatorio::AcessoAoKeychain];
            assert_eq!(validar(&dados, &h), Err(ErroDeCadastro::NomeVazio));
        }
    }

    #[test]
    fn harness_de_id_diferente_do_catalogo_e_recusado() {
        let h = harness_claude_code_login_oficial();
        let dados = dados_minimos(
            &IdDeHarness::novo("outro-harness"),
            ModoDeAutenticacao::LoginOficial,
        );
        assert_eq!(
            validar(&dados, &h),
            Err(ErroDeCadastro::HarnessDesconhecido)
        );
    }

    // CA39: só modos medidos (declarados disponíveis no perfil) são aceitos.
    #[test]
    fn modo_de_autenticacao_indisponivel_e_recusado() {
        let h = harness_claude_code_login_oficial();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::EnderecoEChave);
        dados.endereco = Some("https://exemplo.invalido".to_string());
        dados.referencia_da_chave_no_cofre = Some("ref-1".to_string());
        dados.limite_diario = Some(10);
        dados.avisos_confirmados = vec![AvisoObrigatorio::ProvedorDoEnderecoEChave];
        assert_eq!(
            validar(&dados, &h),
            Err(ErroDeCadastro::ModoDeAutenticacaoIndisponivel)
        );
    }

    #[test]
    fn endereco_e_chave_sem_endereco_ou_sem_referencia_e_recusado() {
        let h = harness_opencode_endereco_e_chave();
        let mut sem_endereco = dados_minimos(&h.id, ModoDeAutenticacao::EnderecoEChave);
        sem_endereco.referencia_da_chave_no_cofre = Some("ref-1".to_string());
        sem_endereco.limite_diario = Some(10);
        sem_endereco.avisos_confirmados = vec![
            AvisoObrigatorio::ProvedorDoEnderecoEChave,
            AvisoObrigatorio::LocalhostAmplo,
        ];
        assert_eq!(
            validar(&sem_endereco, &h),
            Err(ErroDeCadastro::EnderecoObrigatorio)
        );

        let mut sem_referencia = sem_endereco.clone();
        sem_referencia.endereco = Some("https://exemplo.invalido".to_string());
        sem_referencia.referencia_da_chave_no_cofre = None;
        assert_eq!(
            validar(&sem_referencia, &h),
            Err(ErroDeCadastro::ReferenciaDaChaveObrigatoria)
        );
    }

    #[test]
    fn so_espaco_no_endereco_ou_na_referencia_conta_como_vazio() {
        let h = harness_opencode_endereco_e_chave();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::EnderecoEChave);
        dados.endereco = Some("   ".to_string());
        dados.referencia_da_chave_no_cofre = Some("ref-1".to_string());
        dados.limite_diario = Some(10);
        assert_eq!(
            validar(&dados, &h),
            Err(ErroDeCadastro::EnderecoObrigatorio)
        );
    }

    // CA41: aviso do Keychain exigido no login oficial do Claude Code; sem
    // confirmação, nada é salvo.
    #[test]
    fn aviso_do_keychain_nao_confirmado_impede_salvar_e_confirmado_libera() {
        let h = harness_claude_code_login_oficial();
        let dados = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
        assert_eq!(
            validar(&dados, &h),
            Err(ErroDeCadastro::AvisoNaoConfirmado(
                AvisoObrigatorio::AcessoAoKeychain
            ))
        );
    }

    // CA41 (trocar e voltar exige de novo): o aviso confirmado para outro
    // modo não vale para o login oficial de novo, se a confirmação não
    // estiver presente nos avisos_confirmados desta chamada.
    #[test]
    fn trocar_de_modo_e_voltar_exige_o_aviso_de_novo() {
        let h = harness_claude_code_login_oficial();
        // No modo endereço e chave, o aviso do Keychain não se aplica.
        let mut em_endereco = dados_minimos(&h.id, ModoDeAutenticacao::EnderecoEChave);
        em_endereco.endereco = Some("https://exemplo.invalido".to_string());
        em_endereco.referencia_da_chave_no_cofre = Some("ref-1".to_string());
        em_endereco.limite_diario = Some(10);
        em_endereco.avisos_confirmados = vec![AvisoObrigatorio::ProvedorDoEnderecoEChave];
        // Esse modo está indisponível no perfil deste harness de teste, mas
        // o que importa aqui é: o aviso do Keychain não é exigido quando o
        // modo não é login oficial.
        assert_eq!(
            avisos_aplicaveis(&h, ModoDeAutenticacao::EnderecoEChave),
            vec![AvisoObrigatorio::ProvedorDoEnderecoEChave]
        );

        // De volta ao login oficial, sem o aviso confirmado NESTA chamada:
        // recusado, mesmo que ele tivesse sido confirmado antes para outro
        // modo (o chamador decide o que sobrevive entre trocas; o módulo
        // de domínio sempre exige o aviso aplicável ao modo atual).
        let voltando = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
        assert_eq!(
            validar(&voltando, &h),
            Err(ErroDeCadastro::AvisoNaoConfirmado(
                AvisoObrigatorio::AcessoAoKeychain
            ))
        );
    }

    // CA34: aviso do provedor de endereço e chave, mais o localhost amplo
    // do OpenCode (pergunta 8 da spec), os dois exigidos juntos.
    #[test]
    fn endereco_e_chave_no_opencode_exige_os_dois_avisos() {
        let h = harness_opencode_endereco_e_chave();
        let completos = |confirmados: Vec<AvisoObrigatorio>| {
            let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::EnderecoEChave);
            dados.endereco = Some("https://exemplo.invalido".to_string());
            dados.referencia_da_chave_no_cofre = Some("ref-1".to_string());
            dados.limite_diario = Some(10);
            dados.avisos_confirmados = confirmados;
            dados
        };
        assert_eq!(
            validar(
                &completos(vec![AvisoObrigatorio::ProvedorDoEnderecoEChave]),
                &h
            ),
            Err(ErroDeCadastro::AvisoNaoConfirmado(
                AvisoObrigatorio::LocalhostAmplo
            ))
        );
        assert!(
            validar(
                &completos(vec![
                    AvisoObrigatorio::ProvedorDoEnderecoEChave,
                    AvisoObrigatorio::LocalhostAmplo,
                ]),
                &h
            )
            .is_ok()
        );
    }

    // CA64, delegado: endereço e chave sem limite é recusado (o
    // `consumo::ConfiguracaoDeConsumo` já prova isso; aqui só a integração).
    #[test]
    fn endereco_e_chave_sem_limite_diario_e_recusado_via_consumo() {
        let h = harness_opencode_endereco_e_chave();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::EnderecoEChave);
        dados.endereco = Some("https://exemplo.invalido".to_string());
        dados.referencia_da_chave_no_cofre = Some("ref-1".to_string());
        dados.avisos_confirmados = vec![
            AvisoObrigatorio::ProvedorDoEnderecoEChave,
            AvisoObrigatorio::LocalhostAmplo,
        ];
        assert_eq!(
            validar(&dados, &h),
            Err(ErroDeCadastro::Consumo(ErroDeConsumo::LimiteObrigatorio))
        );
    }

    #[test]
    fn login_oficial_pode_ficar_sem_limite_diario() {
        let h = harness_claude_code_login_oficial();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
        dados.avisos_confirmados = vec![AvisoObrigatorio::AcessoAoKeychain];
        assert!(validar(&dados, &h).is_ok());
    }

    #[test]
    fn avisos_aplicaveis_filtra_pelo_modo() {
        let h = harness_claude_code_login_oficial();
        assert_eq!(
            avisos_aplicaveis(&h, ModoDeAutenticacao::LoginOficial),
            vec![AvisoObrigatorio::AcessoAoKeychain]
        );
        assert_eq!(
            avisos_aplicaveis(&h, ModoDeAutenticacao::EnderecoEChave),
            vec![AvisoObrigatorio::ProvedorDoEnderecoEChave]
        );
    }
}
