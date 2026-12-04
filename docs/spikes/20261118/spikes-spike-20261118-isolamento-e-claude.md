# Spike 20261118: isolamento (Seatbelt) e chamada do claude

Spike da ETAPA 2 da decisão do dono, para validar os critérios CA9, CA28, CA31 e a seção 6.2 do TSR, antes da implementação da fatia 1 do squad-bots. Ver `adr/adr-20261117-adr-portas-adaptadores.md` (seção 8), `tsr/tsr-20261117-tsr-rust-tauri.md` (seção 6.2), `specs/001-fatia-devops-esteira.md` (CA9, CA28, CA31), `_rules/regras-inegociaveis.md`.

**AVISO OPERACIONAL IMPORTANTE: esta página e as subpáginas (`spikes-spike-20261118-a-seatbelt.md`, `-b-claude.md`, `-c-env.md`) NÃO foram gravadas no servidor MCP `ai-memory` como pedido na delegação, porque esse servidor não estava disponível nesta sessão (nenhuma ferramenta `ai-memory_*` apareceu na lista de ferramentas, nem antes nem depois do restart do servidor MCP que ocorreu no meio do trabalho). O conteúdo foi escrito em arquivos de texto nesta pasta temporária. O dono/orchestrator precisa gravá-las manualmente no ai-memory (workspace=default, project=squad-bots) quando o servidor voltar a ficar disponível.**

## Resumo executivo

| Área | Status |
|---|---|
| CA9 (escopo de arquivo, Seatbelt) | **Passou de forma robusta.** Leitura/escrita fora do worktree bloqueadas, inclusive via `../` e via symlink interno apontando pra fora. |
| CA28 (rede só para o provedor de IA) | **Parcialmente inviável como "só o provedor" via Seatbelt puro.** Seatbelt filtra só IP:porta, nunca domínio (confirmado). "Só porta 443" é possível e funciona, mas deixa passar qualquer servidor HTTPS, não só o provedor de IA. **Existe uma solução viável**: proxy CONNECT local (testado e funcionando) + Seatbelt restrito a `localhost:<porta do proxy>`. Precisa de decisão do dono sobre se vale a complexidade extra de manter um proxy local no produto. |
| CA31 (variáveis mínimas do processo filho) | **Passou.** `env_clear()` + lista explícita prova que uma sentinela do app pai não vaza ao filho. `claude -p` funcionou só com `PATH` na lista (chamando o binário por nome) num teste trivial; lacuna: não testei chamando por caminho absoluto, nem com um cenário mais realista (edição + verificação). |
| TSR 6.2 (flags do `claude`, `--permission-mode`, `--tools`) | **Parcialmente confirmado, com uma correção importante ao TSR.** Todas as flags citadas existem na versão 2.1.312. `acceptEdits` e `auto` editam de fato; **`dontAsk` NÃO edita — nega a edição automaticamente**, contrariando a proposta do TSR de usar `dontAsk` como padrão. Recomendo trocar a proposta para `acceptEdits`. |
| Combinação Seatbelt + `claude -p` rodando de fato | **Não fechado / inviável dentro do tempo do spike.** `claude -p` sob Seatbelt restrito ao worktree trava indefinidamente porque carrega os MCP servers pessoais do dono configurados em `~/.claude.json` real. Isolar com `--strict-mcp-config` + `--mcp-config vazio` + `--setting-sources vazio` evita o travamento mas quebra a autenticação OAuth (erro "OAuth session expired"). Usar `--setting-sources user` volta a travar (por causa de MCP/plugins no settings.json real do dono). **Recomendação: o produto precisa usar um `HOME`/diretório de config do Claude Code dedicado e mínimo para o processo filho, não o HOME real do dono** — isso elimina o problema na raiz (sem MCP/plugins pessoais para carregar). Esse teste específico (HOME dedicado + Seatbelt + claude -p) não foi executado por falta de tempo/orçamento; fica como próximo passo claro. |
| `--restricted` do CLI (sem Seatbelt) | **Achado crítico: quebra OAuth.** Toda chamada com `--restricted` falhou com "Failed to authenticate: OAuth session expired" no ambiente do dono, mesmo com login válido confirmado antes/depois. Só funcionou passando `--settings` explícito para o settings.json real do dono — que contém um `ANTHROPIC_AUTH_TOKEN` (gateway de terceiros), não login OAuth puro. **Não ficou claro se o problema é específico desse gateway customizado ou geral do `--restricted`.** Além disso, confirmado que `--restricted` confina Read/Edit/Write ao diretório de trabalho, mas **não confina Bash** (leu arquivo fora via `cat`). Isso reforça que o CLI sozinho não basta; o Seatbelt é indispensável. |
| Sandbox-exec deprecated (impacto) | Registrado com honestidade: funciona hoje, Apple marca como deprecated sem alternativa de primeira classe equivalente para processos fora de App Sandbox. Risco real de obsolescência futura, sem prazo conhecido. |
| Ambiente/instalação | **Nada foi instalado no sistema.** Rust/cargo usados pela toolchain órfã pré-existente (`~/.rustup/toolchains/stable-aarch64-apple-darwin/bin`), por caminho absoluto, PATH exportado só na sessão do comando. Único download: a crate `tokio` via `cargo build` dentro do projeto cargo temporário (explicitamente permitido). Nada instalado via brew/rustup/npm -g. |
| Repo squad-bots | **Intocado.** `git status --short` antes e depois mostra só os untracked pré-existentes (`.ai-memory.toml`, `AGENTS.md`, `CLAUDE.md`, `adr/`, `tsr/`). Nenhum arquivo de código do produto foi criado. |
| Segredos | Ver seção "Achado sensível" abaixo — não reexibido, mascarado. |

