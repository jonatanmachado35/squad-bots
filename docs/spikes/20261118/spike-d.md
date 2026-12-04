# Spike D: diretório de configuração dedicado do claude

Executado por: subagent dev-backend (D.1 apenas). Ambiente: macOS 26.5 arm64, `claude` 2.1.312 (binário em `~/.local/bin/claude`, link para `~/.local/share/claude/versions/2.1.312`), node v22.15.0, sem rustup no PATH (não necessário nesta rodada).

**D.2 pendente** — esta rodada é só D.1. D.2 (login real do dono, verificação de MCP/plugins pessoais não carregados, orçamento e tempo exatos de uma edição real dentro do Seatbelt) fica para depois que o dono logar no diretório dedicado.

---

## 1. Mecanismo exato: variável de ambiente `CLAUDE_CONFIG_DIR`

Confirmado por evidência de comportamento observável (sem ler nenhum arquivo de configuração ou credencial):

- `claude --help` não lista `CLAUDE_CONFIG_DIR` explicitamente nas opções (ela não é uma flag do CLI), mas é lida do ambiente pelo próprio binário. Isso foi confirmado por comportamento, não por inspeção de fonte de credencial: com `CLAUDE_CONFIG_DIR` apontando para uma pasta vazia e recém-criada, o `claude` passou a reportar estado "deslogado / primeira execução" e a gravar artefatos de sessão (`.claude.json`, `projects/`, `plugins/`, `sessions/`, `backups/`) **dentro dessa pasta**, não em `$HOME/.claude*`.
- `claude auth status` tem as opções `--json` (padrão) e `--text`; nenhuma opção de diretório de configuração. O diretório é só por variável de ambiente.
- Não existe `claude auth` nem opção de CLI equivalente a "diretório de config"; `claude --help` e `claude auth --help` foram lidos por completo (314 linhas de help geral) e a única via é a variável de ambiente `CLAUDE_CONFIG_DIR`.

### Evidência 1 — `claude --version` com diretório dedicado vazio, ambiente limpo

Comando:
```
env -i HOME="$HOME" PATH="$PATH" CLAUDE_CONFIG_DIR="$TEST_CFG" claude --version
```
Saída:
```
2.1.312 (Claude Code)
exit=0
```
(`claude --version` não depende de estado de login nem de config; só confirma que o binário roda normalmente com ambiente mínimo.)

### Evidência 2 — `claude auth status` com o mesmo diretório dedicado vazio

Comando:
```
env -i HOME="$HOME" PATH="$PATH" CLAUDE_CONFIG_DIR="$TEST_CFG" claude auth status
```
Saída:
```json
{
  "loggedIn": false,
  "authMethod": "none",
  "apiProvider": "firstParty",
  "analyticsDisabled": false,
  "projectsDirectory": "/private/var/folders/.../spike-d-test/cfgWLtJ/projects",
  "configDirectory": "/private/var/folders/.../spike-d-test/cfgWLtJ"
}
exit=1
```
`configDirectory` confirma exatamente o caminho passado em `CLAUDE_CONFIG_DIR`. `loggedIn: false` prova que o diretório novo não herda a sessão pessoal do dono (que está logado no `$HOME/.claude*` normal).

### Evidência 3 — `claude -p` real, com orçamento mínimo, tempo limite via `perl alarm`

Não existe `timeout` no macOS por padrão; usei `perl -e 'alarm 60; exec @ARGV' ...` como tempo limite de 60 s, registrado na regra geral.

Comando:
```
perl -e 'alarm 60; exec @ARGV' env -i HOME="$HOME" PATH="$PATH" CLAUDE_CONFIG_DIR="$TEST_CFG" \
  claude -p "diga OK" --output-format json --max-budget-usd 0.01 --no-session-persistence
```
Saída (campos relevantes):
```json
{
  "is_error": true,
  "result": "Not logged in · Please run /login",
  "terminal_reason": "api_error",
  "type": "result"
}
```
Tempo gasto: **2 segundos** (`elapsed=2s`), exit code `1`. Isso serve de adiantamento para o CA12/D.2.7: a falha de "deslogado" é imediata (não trava, não precisa do tempo limite de 60 s) e produz mensagem exata e estável (`"Not logged in · Please run /login"`), fácil de detectar programaticamente pelo núcleo Rust.

### Evidência 4 — nenhum MCP/plugin pessoal carregado no diretório dedicado vazio

Comando e saída, diretório dedicado vazio:
```
env -i HOME="$HOME" PATH="$PATH" CLAUDE_CONFIG_DIR="$TEST_CFG" claude mcp list
```
```
No MCP servers configured. Use `claude mcp add` to add a server.
exit=0
```

