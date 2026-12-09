//! Sessão sob demanda: a conversa do dev com um agent de um projeto.
//!
//! Este módulo tem a porta [`SessaoDeAgent`] e os tipos de domínio da sessão
//! (TSR `tsr-20261209-sob-demanda`, seção 6.4). A porta fala só em conceitos do
//! app. Quem traduz um protocolo de agent para estes tipos é um adaptador:
//! nenhum tipo de protocolo, nome de harness ou identificador de modo de
//! harness existe aqui. O identificador de modo que o harness usa é texto
//! opaco, só repassado.
//!
//! O estado da sessão tem um único dono, o [`controlador::Controlador`].

pub mod controlador;
pub mod publicacao;

use std::fmt;
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use crate::catalogo::IdDeHarness;
use crate::projeto::{IdDeProjeto, ModoDeAutenticacao};

/// Categoria de modo, fechada. Não existe categoria para modo que pula
/// permissão ou escreve sem pedir: sem categoria, não há como selecionar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CategoriaDeModo {
    Plano,
    Manual,
    SomenteLeitura,
}

impl fmt::Display for CategoriaDeModo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Plano => "Plano",
            Self::Manual => "Manual",
            Self::SomenteLeitura => "Somente leitura",
        })
    }
}

/// Estado da sessão (spec 3.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoDaSessao {
    /// Conferências e confirmação do modo inicial.
    Abrindo,
    /// Modo confirmado, aguardando mensagem do dev.
    Pronta,
    TurnoEmAndamento,
    /// Pedido de permissão ou aprovação de plano pendente.
    AguardandoDev,
    Encerrada(MotivoDeEncerramento),
}

/// Motivo do encerramento, lista fechada (spec 3.6, v1.2).
///
/// Cancelar um turno (pelo dev, pelo teto de recusas ou por inatividade) não
/// encerra a sessão e por isso não aparece aqui.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoDeEncerramento {
    PeloDev,
    JanelaFechada,
    AppEncerrado,
    FalhaAoAbrir,
    ModoNaoConfirmado,
    TrocaDeModoPeloHarness,
    FalhaDoHarness,
    /// O proxy ou a barreira de rede caiu. Separado de `FalhaDoHarness` para o
    /// dev saber que a sessão caiu por causa do isolamento, não do harness.
    FalhaDoIsolamentoDeRede,
}

impl fmt::Display for MotivoDeEncerramento {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::PeloDev => "encerrada pelo dev",
            Self::JanelaFechada => "janela da sessão fechada",
            Self::AppEncerrado => "app encerrado",
            Self::FalhaAoAbrir => "falha ao abrir a sessão",
            Self::ModoNaoConfirmado => "o modo da sessão não foi confirmado",
            Self::TrocaDeModoPeloHarness => "o harness trocou de modo sem pedido do app",
            Self::FalhaDoHarness => "falha do harness",
            Self::FalhaDoIsolamentoDeRede => "falha do isolamento de rede (proxy fora do ar)",
        })
    }
}

/// As nove conferências de abertura (spec 3.1), na ordem da spec.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Conferencia {
    Sistema,
    HarnessEVersao,
    Autenticacao,
    AmbienteSemCredencialHerdada,
    Pasta,
    Preparacao,
    Proxy,
    CredencialNoRepositorio,
    SessaoUnica,
}

impl Conferencia {
    /// Todas, na ordem da spec 3.1.
    pub const TODAS: [Conferencia; 9] = [
        Conferencia::Sistema,
        Conferencia::HarnessEVersao,
        Conferencia::Autenticacao,
        Conferencia::AmbienteSemCredencialHerdada,
        Conferencia::Pasta,
        Conferencia::Preparacao,
        Conferencia::Proxy,
        Conferencia::CredencialNoRepositorio,
        Conferencia::SessaoUnica,
    ];

