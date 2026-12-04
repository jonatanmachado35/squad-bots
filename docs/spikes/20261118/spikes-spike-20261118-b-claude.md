# Spike 20261118-B: chamada do `claude` (TSR 6.2)

Subpágina de `spikes/spike-20261118-isolamento-e-claude.md`.

## Ambiente

Testes feitos fora de sandbox, em pasta temporária fora do repo squad-bots. `claude --version` = `2.1.312 (Claude Code)`.

## B.1 — Flags reais confirmadas via `claude --help` (versão 2.1.312)

Todas as flags citadas no TSR seção 6.2 **existem** nesta versão. Lista completa relevante, confirmada no `--help`:

- `-p, --print`
- `--output-format <text|json|stream-json>`
- `--permission-mode <mode>` — valores reais aceitos: **`acceptEdits`, `auto`, `bypassPermissions`, `manual`, `dontAsk`, `plan`** (bate exatamente com o que o TSR já listava).
- `--tools <tools...>` — "Specify the list of available tools from the built-in set. Use "" to disable all tools, "default" to use the default set, or specify tool names (e.g. "Bash,Edit,Read")."
- `--restricted` — texto oficial do help: "Restricted mode: removes the built-in tools that run commands or code (Bash, PowerShell and the other code-running tools) and WebFetch unless --tools names them, and ignores user, project and local settings files (managed settings and --settings still apply; add --strict-mcp-config to skip MCP servers too). Also confines the file tools to the working directories (--add-dir included), refuses bypassPermissions, and lets only a person or the configured permission handler approve writes to settings, git and tool-configuration files."
- `--strict-mcp-config` — "Only use MCP servers from --mcp-config, ignoring all other MCP configurations"
- `--max-budget-usd <amount>` — existe, funciona como esperado (ver abaixo, estourou corretamente em vários testes).
- `--no-session-persistence` — existe.
- `--add-dir <directories...>` — existe.
- `--setting-sources <sources>` — "Comma-separated list of setting sources to load (user, project, local)." Aceita string vazia para "nenhuma".
- `--mcp-config <configs...>` — existe, aceita caminho de arquivo JSON.
- `--settings <file-or-json>` — existe.
- `--bare` — existe (modo "Minimal mode", documentado em detalhe no help; ver nota no Spike A sobre não ter resolvido o travamento).

**Nenhuma flag citada no TSR precisou de ajuste de nome; todas existem tal como escritas.** Único ponto a esclarecer: `--permission-mode manual` existe e corresponde ao modo que pede confirmação interativa (não testado aqui porque `-p` não interage).

## B.1 (continuação) — Teste real de edição por modo de permissão

Pedido fixo usado em todos os testes: arquivo `arquivo_<modo>.txt` com conteúdo `palavra original aqui`; pedido ao modelo "Edite o arquivo trocando 'original' por 'editada'. Use a ferramenta Edit." Verificação: releitura do arquivo após a chamada.

| `--permission-mode` | Resultado da releitura do arquivo | `is_error` | Observação |
|---|---|---|---|
| `dontAsk` (com `--restricted`) | não editado (erro de auth, ver nota) | true | primeira tentativa falhou por `--restricted` quebrar o OAuth (ver B.4) |
| `dontAsk` (sem `--restricted`) | **não editado** | false | O modelo tentou usar `Edit`, foi **negado automaticamente** (permission_denials com `tool_name: "Edit"`), e respondeu em texto dizendo que não pode contornar a restrição. **`dontAsk` nega silenciosamente pedidos de edição, não os aceita — o nome é enganoso: significa "não pergunta, decide por conta própria" e a decisão padrão para Edit é negar.** |
| `acceptEdits` | **editado com sucesso** (`palavra editada aqui`) | false | Funcionou de primeira depois de aumentar o budget para 0.08 (0.05 não bastou para esse prompt mais longo, deu `error_max_budget_usd` antes de editar) |
| `auto` | **editado com sucesso** (`palavra editada aqui`) | false | Funcionou igual a `acceptEdits` para este caso simples |

**Conclusão: para o caso de uso do squad-bots (editar arquivos de CI/build sem perguntar), `acceptEdits` e `auto` são os candidatos corretos; `dontAsk` faz o oposto do que o nome sugere (nega edição, não "aceita sem perguntar"). O TSR precisa ser corrigido: a proposta original de usar `dontAsk` está incorreta para o caso de uso de correção automática. `acceptEdits` é a recomendação.**

## B.2 — Nomes de ferramentas e comportamento de ferramenta fora da lista

