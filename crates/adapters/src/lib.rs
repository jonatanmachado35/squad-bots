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

pub mod catalogo;
pub mod git_local;
pub mod isolamento;
pub mod processo;
pub mod projeto;
pub mod proxy;
