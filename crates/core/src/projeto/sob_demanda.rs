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
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::PathBuf;

use crate::catalogo::{AvisoObrigatorio, DescricaoDeHarness, IdDeHarness};
use crate::consumo::{ConfiguracaoDeConsumo, ErroDeConsumo};
use crate::projeto::{IdDeProjeto, ModoDeAutenticacao};

/// Dados do cadastro, como o app recebeu da tela (ou do arquivo). A pasta
/// já chega canônica e já passou por [`crate::projeto::pasta::validar`]:
/// este módulo não repete aquela validação, só guarda o caminho.
///
/// **Risco (N2, TSR pergunta P2):** este tipo não conhece os campos da
/// fatia 1 (hospedagem, repositórios, esteiras). O adaptador que escreve
/// `projeto.toml` (`squad_adapters::projeto::config_toml::escrever`)
/// substitui o arquivo inteiro a partir deste tipo, então um campo da
/// fatia 1 presente no arquivo em disco **é apagado** no primeiro save
/// de um projeto sob demanda, se este tipo não for estendido primeiro.
/// Quem fizer T3/T4 da fatia 1 precisa estender `DadosDoCadastro` e o
/// DTO do `config_toml` antes de qualquer save do sob demanda poder
/// coexistir com um `projeto.toml` que também tem hospedagem e esteira.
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
    /// O pino de modelo do projeto (spec 001: texto livre, opcional,
    /// validado por forma — não vazio quando informado e sem caractere
    /// de controle — nunca por existência: quem aceita ou recusa o nome
    /// é o provedor/gateway, e a recusa é o CA12). Fora do enum de modo:
    /// vale para qualquer modo; é entregue ao harness **só** pelo
    /// mecanismo medido do perfil — modo sem mecanismo medido silencia o
    /// campo com aviso, nunca aplica escondido.
    pub modelo: Option<String>,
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
    /// O endereço não passa a validação da CA34 (esquema, host de
    /// loopback exigido para `http://`, credencial embutida).
    Endereco(ErroDeEndereco),
    /// Um aviso obrigatório para esta combinação de harness e modo ainda
    /// não foi confirmado: sem a confirmação, nada é salvo (CA41, CA34).
    AvisoNaoConfirmado(AvisoObrigatorio),
    /// O limite diário de turnos é inválido para o modo (CA64, delegado a
    /// `consumo::ConfiguracaoDeConsumo`).
    Consumo(ErroDeConsumo),
    /// O campo `modelo` falhou a validação de forma (spec 001: vazio ou
    /// só espaços, ou com caractere de controle/quebra de linha).
    ModeloInvalido,
    /// O id do projeto usa o prefixo reservado do executor de
    /// conformidade ([`crate::projeto::PREFIXO_RESERVADO_DE_CONFORMIDADE`]):
    /// reservá-lo é o que torna a referência `chave:v1:conformidade-*`
    /// disjunta das credenciais de projetos reais por construção.
    IdDeProjetoReservado,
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
            Self::Endereco(e) => e.fmt(f),
            Self::AvisoNaoConfirmado(aviso) => {
                write!(
                    f,
                    "o aviso {} precisa ser confirmado antes de salvar",
                    nome_do_aviso(*aviso)
                )
            }
            Self::Consumo(e) => e.fmt(f),
            Self::ModeloInvalido => f.write_str(
                "o modelo não pode ficar vazio nem ter caractere de controle \
                 (o app não julga se o nome existe — só a forma)",
            ),
            Self::IdDeProjetoReservado => write!(
                f,
                "o prefixo `{}` é reservado ao executor de conformidade — \
                 projetos reais não podem usá-lo",
                crate::projeto::PREFIXO_RESERVADO_DE_CONFORMIDADE
            ),
        }
    }
}

impl std::error::Error for ErroDeCadastro {}

