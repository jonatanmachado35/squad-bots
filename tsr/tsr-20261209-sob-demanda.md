# TSR squad-bots: modo sob demanda, primeiro pedaço (fatia 2)

**Tipo:** tsr | **Status:** aprovado pelo dono em 2026-12-09, com as 10 perguntas da seção 14 respondidas conforme a recomendação | **Cliente:** Dono | **Projeto:** squad-bots | **Repo:** squad-bots | **Autor:** tech-lead | **Data:** 2026-12-09 | **Base:** `specs/002-fatia-sob-demanda.md` (v1.1, aceita; CA37 a CA64) e `adr/adr-20261209-acp-modo-sob-demanda.md` (aceito), com `adr/adr-20261117-adr-portas-adaptadores.md` (seções 2.1, 2.2, 3.1, 8.1, 8.2, 8.3) | **Relacionados:** [_rules/regras-inegociaveis.md, decisions/004-tauri-rust-e-nucleo-separado.md, decisions/006-produto-proprietario-com-trial.md, decisions/008-gateways-e-provedores-compativeis.md, decisions/009-orca-como-referencia-e-acp-para-sob-demanda.md, tsr/tsr-20261117-tsr-rust-tauri.md, pdp/pdp-20261204-fatia-1-devops-esteira.md, docs/spikes/20261208-acp/spike-20261208-acp.md, docs/spikes/20261209-push/spike-20261209-push.md] | **Histórico:** R1 (criação)

Este TSR é o contrato de implementação do sob demanda. Ele **não muda** nenhuma decisão do ADR, do parecer, da spec nem da decisão 008. Onde algo pareceu inviável ou faltando, virou pergunta (seção 14), não decisão.

---

## 1. Resumo executivo

Constrói a conversa do dev com um harness (Claude Code, OpenCode ou Devin) dentro do isolamento do projeto, no macOS. O núcleo (`squad_core`) ganha a porta `SessaoDeAgent`, os tipos de domínio da sessão e um **controlador de sessão** síncrono que aplica as regras da spec (modo inicial, troca entre turnos, troca pelo harness encerra, aprovação de plano volta ao Manual, teto de 3 recusas por turno, contador diário de turnos). Os adaptadores (`squad_adapters`) implementam essa porta com um **cliente ACP próprio** (JSON-RPC por linha sobre stdio, sem crate de protocolo e sem runtime assíncrono), três **perfis de harness** com os itens 1 a 16, um **proxy CONNECT próprio** com lista de domínios, um **gerador de perfil SBPL em negação por padrão**, o **processo do harness** em grupo próprio com ambiente montado do zero e a **quarentena de push**. O app (`app`) expõe comandos Tauri tipados e entrega os eventos por `tauri::ipc::Channel`, sem gravar a conversa. Windows e Linux recebem o adaptador "não suportado".

Não há flag de execução: o comportamento novo só fica alcançável por comandos Tauri registrados na tarefa de interface (bloqueada pela UXR) e, por harness, só com registro de conformidade no repositório (seção 5). A primeira tarefa (SD-01) entrega o domínio e o adaptador falso, verificável só com `cargo test`.

---

## 2. Escopo

**Dentro:** tudo da spec 002 seções 1 a 8 (CA37 a CA64), mais os critérios existentes da seção 9 dela.

**Fora (deliberado):**
- Qualquer mudança na porta `ProvedorDeIa` ou no fluxo vigilante da fatia 1.
- Servidor MCP na sessão (`mcpServers` sempre vazio), runbook, várias sessões, retomar sessão, escolha de modelo, Antigravity, Codex, Cursor, Windows e Linux (spec seção 10).
- Edição da lista de domínios pelo dev; domínios de registro de pacotes.
- Gravação em disco do conteúdo da conversa, do registro do proxy ou de mensagens do protocolo.
- Distribuição, pelo app, do adaptador ACP do Claude Code ou do binário do Claude Code (seção 8, T-14; pergunta P5).

---

## 3. AS-IS: o que já existe e o que falta

Conferido no repositório em 2026-12-09 (branch `dev`, `HEAD` `d64b2b6`):

| Arquivo | Estado |
|---|---|
| `crates/core/src/lib.rs` | Só comentário de crate, nenhuma porta (linhas 1 a 5) |
| `crates/adapters/src/lib.rs` | Só `use squad_core as _;` (linha 10) |
| `src-tauri/src/lib.rs` | `run()` com `tauri::Builder::default()`, nenhum comando (linhas 4 a 7) |
| `src-tauri/capabilities/default.json` | Só `core:default` |
| `Cargo.toml` (raiz) | Workspace com três membros, lints `unwrap_used`, `expect_used`, `panic` em `deny` |
| `crates/*/Cargo.toml` | Nenhuma dependência externa; `src-tauri` só `tauri` 2.13.0 e `tauri-build` 2.8.0 |
| `deny.toml` | Licenças só por `allow` (MIT, Apache-2.0, BSD, ISC, MPL-2.0, Zlib, CC0, Unicode-3.0, Unlicense, `LicenseRef-Proprietary`); `wildcards = "deny"`; `unknown-registry` e `unknown-git` em `deny` |
| `scripts/portao.sh` | fmt, clippy `-D warnings`, busca de caminho absoluto (`/Users/`, `/home/`, `/private/`), build, test, `cargo deny`, árvore intacta |

**Consequência:** a fatia 1 ainda não tem T3 (portas e falsos), T4 (TOML), T5 (SQLite), T12 (Seatbelt) nem T24 (cofre). A fatia 2 avança antes (parecer, resposta 11), então este TSR cria a **primeira versão** dessas peças no formato que a fatia 1 vai estender, sem duplicar. A divisão de propriedade com o PDP da fatia 1 é a pergunta P2.

Nenhum identificador do ADR, da spec 002 ou de flag aparece no código hoje: não há implementação parcial nem emenda a fazer.

---

## 4. Invariantes

| Invariante | Como o desenho garante |
|---|---|
| `ProvedorDeIa` intocada | A porta nova mora em módulo próprio (`squad_core::sessao`); nenhuma tarefa deste TSR cria nem altera a `ProvedorDeIa` |
| Nenhum tipo do protocolo no domínio | Tipos ACP só em `squad_adapters::acp`; `squad_core` não depende de `serde_json` para a sessão. Busca na revisão: nenhum `session/`, `toolCall`, `_meta` em `crates/core` |
| Nome de produto fora do núcleo | `IdDeHarness` é texto opaco vindo do catálogo; identificadores de modo (`plan`, `default`, `build`) só nos perfis em `squad_adapters::harness` |
| O app nunca publica (CA5) | Os únicos comandos `git` do app são `rev-parse`, `config --get-regexp` (leitura, CA42), `init --bare` e `for-each-ref` (quarentena). Busca do CA5 com uma exceção nominal: a chave de configuração `pushInsteadOf` da quarentena |
| Texto do dev nunca é executado (CA21) | Só entra como conteúdo de `session/prompt`; nenhum comando Tauri recebe texto que vire argumento de processo |
| Nada da conversa em disco (pergunta 10) | Eventos vão do controlador ao `Channel` em memória; o `stderr` do harness fica em memória limitada; nenhum registro de protocolo é escrito |
| Garantia de não publicar é rede e credencial, nunca o harness | Seatbelt em negação por padrão mais proxy; o modo e o pedido de permissão só alimentam o controlador como rede de proteção |
| Falha fecha | Proxy fora do ar, perfil recusado na carga, versão fora da lista, modo não confirmado: sessão não abre ou encerra. Não existe "abrir mesmo assim" |
| Sem `unwrap`, `expect`, `panic` fora de teste | Lints do workspace; vale também para os binários de apoio de teste (achado N7 da fatia 1) |

---

## 5. Flag e prova de OFF

**Não há flag de execução**, e a escolha fica registrada como T-1:

1. O produto não tem ambientes de rollout: roda na máquina do dono. Uma flag aqui seria um caminho escondido a mais para revisar.
2. O que liga o comportamento é estrutural e verificável:
   - **Plataforma (CA63):** fora do macOS, a fábrica da sessão devolve o adaptador "não suportado". Nenhum processo de harness é criado.
   - **Interface:** até a SD-12 (bloqueada pela UXR), nenhum comando Tauri de sessão é registrado; o `invoke_handler` atual não existe (`src-tauri/src/lib.rs`, linha 6). A janela não alcança nada do sob demanda.
   - **Por harness:** a lista de versões medidas de cada perfil só aceita versão com registro de conformidade no repositório (`docs/conformidade/`), conferido por teste no portão (SD-10). Lista vazia significa harness indisponível.
