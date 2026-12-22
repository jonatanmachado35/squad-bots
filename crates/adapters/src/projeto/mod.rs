//! Adaptadores do cadastro de projeto sob demanda (SD-02, TSR seções 6.2,
//! 7.9 e 12.1).
//!
//! - [`pasta`]: canonização do caminho da pasta de trabalho, detecção da
//!   posição em relação a um repositório `git` (TSR 12.1, decisão 2) e
//!   varredura de hardlink de segredo (TSR 12.1, decisão 1). Tudo aqui faz
//!   I/O; as regras de recusa em si moram em
//!   `squad_core::projeto::pasta`, que recebe só caminhos já canônicos. O
//!   módulo inteiro compila nos três sistemas (B1, CA22/CA23); só a
//!   varredura de hardlink depende de `nlink` e é isolada por
//!   `#[cfg(unix)]` dentro do próprio módulo, ver a doc dele.
//! - [`layout`]: construção pura dos caminhos do layout por projeto e por
//!   harness (`<dados>/projetos/<id>/harness/<id-do-perfil>/{home,tmp}`,
//!   TSR 7.9). Sem I/O: quem cria os diretórios é quem chama.
//! - [`config_toml`]: leitura e escrita de `projeto.toml` (TOML, `serde`,
//!   `deny_unknown_fields`, TSR 7.9), com conversão para e a partir dos
//!   tipos de domínio de `squad_core::projeto::sob_demanda`.

pub mod config_toml;
pub mod layout;
pub mod pasta;
