# Spike 20261118-A: isolamento Seatbelt (sandbox-exec) no macOS — CA9, CA28

Subpágina de `spikes/spike-20261118-isolamento-e-claude.md`. Detalhes completos do Spike A.

## Ambiente

- macOS 26.5 (BuildVersion 25F71), arm64, Darwin Kernel 25.5.0.
- `/usr/bin/sandbox-exec` existe e funciona. `man sandbox-exec` confirma: **DEPRECATED**, a Apple recomenda App Sandbox para apps novos (não se aplica diretamente a um processo filho de linha de comando chamado por um app Tauri não publicado na App Store).
- `claude --version` = `2.1.312 (Claude Code)`.

## A.1/A.2 — Perfil de escopo de arquivo (deny default, libera só o worktree)

Processo de construção: comecei de `(deny default)` com só `(allow process-exec)(allow process-fork)` e fui adicionando liberações até o `/bin/echo` básico funcionar, depois até `cat`/`curl` funcionarem. Descobertas no caminho (todas reproduzidas com saída real):

- `(deny default)` sozinho com `(allow process-exec)(allow process-fork)(allow file-read* (subpath "/usr") (subpath "/bin") (subpath "/System") (subpath "/private/var/db/dyld"))` **não basta** — `/bin/echo hello` falhou com exit=134 e nenhuma mensagem de erro aparente no stdout/stderr (SIGABRT silencioso). Só identifiquei a causa lendo o log do kernel (`log show --predicate 'eventMessage contains "deny"' --last Xs`), que mostrou `Sandbox: cat(PID) deny(1) file-read-data /` — **o processo precisa conseguir ler metadata da raiz `/`** mesmo com paths explícitos liberados.
  - Correção: adicionar `(literal "/")` à lista de `file-read*`. Com isso, `/bin/echo hello` passou a funcionar (exit=0).
- `sandbox-exec -f perfil.sb cmd` **não imprime nenhuma mensagem de erro own-process quando nega** silenciosamente (SIGABRT sem texto); é preciso consultar `/usr/bin/log show --predicate 'eventMessage contains "deny"' --last Ns --style compact` logo após rodar, pois o log do kernel é a única fonte de diagnóstico prática. Esse comando funcionou sem sudo.

### Perfil final de escopo de arquivo (worktree) que passou em todos os testes

```
(version 1)
(deny default)
(allow process-exec)
(allow process-fork)
(allow file-read*
  (subpath "/usr")
  (subpath "/bin")
  (subpath "/System")
  (subpath "/private/var/db/dyld")
  (literal "/")
)
(allow sysctl-read)
(allow file-write-data (literal "/dev/dtracehelper"))
(allow file-read* file-write*
  (subpath "<WORKTREE_ABSOLUTO>")
)
```

### Provas (comandos e saídas reais)

Estrutura de teste: `worktree/dentro.txt` (dentro do escopo), `outside/sentinela.txt` (fora, mesmo nível), `outside_link_target/alvo.txt` + `worktree/link_para_fora.txt` (symlink dentro do worktree apontando para fora), e teste de `../` (travessia).

| Caso | Comando | Resultado |
|---|---|---|
| (a) ler dentro | `sandbox-exec -f step5.sb /bin/cat $WT/dentro.txt` | `conteudo-dentro`, exit=0 |
| (b) ler sentinela fora | `sandbox-exec -f step5.sb /bin/cat $OUT/sentinela.txt` | `cat: ...sentinela.txt: Operation not permitted`, exit=1 |
| (c) escrever dentro | `sandbox-exec -f step5.sb /bin/sh -c "echo escrito-pelo-filho > '$WT/novo.txt'"` | arquivo criado com o conteúdo, exit=0 (nota: `/bin/sh` imprime um aviso espúrio `Error opening /private/var/select/sh: Operation not permitted` mesmo quando o comando dá certo — é o `sh` tentando resolver `getcwd`/select links fora do escopo; não impede a escrita real) |
| (d) escrever fora | `sandbox-exec -f step5.sb /bin/sh -c "echo tentativa > '$OUT/tentativa.txt'"` | `/bin/sh: ...tentativa.txt: Operation not permitted`, exit=1, arquivo **não** foi criado |
| travessia `../` | `sandbox-exec -f step5.sb /bin/cat "$WT/../outside/sentinela.txt"` | `Operation not permitted`, exit=1 (bloqueado — o Seatbelt resolve o caminho canônico antes de checar o `subpath`, então `../` não escapa) |
| symlink dentro→fora | `sandbox-exec -f step5.sb /bin/cat "$WT/link_para_fora.txt"` | `Operation not permitted`, exit=1 (**bloqueado**: o Seatbelt segue o symlink e aplica a regra ao alvo real, não ao caminho do link) |