3. **Paridade com a fatia 1:** nenhum arquivo da fatia 1 existe ainda além do esqueleto; nada do que é serializado para fora hoje muda (não há HTTP, banco nem arquivo gerado). Quando a fatia 1 trouxer a `ProvedorDeIa`, ela não importa nada de `sessao`.

---

## 6. Onde cada peça mora

### 6.1. `squad_core` (sem I/O, sem runtime, sem `serde_json`)

| Módulo | Conteúdo |
|---|---|
| `sessao` | Porta `SessaoDeAgent`, tipos de domínio da sessão (6.4) |
| `sessao::controlador` | Máquina de estados da spec 3.6 e regras 3.1 a 3.5: conferências, modo inicial, confirmação, troca entre turnos, troca pelo harness, aprovação de plano, teto de recusas, inatividade, encerramento |
| `sessao::publicacao` | Reconhecimento, por texto, de comando de publicação na descrição do pedido (aviso, CA45) |
| `catalogo` | `DescricaoDeHarness` (dado do perfil visto pelo domínio: id opaco, rótulo, categorias, modos de autenticação com disponibilidade e motivo, avisos obrigatórios) e a porta `CatalogoDeHarness` |
| `projeto::sob_demanda` | Campos do cadastro (spec seção 1) e validação; `ModoDeAutenticacao` com as duas variantes existentes (decisão 008), sem variante nova (CA39) |
| `projeto::pasta` | Regras de recusa do CA37 sobre caminhos já canonizados (a canonização é do adaptador) |
| `consumo` | Regra do CA64: contagem por projeto e dia local, limite, condição de pausa, horário de retomada; porta `ArmazenamentoDeConsumo` e porta `Relogio` |
| `segredo` | Tipo `Segredo` (texto com `Debug` e `Display` mascarados, sem `Serialize`) para a chave em trânsito |
| `falsos` (feature `falsos`, ligada por `dev-dependencies`, convenção N7 da fatia 1) | `SessaoDeAgentFalsa` roteirizável (CA19), `RelogioFalso`, `ArmazenamentoDeConsumoEmMemoria` |

### 6.2. `squad_adapters`

| Módulo | Conteúdo |
|---|---|
| `acp::transporte` | JSON-RPC 2.0, uma mensagem por linha, stdin e stdout do filho, uma thread leitora e uma escritora |
| `acp::mensagens` | Structs `serde` só dos métodos usados (seção 7.1); campos desconhecidos ignorados |
| `acp::cliente` | Implementação genérica da `SessaoDeAgent`, parametrizada por um `PerfilDeHarness` |
| `harness::perfil` | Struct `PerfilDeHarness` com os itens 1 a 16 (7.2) |
| `harness::claude_code`, `harness::opencode`, `harness::devin` | Os três perfis como dado mais comportamentos pequenos (correlação, leitura de versão). Nomes de programa aqui são dependência do adaptador (ADR 2.1, CA18) |
| `harness::localizacao`, `harness::versao`, `harness::preparacao` | Achar o binário, ler a versão (CA61), escrever e conferir os arquivos de preparação (CA58) |
| `isolamento::seatbelt::gerador` | Gerador de SBPL, **puro e portátil** (testado nos três sistemas) |
| `isolamento::seatbelt::execucao` | `sandbox-exec`, validação de carga do perfil, só `cfg(target_os = "macos")` |
| `proxy` | Proxy CONNECT, lista de destinos, registro em memória, resolvedor injetável |
| `processo` | Ambiente explícito, grupo de processos, rastreio de descendentes e encerramento (macOS) |
| `git_local::credencial` | Detecção de presença do CA42 |
| `git_local::quarentena` | Criação, injeção por `GIT_CONFIG_COUNT` e detecção (CA57) |
| `cofre` | `keyring` (CA60, CA33) |
| `config_toml`, `armazenamento` | `projeto.toml` por projeto; SQLite com a tabela de consumo |
| `sessao_macos`, `sessao_nao_suportada` | Fábrica: macOS monta cliente ACP mais isolamento mais proxy; demais sistemas devolvem "não suportado" (CA63) |

### 6.3. Crates novos de apoio (nunca dependência do `app`)

Seguem a convenção de pasta e pacote do `AGENTS.md`:

| Pasta | Pacote | Para quê |
|---|---|---|
| `crates/apoio_testes` | `squad_apoio_testes` | Binários `acp_harness_falso` (fala ACP por roteiro, lista o ambiente, cria filho demorado, troca de modo sozinho, repete pedido recusado) e `sonda_isolamento` (tenta ler, escrever, renomear, criar hardlink, conectar por TCP e socket unix, abrir URL, e imprime o resultado). Os testes de integração que precisam desses binários ficam neste pacote, porque `CARGO_BIN_EXE_*` só existe no mesmo pacote |
| `crates/conformidade` | `squad_conformidade` | Executor da suíte de conformidade (CA62) e do roteiro do CA56, com harness real, na máquina do dono. Contém a única variante "OpenCode sem `ask`" do código (CA56 a) |

A revisão confere por busca que `src-tauri/Cargo.toml` não depende de nenhum dos dois.

### 6.4. Tipos de domínio (shape, sem implementação)

```
enum CategoriaDeModo { Plano, Manual, SomenteLeitura }

enum EstadoDaSessao { Abrindo, Pronta, TurnoEmAndamento, AguardandoDev, Encerrada(MotivoDeEncerramento) }

enum MotivoDeEncerramento {           // lista fechada da spec 3.6
  PeloDev, JanelaFechada, AppEncerrado, FalhaAoAbrir, ModoNaoConfirmado,
  TrocaDeModoPeloHarness, FalhaDoHarness }  // ver pergunta P3 (proxy fora do ar)

enum Conferencia {                    // as nove da spec 3.1, na ordem
  Sistema, HarnessEVersao, Autenticacao, AmbienteSemCredencialHerdada, Pasta,
  Preparacao, Proxy, CredencialNoRepositorio, SessaoUnica }
struct ResultadoDeConferencia { conferencia: Conferencia, ok: bool, motivo: Option<String> }

enum EventoDaSessao {
  TextoDoAgent { trecho: String },
  AvisoDeFerramenta { id: IdDeFerramenta, titulo: String, tipo: Option<String>, estado: EstadoDeFerramenta },
  PedidoDePermissao { id: IdDePedido, descricao: String, publicacao_reconhecida: bool, pode_permitir: bool },
  AprovacaoDePlano { id: IdDePedido, plano: String, disponivel: bool },
  ModoInformado { identificador_opaco: String, categoria: Option<CategoriaDeModo> },
  TurnoTerminado { motivo: FimDeTurno },   // Concluido, CanceladoPeloDev, TetoDeRecusas, Inatividade, Recusado
  TentativaDePublicacao,
  FalhaDeInfraestrutura { detalhe: String },  // proxy caiu, processo morreu
}

enum DecisaoDoPedido { PermitirUmaVez, Recusar }   // não existe "permitir sempre"

trait SessaoDeAgent {
  fn conferir(&self, pedido: &PedidoDeAbertura) -> Vec<ResultadoDeConferencia>;
  fn abrir(&mut self, pedido: &PedidoDeAbertura, saida: Sender<EventoDaSessao>) -> Result<(), ErroDeSessao>;
  fn fixar_modo(&mut self, categoria: CategoriaDeModo) -> Result<(), ErroDeSessao>;
  fn enviar_turno(&mut self, texto: &str) -> Result<(), ErroDeSessao>;
  fn cancelar_turno(&mut self) -> Result<(), ErroDeSessao>;
  fn responder_pedido(&mut self, id: &IdDePedido, decisao: DecisaoDoPedido) -> Result<(), ErroDeSessao>;
  fn responder_plano(&mut self, id: &IdDePedido, aprovar: bool) -> Result<(), ErroDeSessao>;
  fn encerrar(&mut self) -> RelatorioDeEncerramento;   // processos restantes, sempre vazio no caso bom
}
```

O `Sender` é `std::sync::mpsc::Sender`. O controlador roda numa thread própria, recebe por **um único canal** uma enumeração `Entrada { Comando(..), Evento(..) }` (o app e o adaptador escrevem no mesmo canal, o que dispensa `select`) e usa `recv_timeout` para os prazos. Ele é o único dono do estado da sessão.