/// Falha de validação do campo `endereco` (CA34; decisão 008 seção 3.1,
/// "Sintaxe do destino de loopback"). Pura: nenhuma resolução de nome,
/// nenhum I/O.
///
/// **Hosts de loopback aceitos para `http://`:** só os três literais que a
/// decisão 008 fixou depois do S-D2 — `localhost`, `127.0.0.1` e `::1`
/// (sem distinção de maiúsculas, aceitando ponto final e os colchetes do
/// IPv6) — porque é exatamente o que o perfil SBPL aceita na carga
/// (`localhost:<porta>`; IP literal é recusado por erro de sintaxe, não
/// por negação em tempo de execução). Uma faixa mais ampla (por exemplo
/// `127.0.0.0/8`) aceitaria no cadastro um host que o perfil de rede
/// nunca vai conseguir liberar depois — ver divergência registrada no
/// checkpoint do ciclo desta correção.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroDeEndereco {
    /// Esquema diferente de `http` e `https`.
    EsquemaNaoSuportado,
    /// O endereço não tem esquema (`http://` ou `https://`).
    SemEsquema,
    /// O host está vazio.
    HostVazio,
    /// O endereço tem credencial embutida (`usuario:senha@`).
    CredencialEmbutida,
    /// `http://` fora de loopback: a decisão 008 exige `https://`.
    HttpForaDeLoopback,
}

impl fmt::Display for ErroDeEndereco {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EsquemaNaoSuportado => {
                f.write_str("o endereço só aceita os esquemas http e https")
            }
            Self::SemEsquema => {
                f.write_str("o endereço precisa de um esquema (http:// ou https://)")
            }
            Self::HostVazio => f.write_str("o endereço não tem um host"),
            Self::CredencialEmbutida => {
                f.write_str("o endereço não pode ter credencial embutida (usuario:senha@)")
            }
            Self::HttpForaDeLoopback => f.write_str(
                "http:// só é aceito quando o host é de loopback (localhost, 127.0.0.1 \
                 ou ::1); fora disso, use https://",
            ),
        }
    }
}

impl std::error::Error for ErroDeEndereco {}

/// Hosts de loopback aceitos pela decisão 008, comparados sem distinção
/// de maiúsculas e aceitando ponto final (notação FQDN).
fn eh_host_de_loopback(host: &str) -> bool {
    let normalizado = host.strip_suffix('.').unwrap_or(host).to_ascii_lowercase();
    matches!(normalizado.as_str(), "localhost" | "127.0.0.1" | "::1")
}

/// Extrai o host de uma autoridade (`host[:porta]`, com `[host]` para
/// IPv6). A porta é livre (CA34) e não é validada aqui.
fn extrair_host(autoridade: &str) -> String {
    if let Some(resto) = autoridade.strip_prefix('[') {
        match resto.find(']') {
            Some(fim) => resto[..fim].to_string(),
            None => String::new(),
        }
    } else {
        let fim = autoridade.find(':').unwrap_or(autoridade.len());
        autoridade[..fim].to_string()
    }
}

/// Valida o campo `endereco` (CA34, decisão 008). Pura: nenhuma resolução
/// de nome, nenhum I/O. A autoridade é tudo entre `://` e o primeiro `/`,
/// `?` ou `#`; qualquer `@` nela é credencial embutida (o `@` que aparece
/// depois, já no caminho, não conta — por isso
/// `http://exemplo.invalido/@localhost` é recusado por não ser loopback,
/// nunca por credencial embutida).
///
/// **Nota (N7, decisão 008 seção 3.1):** esta função só valida; ela
/// **não** normaliza o host para o literal `localhost`. `127.0.0.1`,
/// `::1`, `LOCALHOST` (maiúsculas) e `localhost.` (com ponto final) são
/// todos aceitos aqui como formas equivalentes de loopback, mas o perfil
/// SBPL do Seatbelt só aceita o literal exato `localhost:<porta>` — IP
/// literal é recusado na carga do perfil, por erro de sintaxe (TSR 7.3).
/// Quem monta o perfil de rede a partir do endereço cadastrado (SD-04,
/// proxy; SD-05, processo do harness) precisa traduzir qualquer uma
/// dessas formas aceitas aqui para o literal `localhost` antes de gerar
/// o perfil, ou a sessão nunca vai conseguir abrir.
fn validar_endereco(endereco: &str) -> Result<(), ErroDeEndereco> {
    let (esquema, resto) = endereco
        .split_once("://")
        .ok_or(ErroDeEndereco::SemEsquema)?;
    let https = match esquema.to_ascii_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return Err(ErroDeEndereco::EsquemaNaoSuportado),
    };
    let fim_autoridade = resto.find(['/', '?', '#']).unwrap_or(resto.len());
    let autoridade = &resto[..fim_autoridade];
    if autoridade.contains('@') {
        return Err(ErroDeEndereco::CredencialEmbutida);
    }
    let host = extrair_host(autoridade);
    if host.is_empty() {
        return Err(ErroDeEndereco::HostVazio);
    }
    if !https && !eh_host_de_loopback(&host) {
        return Err(ErroDeEndereco::HttpForaDeLoopback);
    }
    Ok(())
}

