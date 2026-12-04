# Ciclo squad-bots-spikes-20261118 — dev-backend

## Status: concluído (spikes executados), mas registro na memória pendente (servidor ai-memory indisponível nesta sessão)

## O que foi feito nesta rodada
- Spike A (Seatbelt/macOS): perfil de escopo de arquivo construído do zero (`deny default` → liberações), testado com 6 casos (ler/escrever dentro/fora, travessia `../`, symlink interno→externo). Todos passaram como esperado.
- Spike A (rede/CA28): confirmado que Seatbelt filtra só IP:porta, nunca domínio. Construído e testado um proxy CONNECT local com allowlist de domínio como mitigação viável.
- Spike A (claude -p sob Seatbelt): tentativa de rodar `claude -p` restrito ao worktree; travou por causa de MCP servers pessoais do dono sendo carregados; não fechado dentro do tempo.
- Spike B (flags do claude): confirmadas todas as flags do TSR 6.2 via `--help`; testado `--permission-mode` nos 3 modos relevantes (dontAsk nega edição, acceptEdits e auto editam); confirmado formato do JSON de saída; `--restricted` quebrou OAuth no ambiente real do dono.
- Spike C (env do filho): Rust com tokio, `env_clear()` + allowlist, provado que sentinela não vaza; `claude -p` funcionou só com `PATH` na allowlist.
- Um restart do servidor MCP ocorreu no meio do trabalho, limpando o TMPDIR e derrubando a disponibilidade do servidor `ai-memory`. Refiz os testes essenciais do Spike C numa pasta nova.

## Arquivos tocados
- Nenhum arquivo do repo squad-bots. Tudo em `/private/var/folders/q3/1cs2ny7103111d0ltzqpdkz00000gn/T/opencode/spike-20261118.ASTlWb/` (primeira rodada, perdida no restart) e `/private/var/folders/q3/1cs2ny7103111d0ltzqpdkz00000gn/T/opencode/spike-20261118-cont/` (segunda rodada + páginas de memória pendentes).

## Abordagem/decisões de implementação tomadas
- Usei `log show --predicate 'eventMessage contains "deny"'` como principal ferramenta de diagnóstico do Seatbelt, já que `sandbox-exec` não imprime erro algum quando nega (SIGABRT silencioso).
- Montei o perfil de rede do Seatbelt por bissecção (allow default + deny seletivo) para isolar a causa real da falha de DNS, descobrindo que `mDNSResponder` é modelado como socket de arquivo local, não endereço remoto.
- Construí um proxy CONNECT mínimo em Python (stdlib, sem instalar nada) para provar a mitigação de filtro por domínio.
- Usei HOME temporário vazio para simular "claude deslogado" com segurança, sem tocar no login real.

## Bugs do QA endereçados nesta rodada (se aplicável)
N/A — esta é a primeira rodada deste THREAD_ID, não houve relatório de QA ainda.

## Onde parei / o que falta
- **Páginas de memória não gravadas no ai-memory real** — estão em arquivos locais em `paginas-ai-memory/` dentro da pasta de trabalho temporária, prontas para serem copiadas quando o servidor voltar.
- Lacuna clara do Spike A: não fechei uma combinação de Seatbelt + flags do `claude -p` que funcione rápido, autentique e fique isolada ao worktree. Caminho recomendado não testado: HOME/CLAUDE_CONFIG_DIR dedicado ao squad-bots (sem MCP pessoais do dono).
- Lacuna do Spike B: não confirmei o campo exato do JSON para "ferramenta pedida fora da lista --tools" (distinto de permission_denials por modo); e não investiguei se o erro de `--restricted` quebrando OAuth é específico do gateway de terceiros do dono ou geral.
- Lacuna do Spike C: não testei a lista mínima de env vars com um cenário mais realista (edição + comando_verificacao), nem chamando o `claude` por caminho absoluto em vez de por nome via PATH.
- Achado sensível não resolvido: o dono usa um token de API via gateway de terceiros (`ANTHROPIC_AUTH_TOKEN` + `ANTHROPIC_BASE_URL`) no `~/.claude/settings.json` real, não OAuth puro — precisa de decisão do dono sobre se isso é compatível com a regra inegociável 3.
- Próximo passo natural, se o dono quiser avançar: um Spike D focado especificamente em "HOME dedicado + Seatbelt + claude -p + acceptEdits + edição real de arquivo", que fecharia a lacuna principal deste ciclo.