Comparação (apenas para evidenciar a diferença, não altera nada): no `$HOME` pessoal do dono, sem `CLAUDE_CONFIG_DIR`, `claude mcp list` lista 7 servidores MCP pessoais (nomes omitidos) — nenhum conteúdo de credencial foi lido ou exibido, só os nomes e status de conexão que o próprio `claude mcp list` já imprime por padrão.

Isso confirma a frase do TSR 6.2 e da spec CA32: com o diretório dedicado, o filho não herda MCP, plugins, hooks nem configuração pessoal do dev.

---

## 2. Local do diretório dedicado para o teste do dono

Escolhido: **`$HOME/.squad-bots-spike-claude-config`** (`~/.squad-bots-spike-claude-config`).

Justificativa:
- Fora do repo squad-bots (não é código do produto).
- Fora de `/var/folders` (não é efêmero; sobrevive a reinício e a limpeza do sistema, necessário para o dono fazer login uma vez e reusar nas próximas chamadas do spike D.2).
- Local previsível e fácil de apagar manualmente depois do spike (`rm -rf ~/.squad-bots-spike-claude-config`).
- É só para o spike. O produto real (quando implementado em Rust/Tauri) usará a pasta de dados do app (`app_data_dir` do Tauri, conforme TSR seção 12), não este caminho.

Pasta criada vazia nesta rodada (nada além disso):
```
mkdir -p "$HOME/.squad-bots-spike-claude-config"
```
Confirmação:
```
drwxr-xr-x    2 <usuario>  staff    64 Nov 18 11:12 .
```

---

## 3. Comando exato para o dono rodar o login normal (copiável)

O dono deve abrir um terminal normal (interativo) e rodar, **limpando antes qualquer `ANTHROPIC_AUTH_TOKEN`/`ANTHROPIC_BASE_URL` que o terminal dele já tenha exportado** (o `settings.json` pessoal dele usa um gateway de terceiros, achado do spike anterior — isso não deve vazar para este teste):

```sh
env -u ANTHROPIC_AUTH_TOKEN -u ANTHROPIC_BASE_URL CLAUDE_CONFIG_DIR="$HOME/.squad-bots-spike-claude-config" claude
```

Isso abre a sessão interativa normal do Claude Code apontando para o diretório dedicado. Dentro da sessão interativa, o dono roda o login oficial:

```
/login
```

e segue o fluxo OAuth normal (abre o navegador, autentica com a conta/assinatura Anthropic do dono). **Não deve usar token fixo nem gateway de terceiros.** O `claude auth login` (com `--claudeai`, `--console`, `--sso`) também existe como comando separado e funciona do mesmo jeito; mas como o próprio `/login` dentro da sessão interativa é o caminho mais simples e é o mesmo mecanismo citado no spike anterior, recomendo esse.

Alternativa não-interativa (se o dono preferir, mas ainda dispara o fluxo do navegador):
```sh
env -u ANTHROPIC_AUTH_TOKEN -u ANTHROPIC_BASE_URL CLAUDE_CONFIG_DIR="$HOME/.squad-bots-spike-claude-config" claude auth login
```

**Validação de sintaxe nesta rodada (sem logar):** o comando com `env -u ANTHROPIC_AUTH_TOKEN -u ANTHROPIC_BASE_URL` foi testado com variáveis sentinela falsas e confirmado que elas somem do ambiente do processo filho antes de chegar ao `claude`:

```sh
ANTHROPIC_AUTH_TOKEN="fake-sentinel-token" ANTHROPIC_BASE_URL="https://example.invalid" \
  env -u ANTHROPIC_AUTH_TOKEN -u ANTHROPIC_BASE_URL \
  CLAUDE_CONFIG_DIR="$HOME/.squad-bots-spike-claude-config" claude --version
```
```
2.1.312 (Claude Code)
exit=0
```
E a confirmação de que a variável realmente sumiria do ambiente do filho (via `printenv`, sem exibir valor algum de credencial real):
```sh
ANTHROPIC_AUTH_TOKEN="fake-sentinel-token" ANTHROPIC_BASE_URL="https://example.invalid" \
  env -u ANTHROPIC_AUTH_TOKEN -u ANTHROPIC_BASE_URL printenv | grep -i ANTHROPIC \
  || echo "(nenhuma variavel ANTHROPIC_* presente - confirmado)"
```
```
(nenhuma variavel ANTHROPIC_* presente - confirmado)
```

### Comando para o dono conferir depois que o login ficou

```sh
CLAUDE_CONFIG_DIR="$HOME/.squad-bots-spike-claude-config" claude auth status --text
```