## Achado sensível (reportar ao dono, não é opcional)

Ao depurar por que `--restricted` quebrava a autenticação, precisei inspecionar `~/.claude/settings.json` do dono (leitura legítima de depuração, não é um arquivo de credencial dedicado como Keychain). Esse arquivo contém, em texto plano, um bloco:
```
"env": { "ANTHROPIC_BASE_URL": "<URL-DO-GATEWAY>", "ANTHROPIC_AUTH_TOKEN": "sk-...(mascarado)..." }
```
Ou seja: **o dono está configurado hoje para autenticar o Claude Code via um token de API fixo, em variável de ambiente, roteado por um gateway de terceiros, e não pelo login OAuth nativo do Claude Code (regra inegociável 3 do squad-bots).** Isso é uma configuração pessoal do ambiente do dono, não algo que este spike criou ou alterou — não copiei, não gravei em nenhum lugar além desta frase mascarada, e não vou reexibir o valor. Reporto porque (a) explica o comportamento de `--restricted` quebrar OAuth (o fluxo real não é OAuth puro), e (b) pode ser relevante para a decisão de arquitetura do squad-bots v1, que assume "login OAuth do CLI oficial do dev" como único caminho de autenticação (regra 3). **Recomendo ao dono decidir se esse gateway personalizado deve ser suportado pelo squad-bots (como uma forma válida de "login oficial") ou se o ambiente de testes do squad-bots deve usar uma sessão OAuth pura, sem o gateway, para não confundir os resultados dos próximos spikes.**

## Ambiente (igual ao relatado na etapa 1, reconfirmado)

- macOS 26.5 (BuildVersion 25F71) arm64, Darwin Kernel 25.5.0.
- `sandbox-exec` em `/usr/bin/sandbox-exec`, confirmado DEPRECATED pelo `man`, mas funcional.
- `claude --version` = `2.1.312 (Claude Code)`.
- `rustc/cargo` não estão no PATH por padrão; toolchain órfã usada por caminho absoluto: `rustc 1.93.0`, `cargo 1.93.0`.
- Um restart do servidor MCP ocorreu no meio da execução deste spike, limpando o `TMPDIR` anterior e derrubando a disponibilidade do servidor `ai-memory`. Os testes essenciais do Spike C foram refeitos numa nova pasta temporária após o restart; os resultados qualitativos são idênticos aos da primeira rodada (perdida).

## Detalhes completos

- Spike A (Seatbelt / CA9 / CA28): ver `spikes-spike-20261118-a-seatbelt.md`.
- Spike B (chamada do claude / TSR 6.2): ver `spikes-spike-20261118-b-claude.md`.
- Spike C (ambiente do processo filho / CA31): ver `spikes-spike-20261118-c-env.md`.

