//! `PerfilDeHarness`: o dado que parametriza o cliente ACP (TSR 7.2).
//!
//! Versão mínima da SD-06: só os itens que o protocolo usa. Os itens que
//! pertencem à localização do binário, à leitura de versão, à preparação
//! obrigatória, ao ambiente e ao isolamento entram na SD-07, quando os
//! três perfis reais forem escritos como dado medido.
//!
//! Identificadores de modo do harness (`plan`, `default`, `build`) vivem
//! **aqui**, como dado do perfil — nunca no núcleo (ADR 2.1, invariante
//! da seção 4 do TSR).

use squad_core::sessao::CategoriaDeModo;

/// Item 9 do TSR 7.2: como o harness confirma o modo fixado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmacaoDeModo {
    /// A resposta do `session/set_mode` já é a confirmação: o cliente
    /// emite `ModoInformado` logo após o resultado.
    RespostaDoSetMode,
    /// A confirmação chega depois, como notificação `current_mode_update`.
    RespostaMaisNotificacao,
}

/// Item 11 do TSR 7.2: como montar a descrição de um pedido que chega sem
/// texto (o caso do Devin).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorrelacaoDePedido {
    Nenhuma,
    /// A descrição é a do último aviso de ferramenta. A montagem é do
    /// controlador; aqui fica o registro do que o perfil mediu.
    PeloUltimoAviso,
}

/// Item 12 do TSR 7.2 (com o item 7): como reconhecer o pedido de saída
/// do Plano e qual opção leva **direto** ao Manual (T-9).
///
/// `None` no perfil significa aprovação de plano **indisponível**: todo
/// pedido de saída chega ao dev como `disponivel: false` e é recusado
/// automaticamente pelo controlador (T-10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AprovacaoDePlano {
    /// `kind`s do `toolCall` que identificam o pedido de saída do Plano
    /// (no falso e nas medidas da fase 2, `switch_mode`).
    pub kinds_do_pedido: Vec<String>,
    /// Opção que leva direto ao Manual, casada contra `optionId`, `kind`
    /// ou `name` das opções oferecidas pelo harness.
    pub opcao_para_o_manual: String,
    /// Item 7: chave dentro de `toolCall.rawInput` onde está o texto do
    /// plano. `None`: o plano é o título do `toolCall`.
    pub campo_do_plano: Option<String>,
}

/// Perfil de um harness, restrito ao que o cliente ACP precisa.
///
/// `Clone`: o cliente compartilha um resumo com a thread leitora.
#[derive(Debug, Clone)]
pub struct PerfilDeHarness {
    /// Item 8: `[(identificador opaco do modo no harness, categoria)]`.
    /// A lista é também a de permitidos: modo fora dela não é selecionável
    /// e, informado pelo harness sem pedido, encerra a sessão (CA48).
    pub modos_permitidos: Vec<(String, CategoriaDeModo)>,
    /// Item 9.
    pub confirmacao_do_modo: ConfirmacaoDeModo,
    /// Se `session/set_mode` for recusado, pode-se tentar
    /// `session/set_config_option` (TSR 7.1). Só `true` quando o perfil
    /// mediu a alternativa.
    pub set_config_option_como_alternativa: bool,
    /// Item 11.
    pub correlacao_de_pedido: CorrelacaoDePedido,
    /// Item 12 (+7). `None`: aprovação indisponível neste harness (T-10).
    pub aprovacao_de_plano: Option<AprovacaoDePlano>,
    /// Item 6: trechos que marcam "não autenticado" nas mensagens de erro
    /// do harness, para o aviso claro do CA12.
    pub textos_de_nao_autenticado: Vec<String>,
    /// Item 3 (só a parte do protocolo): no modo endereço e chave, a chave
    /// vai pelo canal (`initialize` declara `auth._meta.gateway` e a
    /// sessão recebe `authenticate` com o método `gateway`). A entrega
    /// por variáveis de ambiente não passa por este cliente.
    pub credencial_pelo_canal: bool,
}

impl PerfilDeHarness {
    /// Identificador do modo da `categoria`, se listado.
    pub fn id_do_modo(&self, categoria: CategoriaDeModo) -> Option<&str> {
        self.modos_permitidos
            .iter()
            .find(|(_, c)| *c == categoria)
            .map(|(id, _)| id.as_str())
    }

    /// Categoria do identificador `id`, ou `None` se fora da lista.
    pub fn categoria_do_modo(&self, id: &str) -> Option<CategoriaDeModo> {
        self.modos_permitidos
            .iter()
            .find(|(m, _)| m == id)
            .map(|(_, c)| *c)
    }
}
