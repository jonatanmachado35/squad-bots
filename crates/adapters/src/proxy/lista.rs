//! Lista de destinos do proxy: tipos puros, sem I/O (TSR 7.3).
//!
//! A lista vem do perfil do harness (medida por versão, CA55) e o dev não
//! a edita. O destino cadastrado do modo "endereço e chave, host remoto"
//! entra como regra [`TipoDeRegra::Exato`] automática — inclusive com IP
//! literal e porta diferente de 443 — e é **isento** do teste de endereço
//! proibido do resolvedor, porque pode ser um gateway na rede local.
//!
//! Toda a decisão é tomada por [`ListaDeDestinos::decidir`]: permitido se
//! casa uma regra e **nenhuma exclusão casa** (exclusões vencem; servem,
//! por exemplo, para tirar um host de MCP da conta — risco R10).
//!
//! # Porta da regra
//!
//! [`RegraDeDestino`] carrega `porta` na forma `{ host, tipo, porta }`
//! (item 5 da seção 7.2 do TSR). A invariante de segurança — regra de
//! domínio do perfil só libera a **443** — é imposta na construção:
//! [`RegraDeDestino::nova`] recusa outra porta, então nenhuma regra
//! não-443 consegue existir. O destino cadastrado não passa por essa
//! struct e continua com porta livre. [`decidir`] confere a porta de
//! novo, como segunda trava.

use std::fmt;

/// Como uma regra casa com o host pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TipoDeRegra {
    /// Só o próprio host (`api.exemplo.com`, não `a.api.exemplo.com`).
    Exato,
    /// O domínio e qualquer subdomínio dele.
    Sufixo,
}

/// Uma regra na forma `{ host, tipo, porta }` (TSR 7.2, item 5): host já
/// normalizado (minúsculas, sem ponto final) e porta sempre 443 — a
/// construção recusa qualquer outra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegraDeDestino {
    pub tipo: TipoDeRegra,
    /// Host da regra, já normalizado por [`normalizar_host`].
    pub host: String,
    /// Porta liberada pela regra. Hoje só 443 existe.
    pub porta: u16,
}

/// Falha ao montar uma regra ou cadastrar um destino. Os motivos são
/// fixos (CA1): nunca carregam o texto rejeitado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErroDeRegra {
    /// Host vazio ou malformado.
    HostInvalido,
    /// Regra de domínio em porta diferente de 443: a invariante de
    /// segurança não se quebra na construção.
    PortaNaoPermitida,
}

impl fmt::Display for ErroDeRegra {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::HostInvalido => write!(f, "host vazio ou malformado"),
            Self::PortaNaoPermitida => {
                write!(f, "regra de domínio só pode ser criada na porta 443")
            }
        }
    }
}

impl std::error::Error for ErroDeRegra {}

/// Regra de domínio do perfil só pode liberar a 443.
const PORTA_DA_REGRA_DE_DOMINIO: u16 = 443;

impl RegraDeDestino {
    /// Monta a regra validando host e porta. Devolve
    /// [`ErroDeRegra::PortaNaoPermitida`] se `porta` não for 443.
    pub fn nova(tipo: TipoDeRegra, host: &str, porta: u16) -> Result<Self, ErroDeRegra> {
        if porta != PORTA_DA_REGRA_DE_DOMINIO {
            return Err(ErroDeRegra::PortaNaoPermitida);
        }
        Ok(Self {
            tipo,
            host: normalizar_host(host).map_err(|_| ErroDeRegra::HostInvalido)?,
            porta,
        })
    }

    /// Casa com um host **já normalizado** (saída de [`normalizar_host`]),
    /// sem conferir porta — a porta entra em [`ListaDeDestinos::decidir`].
    #[must_use]
    pub fn casa(&self, host_normalizado: &str) -> bool {
        match self.tipo {
            TipoDeRegra::Exato => host_normalizado == self.host,
            TipoDeRegra::Sufixo => {
                host_normalizado == self.host
                    || host_normalizado
                        .strip_suffix(&self.host)
                        .is_some_and(|resto| resto.ends_with('.'))
            }
        }
    }
}

