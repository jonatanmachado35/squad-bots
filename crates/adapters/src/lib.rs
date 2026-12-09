//! Implementações concretas das portas definidas em `squad_core`.
//!
//! Este crate depende de `squad_core` e nunca o contrário (inversão de
//! dependência). Cada adaptador entra na tarefa que o utiliza.
//!
//! - [`isolamento`]: Seatbelt do macOS (SD-03): gerador do perfil SBPL,
//!   execução com validação de carga e modo de medição.

pub mod isolamento;

// Declara o vínculo de dependência com `squad_core` sem reexportá-lo como
// API pública deste crate. Existe só para que a dependência não seja
// relatada como não utilizada antes do primeiro adaptador real existir.
use squad_core as _;
