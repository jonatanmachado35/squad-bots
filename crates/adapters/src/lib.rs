//! Implementações concretas das portas definidas em `squad_core`.
//!
//! Este crate depende de `squad_core` e nunca o contrário (inversão de
//! dependência). Nenhum adaptador real é implementado nesta tarefa; cada
//! adaptador entra na tarefa que o utiliza.

// Declara o vínculo de dependência com `squad_core` sem reexportá-lo como
// API pública deste crate. Existe só para que a dependência não seja
// relatada como não utilizada antes do primeiro adaptador real existir.
use squad_core as _;