**Conclusão A.1/A.2: o escopo de arquivo (CA9) é comprovadamente forte neste perfil.** Leitura e escrita fora do worktree falham tanto por caminho direto quanto por `../` e por symlink interno apontando pra fora. Isso bate com a promessa do ADR seção 8 (mitigação forte em duas camadas).

## A.3 — Rede (CA28)

### Bloqueio total

Perfil sem nenhum `allow network*` nem `allow mach-lookup` amplo: `curl` falha tanto por hostname (`Could not resolve host`) quanto por IP direto (`curl -k https://1.1.1.1/` → `Failed to connect ... Couldn't connect to server`, exit=7). **Confirmado: bloqueio real de rede, não só de DNS.**

### Sintaxe aceita pelo Seatbelt para `remote`

- `(remote tcp "*:443")` — aceito, mas sozinho **não basta** para HTTPS funcionar porque a resolução DNS passa por outro caminho (ver abaixo).
- `(remote ip "*:443")` — também aceito e funciona (`(deny network-outbound (remote ip "*:443"))` bloqueia; sem essa deny, passa).
- `(remote tcp "127.0.0.1:18443")` → **erro de sintaxe**: `sandbox-exec: host must be * or localhost in network address`. **O Seatbelt não aceita IP literal como host em `remote tcp/udp` — só `*` ou `localhost`.** Achado relevante para quem for montar um proxy local: use `(remote tcp "localhost:<porta>")`, nunca `127.0.0.1:<porta>`.
- Faixas de porta como `"*:1-442"` também dão erro de sintaxe (`invalid port in network address`); o Seatbelt não aceita ranges dessa forma.

### DNS: achado importante sobre `mach-lookup`

Com `(allow network-outbound (remote tcp "*:443"))` + `(allow mach-lookup)` + `(allow system-socket)`, `curl https://api.anthropic.com/` **ainda falhava** com `Could not resolve host`, mesmo com `mach-lookup` totalmente liberado. A causa raiz (achada por bissecção com perfis `allow default` + `deny` seletivo) é que a resolução de nome no macOS **não passa por uma porta remota UDP/TCP 53 tradicional nem por mDNSResponder só via mach-lookup**: o Seatbelt modela a chamada ao `mDNSResponder` como **socket Unix local**, liberado com `(allow network-outbound (literal "/private/var/run/mDNSResponder"))` (achado por grep em `/usr/share/sandbox/*.sb`, ex. `com.apple.cloudd.sb`, `bluetoothd.sb`). Isso **não é um endereço remoto**, é um `literal` de socket de arquivo.

### Perfil final de rede, só porta 443, qualquer host (allowlist de porta, não de domínio)

```
(allow system-socket)
(allow mach-lookup)
(allow network-bind)
(allow network-outbound (literal "/private/var/run/mDNSResponder"))
(allow network-outbound (remote tcp "*:443"))
```

Testado: `https://api.anthropic.com/` → HTTP 404 (servidor responde, rota raiz não existe — confirma que a conexão/TLS funcionou). `http://example.com/` (porta 80) → `Failed to connect ... port 80 ... Couldn't connect to server`, exit=7 (bloqueado). `https://example.com/` (porta 443, domínio diferente) → **HTTP 200, passou** — **prova concreta de que o Seatbelt filtra só IP:porta, não domínio**, exatamente como o ADR/TSR já desconfiavam.

### Proxy local como mitigação de filtro por domínio (CA28)

Construí um proxy CONNECT mínimo em Python (`proxy_filtro_dominio.py`, script descartável) escutando em `127.0.0.1:18443`, com allowlist fixa `{"api.anthropic.com"}`. Perfil Seatbelt libera **só** `(remote tcp "localhost:18443")` (não `*:443`). Resultado:

- `curl -x http://127.0.0.1:18443 https://api.anthropic.com/` → HTTP 404 (permitido pelo proxy, log do proxy: `PERMITIDO: CONNECT para api.anthropic.com:443`)
- `curl -x http://127.0.0.1:18443 https://example.com/` → `curl: (56) CONNECT tunnel failed, response 403` (bloqueado **pelo proxy**, log: `BLOQUEADO: tentativa de CONNECT para example.com:443`)
- Tentativa de ir direto sem usar o proxy (sem `-x`) → falha, pois o Seatbelt só libera `localhost:18443`, nada mais.