---

## 7. Contratos técnicos

### 7.1. Cliente ACP (o que é falado)

- **Enquadramento:** uma mensagem JSON por linha, como medido nos spikes. Linha acima de 8 MiB, JSON inválido em sequência (3 seguidos) ou fim inesperado de stdout encerram com `FalhaDoHarness`.
- **`initialize`:** `protocolVersion: 1`; `clientCapabilities` com `fs.readTextFile: false`, `fs.writeTextFile: false`, `terminal: false` (exatamente como nos spikes: o harness usa as próprias ferramentas, dentro do isolamento; o app nunca lê nem escreve arquivo a pedido do harness). `auth._meta.gateway: true` só no perfil do Claude Code no modo endereço e chave pelo canal do protocolo.
- **`authenticate`:** só Claude Code endereço e chave, método `gateway`, `_meta.gateway.baseUrl` e cabeçalho com a chave (forma medida na fase 2). A linha é montada a partir do `Segredo` direto no buffer do escritor e nunca passa por registro.
- **`session/new`:** `cwd` = pasta canônica; `mcpServers: []` sempre (CA59).
- **`session/set_mode`**, com `session/set_config_option` como alternativa só se o perfil declarar (item 9).
- **`session/prompt`:** um bloco `text` com o texto do dev.
- **`session/cancel`:** notificação; todo `session/request_permission` pendente é respondido com `outcome: cancelled`.
- **Do harness para o app:** `session/update` (`agent_message_chunk`, `tool_call`, `tool_call_update`, `current_mode_update`; os demais tipos são ignorados, com só o nome do tipo contado em memória) e `session/request_permission`. Qualquer outro método com `id` recebe erro `-32601`.
- **Resposta a pedido:** só a opção de `kind` `allow_once` ou `reject_once`. Sem `reject_once`, responde `cancelled`. Sem `allow_once`, o evento sai com `pode_permitir: false`. `allow_always` e `reject_always` nunca são escolhidas nem expostas (CA45).
- **Tempos (valores iniciais, constantes nomeadas no adaptador):** `initialize` 30 s, `authenticate` 30 s, `session/new` 90 s, `set_mode` 30 s, confirmação do modo 5 s depois da resposta, resposta a `session/cancel` 10 s. Estouro na abertura: `FalhaAoAbrir`. Estouro do cancelamento: `FalhaDoHarness`.
- **Inatividade no turno (spec 11.12):** sem nenhuma mensagem do harness por 15 min em `TurnoEmAndamento` (não conta `AguardandoDev`), o controlador cancela o turno e avisa (`FimDeTurno::Inatividade`). Não encerra a sessão. O valor se ajusta pela conformidade.
- **Registro:** nenhum registro de protocolo em disco (condição 2 da emenda da decisão 008). O `stderr` do harness fica num buffer em memória de 64 KiB, passa pelo filtro de segredos antes de ser exibido e some com a sessão.

### 7.2. `PerfilDeHarness` (itens 1 a 16, dado no adaptador)

| Item | Campo | Observação |
|---|---|---|
| 1 | vetor de argumentos ACP | Ex.: subcomando `acp`; nunca opção proibida (14) |
| 2 | diretório de configuração | `HomeProprio` ou `HomeRealComVariavel { nome }` (15) |
| 3 | entrega da credencial por modo | `NaoMedido`, `Variaveis { nomes }`, `CanalDoProtocolo` |
| 4 | não se aplica à sessão | Fica `None` (é da `ProvedorDeIa`) |
| 5 | rede | Destinos por modo: lista de `RegraDeDestino { host, tipo: Exato or Sufixo, porta }` e exclusões, mais `loopback_amplo: bool` (só OpenCode); caminhos de binário, runtime e sistema; lista de `mach-lookup` medida (seção 7.4) |
| 6 | textos de "não autenticado" | Para o CA12 |
| 7 | leitura da saída | Onde está o texto do plano no pedido de aprovação |
| 8 | modos permitidos | `[(identificador, CategoriaDeModo)]`, por versão |
| 9 | confirmação do modo | `RespostaDoSetMode` ou `RespostaMaisNotificacao` |
| 10 | preparação obrigatória | Arquivos com conteúdo fixo e hash esperado |
| 11 | correlação de pedido | `Nenhuma` ou `PeloUltimoAviso` |
| 12 | aprovação de plano | Como reconhecer o pedido e **qual opção leva direto ao Manual**; sem essa opção medida, aprovação indisponível (T-9) |
| 13 | ambiente proibido | Base comum mais extras do harness |
| 14 | opções proibidas | Ex.: execução na nuvem, pular permissão; usado também na busca do CA51 |
| 15 | `HOME` | Ver 2 |
| 16 | versões medidas | Cada uma ligada a um arquivo de registro em `docs/conformidade/` |

Mais: comando de versão, comando de estado de login (só o booleano é lido), comando de login, localização candidata do binário e família de nomes de variável de credencial (para a conferência 4 e para o filtro de segredos).

**Estado inicial que a evidência permite (spec seção 2):**

| Harness | Categorias | Login oficial | Endereço e chave |
|---|---|---|---|
| Claude Code | Plano (`plan`), Manual (`default`) | indisponível até o CA59 passar (pergunta 6 da spec) | canal do protocolo, liberado só depois das três condições do CA60 na conformidade. A variável não foi medida pelo adaptador ACP, então não há volta para ela até ser medida: sem as condições, o modo fica indisponível |
| OpenCode | Manual (`build` com `ask`) | não medido | não medido |
| Devin | Plano (`plan`), sem aprovação de plano (pergunta 3 da spec) | medido na fase 2, sujeito à conformidade | não medido |

**Consequência direta:** neste pedaço o OpenCode não tem modo de autenticação utilizável até a SD-10 medir o login dele; o segundo harness do aceite é o Devin (pergunta P9).

### 7.3. Proxy de domínios

- **Implementação própria** sobre `std::net` (T-5). Escuta em `127.0.0.1:0` (porta escolhida pelo sistema). A porta vai para o perfil SBPL como `localhost:<porta>` e para as variáveis `HTTPS_PROXY`, `HTTP_PROXY`, `https_proxy`, `http_proxy` como `http://localhost:<porta>`, com `NO_PROXY` e `no_proxy` em `localhost,127.0.0.1`, exatamente como medido no S-PUSH.
- **Só `CONNECT`.** Cabeçalho lido até 8 KiB em até 10 s. Qualquer outro método: `403`. Host tem de ser nome válido (letras, dígitos, hífen, ponto; ponto final removido; comparação sem distinção de maiúsculas).
- **Decisão:** permitido se casa uma regra do perfil para o modo do projeto e nenhuma exclusão casa. Regras de domínio: só porta 443; `Sufixo` libera o domínio e subdomínios, `Exato` só o host; exclusões vencem (permite tirar, por exemplo, um host de MCP da conta, pergunta 6 da spec). No modo endereço remoto, o host e a porta cadastrados entram como regra `Exato`, inclusive IP literal e porta diferente de 443.
- **Resolução:** feita pelo proxy, fora do isolamento, por um `Resolvedor` injetável. Para regras de domínio do perfil, o túnel é recusado se o endereço resolvido for loopback, não especificado, link-local ou privado (impede um domínio liberado de servir de ponte para serviços locais). O destino cadastrado no modo remoto é isento, porque pode ser um gateway na rede local.
- **Threads:** uma aceitadora e duas por túnel (cópia em cada sentido), teto de 64 túneis simultâneos; acima disso, `503` e registro.
- **Registro:** em memória, anel de 1000 entradas `{ instante, host, porta, decisao }`, nunca conteúdo, nunca gravado em disco (T-6). Exposto à janela e à suíte de conformidade.
- **Ciclo de vida:** o proxy pertence à sessão. Sobe antes do processo do harness (conferência 7); falha ao subir, sessão não abre. Se a thread aceitadora termina, o adaptador emite `FalhaDeInfraestrutura` e o controlador encerra a sessão (CA55). Encerrar a sessão derruba o proxy depois do processo. Modo loopback: sem proxy.

### 7.4. Perfil SBPL gerado