/// Destino cadastrado pelo dev no modo "endereço e chave, host remoto":
/// entra como regra `Exato` com a própria porta, inclusive IP literal e
/// porta diferente de 443.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinoCadastrado {
    /// Host já normalizado (aceita IP literal em texto).
    pub host: String,
    pub porta: u16,
}

/// De onde veio a liberação: decide se o endereço resolvido passa pelo
/// teste de endereço proibido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrigemDaPermissao {
    /// Regra de domínio do perfil: endereços resolvidos locais ou privados
    /// recusam o túnel (impede um domínio liberado de servir de ponte
    /// para serviços locais).
    RegraDeDominio,
    /// Destino cadastrado do modo remoto: isento do teste, porque pode
    /// ser um gateway na rede local.
    DestinoCadastrado,
}

/// Motivo da recusa, nomeado para o registro e para o diagnóstico (CA1).
/// Nenhuma variante carrega conteúdo do pedido.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoDaDecisao {
    /// O método não é `CONNECT` (qualquer outro recebe 403).
    MetodoNaoSuportado,
    /// Cabeçalho malformado: sem linha de pedido, sem `host:porta`, sem
    /// versão HTTP ou acima do limite de leitura.
    PedidoInvalido,
    /// Host vazio ou com caracteres fora de letras, dígitos, hífen e
    /// ponto, ou labels malformados. IPv6 literal cai aqui (`:` não é
    /// caractere válido).
    HostInvalido,
    /// Porta ausente, zero ou fora de `u16`.
    PortaInvalida,
    /// Regra de domínio pedida em porta diferente da declarada (hoje 443).
    PortaNaoPermitida,
    /// Nenhuma regra do perfil nem o destino cadastrado casam. Cobre a
    /// telemetria dos harnesses (CA25) e qualquer domínio fora da lista.
    ForaDaLista,
    /// Uma exclusão casou; exclusões vencem qualquer permissão.
    Excluido,
    /// O host liberado por regra de domínio resolveu para endereço
    /// loopback, não especificado, link-local ou privado.
    EnderecoProibido,
    /// O resolvedor não devolveu nenhum endereço para o host.
    SemResolucao,
    /// O teto de túneis simultâneos foi atingido (resposta 503).
    TetoDeTuneis,
}

/// Decisão final sobre um pedido: o que vai para o registro em memória.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisaoDoProxy {
    Permitido(OrigemDaPermissao),
    Recusado(MotivoDaDecisao),
}

impl DecisaoDoProxy {
    #[must_use]
    pub fn permitida(&self) -> bool {
        matches!(self, Self::Permitido(_))
    }
}

/// Host vazio ou malformado, devolvido por [`normalizar_host`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ErroDeHost;

impl fmt::Display for ErroDeHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "host vazio ou malformado")
    }
}

impl std::error::Error for ErroDeHost {}

const TAMANHO_MAXIMO_DO_HOST: usize = 253;
const TAMANHO_MAXIMO_DO_LABEL: usize = 63;

/// Normaliza um host para comparação: minúsculas e sem ponto final.
/// Recusa vazio, caracteres fora de `a-z 0-9 - .`, label vazio ou acima
/// dos limites. IPv6 literal é recusado porque `:` não é válido.
pub fn normalizar_host(host: &str) -> Result<String, ErroDeHost> {
    let sem_ponto_final = host.trim_end_matches('.');
    if sem_ponto_final.is_empty() || sem_ponto_final.len() > TAMANHO_MAXIMO_DO_HOST {
        return Err(ErroDeHost);
    }
    if !sem_ponto_final
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
    {
        return Err(ErroDeHost);
    }
    let normalizado = sem_ponto_final.to_ascii_lowercase();
    for label in normalizado.split('.') {
        if label.is_empty() || label.len() > TAMANHO_MAXIMO_DO_LABEL {
            return Err(ErroDeHost);
        }
    }
    Ok(normalizado)
}