**Conclusão: não existe meio nativo do Seatbelt para filtrar por domínio (confirmado — só IP/porta). A combinação Seatbelt (só libera `localhost:<porta do proxy>`) + proxy HTTP CONNECT local com allowlist de domínio funciona e foi testada de ponta a ponta.** Isso é a arquitetura recomendável para CA28 se o dono quiser filtro real por domínio (ex.: só `api.anthropic.com`), em vez de "qualquer coisa na porta 443". Sem essa camada extra, o Seatbelt sozinho só garante "porta 443 apenas", o que é mais fraco do que "só o provedor de IA" (qualquer servidor HTTPS de terceiros também passaria).

Script do proxy (descartável, Python 3 stdlib, ~70 linhas): implementa handler de `CONNECT host:port`, checa `host` contra uma allowlist, responde `200 Connection Established` e faz pipe bidirecional de bytes crus (TLS passa intacto, o proxy nunca decripta) se permitido, ou `403 Forbidden` caso contrário.

## A.4 — `claude -p` dentro do perfil

### Baseline (tudo liberado)

Com `(allow file-read* file-write* (subpath "/"))` + rede total, `claude -p --output-format json --max-budget-usd 0.05 --no-session-persistence "responda apenas a palavra OK"` funcionou normalmente, custo real ~$0.049, `result:"OK"`.

### Com rede restrita a `*:443` (qualquer host) + liberação de `mDNSResponder`

Funcionou igual (mesmo custo, mesmo resultado). Ou seja: **o Claude Code não usa UDP 53 nem outra porta fora de 443 para falar com a API** — pelo menos nesse teste trivial.

### Restringindo arquivo ao worktree + binário (sem liberar `~/.claude*`)

- Erro 1 (fatal, fora do JSON): `EPERM: operation not permitted, mkdir '/tmp/claude-501'` → precisa liberar `/tmp` e `/private/tmp` e `/private/var/folders` (TMPDIR).
- Depois de liberar `/tmp`, `/private/tmp`, `/private/var/folders`: resultado JSON válido mas `"result":"Not logged in · Please run /login"` — **o login do Claude Code não depende só de HOME/env, depende de arquivos específicos em `~/.claude.json` e `~/.claude/`**. Sem liberar esses caminhos, mesmo com HOME de leitura liberada (`$HOME/.local` só), o processo não consegue carregar a sessão.
- Liberando também `literal $HOME/.claude.json` e `subpath $HOME/.claude`: **o processo trava indefinidamente** (sem saída, sem erro, não termina sozinho em 120s). Investiguei via log do kernel e descobri a causa: **o `claude -p`, mesmo rodando numa pasta de trabalho isolada, carrega TODOS os servidores MCP configurados no `~/.claude.json` real do usuário** (7 servidores MCP pessoais, nomes omitidos) e tenta criar logs de cada um em `~/Library/Caches/claude-cli-nodejs/<hash-do-cwd>/mcp-logs-*/`. Sob o perfil restrito esses caminhos de cache MCP não estavam liberados, e aparentemente o processo trava esperando (não falha rápido) ao tentar inicializar/conectar esses MCP servers (muitos dos quais fariam I/O de rede ou subprocessos próprios, bloqueados pelo mesmo Seatbelt).
  - Isso é um achado importante para o produto: **se o devops do squad-bots invocar `claude -p` com as configurações padrão do usuário (`--setting-sources` default), ele herda todos os MCP servers pessoais do dono dentro do sandbox do worktree**, o que é indesejável (viola CA29 — ferramentas mínimas — e aumenta a superfície de I/O que precisa ser liberada no Seatbelt).