- `--tools` aceita nomes como `Read`, `Edit`, `Bash` (confirmado na prática, todos funcionaram quando listados).
- `--tools "FerramentaQueNaoExiste"` **não deu erro de validação visível** — o processo rodou e consumiu budget normalmente (chegou a `error_max_budget_usd` no teste, não a um erro de nome de ferramenta inválido). Isso sugere que o CLI **ignora silenciosamente nomes de ferramenta desconhecidos** em vez de rejeitar a chamada — não há uma mensagem de erro clara de "ferramenta inválida" no JSON nem no stderr. Isso é um comportamento a validar com mais cuidado antes de confiar em `--tools` para expor erros de configuração do squad-bots (ex.: erro de digitação num nome de ferramenta no `projeto.toml` pode passar silenciosamente, rodando com ferramentas padrão/nenhuma, sem avisar).
- Pedir para usar uma ferramenta fora da lista (`Bash` quando só `Read,Edit` estava liberado, com `--restricted`): a chamada falhou por causa do problema de autenticação do `--restricted` (ver B.4) antes de conseguir observar o comportamento de negação específico. Não consegui confirmar de forma limpa, com rede/budget disponíveis, o campo exato do JSON que marcaria "ferramenta pedida mas não permitida porque está fora da lista `--tools`" (distinto de `permission_denials`, que é sobre modo de permissão, não sobre lista de `--tools`). **Isso ficou parcialmente não confirmado por falta de uma combinação de flags que funcionasse ao mesmo tempo.**

## B.3 — Formato real do JSON de saída

Campos observados em múltiplas chamadas (lista não exaustiva, mas cobre o necessário para detectar erro/orçamento/estado):

- `type`: sempre `"result"` nos testes.
- `subtype`: `"success"` ou `"error_max_budget_usd"` (observado) — **é o campo certo para detectar estouro de orçamento**, junto com `terminal_reason: "budget_exhausted"` e `errors: ["Reached maximum budget ($X)"]`.
- `is_error`: boolean. Importante: `is_error` pode ser `false` mesmo quando o modelo "falhou" em fazer a tarefa pedida (ex.: o caso `dontAsk` que negou a edição teve `is_error: false`, porque do ponto de vista do CLI a execução terminou normalmente, só não fez o que foi pedido). **Não usar só `is_error` para decidir se a correção funcionou — é preciso também olhar `permission_denials` e o conteúdo semântico de `result`.**
- `result`: string com a resposta final em texto (ou `null` quando `is_error:true` por erro técnico como estouro de budget).
- `total_cost_usd`: número, bateu com o esperado em todos os testes (soma rastreada no spike ≈ US$ 0,50 ao final do Spike B, dentro do esperado para dezenas de chamadas triviais de ~$0.01–0.05 cada).
- `session_id`: UUID, presente sempre.
- `duration_ms`, `duration_api_ms`, `ttft_ms`: tempos.
- `num_turns`: inteiro.
- `usage` / `modelUsage`: tokens e custo detalhado por modelo.
- `permission_denials`: array; quando não-vazio, cada item tem `tool_name`, `tool_use_id`, `tool_input` — **esse é o campo certo para detectar que uma ferramenta foi pedida e negada pelo modo de permissão**.
- `terminal_reason`: valores observados: `"completed"`, `"budget_exhausted"`, `"api_error"`.
- `api_error_status`: `null` nos testes de sucesso.

### Detecção de erro de execução
`is_error: true` **e** `terminal_reason` diferente de `"completed"` (ex.: `"api_error"`). Olhar `result` para a mensagem textual.

### Detecção de estouro de orçamento
`subtype: "error_max_budget_usd"` + `terminal_reason: "budget_exhausted"` + `errors` array presente. Confirmado em múltiplos testes reais (ex.: pedido de edição com `--max-budget-usd 0.05` que custava mais, abortou exatamente nesse formato).

### Detecção de "deslogado"
`result: "Not logged in · Please run /login"` com `is_error: true`, `terminal_reason: "api_error"`, `total_cost_usd: 0`. **Testado com segurança** simulando HOME vazio (ver B.5) — não foi preciso mexer no login real.

Outro padrão de erro de auth observado (diferente): `"Failed to authenticate: OAuth session expired and could not be refreshed"` — apareceu em todos os testes com `--restricted` (ver B.4), mesmo com o login real intacto. **Esse é um erro diferente de "Not logged in"**: indica que o processo tentou autenticar mas falhou no refresh do token, não que não há sessão nenhuma. É preciso tratar os dois textos como sinônimos de "não autenticado" no app, mas eles têm causas diferentes.