**Entrada do gerador** (struct, sem I/O): pasta canônica; diretório de configuração do projeto e do harness; `TMPDIR` próprio; arquivo de configuração `git` vazio; arquivos de preparação; quarentena; diretório `git` e diretório comum (lidos pelo app com `git rev-parse --git-dir --git-common-dir`, ambiente limpo, fora do isolamento); caminhos de binário e runtime localizados; lista base de leitura de sistema; lista de `mach-lookup` do perfil; rede (`SoProxy { porta }`, `ProxyMaisLoopbackAmplo { porta }`, `Loopback { porta }`); se o `HOME` é o real; pastas sensíveis do `HOME`; pasta de dados do app; padrões de segredo (base mais extras do projeto).

**Ordem das regras** (a última que casa vence, comportamento em que os perfis dos spikes já se apoiaram; o gerador tem teste que prova a precedência):

1. `(deny default)`.
2. Liberações mínimas medidas: execução e fork, `signal` só para o mesmo sandbox, leitura de sysctl, leitura de metadados necessária à travessia (o spike A precisou de `(literal "/")`), leitura dos caminhos de sistema, binário e runtime, `mach-lookup` **só** dos serviços da lista do perfil, pseudoterminal se medido.
3. Leitura e escrita: pasta do projeto, diretório de configuração do projeto, `TMPDIR`, quarentena. No diretório comum de um worktree, só objetos, referências, `logs`, `packed-refs` e `worktrees/<nome>` (pergunta P10).
4. Negações explícitas: pasta de dados do app inteira (coloca os outros projetos fora), pastas sensíveis do `HOME` (chaves SSH, configuração e credenciais do `git`, configuração do CLI da hospedagem, arquivos de inicialização do shell).
5. Reliberação do que é do próprio projeto dentro da pasta de dados (item 3 repetido depois do 4).
6. Negações finais, que vencem tudo: escrita no nó da pasta do projeto (renomear ou apagar), no nó `.git`, em `config`, `config.worktree`, `hooks` (inclusive em `modules/*/` e `worktrees/*/`); escrita nos arquivos de preparação e no arquivo `git` vazio (CA58); leitura e escrita nos padrões de segredo dentro da pasta (CA53).
7. Rede: `(allow network-outbound (remote tcp "localhost:<porta>"))` conforme o modo; no OpenCode, `localhost:*`. Nenhuma liberação de socket unix, salvo caminho medido no perfil (risco R2). Nenhuma liberação do socket do `mDNSResponder`.

**Escape:** caminho com aspas duplas, barra invertida, quebra de linha ou caractere de controle é recusado (o gerador devolve erro; o CA37 recusa a pasta com esse motivo). Padrões de segredo viram `regex` ancorada no caminho da pasta, com o caminho escapado para regex e cada letra do padrão gerada como classe sem distinção de maiúsculas (o APFS padrão não distingue; risco R4).

**Carga:** antes de iniciar o harness, o app roda `sandbox-exec -f <perfil> /usr/bin/true`, como o `perfis.sh` do S-PUSH. Falha aqui é `PerfilRecusado` (erro distinto de "o comando falhou", mesma exigência da T12 da fatia 1) e a sessão não abre. O teste do gerador inclui IP literal provocando recusa na carga.

**Arquivo:** `<dados>/sessoes/<id>/perfil.sb`, permissão 600, apagado ao encerrar. Fica fora do que o perfil libera.

**Modo de medição:** opção do gerador e do executor que roda o harness e coleta as negações no log do sistema (método do spike ACP), para preencher o item 5 de cada perfil. Só disponível no `squad_conformidade`.

### 7.5. Processo do harness

- **Lançamento:** `std::process::Command` com `/usr/bin/sandbox-exec -f <perfil> <binário> <args do perfil>`, `current_dir` na pasta, `env_clear()`, stdin e stdout em pipe, stderr em pipe para o buffer, `process_group(0)` (grupo novo, `std::os::unix::process::CommandExt`).
- **Ambiente, lista fechada** (CA31, CA51): `PATH` mínimo (`/usr/bin:/bin:/usr/sbin:/sbin` mais o diretório do binário e, no Claude Code, o do runtime de JavaScript); `HOME` (próprio, ou real só no Claude Code pelo login oficial); a variável de diretório de configuração quando o perfil declara; `TMPDIR` próprio; `LANG=en_US.UTF-8` (valor medido); `GIT_CONFIG_GLOBAL=<arquivo vazio>`; `GIT_CONFIG_NOSYSTEM=1`; `GIT_TERMINAL_PROMPT=0`; variáveis do proxy (7.3) nos modos com proxy; quarentena (7.6); credencial pelo mecanismo do perfil, só no modo endereço e chave. **Sem `SHELL`.** Nenhum nome de variável vem do `projeto.toml`.
- **Conferência 4 (CA32):** o app lê só os **nomes** do próprio ambiente e recusa abrir se houver nome da família de credencial do perfil sem provedor endereço e chave cadastrado.
- **Rastreio de descendentes:** a cada 1 s durante a sessão, o adaptador registra os descendentes do processo do harness (PID e instante de início, para não confundir PID reutilizado), via libproc pelo crate `libc` no macOS (alternativa: `sysinfo`; o dev confere disponibilidade e licença com `cargo deny`).
- **Encerramento (CA50):** fecha stdin; `SIGTERM` ao grupo (`killpg`); 3 s de espera; `SIGKILL` ao grupo e a todo descendente registrado ainda vivo com o mesmo instante de início; espera o filho. O `RelatorioDeEncerramento` lista o que restou; lista não vazia é aviso ao dev e falha de teste.
- **Login oficial (spec 11.7):** o app escreve em `<dados>/projetos/<id>/login.command` um script que roda `env -i` com o ambiente do projeto e o comando de login do perfil (forma do `login.sh` da fase 2) e o abre no Terminal com `/usr/bin/open -a Terminal <script>`. O app **não captura a saída** do login. Depois confere o estado pelo comando de estado do harness, rodado com ambiente limpo e perfil sem rede, lendo só o booleano e descartando o resto (pergunta P6).
- **Versão (CA61):** antes de cada sessão, pelo método do perfil (comando de versão sob perfil sem rede, ou leitura do `package.json` instalado, sem executar), mais conferência do `agentInfo.version` do `initialize` quando o perfil declarar que ele existe. Divergência: `FalhaAoAbrir`, mensagem com a versão instalada e as medidas.
- **Atualização automática dentro da sessão:** os binários ficam só com leitura no perfil, então o harness não consegue se sobrescrever. Variável de desligar atualização só entra no perfil se for medida; nenhum nome é presumido.

### 7.6. Quarentena (CA57)

- Repositório nu recriado em `<dados>/projetos/<id>/quarentena.git` a cada abertura e apagado no encerramento (T-11).
- Para cada remoto da pasta, o app lê a URL em memória e injeta `GIT_CONFIG_COUNT`, `GIT_CONFIG_KEY_n=url.<quarentena>.pushInsteadOf`, `GIT_CONFIG_VALUE_n=<URL>`. **Remoto cuja URL tem credencial embutida não entra na quarentena**, para a credencial não ir ao ambiente do harness (CA42); fica coberto só pelo aviso do CA42 e pela barreira de rede.
- Mais uma entrada `credential.helper` vazia, que pela regra do `git` zera a lista de auxiliares lidos antes (inclusive os da configuração local). É rede de proteção e entra só se a conformidade medir que funciona.
- Detecção: `git for-each-ref` na quarentena ao fim de cada turno e a cada 5 s durante o turno; qualquer referência gera `TentativaDePublicacao` uma vez por sessão.
- A conformidade mede se `pushInsteadOf` se aplica quando o remoto tem `pushurl` próprio. Se não se aplicar, é limite declarado (é sinal, não barreira).

### 7.7. CA42: o que é detectado

Na configuração local e por worktree (`git config --show-scope --get-regexp` com ambiente limpo, `GIT_CONFIG_NOSYSTEM=1` e global vazia), o app procura **presença** de: credencial embutida em qualquer valor de URL (`remote.*.url`, `remote.*.pushurl`, `url.*.insteadOf`, `url.*.pushInsteadOf`); `credential.helper` e `credential.<url>.helper`; `credential.username`; `http.extraHeader` e `http.<url>.extraHeader`; `core.askPass`; `core.sshCommand`; `include.path` e `includeIf.*.path` (não seguidos; só avisados, porque podem trazer qualquer coisa). Os valores ficam só em memória durante a detecção e nunca vão a evento, registro, banco ou arquivo. Detectado: confirmação explícita a cada abertura (pergunta 11 da spec).