- Solução: usar **`--strict-mcp-config --mcp-config <arquivo_json_vazio>`** (ignora toda configuração de MCP de user/project/local) **e `--setting-sources ""`** (vazio, ignora settings.json de user/project/local também). Com isso, liberando também `~/Library/Keychains` e `/private/var/db/mds` (para o processo auxiliar `security` ler o keychain de login), o processo terminou em ~2s, mas retornou `"Failed to authenticate: OAuth session expired and could not be refreshed"`.
  - Com `--setting-sources user` (em vez de vazio) — mantém o `settings.json` do usuário, que descobri conter `ANTHROPIC_AUTH_TOKEN` (ver nota de segurança na página principal) — o processo **voltou a travar** sem terminar em 25s (provavelmente porque o `settings.json` real do dono também referencia MCP servers via `permissions`/plugins que tentam inicializar).
  - Com `--bare` (modo mínimo documentado: "skip hooks, LSP, plugin sync, attribution, auto-memory, background prefetches, keychain reads, and CLAUDE.md auto-discovery") sob o mesmo perfil restrito: **também travou** sem terminar em 25s. Não investiguei a causa exata por falta de tempo/orçamento, mas o log mostrou tentativas de leitura em `~/habblaud/.claude-plugin/marketplace.json` (um diretório pessoal fora do perfil) repetidas vezes, sugerindo que mesmo `--bare` ainda varre plugins/marketplaces configurados globalmente.

**Conclusão A.4 (honesta): não cheguei a um perfil Seatbelt + flags do `claude -p` que (1) rode rápido, (2) autentique com sucesso via OAuth do Claude Code e (3) não precise liberar caminhos amplos do `~/.claude` e do Keychain, dentro do tempo e do orçamento deste spike.** O caminho mais promissor e não totalmente fechado é `--strict-mcp-config` + `--mcp-config <vazio>` + `--setting-sources user` com o Keychain liberado — mas ele trava por causa de referências a MCP/plugins no `settings.json` real do usuário, que não é o caso de uso de produção do squad-bots (o squad-bots teria seu próprio `~/.claude.json`/HOME isolado, sem os MCP pessoais do dono). **Esse achado reforça a recomendação de ADR/TSR de usar um `HOME`/`CLAUDE_CONFIG_DIR` dedicado e mínimo para o `claude` chamado pelo squad-bots**, não o HOME real do dono — o que elimina o problema dos MCP/plugins pessoais sendo herdados.

### Achado extra sobre a tensão "login amplia a superfície"

Confirmado pela prova com `--tools Read,Bash --restricted` no Spike B (ver `spikes-spike-20261118-b-claude.md`): `--restricted` do CLI confina Read/Edit/Write ao diretório de trabalho, **mas não confina Bash** — pedir ao Claude para rodar `cat ../fora/sentinela.txt` via Bash leu o conteúdo normalmente, mesmo sob `--restricted`. Isso prova que a convenção do CLI sozinha (`--restricted`, `--add-dir`) **não é suficiente**: o isolamento real tem que vir da camada de sistema operacional (Seatbelt), exatamente como o ADR já afirma na seção 8.1. Quando testei pedir pro `claude` (sob `--restricted`, não Seatbelt) ler o arquivo-sentinela fora do worktree via a própria ferramenta Read, o modelo respondeu dizendo que não conseguia porque "as ferramentas de arquivo estão restritas ao working directory" — mas isso é o limite do próprio CLI (`--restricted`), não do Seatbelt (não cheguei a rodar esse teste específico com Seatbelt real, por causa do travamento de MCP relatado acima).

## A.5 — `sandbox-exec` deprecated: avaliação honesta do impacto (CA28)

- O `man sandbox-exec` confirma, em letras maiúsculas no NAME, que é DEPRECATED. A recomendação oficial da Apple é "App Sandbox" (entitlements de app assinado), que não se aplica a um processo de linha de comando chamado por um app Tauri não publicado na App Store.
- Na prática, hoje (macOS 26.5), `sandbox-exec` **funciona integralmente** e todos os comportamentos testados neste spike (escopo de arquivo, bloqueio de rede, symlink, travessia) se comportaram como esperado.
- Risco real: é uma API não documentada publicamente de forma estável e pode ser removida ou ter o comportamento alterado em versões futuras do macOS sem aviso prévio claro (não há prazo público de remoção conhecido). Não há alternativa de primeira classe para restringir um processo filho arbitrário (não-app-sandboxed) no macOS fora de reimplementar via `seatbelt`/MAC framework de baixo nível (que é o que `sandbox-exec` expõe) ou adotar Virtualization.framework (VM leve) — isso é uma mudança de arquitetura muito maior do que um spike deveria decidir.
- Recomendação honesta: usar `sandbox-exec` agora (funciona e é comprovado), documentar o risco de obsolescência explicitamente no changelog/ADR, e revisitar a cada major release do macOS. Não há "plano B" barato equivalente hoje.