    /// Nome legível para a interface.
    pub fn nome(&self) -> &'static str {
        match self {
            Self::Sistema => "sistema suportado",
            Self::HarnessEVersao => "harness instalado e versão medida",
            Self::Autenticacao => "modo de autenticação utilizável",
            Self::AmbienteSemCredencialHerdada => "ambiente sem credencial herdada",
            Self::Pasta => "pasta válida",
            Self::Preparacao => "arquivos de preparação íntegros",
            Self::Proxy => "proxy de pé",
            Self::CredencialNoRepositorio => "configuração local do repositório conferida",
            Self::SessaoUnica => "nenhuma outra sessão aberta",
        }
    }
}

/// Resultado de uma conferência. Toda falha traz o motivo (CA1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoDeConferencia {
    pub conferencia: Conferencia,
    pub ok: bool,
    pub motivo: Option<String>,
}

impl ResultadoDeConferencia {
    pub fn aprovada(conferencia: Conferencia) -> Self {
        Self {
            conferencia,
            ok: true,
            motivo: None,
        }
    }

    pub fn reprovada(conferencia: Conferencia, motivo: impl Into<String>) -> Self {
        Self {
            conferencia,
            ok: false,
            motivo: Some(motivo.into()),
        }
    }
}

/// Identificador de um pedido (permissão ou aprovação de plano).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IdDePedido(String);

impl IdDePedido {
    pub fn novo(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn como_str(&self) -> &str {
        &self.0
    }
}

/// Identificador de um aviso de ferramenta.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IdDeFerramenta(String);

impl IdDeFerramenta {
    pub fn novo(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn como_str(&self) -> &str {
        &self.0
    }
}

/// Andamento de uma ferramenta que o harness está usando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EstadoDeFerramenta {
    Pendente,
    EmAndamento,
    Concluida,
    Falhou,
}

/// Como um turno terminou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FimDeTurno {
    Concluido,
    CanceladoPeloDev,
    /// O controlador cancelou o turno ao chegar ao teto de recusas (CA46).
    TetoDeRecusas,
    /// O controlador cancelou o turno por falta de atividade do harness.
    Inatividade,
    Recusado,
}

/// De onde veio uma falha de infraestrutura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrigemDaFalha {
    /// O processo do harness morreu ou o protocolo quebrou.
    Harness,
    /// O proxy ou a barreira de rede caiu (CA55).
    IsolamentoDeRede,
}

/// O que o adaptador conta ao controlador, já em conceitos do domínio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventoDaSessao {
    TextoDoAgent {
        trecho: String,
    },
    AvisoDeFerramenta {
        id: IdDeFerramenta,
        titulo: String,
        tipo: Option<String>,
        estado: EstadoDeFerramenta,
    },
    /// Pedido de permissão. `descricao` pode vir vazia (o harness não
    /// descreveu); o controlador completa. `pode_permitir` é falso quando o
    /// harness não ofereceu uma opção de permitir só uma vez.
    PedidoDePermissao {
        id: IdDePedido,
        descricao: String,
        publicacao_reconhecida: bool,
        pode_permitir: bool,
    },
    /// Pedido de saída do modo Plano, distinto de pedido de ferramenta comum.
    /// `disponivel` é falso quando o adaptador não tem medida a opção que leva
    /// direto ao Manual (T-9).
    AprovacaoDePlano {
        id: IdDePedido,
        plano: String,
        disponivel: bool,
    },
    /// O harness informou o modo em que está. `categoria` é a categoria da
    /// lista de permitidos, ou `None` se o modo não está na lista.
    ///
    /// O adaptador emite este evento (a) ao confirmar um `fixar_modo`, (b) ao
    /// responder a uma aprovação de plano e (c) sempre que o harness anuncia
    /// o próprio modo, inclusive o modo inicial dele e trocas que o app não
    /// pediu.
    ModoInformado {
        identificador_opaco: String,
        categoria: Option<CategoriaDeModo>,
    },
    TurnoTerminado {
        motivo: FimDeTurno,
    },
    /// Algo chegou à quarentena de push. É sinal, não barreira.
    TentativaDePublicacao,
    FalhaDeInfraestrutura {
        origem: OrigemDaFalha,
        detalhe: String,
    },
}

/// Decisão do dev sobre um pedido de permissão. Só duas: não existe
/// "permitir sempre" (CA45).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DecisaoDoPedido {
    PermitirUmaVez,
    Recusar,
}