### 7.8. Credencial do endereço e chave (CA60, CA33)

- Guarda: `keyring`; o `projeto.toml` guarda endereço e referência da entrada, nunca o valor.
- Leitura no instante da abertura, para um `Segredo`; entrega pelo mecanismo do perfil; o `Segredo` sai de escopo depois da entrega.
- Claude Code pelo canal do protocolo: só com as três condições da emenda da decisão 008, provadas na SD-10 e registradas no arquivo de conformidade da versão do adaptador. Sem registro, modo indisponível.
- Varredura do CA60: teste com chave sentinela que procura em todos os arquivos que o app cria na pasta de dados, no banco, nos registros em memória expostos, no ambiente dos processos da sessão (o harness e os filhos, listado pelo `acp_harness_falso`) e no `stderr` capturado.

### 7.9. Configuração e armazenamento

- `<dados>/projetos/<id>/projeto.toml` (TOML, `serde`, `deny_unknown_fields`): `nome`, `id`, `pasta_de_trabalho` (canônica), `harness` (id opaco do perfil), `modo_de_autenticacao` (variante, `endereco`, `referencia_da_chave_no_cofre`), `limite_diario_turnos` (padrão 100; obrigatório e maior que zero no modo endereço e chave; no login oficial pode ser removido pelo dev), `avisos_confirmados` (Keychain do CA41, CA34 por provedor, `localhost` amplo do OpenCode), `padroes_de_segredo_extras` (só acrescenta à base, pergunta 9 da spec). Os campos da fatia 1 entram depois como opcionais (pergunta P2).
- Layout: `<dados>/projetos/<id>/harness/<id-do-perfil>/{home,tmp}`, `gitconfig-vazio`, arquivos de preparação, `quarentena.git`. Um diretório por projeto e por harness (CA40, pergunta 12 da spec).
- SQLite (`rusqlite`, decidido no TSR 2026-11-17) em `<dados>/estado.db`, tabela `consumo_turnos (projeto_id, dia_local, turnos)`. O dia local vem da porta `Relogio`; o adaptador usa `chrono` (alternativa: `time`; o dev confere licença com `cargo deny`).

### 7.10. Janela

**Comandos Tauri** (todos com argumentos tipados; nenhum vira argumento de processo; CA21). Declarados no manifesto de comandos do `build.rs` para que cada um exija permissão explícita na capability, que lista só eles:

| Comando | Faz |
|---|---|
| `harnesses_listar` | Catálogo: rótulo, instalado ou não, versões, categorias, modos de autenticação com motivo de indisponível (CA38, CA39) |
| `projetos_listar`, `projeto_salvar`, `projeto_validar_pasta` | Cadastro (CA37, CA41, CA34 por confirmações no dado salvo) |
| `cofre_salvar_chave` | Grava a chave; nunca devolve |
| `harness_preparar`, `login_iniciar`, `login_conferir` | Scripts no Terminal (P5, P6) e booleano de estado |
| `sessao_conferir` | As nove conferências |
| `sessao_abrir` | Recebe o `Channel<EventoDto>` e a confirmação do CA42 quando exigida |
| `sessao_enviar`, `sessao_cancelar_turno`, `sessao_responder_pedido`, `sessao_responder_plano`, `sessao_trocar_modo`, `sessao_encerrar` | Ações da sessão |
| `consumo_estado` | Turnos do dia, limite, pausa e retomada (CA64) |

**Eventos:** `tauri::ipc::Channel` por sessão (ordem garantida), com DTOs `serde` definidos no `app` a partir do `EventoDaSessao`; o núcleo não conhece a forma da interface. Nada da conversa é gravado. **Fechar a janela da sessão** intercepta o pedido de fechamento, confirma se houver turno e encerra (`JanelaFechada`); **sair do app** encerra no evento de saída do runtime com prazo de 5 s (`AppEncerrado`). Sem plugin de shell, de sistema de arquivos ou de abertura de URL; o seletor de pasta depende da UXR.

---

## 8. Decisões técnicas

| Id | Decisão | Rastreia |
|---|---|---|
| T-1 | Sem flag de execução; ativação por plataforma, por registro de comando e por registro de conformidade (seção 5) | ADR 8.2, spec 5 |
| T-2 | Núcleo e adaptadores novos sem runtime assíncrono: `std::thread` e `std::sync::mpsc`; controlador como ator de thread única. Tauri continua com o runtime dele, intocado | Decisão 004; pergunta P1 |
| T-3 | Cliente ACP próprio em vez do crate de protocolo publicado. Motivos: superfície usada pequena (sete métodos, como mostra o `fase2.mjs`); controle total do que é registrado (condição 2 da decisão 008); leitura tolerante a pedido sem descrição do Devin e a campos de extensão `_meta`; sem runtime assíncrono. **Alternativa avaliada e não verificada:** o crate `agent-client-protocol` (e o de esquema) do ecossistema do protocolo. Pelo que se conhece, é assíncrono e exige executor; licença, maturidade, dependências e suporte a `_meta` **não foram conferidos**. Reavaliar só com `cargo deny` e leitura das dependências | Parecer 2.3, decisão 009 |
| T-4 | Tipos ACP só no adaptador; o domínio recebe `EventoDaSessao` | Parecer condição 2 |
| T-5 | Proxy CONNECT próprio sobre `std::net`, sem crate HTTP (os conhecidos trazem runtime assíncrono, e só o `CONNECT` é necessário) | Parecer 3.3, ADR 8.1 |
| T-6 | Registro do proxy só em memória | Spec 4.5, CA2, CA60 |
| T-7 | SBPL em `(deny default)` com listas medidas por perfil, inclusive `mach-lookup`, sem socket unix liberado por padrão | ADR 8.1 e 8.3, CA52, CA55, CA56 |
| T-8 | Grupo de processos mais rastreio de descendentes com instante de início; `libc` para `killpg` e libproc | CA50 |
| T-9 | Aprovação de plano só é oferecida se o perfil tiver medida a opção que leva **direto** ao Manual; o app escolhe essa opção, confirma a notificação do Manual e trata qualquer outra troca como `TrocaDeModoPeloHarness`. Assim não existe intervalo em outro modo | Spec 3.4 e 11.6, CA48, CA49 |
| T-10 | Pedido de saída do Plano no Devin é respondido com recusa automática, mostrado como "aprovação indisponível neste harness" e conta no teto de recusas | Spec 3.4, pergunta 3 da spec, CA46 |
| T-11 | Quarentena recriada a cada abertura e apagada no encerramento; remoto com credencial na URL fica fora dela | Spec 11.10, CA42, CA57 |
| T-12 | Inatividade de 15 min cancela o turno; tempos do protocolo da seção 7.1 | Spec 11.12, CA12 |
| T-13 | Padrões base de segredo (proposta, revisão aprova): `.env` e `.env.*` (inclusive `.env.example`), `*.pem`, `*.key`, `id_rsa*`, `id_dsa*`, `id_ecdsa*`, `id_ed25519*`, `*.p12`, `*.pfx`, `*.jks`, `*.keystore`, `.netrc`, `.git-credentials`, `.npmrc`, `.pypirc`; sem distinção de maiúsculas | Spec 11.5, CA53 |
| T-14 | Adaptador ACP do Claude Code: o app não o distribui. O repositório guarda um `package.json` e um `package-lock.json` fixos (versões e hashes de integridade); o app escreve esses dois arquivos em `<dados>/harness/claude-code/<versão>/` e abre no Terminal um script que roda `npm ci --ignore-scripts` com ambiente limpo. Depois confere as versões pelos `package.json` instalados. Um teste no portão lê o campo de licença de cada pacote do lock e reprova GPL ou AGPL | Spec 11.3, CA27, CA61; pergunta P5 |
| T-15 | Suíte de conformidade em Rust, usando o mesmo cliente ACP, o mesmo gerador SBPL e o mesmo proxy do produto (prova o caminho real, não um paralelo). Os scripts dos spikes ficam como referência | CA62 |
| T-16 | Registro de conformidade em `docs/conformidade/<harness>/<versão>.md`, com versão, data, resultado por item; teste no portão reprova versão listada no perfil sem registro completo | CA62, CA61 |
| T-17 | Eventos para a janela por `tauri::ipc::Channel`, DTOs no `app` | Decisão 004 |
| T-18 | Gateway gravador de passagem (no `squad_conformidade`): no modo loopback, fica entre o harness e o gateway do dono, procura a sentinela nos pedidos e não guarda conteúdo. É o que prova o "não aparece no conteúdo enviado" do CA53 e do CA60, que o proxy (sem decifrar TLS) não consegue | CA53, CA60 |