## Tabela de resultados por critério

| Critério | Resultado | Evidência |
|---|---|---|
| CA9 | Passou | Spike A.1/A.2: tabela de 6 casos (ler/escrever dentro e fora, travessia, symlink), todos com o comportamento esperado e comandos/saídas reais registrados. |
| CA28 | Parcial / decisão do dono necessária | Spike A.3: Seatbelt comprovadamente filtra só IP:porta (teste cruzado com `example.com` passando na porta 443). Mitigação adicional (proxy local com allowlist de domínio) testada e funcionando, mas é complexidade extra não decidida pelo ADR/TSR. |
| CA31 | Passou (com lacuna) | Spike C: prova de `env_clear()` + lista explícita funcionando; `claude -p` funcionou só com `PATH`, mas teste foi trivial ("diga OK"), não cobriu edição/verificação nem chamada por caminho absoluto. |
| TSR 6.2 | Confirmado com uma correção | Spike B.1: todas as flags existem; tabela de permission-mode mostra que `dontAsk` nega edição (contrário à proposta do TSR) e `acceptEdits`/`auto` editam de fato. |

## Pontos inviáveis ou arriscados

1. **Filtro de rede por domínio não é nativo do Seatbelt** — só por IP/porta. Exige proxy local extra para cumprir CA28 "literal" (só o provedor de IA). Decisão do dono: aceitar "só porta 443, qualquer host" como suficiente, ou exigir o proxy local.
2. **`claude -p` sob Seatbelt restrito trava** quando herda os MCP servers pessoais do dono. Não cheguei a uma combinação que funcione rápido, autentique e fique isolada dentro do tempo do spike. Caminho recomendado (não testado): HOME/CLAUDE_CONFIG_DIR dedicado ao squad-bots, sem MCP pessoais.
3. **`--restricted` quebra OAuth** no ambiente real do dono (que usa um gateway de terceiros via token de API, não OAuth puro — ver achado sensível). Não sei se isso se repete com OAuth puro.
4. **`--restricted` não confina Bash**, só Read/Edit/Write nativos — reforça que o isolamento real tem que vir do SO (Seatbelt), não do CLI.
5. **`--tools` com nome de ferramenta inválido não dá erro visível** — risco de erro de configuração do squad-bots passar silencioso.
6. **`sandbox-exec` é deprecated** sem substituto de primeira classe conhecido; funciona hoje, risco de quebra futura sem aviso.
7. **O dono usa um token de API fixo via gateway de terceiros**, não OAuth nativo — acha a regra inegociável 3 em tensão com o ambiente real de testes (achado sensível, decisão do dono).
8. **Servidor ai-memory ficou indisponível nesta sessão** (antes e depois do restart) — as páginas deste spike não foram persistidas na memória real, só em arquivo local. Precisa de ação manual do dono/orchestrator para migrar o conteúdo.

## Perguntas para o dono

1. CA28: aceitar "Seatbelt libera só porta 443, qualquer host" como suficiente para a v1, ou exigir a camada extra de proxy local com allowlist de domínio desde já?
2. TSR seção 6.2: aprovar a troca de `dontAsk` para `acceptEdits` como modo padrão de correção automática (dado que `dontAsk` nega edições)?
3. Isolamento de configuração do `claude` chamado pelo squad-bots: usar um `HOME`/diretório de config dedicado (não o HOME real do dev) para evitar herdar MCP servers e plugins pessoais? Isso parece necessário para o Seatbelt não travar, mas precisa ser testado e decidido.
4. Sobre o gateway de terceiros configurado no ambiente pessoal do dono via `ANTHROPIC_AUTH_TOKEN`: isso deveria contar como "programa oficial logado" (regra 3) para fins do squad-bots, ou o ambiente de testes/produção deveria usar OAuth puro do Claude Code?
5. Quer que eu (ou outro spike) teste a combinação específica "HOME dedicado + Seatbelt + claude -p com acceptEdits + edição real de arquivo", que ficou como lacuna clara deste spike?
6. Como preferir persistir estas páginas agora que o `ai-memory` está indisponível: tentar de novo mais tarde na mesma sessão, delegar a outro agente com acesso ao MCP, ou copiar manualmente o conteúdo dos arquivos locais para o ai-memory?
