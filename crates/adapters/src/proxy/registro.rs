//! Registro de decisões do proxy: anel em memória, nunca disco (T-6).
//!
//! Cada entrada guarda **instante, host, porta e decisão** — nunca
//! conteúdo do pedido nem do tráfego (CA2). Pedidos malformados ou de
//! outro método podem não ter host e porta confiáveis: ficam com
//! `host`/`porta` em `None`, e a decisão de recusa continua observável.
//!
//! O anel tem capacidade fixa (padrão 1000): a entrada mais antiga sai
//! quando a mais nova chega com o anel cheio. [`snapshot`] devolve uma
//! cópia ordenada para a janela e para a suíte de conformidade.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::SystemTime;

use super::lista::DecisaoDoProxy;

/// Uma decisão registrada. `host` e `porta` são `None` quando o pedido
/// não os trouxe de forma confiável (método não-CONNECT, cabeçalho
/// malformado).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaDeRegistro {
    pub instante: SystemTime,
    pub host: Option<String>,
    pub porta: Option<u16>,
    pub decisao: DecisaoDoProxy,
}

/// Anel de registro compartilhado entre o proxy e quem o observa.
/// Thread-safe por `Mutex`; barato de clonar (`Arc` fora).
#[derive(Debug)]
pub struct RegistroDoProxy {
    entradas: Mutex<VecDeque<EntradaDeRegistro>>,
    capacidade: usize,
}

impl RegistroDoProxy {
    /// Capacidade padrão do anel (TSR 7.3).
    pub const CAPACIDADE_PADRAO: usize = 1000;

    #[must_use]
    pub fn nova(capacidade: usize) -> Self {
        Self {
            entradas: Mutex::new(VecDeque::with_capacity(capacidade)),
            capacidade,
        }
    }

    /// Registra uma decisão. `host` deve vir já normalizado ou `None`.
    pub fn registrar(&self, host: Option<String>, porta: Option<u16>, decisao: DecisaoDoProxy) {
        let entrada = EntradaDeRegistro {
            instante: SystemTime::now(),
            host,
            porta,
            decisao,
        };
        let mut entradas = self.entradas.lock().unwrap_or_else(|e| e.into_inner());
        if entradas.len() >= self.capacidade {
            entradas.pop_front();
        }
        entradas.push_back(entrada);
    }

    /// Cópia das entradas, da mais antiga à mais nova.
    #[must_use]
    pub fn snapshot(&self) -> Vec<EntradaDeRegistro> {
        self.entradas
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    /// Quantas entradas o anel tem agora.
    #[must_use]
    pub fn tamanho(&self) -> usize {
        self.entradas
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::proxy::lista::MotivoDaDecisao;

    #[test]
    fn anel_respeita_a_capacidade() {
        let registro = RegistroDoProxy::nova(3);
        for i in 0..5u16 {
            registro.registrar(
                Some(format!("h{i}.com")),
                Some(443),
                DecisaoDoProxy::Recusado(MotivoDaDecisao::ForaDaLista),
            );
        }
        let snap = registro.snapshot();
        assert_eq!(snap.len(), 3);
        assert_eq!(snap[0].host.as_deref(), Some("h2.com"));
        assert_eq!(snap[2].host.as_deref(), Some("h4.com"));
    }

    #[test]
    fn registra_recusa_sem_host() {
        let registro = RegistroDoProxy::nova(10);
        registro.registrar(
            None,
            None,
            DecisaoDoProxy::Recusado(MotivoDaDecisao::PedidoInvalido),
        );
        let snap = registro.snapshot();
        assert_eq!(snap.len(), 1);
        assert!(snap[0].host.is_none() && snap[0].porta.is_none());
        assert!(!snap[0].decisao.permitida());
    }
}