/// Conjunto fechado de destinos: regras do perfil, exclusões e o destino
/// cadastrado do modo remoto. Montado uma vez por sessão.
#[derive(Debug, Clone, Default)]
pub struct ListaDeDestinos {
    regras: Vec<RegraDeDestino>,
    exclusoes: Vec<RegraDeDestino>,
    destino_remoto: Option<DestinoCadastrado>,
}

impl ListaDeDestinos {
    #[must_use]
    pub fn nova() -> Self {
        Self::default()
    }

    /// Acrescenta uma regra do perfil (`{ host, tipo, porta }`); host é
    /// normalizado e a porta tem de ser 443.
    pub fn com_regra(
        mut self,
        tipo: TipoDeRegra,
        host: &str,
        porta: u16,
    ) -> Result<Self, ErroDeRegra> {
        self.regras.push(RegraDeDestino::nova(tipo, host, porta)?);
        Ok(self)
    }

    /// Acrescenta uma exclusão na mesma forma `{ host, tipo, porta }`:
    /// casa host **e** porta e sempre vence uma permissão.
    pub fn com_exclusao(
        mut self,
        tipo: TipoDeRegra,
        host: &str,
        porta: u16,
    ) -> Result<Self, ErroDeRegra> {
        self.exclusoes
            .push(RegraDeDestino::nova(tipo, host, porta)?);
        Ok(self)
    }

    /// Cadastra o destino do modo remoto (host e porta livres).
    pub fn com_destino_remoto(mut self, host: &str, porta: u16) -> Result<Self, ErroDeRegra> {
        self.destino_remoto = Some(DestinoCadastrado {
            host: normalizar_host(host).map_err(|_| ErroDeRegra::HostInvalido)?,
            porta,
        });
        Ok(self)
    }

    /// Destino cadastrado do modo remoto, se houver.
    #[must_use]
    pub fn destino_remoto(&self) -> Option<&DestinoCadastrado> {
        self.destino_remoto.as_ref()
    }