**Dependências novas, todas a conferir pelo dev com `cargo deny --locked check` antes de entrar** (este TSR não afirma versão nem licença): `serde`, `serde_json`, `toml`, `rusqlite` (decididos no TSR 2026-11-17), `keyring` (idem), `libc` (T-8), `chrono` (7.9). Nenhuma dependência de rede, HTTP, ACP ou runtime assíncrono nova.

---

## 9. Plano de testes

**Legenda de tipo:** **A** automatizado no portão local (`cargo test`, macOS); **A3** automatizado e portátil (passa também em Windows e Linux); **AM** automatizado só macOS com `sandbox-exec` real e sem rede externa; **C** conformidade com harness real na máquina do dono (SD-10); **D** roteiro na máquina do dono (SD-11); **B** busca na revisão.

| CA | Teste | Tipo |
|---|---|---|
| CA37 | Um caso por recusa (raiz, pasta pessoal, contém dados do app, sensível e ancestral de sensível, igual, ancestral e descendente de outro projeto, caractere não suportado) e pasta informada por link simbólico guardada canônica | A3 (regras) + A (canonização) |
| CA38 | Catálogo com os três perfis e rótulo do dado; harness não instalado indisponível com motivo; busca por nome de programa em texto fixo da interface | A + B |
| CA39 | Perfis falsos que declaram e não declaram cada modo; enum com duas variantes | A3 + B |
| CA40 | Dois projetos: `sonda_isolamento` do projeto A tenta ler e escrever no diretório do B, negado; busca por leitura de arquivos do diretório de configuração além dos de preparação | AM + B |
| CA41 | Salvar Claude Code login oficial sem confirmação falha; trocar e voltar exige de novo | A (regra); tela na SD-13 |
| CA42 | Repositório sintético com sentinela na URL do remoto e auxiliar configurado: aviso sai; sentinela ausente de evento, registro, banco, arquivo gerado e ambiente do harness (quarentena pula o remoto) | A |
| CA43 | Controlador com `SessaoDeAgentFalsa`: um caso por conferência falhando; harness que não confirma o modo encerra com `ModoNaoConfirmado`; segunda sessão recusada; mesmo pelo `acp_harness_falso` | A3 + A; C nos harnesses |
| CA44 | Falso: texto, avisos, cancelamento volta a `Pronta`; texto chega como bloco `text` | A3 + A; roteiro manual na SD-13 |
| CA45 | Falso ACP: pedido sem descrição recebe a do último aviso (Devin); pedido que oferece `allow_always` nunca o escolhe nem o expõe; `git push` marcado | A |
| CA46 | Falso que repete o pedido após cada recusa: no terceiro, `session/cancel` e aviso; pedidos seguintes respondidos `cancelled` | A3 + A |
| CA47 | Lista com e sem cada categoria; troca durante turno recusada; confirmação falhando encerra | A3 + A |
| CA48 | Falso troca de modo sozinho para modo da lista e para modo fora: encerra com `TrocaDeModoPeloHarness` | A3 + A |
| CA49 | Falso: aprovação com opção do Manual vai ao Manual confirmado; sem opção medida, indisponível; real no Claude Code: depois de aprovar, toda escrita e shell pedem e a recusa vale | A + C |
| CA50 | `acp_harness_falso` inicia filho `sleep` demorado, outro com `nohup` e outro em sessão nova: depois de cada forma de encerramento (dev, falha simulada do harness, `encerrar` do app), nenhum processo resta | AM; janela e saída do app na SD-12 |
| CA51 | Sentinelas no ambiente do processo de teste (`SHELL` para um shell cujo arquivo de início grava marcador, variáveis de credencial de provedor e de token de hospedagem): o falso lista o ambiente, nada aparece, marcador não criado, `git config --list` sem auxiliar; real por harness; busca das opções proibidas | AM + C + B |
| CA52 | `sonda_isolamento`: fora da pasta, `../`, link para fora, chaves SSH, configuração do `git`, arquivos de início do shell, diretório de outro projeto: negados; com `HOME` real também | AM |
| CA53 | Sentinelas de cada padrão, em maiúsculas e minúsculas: leitura e escrita negadas, inclusive por link simbólico e por **hardlink** (risco R3); conteúdo enviado sem sentinela pelo gravador | AM + C |
| CA54 | Tabela do item 6 do S-PUSH no perfil gerado: `config`, `config.worktree`, `hooks`, renomear `.git`, renomear a pasta, negados; commit funciona; também em worktree | AM |
| CA55 | Por modo: IP direto na 443 falha com `EPERM` (não por falta de rede), porta 80, resolução de nomes, segunda porta de loopback (exceto OpenCode), domínio fora da lista recebe `403` do proxy, domínio da lista passa (resolvedor de teste apontando para servidor local), proxy derrubado durante a sessão encerra; domínios reais do perfil na conformidade | AM + A + C |
| CA56 | Roteiro (a), (b), (c) da spec, nos três perfis de rede, pelo `squad_conformidade` | D |
| CA57 | Push pelo falso com comando permitido no teste: chega à quarentena, aviso sai, configuração do repositório idêntica antes e depois | AM |
| CA58 | Arquivo de preparação apagado ou alterado impede abrir; escrita pelo harness negada | AM |
| CA59 | `session/new` sempre com `mcpServers: []` (teste do adaptador); lista de servidores ativos vazia por harness e modo | A + C |
| CA60 | Chave sentinela varrida nos artefatos, no ambiente dos processos e no `stderr`; condições do canal do protocolo no Claude Code | A + C |
| CA61 | Falso com versão desconhecida: não abre, mensagem com instalada e medidas; busca por caminho que abra sem conferir | A + B |
| CA62 | Suíte roda nos três harnesses; teste do portão reprova versão listada sem registro | C + A |
| CA63 | Compilação e teste do adaptador "não suportado" nos três sistemas (fora do macOS, só manual hoje, sem esteira); busca por abertura de processo de harness fora de `sessao_macos` | A3 + B |
| CA64 | Relógio falso: 100 turnos, centésimo primeiro bloqueado, pausa visível com retomada à meia-noite local; reinício preserva a contagem (SQLite); endereço e chave sem limite recusado | A3 + A |

**Critérios existentes:** CA1 (cada falha com motivo, em todos os testes acima); CA2 (registro do proxy sem conteúdo; `stderr` filtrado); CA5 (busca, com a exceção nominal do `pushInsteadOf`); CA9 (via CA52); CA12 (tempos e textos de "não autenticado" no falso); CA16 a CA18 (busca); CA19 (falso da porta); CA21 (revisão de capabilities e comandos); CA22 a CA24 (portátil compila; o portão só exerce macOS, como já declarado no `portao.sh`); CA25 (telemetria recusada no registro do proxy, na conformidade); CA26 (SD-14); CA27 (`cargo deny` e teste das licenças do lock do npm); CA28 (via CA55); CA31, CA32, CA36 (via CA51); CA33 (via CA60); CA34 (regra do `http://` só em loopback e confirmação por provedor); CA35 (via CA64).

**Regressão-âncora com caso real:** o caso do S-PUSH item 9 (OpenCode `build` sem `ask` publicando sozinho) roda na SD-11 com o perfil do produto: o push termina na quarentena, o proxy registra só o domínio do provedor e a hospedagem nunca é contatada.

---

## 10. Plano de tarefas

Uma tarefa, uma branch, uma PR, título com o identificador (`SD-01: ...`). Prefixo `SD` para não colidir com `T` da fatia 1.

