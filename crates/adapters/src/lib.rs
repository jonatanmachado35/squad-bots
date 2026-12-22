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

pub mod catalogo;
pub mod isolamento;
pub mod projeto;
pub mod proxy;