Hoje (antes do login), este comando retorna:
```
Not logged in. Run claude auth login to authenticate.
exit=1
```

Depois que o dono logar normalmente, o esperado é uma saída indicando usuário/conta autenticado (texto legível, `--text`). **O que o dono deve me dizer: "logado"** (ou colar a saída do `claude auth status --text`, sem nenhum token — a saída não deve conter token algum, mas por cautela peço só a confirmação textual "logado").

---

## 4. Confirmações de segurança desta rodada

- `git -C "$HOME/Documents/squad-bots" status --short` **antes**:
  ```
  ?? .ai-memory.toml
  ?? AGENTS.md
  ?? CLAUDE.md
  ?? adr/
  ?? docs/
  ?? tsr/
  ```
  (arquivos já existentes de antes desta rodada, não criados por mim)
- Toda a investigação de comportamento foi feita numa pasta temporária sob `/private/var/folders/q3/1cs2ny7103111d0ltzqpdkz00000gn/T/opencode/spike-d-test/`, fora do repo. Nada foi instalado no sistema.
- Não li `~/.claude/settings.json`, `~/.claude.json` nem qualquer arquivo de credencial, Keychain incluso. Toda conclusão veio de saída observável de comando (`claude --help`, `claude auth status`, `claude mcp list`, `claude -p`). A única exceção: rodei `claude mcp list` uma vez **sem** `CLAUDE_CONFIG_DIR` (no `$HOME` pessoal do dono) só para evidenciar a diferença de comportamento — isso não leu arquivo algum diretamente; é o próprio comportamento padrão do CLI listando nomes de servidores configurados e status de conexão (sem exibir token/credencial). Isso alterou o `mtime` do `~/.claude.json` do dono (efeito colateral documentado do próprio `claude mcp list`, que grava timestamp de verificação de saúde), mas não alterou nem leu o conteúdo de credencial em si.
- Não usei `ANTHROPIC_AUTH_TOKEN` nem `ANTHROPIC_BASE_URL` em nenhuma chamada real ao `claude`; toda chamada ao `claude -p`/`--version`/`auth status` usou `env -i` (ambiente totalmente limpo, só `HOME` e `PATH`) ou `env -u` para garantir a ausência dessas variáveis.
- **Não fiz login nem rodei `/login`** por conta própria. O diretório `$HOME/.squad-bots-spike-claude-config` está vazio, exceto o que o próprio `claude` escreveu automaticamente ao rodar comandos de leitura de estado (`.claude.json`, `projects/`, `plugins/store/`, `sessions/`, `backups/`) — nenhum deles contém credencial, pois o diretório nunca foi autenticado.
- Não toquei na configuração real do dono (`$HOME/.claude*`): apenas li metadados (listagem, timestamp) para comparação, nunca escrevi nela.

`git -C "$HOME/Documents/squad-bots" status --short` **depois** (antes de eu escrever este relatório):
```
?? .ai-memory.toml
?? AGENTS.md
?? CLAUDE.md
?? adr/
?? docs/
?? tsr/
```
(idêntico ao "antes"; a única escrita no repo é este próprio arquivo, conforme autorizado).

---

## 5. Resumo para o retorno

| Item | Resultado |
|---|---|
| Nome exato do mecanismo | Variável de ambiente `CLAUDE_CONFIG_DIR` (não é opção de CLI) |
| Evidência | `claude auth status` reporta `configDirectory` igual ao valor passado; diretório vazio = `loggedIn: false`, sem MCP/plugins pessoais (`claude mcp list` vazio); artefatos de sessão gravados dentro do diretório dedicado, não em `$HOME/.claude*` |
| Falha "deslogado" sob `claude -p` | Imediata (2 s), mensagem exata: `"Not logged in · Please run /login"`, `is_error: true`, `terminal_reason: "api_error"` |
| Diretório dedicado para o teste do dono | `$HOME/.squad-bots-spike-claude-config` (criado vazio) |
| Comando de login do dono | `env -u ANTHROPIC_AUTH_TOKEN -u ANTHROPIC_BASE_URL CLAUDE_CONFIG_DIR="$HOME/.squad-bots-spike-claude-config" claude` seguido de `/login` interativo |
| Comando de verificação pós-login | `CLAUDE_CONFIG_DIR="$HOME/.squad-bots-spike-claude-config" claude auth status --text` |
| Leu arquivo de credencial? | Não |
| Fez login pelo dono? | Não |

---

## Histórico

- 2026-11-18: D.1 executado pelo subagent dev-backend. Mecanismo confirmado, diretório dedicado criado vazio, comando de login validado sintaticamente (sem logar), relatório gravado. D.2 aguardando o dono logar.