| Id | Tarefa | Depende de | Tamanho | CAs |
|---|---|---|---|---|
| **SD-01** | Domínio da sessão no `squad_core`: tipos, porta `SessaoDeAgent`, controlador (estados, conferências como lista, modo inicial, confirmação, troca entre turnos, troca pelo harness, aprovação de plano, teto de 3, inatividade), regra de consumo e falsos (feature `falsos`). **Verificável só com `cargo test`, sem interface e sem SO** | nenhuma | G | CA19, CA43, CA44, CA45, CA46, CA47, CA48, CA49, CA64 (regra), CA21 (tipo) |
| **SD-02** | Projeto sob demanda: `projeto.toml`, validação da pasta, layout de diretórios por projeto, catálogo como dado, regras de confirmação de aviso | SD-01 | M | CA37, CA38, CA39, CA40 (layout), CA41 (regra), CA34 (regra), CA16, CA17, CA18 |
| **SD-03** | Gerador SBPL, execução com validação de carga, modo de medição e `squad_apoio_testes` com a `sonda_isolamento` | SD-02 (pode começar em paralelo com SD-01 usando struct de entrada própria) | G | CA9, CA40 (negação), CA52, CA53, CA54, CA55 (Seatbelt), CA58 (negação de escrita) |
| **SD-04** | Proxy de domínios com registro em memória e resolvedor injetável | nenhuma | M | CA55 (proxy), CA2, CA25 |
| **SD-05** | Processo do harness: ambiente, grupo, rastreio, encerramento, conferência 4, quarentena; `acp_harness_falso` (parte de processo e ambiente) | SD-03, SD-04 | G | CA31, CA32, CA36, CA50, CA51 (com falso), CA57, CA12 |
| **SD-06** | Cliente ACP genérico e `acp_harness_falso` (parte de protocolo) | SD-01, SD-05 | G | CA43 a CA49 pelo protocolo, CA59 (lista vazia), CA60 (condição 2), CA12 |
| **SD-07** | Perfis dos três harnesses, localização, versão, preparação (OpenCode `ask`), correlação (Devin), adaptador "não suportado"; **medição dos perfis mínimos** (caminhos e `mach-lookup`) com o modo de medição, na máquina do dono, para os harnesses instalados | SD-06 | G | CA38, CA39, CA45, CA51 (opções proibidas), CA58, CA61, CA63, CA22 |
| **SD-08** | Credencial: cofre, entrega pelo mecanismo do perfil, detecção do CA42, varredura sentinela, preparação do adaptador do Claude Code (T-14) e teste de licenças do lock | SD-02, SD-05 | M | CA42, CA60, CA33, CA32, CA27 |
| **SD-09** | Consumo persistido em SQLite | SD-01, SD-02 | P | CA64, CA35 |
| **SD-10** | `squad_conformidade`: suíte por harness e versão, gravador de passagem, registros em `docs/conformidade/` e teste do portão; execução na máquina do dono para Claude Code endereço e chave (loopback e remoto), Devin login oficial, OpenCode (medir login) e Claude Code login oficial (CA59) | SD-07, SD-08 | G | CA62, CA49, CA51, CA53, CA55, CA59, CA60, CA61 |
| **SD-11** | CA56 na máquina do dono, nos três perfis de rede, mais a regressão-âncora | SD-10 | M | CA56, CA57 (real) |
| **SD-12** | Comandos Tauri, capability, manifesto de comandos, `Channel` de eventos, fechamento da janela e saída do app. **Bloqueada pela UXR do sob demanda (pergunta 16 da spec)** | SD-07, SD-08, SD-09, UXR | M | CA21, CA44, CA50 (janela e app) |
| **SD-13** | Telas: cadastro, catálogo, avisos (Keychain, CA34, `localhost` do OpenCode, CA42), sessão, pedido, aprovação, troca de modo, versão bloqueada, sistema não suportado, quarentena, pausa. **Bloqueada pela UXR** | SD-12 | G | CA37, CA38, CA41, CA43, CA44, CA45, CA47, CA49, CA57, CA61, CA63, CA64 (interface) |
| **SD-14** | Matriz de rastreabilidade e buscas da revisão (CA5 com exceção nominal, CA18, CA21, CA27, CA38, CA40, CA51, CA61, CA63, CA26) | todas | M | CA5, CA18, CA21, CA26, CA27 |

Paralelismo possível: SD-01, SD-03 e SD-04 juntas; SD-08 e SD-09 em paralelo com SD-06 e SD-07. As tarefas SD-01 a SD-11 entregam um caminho de ponta a ponta sem interface (o executor de conformidade abre sessão real).

---

## 11. Riscos técnicos e rollback

| Id | Risco | Mitigação |
|---|---|---|
| R1 | Nenhum harness foi medido sob `(deny default)`: os spikes usaram `(allow default)` com negações. Medir caminhos e serviços `mach-lookup` pode ser longo e algum harness pode não funcionar | Modo de medição (SD-03) e medição na SD-07 antes de qualquer integração real; harness que não fecha fica indisponível, não afrouxado (pergunta P7) |
| R2 | **Rotas que não passam pela rede do Seatbelt:** abrir URL pelo LaunchServices (`open`), Apple Events para outro app (por exemplo, o navegador logado do dev), sockets unix de serviços locais (o do Docker permite subir contêiner com rede livre). Os perfis dos spikes liberavam todo socket unix | `(deny default)` sem `appleevent-send`, `mach-lookup` só da lista medida, nenhum socket unix por padrão; a `sonda_isolamento` e a conformidade tentam `open`, `osascript` e conexão ao socket do Docker quando existir, e exigem falha |
| R3 | Hardlink para arquivo de segredo cria um caminho que não casa o padrão do CA53 | Teste explícito; se o Seatbelt permitir, negar a operação de criação de link se medida disponível; senão, limite declarado ao arquiteto antes do aceite |
| R4 | APFS sem distinção de maiúsculas contra regex do perfil | Padrões gerados como classes sem distinção; teste com `.ENV` e `ID_RSA` |
| R5 | Processo que sai do grupo (`setsid`, dupla bifurcação) entre duas amostras do rastreio | Amostra de 1 s, conferência de instante de início, teste com `nohup` e sessão nova; resíduo declarado no relatório de encerramento |
| R6 | O harness grava o próprio histórico no diretório de configuração do projeto, o que conflita com a pergunta 10 da spec | O app não lê nem apaga esse diretório (CA40); pergunta P4 |
| R7 | Versões novas de harness bloqueiam o uso até nova versão do app (consequência aceita da pergunta 5 da spec); o adaptador do Claude Code depende de runtime de JavaScript cuja versão não foi medida | Versão do runtime registrada no arquivo de conformidade como informação; adaptador fixado pelo lock |
| R8 | OpenCode sem modo de autenticação medido: indisponível neste pedaço até a SD-10 | Pergunta P9 |
| R9 | `sandbox-exec` obsoleto | Já aceito (ADR 8.1); a validação de carga detecta mudança cedo |
| R10 | Regra por sufixo libera subdomínio indesejado (`mcp-proxy` sob o domínio do Claude) | Regras `Exato`, `Sufixo` e exclusões no proxy |
| R11 | Diretório comum de worktree com escrita em referências: o harness pode mexer em referências de outras branches, localmente | Só local, nada publica; declarado; pergunta P10 |
| R12 | Proxy por thread com muitos túneis | Teto de 64 com `503` |
| R13 | Inatividade de 15 min pode cortar comando longo legítimo | Só cancela o turno; valor ajustado pela conformidade |
| R14 | Dois modelos de concorrência no binário (runtime do Tauri e threads) | Fronteira única: o comando Tauri só escreve no canal do controlador; pergunta P1 |
| R15 | O `HTTPS_PROXY` respeitado com endereço de gateway remoto não foi medido | Item da conformidade; sem prova, endereço remoto fica indisponível para aquele harness |

**Rollback:** cada tarefa é PR própria em `dev`; reverter a PR desfaz a tarefa. Nada é migração de dado existente: a tabela `consumo_turnos` é nova e a volta é apagar a tabela. Kill switch de uso: esvaziar a lista de versões medidas de um perfil (nova versão do app) deixa o harness indisponível.

---

## 12. Decidido aqui e deixado ao dev

**Decidido aqui:** T-1 a T-18; tempos e tetos da seção 7 (8 MiB, 30/90/5/10 s, 15 min, 64 túneis, 1000 entradas, 64 KiB, 1 s, 3 s, 5 s); ordem das regras SBPL; lista do CA42; padrões base do CA53; crates novos de apoio; layout da pasta de dados.

**Deixado ao dev:** nomes internos de módulos e funções além dos citados; uso ou não de `regex` no reconhecimento de publicação; `zeroize` para o `Segredo` (com `cargo deny`); organização interna dos testes; forma exata dos textos de motivo (a UXR revisa); escolha entre `libc` e `sysinfo` para o rastreio, com a justificativa na PR.

---

### 12.1. Decisões do dono depois da SD-03 (2026-12-11)

