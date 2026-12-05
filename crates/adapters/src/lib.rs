//! Implementações concretas das portas definidas em `core`.
//!
//! Este crate depende de `core` e nunca o contrário (inversão de
//! dependência). Nenhum adaptador real é implementado nesta tarefa; cada
//! adaptador entra na tarefa que o utiliza.

// Mantém a dependência de `core` visível na árvore de compilação mesmo
// antes de qualquer adaptador real existir.
pub use core as nucleo;
