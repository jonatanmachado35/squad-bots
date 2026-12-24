//! `squad_conformidade` — o executor de conformidade de harnesses
//! (SD-10, TSR seções 8 e 10; CA59–CA62; T-16 e T-18; decisão
//! `2026-12-23-prova-de-conformidade-na-abertura.md`).
//!
//! ## O que é
//!
//! A peça que **produz** a prova de que uma versão de um harness segue o
//! contrato de segurança e de interação do produto, antes de ela poder
//! abrir sessão de verdade. Abre sessões reais pelo mesmo caminho do
//! produto ([`squad_adapters::sessao_macos`]) — a exceção documentada de
//! `montar_para_conformidade`, que não exige a versão na lista medida
//! porque é exatamente a lista que este crate alimenta.
//!
//! ## O que NÃO é
//!
//! - **Não é uma segunda implementação de sessão.** Toda sessão da
//!   suíte passa pelo `SessaoMontada`/`ClienteAcp`/Seatbelt/proxy do
//!   produto; este crate decide *o que* medir e *o que* registrar.
//! - **Não roda dentro do app.** Nunca é dependência de `src-tauri`:
//!   é binário invocado à mão pelo dono, fora do caminho do produto —
//!   as execuções com credencial real e login oficial são atos
//!   coordenados, com o dono presente.
//!
//! ## Peças
//!
//! - [`suite`]: a suíte do CA62 — itens por harness/versão/modo, cada um
//!   com `passa`/`falha`/`nao_aplicavel` e observação.
//! - [`credencial`]: como a credencial da execução é resolvida — a chave
//!   real pré-gravada pelo operador, ou a sentinela gerada.
//! - [`recorde`]: o recorde pass-through do T-18 — encaminha TCP entre
//!   o harness e o gateway contando a sentinela que passa.
//! - [`registro`]: o formato do registro de conformidade (T-16) —
//!   markdown com bloco TOML, escrita, leitura e a conferência de
//!   completude que o portão de versão usa.
//!
//! Fora do macOS, só [`registro`] e [`recorde`] compilam: o portão de
//! registros (CI e `portao.sh`) roda em qualquer sistema; a execução da
//! suíte é peça do macOS, como a sessão que ela mede.

#[cfg(target_os = "macos")]
pub mod credencial;
pub mod recorde;
pub mod registro;
#[cfg(target_os = "macos")]
pub mod suite;