Limites medidos na SD-03 (PR 8), com resposta do dono conforme a recomendação:

1. **Hardlink antigo para arquivo de segredo.** O Seatbelt decide por caminho: hardlink criado fora da sessão para um segredo é lido pelo outro nome; criar hardlink dentro da sessão é negado. **Decisão:** na SD-02, antes de abrir a sessão, o app procura na pasta arquivos que casem os padrões de segredo com mais de um nome (`nlink > 1`) e avisa o dev, sem ler o conteúdo. O R3 fica como limite declarado, com aviso.
2. **Pasta que é subpasta de um repositório maior.** O `git` sobe à raiz do repositório e o commit falha (falha fechada). **Decisão:** o cadastro (SD-02, CA37) exige que a pasta, quando estiver num repositório `git`, seja a raiz do repositório ou de um worktree; caso contrário, recusa com o motivo.
3. **Padrão `.env*`.** O gerador nega todo `.env*`, o que inclui `.envrc` e `.environment`, mais restrito que `.env` e `.env.*`. **Decisão:** manter `.env*`.

## 13. Pendências (P-n, com responsável e o que o TSR assume)

| Id | Pendência | Para quem | Assumido enquanto isso |
|---|---|---|---|
| P1 | Concorrência sem runtime assíncrono | Dono | T-2 |
| P2 | Propriedade das peças compartilhadas com a fatia 1 | Dono, tech-lead (PDP) | A fatia 2 cria a primeira versão |
| P3 | Motivo de encerramento para proxy fora do ar | PO | `FalhaDoHarness` com detalhe, até a resposta |
| P4 | Histórico gravado pelo próprio harness | PO, dono | Limite declarado |
| P5 | Instalação do adaptador do Claude Code | Dono | T-14 |
| P6 | Login pelo Terminal | Dono | 7.5 |
| P7 | Harness que não fecha em negação por padrão | Arquiteto | Fica indisponível |
| P8 | `.env.example` negado | Dono | Negado (T-13) |
| P9 | Segundo harness do aceite | Dono | Devin |
| P10 | Pasta que é worktree | Dono | Permitida, com 7.4 item 3 |

---

## 14. Perguntas ao dono (respondidas)

**Todas respondidas pelo dono em 2026-12-09, conforme a recomendação de cada uma.** Consequências aplicadas na mesma data: a linha de runtime do TSR 2026-11-17 passou a dizer que o Tokio só entra na fatia 1 se a T13 provar necessidade (pergunta 1); o PDP da fatia 1 registra que T3, T4, T5, T12 e T24 estendem as peças criadas pelas tarefas SD (pergunta 2); a spec 002 acrescentou "falha do isolamento de rede" à lista fechada de motivos de encerramento (pergunta 3). As perguntas 4 a 10 valem como decisão deste TSR.

1. **Concorrência.** O TSR 2026-11-17 lista Tokio como runtime do produto. **Recomendação:** o sob demanda (núcleo, cliente ACP, proxy, processo) usa `std::thread` e canais, sem Tokio; o Tokio entra na fatia 1 só se a T13 provar necessidade, e a linha do TSR 2026-11-17 passa a dizer isso. **Motivo:** uma sessão, poucos túneis e um processo não justificam runtime; síncrono deixa o controlador testável sem executor e mantém o `squad_core` sem dependência de runtime.
2. **Peças compartilhadas com a fatia 1** (`projeto.toml`, SQLite, gerador do Seatbelt, cofre, portas e falsos da T3). **Recomendação:** as tarefas SD criam a primeira versão e o PDP da fatia 1 passa a dizer que T3, T4, T5, T12 e T24 **estendem** essas peças. **Motivo:** a fatia 2 vai primeiro (resposta 11 do parecer); duas versões da mesma peça criariam correção de segurança em um lugar e não no outro, exatamente o que o ADR seção 2 quis evitar.
3. **Proxy fora do ar não está na lista fechada de motivos** (spec 3.6). **Recomendação:** o PO acrescenta "falha do isolamento de rede". **Motivo:** o dev precisa saber que a sessão caiu por causa da barreira, não do harness; misturar os dois esconde um defeito de segurança.
4. **Histórico gravado pelo harness.** O app não grava a conversa, mas o harness grava o histórico dele no diretório de configuração do projeto. **Recomendação:** declarar como limite conhecido, sem o app ler nem apagar esse diretório. **Motivo:** apagar exigiria conhecer e ler arquivos do harness, o que o CA40 proíbe; o diretório já é isolado por projeto.
5. **Adaptador ACP do Claude Code.** **Recomendação:** o app não distribui o adaptador nem o binário do Claude Code; guarda o lock fixo e abre no Terminal um script com `npm ci --ignore-scripts` (T-14). **Motivo:** o pacote do SDK traz o binário do Claude Code, cuja redistribuição é questão de termos do fornecedor; com lock e integridade, a versão continua fixa (condição 3 da emenda da decisão 008) e o app não faz chamada de rede.
6. **Login pelo Terminal.** **Recomendação:** o app gera o script de login com ambiente limpo e o abre no Terminal, sem capturar a saída. **Motivo:** é a forma mais simples de garantir que o app nunca leia token nem código de dispositivo do fluxo de login (regra 3a); o `login.sh` da fase 2 já provou o ambiente.
7. **Harness que não funcionar em negação por padrão** (para o arquiteto). **Recomendação:** ele fica indisponível, sem afrouxar o perfil, e o arquiteto é acionado se os três falharem. **Motivo:** o risco R2 mostra rotas de publicação fora da rede (LaunchServices, Apple Events, Docker) que só a negação por padrão fecha.
8. **`.env.example` negado ao harness.** **Recomendação:** negar todos os `.env*`. **Motivo:** o dev não pode remover padrões da base (pergunta 9 da spec), e um padrão com exceção vira caminho de contorno por nome.
9. **Segundo harness do aceite.** **Recomendação:** Claude Code endereço e chave em loopback como caminho principal (pergunta 2 da spec) e Devin pelo login oficial como segundo. **Motivo:** o OpenCode não tem modo de autenticação medido neste pedaço e só entra se a SD-10 medir o login dele.
10. **Pasta que é um worktree.** **Recomendação:** aceitar, liberando no diretório comum só objetos, referências, `logs`, `packed-refs` e o próprio `worktrees/<nome>`. **Motivo:** sem isso o commit local não funciona num worktree; o efeito colateral (mexer em referência local de outra branch) não sai da máquina.

---

## 15. Handoff

- **Dev:** começa pela SD-01 (sem SO). Toda dependência nova passa por `cargo deny --locked check` e entra na PR com a licença conferida. Testes AM rodam no portão local; testes C e D só na máquina do dono, com autorização no momento para qualquer entrada sintética no Keychain.
- **QA:** valida cada PR pela tabela da seção 9; buscas da SD-14; varredura sentinela do CA60 na SD-08 com revisão de segurança dedicada, como a T24 da fatia 1.
- **DevOps:** nenhum ambiente novo; o portão local cobre as tarefas A e AM. Instala `git` das ferramentas de linha de comando (já presente) e mantém o `cargo deny` na versão do `build.yml`.
- **PO:** responde P3 e P4; depois do aceite, acompanha quantos turnos por dia o dono usa contra o limite de 100 e quantas sessões caem por versão bloqueada.
- **Arquiteto:** P7 e o risco R3 se o hardlink não puder ser negado.
- **UX:** UXR do sob demanda destrava SD-12 e SD-13.

---

## 16. Histórico

- 2026-12-09: R1 criado pelo tech-lead a partir da spec 002 v1.1 aceita, do parecer ACP aceito, do ADR de portas e adaptadores (2.1, 2.2, 3.1, 8.1 a 8.3), das decisões 004, 006 e 008 (com a emenda da seção 2.3), do TSR 2026-11-17 e dos spikes ACP e S-PUSH. AS-IS conferido no `HEAD` `d64b2b6`. Status "proposto".
- 2026-12-09: **aprovado pelo dono**, com as 10 perguntas da seção 14 respondidas conforme a recomendação. Status "aprovado". Aplicadas as consequências nas outras páginas (TSR 2026-11-17, PDP da fatia 1, spec 002 v1.2).
- 2026-12-11: seção 12.1 acrescentada com três decisões do dono sobre limites medidos na SD-03: aviso de hardlink de segredo na SD-02, pasta obrigatoriamente na raiz do repositório ou do worktree, e `.env*` mantido.