/// Erro de uma chamada à porta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroDeSessao {
    /// O harness recusou o pedido (por exemplo, não aceitou o modo).
    Recusado(String),
    /// O harness ou o canal falhou: processo morto, protocolo quebrado, prazo
    /// estourado.
    FalhaDoHarness(String),
    /// A operação não cabe no estado atual do adaptador.
    EstadoInvalido(String),
}

impl fmt::Display for ErroDeSessao {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Recusado(m) => write!(f, "o harness recusou: {m}"),
            Self::FalhaDoHarness(m) => write!(f, "falha do harness: {m}"),
            Self::EstadoInvalido(m) => write!(f, "operação fora de estado: {m}"),
        }
    }
}

impl std::error::Error for ErroDeSessao {}

/// Processo que sobrou depois do encerramento.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessoRestante {
    pub pid: u32,
    pub nome: String,
}

/// O que o encerramento deixou para trás. Vazio no caso bom; lista não vazia
/// é aviso ao dev e falha de teste (CA50).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelatorioDeEncerramento {
    pub processos_restantes: Vec<ProcessoRestante>,
}

impl RelatorioDeEncerramento {
    pub fn esta_limpo(&self) -> bool {
        self.processos_restantes.is_empty()
    }
}

/// Tudo o que a sessão precisa saber para abrir.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PedidoDeAbertura {
    pub projeto: IdDeProjeto,
    pub harness: IdDeHarness,
    pub modo_de_autenticacao: ModoDeAutenticacao,
    /// Pasta de trabalho já canônica (a canonização é do adaptador).
    pub pasta_de_trabalho: PathBuf,
    /// Categorias permitidas para este harness e esta versão (lista fechada,
    /// vinda do perfil). O controlador só aceita modo desta lista.
    pub modos_permitidos: Vec<CategoriaDeModo>,
}

/// Porta da sessão sob demanda. Um adaptador por protocolo.
///
/// A porta é síncrona. O adaptador conta o que acontece escrevendo
/// [`EventoDaSessao`] no `Sender` recebido em [`SessaoDeAgent::abrir`];
/// o controlador é o único leitor desses eventos e o único dono do estado.
pub trait SessaoDeAgent: Send {
    /// Executa as conferências de abertura que o adaptador conhece (todas
    /// menos [`Conferencia::SessaoUnica`], que é do controlador). Sem efeito
    /// colateral: não abre processo.
    fn conferir(&self, pedido: &PedidoDeAbertura) -> Vec<ResultadoDeConferencia>;

    /// Abre o processo do harness e a sessão, e guarda `saida` para os eventos.
    fn abrir(
        &mut self,
        pedido: &PedidoDeAbertura,
        saida: Sender<EventoDaSessao>,
    ) -> Result<(), ErroDeSessao>;

    /// Pede ao harness para ir à categoria. `Ok` significa que o pedido foi
    /// aceito, não que o modo está ativo: a confirmação chega como
    /// [`EventoDaSessao::ModoInformado`] e o controlador espera por ela.
    fn fixar_modo(&mut self, categoria: CategoriaDeModo) -> Result<(), ErroDeSessao>;

    /// Envia o texto do dev ao harness. O texto é dado: nunca é executado.
    fn enviar_turno(&mut self, texto: &str) -> Result<(), ErroDeSessao>;

    /// Cancela o turno em andamento. O adaptador responde `cancelado` aos
    /// pedidos pendentes e termina o turno com
    /// [`EventoDaSessao::TurnoTerminado`].
    fn cancelar_turno(&mut self) -> Result<(), ErroDeSessao>;

    fn responder_pedido(
        &mut self,
        id: &IdDePedido,
        decisao: DecisaoDoPedido,
    ) -> Result<(), ErroDeSessao>;

    /// Responde à aprovação de plano. Aprovar escolhe a opção que leva direto
    /// ao Manual (T-9); o adaptador anuncia o Manual com `ModoInformado`.
    fn responder_plano(&mut self, id: &IdDePedido, aprovar: bool) -> Result<(), ErroDeSessao>;

    /// Encerra o harness e tudo o que ele iniciou, e relata o que sobrou.
    fn encerrar(&mut self) -> RelatorioDeEncerramento;
}
