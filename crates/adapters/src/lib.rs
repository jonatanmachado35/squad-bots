//! Implementações concretas das portas definidas em `squad_core`.
//!
//! Este crate depende de `squad_core` e nunca o contrário (inversão de
//! dependência). Cada adaptador entra na tarefa que o utiliza.
//!
//! - [`isolamento`]: Seatbelt do macOS (SD-03): gerador do perfil SBPL,
//!   execução com validação de carga e modo de medição.
//! - [`catalogo`]: implementação da porta `CatalogoDeHarness` (SD-02) com
//!   os três harnesses admitidos nesta fatia, como dado (CA38, CA39).
//! - [`projeto`]: cadastro do projeto sob demanda (SD-02): canonização da
//!   pasta, posição em relação a um repositório `git`, varredura de
//!   hardlink de segredo, layout de diretórios por projeto e por harness,
//!   e `projeto.toml`.
//! - [`proxy`]: proxy CONNECT com lista de destinos, registro em memória
//!   e resolvedor injetável (SD-04).
//! - [`processo`]: processo do harness (SD-05): ambiente em lista fechada,
//!   grupo de processos, rastreio de descendentes, encerramento e
//!   conferência 4.
//! - [`git_local`]: leituras `git` locais do app (SD-05): quarentena de
//!   push (CA57).
//! - [`armazenamento`]: banco de estado SQLite em `<dados>/estado.db`
//!   (SD-09): tabela `consumo_turnos`, contagem de turnos por projeto e
//!   dia local persistida entre reinícios (CA64, CA35).
//! - [`relogio`]: relógio do sistema (SD-09): dia local e monotônico para
//!   a porta `Relogio` do domínio.
//! - [`harness`]: o ponto de variação entre os agents de código (SD-06):
//!   `PerfilDeHarness`, o que muda de um para outro como dado.
//! - [`acp`]: cliente ACP genérico (SD-06): JSON-RPC 2.0 sobre stdio do
//!   processo do harness, uma mensagem por linha, threads dedicadas.
//! - [`cofre`]: cofre do sistema pelo `keyring` (SD-08): a chave do modo
//!   endereço e chave por referência opaca, lida no instante da abertura
//!   (CA60, CA33).
//! - [`credencial`]: entrega da credencial pelo mecanismo do perfil
//!   (SD-08): variáveis de ambiente ou canal do protocolo, com falha
//!   antes de subir o processo (TSR 7.2 item 3, CA60).
//! - [`modelo`]: o pino de modelo do projeto, entregue pelo mecanismo
//!   medido do perfil (hoje `ANTHROPIC_MODEL` no Claude Code endereço e
//!   chave); nos modos sem mecanismo o campo é silenciado com aviso.
//! - [`sessao_macos`]: a montagem da sessão sob demanda no macOS
//!   (SD-10, T-15): compõe as conferências reais da spec 3.1 e o
//!   [`acp::cliente::ClienteAcp`] sobre o processo isolado — usada pela
//!   entrada de sessão do app e pelo executor de conformidade.

pub mod acp;
pub mod armazenamento;
pub mod catalogo;
pub mod cofre;
pub mod credencial;
pub mod git_local;
pub mod harness;
pub mod isolamento;
pub mod modelo;
pub mod processo;
pub mod projeto;
pub mod proxy;
pub mod relogio;
#[cfg(target_os = "macos")]
pub mod sessao_macos;
