//! Proxy de domínios (TSR 7.3): CONNECT sobre `std::net`, lista de
//! destinos, resolução injetável e registro só em memória.
//!
//! O proxy é a barreira de rede dos modos "login oficial" e "endereço e
//! chave, host remoto" (spec 002, seção 4.5): dentro do isolamento o
//! processo só alcança `localhost:<porta do proxy>`, e o proxy — que roda
//! **fora** do isolamento — só abre túnel para os destinos da lista. Ele
//! não decifra TLS, não lê conteúdo e não fala com nenhum servidor do
//! produto (CA25).
//!
//! - [`lista`]: tipos puros e portáteis — regras, lista de destinos e a
//!   decisão, sem I/O.
//! - [`resolucao`]: a porta [`Resolvedor`](resolucao::Resolvedor)
//!   injetável e a implementação do sistema; também o teste de endereço
//!   proibido (loopback, privado etc.).
//! - [`registro`]: anel de decisões em memória (host, porta, decisão;
//!   nunca conteúdo, nunca disco — T-6).
//! - [`servidor`]: o [`ProxyDeDominios`](servidor::ProxyDeDominios)
//!   propriamente dito: aceitadora, cópias do túnel e ciclo de vida.

pub mod lista;
pub mod registro;
pub mod resolucao;
pub mod servidor;