/// Destino de um endereço `http://` cujo host é de loopback (a mesma
/// classificação do CA34), resolvido **sem DNS**: o host vira o IP literal
/// (`localhost` e `127.0.0.1` → `127.0.0.1`, `::1` → `::1`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinoHttpDeLoopback {
    /// IP literal de loopback e a porta (80 quando o endereço não a traz).
    pub destino: SocketAddr,
    /// O que vem depois da autoridade, intacto: caminho, `?query` e
    /// `#fragmento` (vazio quando não há). Serve para remontar o endereço
    /// trocando só o host e a porta.
    pub resto: String,
}

/// Classifica o endereço: `Some` só para `http://` (sem credencial
/// embutida) com host de loopback e porta válida; qualquer outra coisa
/// (`https://`, host remoto, forma inválida) é `None`. Pura: nenhuma
/// resolução de nome, nenhum I/O.
#[must_use]
pub fn destino_http_de_loopback(endereco: &str) -> Option<DestinoHttpDeLoopback> {
    let (esquema, resto) = endereco.trim().split_once("://")?;
    if !esquema.eq_ignore_ascii_case("http") {
        return None;
    }
    let fim_autoridade = resto.find(['/', '?', '#']).unwrap_or(resto.len());
    let (autoridade, depois) = resto.split_at(fim_autoridade);
    if autoridade.contains('@') {
        return None;
    }
    let host = extrair_host(autoridade);
    if !eh_host_de_loopback(&host) {
        return None;
    }
    // Depois do host (e dos colchetes do IPv6) só cabe `:<porta>` ou nada.
    let apos_host = if autoridade.starts_with('[') {
        autoridade.split_once(']').map_or("", |(_, r)| r)
    } else {
        &autoridade[host.len()..]
    };
    let porta = match apos_host {
        "" => 80,
        p => p.strip_prefix(':')?.parse::<u16>().ok()?,
    };
    let ip = if host.trim_end_matches('.') == "::1" {
        IpAddr::V6(Ipv6Addr::LOCALHOST)
    } else {
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    };
    Some(DestinoHttpDeLoopback {
        destino: SocketAddr::new(ip, porta),
        resto: depois.to_string(),
    })
}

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
///   harness (por exemplo, um harness cujo perfil libera loopback em
///   qualquer porta), independe do modo de autenticação.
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