    /// Decide sobre um pedido `CONNECT host:porta`. Não resolve nome:
    /// isso é da [`Resolvedor`](super::resolucao::Resolvedor), chamada
    /// pelo servidor quando a decisão aqui é `Permitido`.
    #[must_use]
    pub fn decidir(&self, host: &str, porta: u16) -> DecisaoDoProxy {
        let host = match normalizar_host(host) {
            Ok(h) => h,
            Err(_) => return DecisaoDoProxy::Recusado(MotivoDaDecisao::HostInvalido),
        };
        if self
            .exclusoes
            .iter()
            .any(|regra| regra.casa(&host) && regra.porta == porta)
        {
            return DecisaoDoProxy::Recusado(MotivoDaDecisao::Excluido);
        }
        if let Some(destino) = &self.destino_remoto
            && destino.host == host
            && destino.porta == porta
        {
            return DecisaoDoProxy::Permitido(OrigemDaPermissao::DestinoCadastrado);
        }
        if self
            .regras
            .iter()
            .any(|regra| regra.casa(&host) && regra.porta == porta)
        {
            return DecisaoDoProxy::Permitido(OrigemDaPermissao::RegraDeDominio);
        }
        if self.regras.iter().any(|regra| regra.casa(&host)) {
            return DecisaoDoProxy::Recusado(MotivoDaDecisao::PortaNaoPermitida);
        }
        DecisaoDoProxy::Recusado(MotivoDaDecisao::ForaDaLista)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn normaliza_maiusculas_e_ponto_final() {
        assert_eq!(
            normalizar_host("API.Exemplo.COM.").ok().as_deref(),
            Some("api.exemplo.com")
        );
    }

    #[test]
    fn recusa_host_invalido() {
        for host in [
            "",
            ".",
            "..",
            "evil exemplo.com",
            "exemplo..com",
            "a_b.com",
            "[::1]",
            "::1",
            "host:443",
        ] {
            assert!(
                normalizar_host(host).is_err(),
                "host aceito indevidamente: {host}"
            );
        }
    }

    #[test]
    fn recusa_label_ou_host_longo_demais() {
        let label_longo = format!("{}.com", "a".repeat(64));
        assert!(normalizar_host(&label_longo).is_err());
        let host_longo = format!("{}.com", "ab.".repeat(90));
        assert!(normalizar_host(&host_longo).is_err());
    }

    #[test]
    fn regra_de_dominio_nao_existe_fora_da_443() {
        assert_eq!(
            RegraDeDestino::nova(TipoDeRegra::Exato, "x.com", 8443),
            Err(ErroDeRegra::PortaNaoPermitida)
        );
        assert!(
            ListaDeDestinos::nova()
                .com_regra(TipoDeRegra::Sufixo, "x.com", 80)
                .is_err()
        );
    }

    fn lista() -> ListaDeDestinos {
        ListaDeDestinos::nova()
            .com_regra(TipoDeRegra::Exato, "api.exemplo.com", 443)
            .and_then(|l| l.com_regra(TipoDeRegra::Sufixo, "anthropic.com", 443))
            .and_then(|l| l.com_exclusao(TipoDeRegra::Exato, "mcp-proxy.anthropic.com", 443))
            .unwrap()
    }

    #[test]
    fn exato_so_o_proprio_host() {
        let l = lista();
        assert_eq!(
            l.decidir("api.exemplo.com", 443),
            DecisaoDoProxy::Permitido(OrigemDaPermissao::RegraDeDominio)
        );
        assert_eq!(
            l.decidir("a.api.exemplo.com", 443),
            DecisaoDoProxy::Recusado(MotivoDaDecisao::ForaDaLista)
        );
    }

    #[test]
    fn sufixo_libera_subdominio_mas_nao_prefixo_colado() {
        let l = lista();
        assert!(l.decidir("x.anthropic.com", 443).permitida());
        assert!(l.decidir("anthropic.com", 443).permitida());
        // "evilanthropic.com" não é subdomínio: não pode casar.
        assert_eq!(
            l.decidir("evilanthropic.com", 443),
            DecisaoDoProxy::Recusado(MotivoDaDecisao::ForaDaLista)
        );
        assert_eq!(
            l.decidir("anthropic.com.evil.com", 443),
            DecisaoDoProxy::Recusado(MotivoDaDecisao::ForaDaLista)
        );
    }

    #[test]
    fn exclusao_vence_permissao() {
        let l = lista();
        assert_eq!(
            l.decidir("mcp-proxy.anthropic.com", 443),
            DecisaoDoProxy::Recusado(MotivoDaDecisao::Excluido)
        );
    }

    #[test]
    fn dominio_fora_da_443_e_recusado() {
        let l = lista();
        assert_eq!(
            l.decidir("api.exemplo.com", 80),
            DecisaoDoProxy::Recusado(MotivoDaDecisao::PortaNaoPermitida)
        );
    }

    #[test]
    fn destino_cadastrado_aceita_ip_literal_e_porta_livre() {
        let l = ListaDeDestinos::nova()
            .com_destino_remoto("127.0.0.1", 8443)
            .and_then(|l| l.com_regra(TipoDeRegra::Sufixo, "exemplo.com", 443))
            .unwrap();
        assert_eq!(
            l.decidir("127.0.0.1", 8443),
            DecisaoDoProxy::Permitido(OrigemDaPermissao::DestinoCadastrado)
        );
        // Outra porta no mesmo host não casa com o destino cadastrado, e
        // a regra de domínio não se aplica a IP nem a outra porta.
        assert_eq!(
            l.decidir("127.0.0.1", 443),
            DecisaoDoProxy::Recusado(MotivoDaDecisao::ForaDaLista)
        );
    }
}