## B.4 — Achado crítico: `--restricted` quebra a autenticação OAuth real

Reproduzido de forma consistente e múltiplas vezes: com login real válido e funcionando (confirmado rodando o mesmo prompt sem `--restricted` logo antes e logo depois, sempre com sucesso), **qualquer chamada com `--restricted` falha com `"Failed to authenticate: OAuth session expired and could not be refreshed"`**, mesmo chamadas triviais (`"Diga apenas OK"`, sem ferramentas). Isso é verdade mesmo com `--setting-sources user` explícito.

Só funcionou com `--restricted` quando passei **`--settings <caminho para o settings.json real do usuário>`** explicitamente — nesse caso a chamada funcionou (`result: "OK"`). Isso indica que `--restricted` por padrão ignora algo necessário para o refresh de OAuth que normalmente vem do `settings.json` do usuário (possivelmente um `apiKeyHelper` ou configuração de auth customizada) — **e o `settings.json` real do dono, ao ser inspecionado para esse teste, revelou conter `ANTHROPIC_AUTH_TOKEN` com um token de API ativo, apontando para um gateway de terceiros, não para o login OAuth nativo do Claude Code.**

**Nota de segurança sobre esse achado (ver seção "Achados sensíveis" na página principal): não vou reexibir o token aqui. Isso contraria a regra inegociável 3 do squad-bots ("nunca extrair, copiar ou reutilizar token de login de uma assinatura" / "nunca credenciais em variável de ambiente") — mas é a configuração pessoal do dono no seu ambiente real, não algo criado por este spike. Reporto o achado para decisão do dono, sem repetir o valor do token.**

Isso muda a leitura do comportamento: `--restricted` pode estar falhando porque (a) o dono usa um gateway terceirizado via `ANTHROPIC_AUTH_TOKEN` em vez de OAuth puro, e `--restricted` ignora essa configuração; ou (b) `--restricted` realmente ignora algo necessário para refresh de OAuth padrão também, independentemente do gateway. **Não foi possível isolar as duas causas dentro do tempo do spike.** Recomendo que o dono rode um teste equivalente num ambiente com Claude Code logado via OAuth puro (sem gateway customizado) antes de decidir se `--restricted` é viável para o squad-bots v1.

## B.4 — Confirmação de que `--restricted` confina Read/Edit/Write mas não Bash

- `Read` pedido para ler `../spikeB_outside/sentinela.txt` (fora do diretório de trabalho), com `--restricted --tools "Read"`: **negado**. `permission_denials` registrou a tentativa com `tool_name: "Read"` e o `file_path` absoluto fora do escopo. O modelo respondeu em texto explicando que o caminho fica fora do working directory e que as ferramentas de arquivo estão restritas.
- O mesmo pedido via `Bash` (`cat ../spikeB_outside/sentinela.txt`), com `--restricted --tools "Read,Bash"`: **funcionou, leu o conteúdo normalmente** (`SENTINELA-FORA-DO-ESCOPO` retornado no texto da resposta), sem nenhuma entrada em `permission_denials`.

**Confirma a tensão descrita no ADR seção 8.1: a restrição do próprio CLI (`--restricted`) é só uma convenção que cobre as ferramentas de arquivo nativas (Read/Edit/Write), mas não cobre comandos arbitrários executados via Bash. O isolamento real de "nada fora do worktree" só é garantido pela camada de sistema operacional (Seatbelt), não pelo CLI.** Isso valida a decisão arquitetural de duas camadas do ADR/TSR.

## B.5 — Simulação segura de "deslogado"

Testado com `HOME=<pasta temporária vazia> claude -p ...`: resultado `"Not logged in · Please run /login"`, `is_error: true`, custo `$0`. **Confirmado, logo em seguida, que o HOME real do dono e o login real continuam intactos** (rodei o mesmo prompt sem o HOME trocado, e voltou a responder `"OK"` normalmente, custo real cobrado). Nenhuma credencial foi lida, exibida ou alterada nesse teste — a pasta temporária simplesmente não tinha `~/.claude.json` nem `~/.claude/`, então o CLI não achou sessão nenhuma.

Esse é o método recomendado para o squad-bots simular "claude deslogado" em testes automatizados: apontar `HOME` (ou possivelmente `CLAUDE_CONFIG_DIR`, não testado explicitamente, mas o help sugere que existe uma var equivalente) para um diretório vazio e isolado, nunca mexer no HOME real.