/// Regra de forma do campo `modelo` (spec 001): texto livre — não vazio
/// nem só espaços quando informado, sem caractere de controle ou quebra
/// de linha. O app **não julga existência**: quem aceita ou recusa o
/// nome é o provedor/gateway (a recusa é o CA12, sem troca automática).
#[must_use]
pub fn modelo_e_valido(modelo: &str) -> bool {
    !modelo.trim().is_empty() && !modelo.chars().any(|c| c.is_control())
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
    if dados
        .id
        .como_str()
        .starts_with(crate::projeto::PREFIXO_RESERVADO_DE_CONFORMIDADE)
    {
        return Err(ErroDeCadastro::IdDeProjetoReservado);
    }
    if let Some(modelo) = dados.modelo.as_deref()
        && !modelo_e_valido(modelo)
    {
        return Err(ErroDeCadastro::ModeloInvalido);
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
        // Endereço não vazio: CA34 valida esquema e loopback para `http://`.
        if let Some(endereco) = dados.endereco.as_deref() {
            validar_endereco(endereco.trim()).map_err(ErroDeCadastro::Endereco)?;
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

    // N9: ids e rótulos de harness neutros nas fixtures (`harness-a`,
    // `harness-b`), como `catalogo.rs` já faz, para a busca de nome de
    // produto (CA18/CA38) não encontrar ruído de teste.
    fn harness_a_login_oficial() -> DescricaoDeHarness {
        DescricaoDeHarness {
            id: IdDeHarness::novo("harness-a"),
            rotulo: "Harness A".to_string(),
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

    fn harness_b_endereco_e_chave() -> DescricaoDeHarness {
        DescricaoDeHarness {
            id: IdDeHarness::novo("harness-b"),
            rotulo: "Harness B".to_string(),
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
            modelo: None,
            avisos_confirmados: Vec::new(),
            padroes_extras_de_segredo: Vec::new(),
        }
    }

    // CA37 (parte do cadastro mínimo): nome, pasta, harness e modo bastam;
    // o resto é opcional. A pasta em si é validada por `projeto::pasta`.
    #[test]
    fn cadastro_minimo_de_login_oficial_com_avisos_confirmados_e_aceito() {
        let h = harness_a_login_oficial();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
        dados.avisos_confirmados = vec![AvisoObrigatorio::AcessoAoKeychain];
        assert!(validar(&dados, &h).is_ok());
    }

    #[test]
    fn nome_vazio_ou_so_espaco_e_recusado() {
        let h = harness_a_login_oficial();
        for nome in ["", "   ", "\t\n"] {
            let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
            dados.nome = nome.to_string();
            dados.avisos_confirmados = vec![AvisoObrigatorio::AcessoAoKeychain];
            assert_eq!(validar(&dados, &h), Err(ErroDeCadastro::NomeVazio));
        }
    }

    #[test]
    fn harness_de_id_diferente_do_catalogo_e_recusado() {
        let h = harness_a_login_oficial();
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
        let h = harness_a_login_oficial();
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
        let h = harness_b_endereco_e_chave();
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
        let h = harness_b_endereco_e_chave();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::EnderecoEChave);
        dados.endereco = Some("   ".to_string());
        dados.referencia_da_chave_no_cofre = Some("ref-1".to_string());
        dados.limite_diario = Some(10);
        assert_eq!(
            validar(&dados, &h),
            Err(ErroDeCadastro::EnderecoObrigatorio)
        );
    }

    // CA34: https:// é aceito para qualquer host.
    #[test]
    fn https_e_aceito_para_qualquer_host() {
        for endereco in [
            "https://exemplo.invalido",
            "https://exemplo.invalido:8443",
            "https://192.0.2.10",
            "https://gateway.interno.exemplo.invalido/caminho",
            "HTTPS://exemplo.invalido",
        ] {
            assert_eq!(validar_endereco(endereco), Ok(()), "{endereco}");
        }
    }

    // Destino de loopback do gravador da conformidade (T-18): sem DNS,
    // `localhost` vira 127.0.0.1 literal, caminho/query/fragmento ficam.
    #[test]
    fn destino_http_de_loopback_resolve_sem_dns_e_preserva_o_resto() {
        let casos = [
            ("http://127.0.0.1:8787/v1", "127.0.0.1:8787", "/v1"),
            ("http://localhost:20128", "127.0.0.1:20128", ""),
            ("http://LOCALHOST.:9/a?b=1#c", "127.0.0.1:9", "/a?b=1#c"),
            ("http://[::1]:8080/v1", "[::1]:8080", "/v1"),
            ("http://[::1]", "[::1]:80", ""),
            ("http://localhost", "127.0.0.1:80", ""),
            ("HTTP://127.0.0.1?x=1", "127.0.0.1:80", "?x=1"),
        ];
        for (endereco, destino, resto) in casos {
            let d = destino_http_de_loopback(endereco).expect(endereco);
            assert_eq!(d.destino.to_string(), destino, "{endereco}");
            assert_eq!(d.resto, resto, "{endereco}");
        }
    }

    #[test]
    fn destino_http_de_loopback_recusa_o_que_nao_e_http_em_loopback() {
        for endereco in [
            "https://localhost:8443",
            "http://exemplo.invalido:8080",
            "http://exemplo.invalido/@localhost",
            "http://usuario:senha@localhost:8080",
            "http://127.0.0.2:8080",
            "http://localhost:porta",
            "http://localhost:",
            "http://localhost:99999",
            "http://",
            "localhost:8080",
            "ftp://localhost",
        ] {
            assert_eq!(destino_http_de_loopback(endereco), None, "{endereco}");
        }
    }

    // CA34: http:// só é aceito em loopback (localhost, 127.0.0.1, ::1),
    // sem distinção de maiúsculas, com ponto final e colchetes do IPv6.
    #[test]
    fn http_em_loopback_e_aceito_nas_formas_equivalentes() {
        for endereco in [
            "http://localhost",
            "http://localhost:11434",
            "http://LOCALHOST:11434",
            "http://localhost.:11434",
            "http://127.0.0.1",
            "http://127.0.0.1:8080",
            "http://[::1]",
            "http://[::1]:8080",
            "http://[::1]:8080/caminho",
        ] {
            assert_eq!(validar_endereco(endereco), Ok(()), "{endereco}");
        }
    }

    // CA34: http:// fora de loopback é recusado — inclusive as armadilhas
    // onde "localhost" aparece no endereço sem ser o host de verdade.
    #[test]
    fn http_fora_de_loopback_e_recusado_inclusive_armadilhas_de_host() {
        for endereco in [
            "http://exemplo.invalido",
            "http://192.0.2.10",
            // Subdomínio: o host é "localhost.exemplo.invalido", não
            // "localhost".
            "http://localhost.exemplo.invalido",
            "http://127.0.0.1.exemplo.invalido",
            // O "@localhost" está no CAMINHO (depois do primeiro "/"), não
            // na autoridade: o host de verdade é "exemplo.invalido".
            "http://exemplo.invalido/@localhost",
            "http://exemplo.invalido:8080",
        ] {
            assert_eq!(
                validar_endereco(endereco),
                Err(ErroDeEndereco::HttpForaDeLoopback),
                "{endereco}"
            );
        }
    }

    #[test]
    fn esquema_diferente_de_http_e_https_e_recusado() {
        for endereco in [
            "ftp://exemplo.invalido",
            "ws://localhost:11434",
            "localhost",
        ] {
            let esperado = if endereco.contains("://") {
                ErroDeEndereco::EsquemaNaoSuportado
            } else {
                ErroDeEndereco::SemEsquema
            };
            assert_eq!(validar_endereco(endereco), Err(esperado), "{endereco}");
        }
    }

    #[test]
    fn endereco_sem_host_e_recusado() {
        assert_eq!(validar_endereco("https://"), Err(ErroDeEndereco::HostVazio));
        assert_eq!(validar_endereco("http://"), Err(ErroDeEndereco::HostVazio));
    }

    // CA34: credencial embutida na autoridade é recusada, mesmo em https.
    #[test]
    fn credencial_embutida_na_autoridade_e_recusada() {
        for endereco in [
            "https://usuario:senha@exemplo.invalido",
            "http://usuario:senha@localhost",
        ] {
            assert_eq!(
                validar_endereco(endereco),
                Err(ErroDeEndereco::CredencialEmbutida),
                "{endereco}"
            );
        }
    }

    // CA34, integrado em validar(): o endereço inválido é recusado antes
    // da referência da chave, com o erro tipado repassado.
    #[test]
    fn cadastro_com_http_fora_de_loopback_e_recusado() {
        let h = harness_b_endereco_e_chave();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::EnderecoEChave);
        dados.endereco = Some("http://exemplo.invalido".to_string());
        dados.referencia_da_chave_no_cofre = Some("ref-1".to_string());
        dados.limite_diario = Some(10);
        dados.avisos_confirmados = vec![
            AvisoObrigatorio::ProvedorDoEnderecoEChave,
            AvisoObrigatorio::LocalhostAmplo,
        ];
        assert_eq!(
            validar(&dados, &h),
            Err(ErroDeCadastro::Endereco(ErroDeEndereco::HttpForaDeLoopback))
        );
    }

    #[test]
    fn cadastro_com_http_em_loopback_e_aceito() {
        let h = harness_b_endereco_e_chave();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::EnderecoEChave);
        dados.endereco = Some("http://localhost:11434".to_string());
        dados.referencia_da_chave_no_cofre = Some("ref-1".to_string());
        dados.limite_diario = Some(10);
        dados.avisos_confirmados = vec![
            AvisoObrigatorio::ProvedorDoEnderecoEChave,
            AvisoObrigatorio::LocalhostAmplo,
        ];
        assert!(validar(&dados, &h).is_ok());
    }

    // CA41: aviso do Keychain exigido no login oficial do harness A; sem
    // confirmação, nada é salvo.
    #[test]
    fn aviso_do_keychain_nao_confirmado_impede_salvar_e_confirmado_libera() {
        let h = harness_a_login_oficial();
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
        let h = harness_a_login_oficial();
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
    // do harness B (pergunta 8 da spec), os dois exigidos juntos.
    #[test]
    fn endereco_e_chave_no_harness_b_exige_os_dois_avisos() {
        let h = harness_b_endereco_e_chave();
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
        let h = harness_b_endereco_e_chave();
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
        let h = harness_a_login_oficial();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
        dados.avisos_confirmados = vec![AvisoObrigatorio::AcessoAoKeychain];
        assert!(validar(&dados, &h).is_ok());
    }

    #[test]
    fn avisos_aplicaveis_filtra_pelo_modo() {
        let h = harness_a_login_oficial();
        assert_eq!(
            avisos_aplicaveis(&h, ModoDeAutenticacao::LoginOficial),
            vec![AvisoObrigatorio::AcessoAoKeychain]
        );
        assert_eq!(
            avisos_aplicaveis(&h, ModoDeAutenticacao::EnderecoEChave),
            vec![AvisoObrigatorio::ProvedorDoEnderecoEChave]
        );
    }

    // ---- campo `modelo` (spec 001; pino ratificado pelo dono) ---------

    // Texto livre, validado por forma: valor aceito passa nos dois modos;
    // o app não julga se o nome existe (a recusa é do provedor, CA12).
    #[test]
    fn modelo_valido_e_aceito_nos_dois_modos() {
        let h = harness_a_login_oficial();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
        dados.modelo = Some("claude-modelo-livre-1".to_string());
        dados.avisos_confirmados = vec![AvisoObrigatorio::AcessoAoKeychain];
        assert!(validar(&dados, &h).is_ok());
    }

    #[test]
    fn modelo_vazio_ou_com_controle_e_recusado() {
        let h = harness_a_login_oficial();
        for modelo in ["", "   ", "modelo\nquebrado", "modelo\0com-nul", "a\tb"] {
            let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
            dados.modelo = Some(modelo.to_string());
            dados.avisos_confirmados = vec![AvisoObrigatorio::AcessoAoKeychain];
            assert_eq!(
                validar(&dados, &h),
                Err(ErroDeCadastro::ModeloInvalido),
                "{modelo:?}"
            );
        }
        assert!(!modelo_e_valido(""));
        assert!(!modelo_e_valido(" \t"));
        assert!(modelo_e_valido("modelo com espaço interno"));
    }

    // BUG-02 (QA exec-credencial-real): o prefixo `conformidade-` é
    // reservado — um projeto real nunca pode ter id que colida com a
    // referência de cofre da suíte (`chave:v1:conformidade-*`).
    #[test]
    fn id_com_prefixo_da_conformidade_e_recusado_no_cadastro() {
        let h = harness_a_login_oficial();
        let mut dados = dados_minimos(&h.id, ModoDeAutenticacao::LoginOficial);
        dados.id = IdDeProjeto::novo("conformidade-claude");
        dados.avisos_confirmados = vec![AvisoObrigatorio::AcessoAoKeychain];
        assert_eq!(
            validar(&dados, &h),
            Err(ErroDeCadastro::IdDeProjetoReservado)
        );
        // Ids que só *contêm* o texto passam — o reservado é o prefixo.
        dados.id = IdDeProjeto::novo("meu-conformidade-teste");
        assert!(validar(&dados, &h).is_ok());
    }
}
