# TSR squad-bots: stack Rust + Tauri 2.x

**Tipo:** tsr | **Status:** aprovado (pelo dono em 2026-11-17; revisão da seção 6.2 em 2026-11-18, após o spike; seções 5, 6.2, 11, 15, 16 e 17 revistas em 2026-12-04 pela decisão 008) | **Cliente:** Dono | **Projeto:** squad-bots | **Repo:** squad-bots | **Autor:** tech-lead (texto consolidado pelo revisor) | **Data:** 2026-11-17 | **Relacionados:** [decisions/004-tauri-rust-e-nucleo-separado.md, decisions/005-multiplataforma-e-produto-publico.md, decisions/008-gateways-e-provedores-compativeis.md, adr/adr-20261117-adr-portas-adaptadores.md, specs/001-fatia-devops-esteira.md, spikes/spike-20261118-isolamento-e-claude.md]

**Tags:** [tsr, stack, tecnologia, cliente/dono, projeto/squad-bots, repo/squad-bots, status/aprovado]

---

## 1. Resumo executivo

O squad-bots é um aplicativo de desktop multiplataforma (macOS na v1, Windows e Linux no desenho) construído com Tauri 2.x para a janela e Rust para o núcleo. Não há servidor, nuvem, Postgres, Redis nem fila externa. O núcleo fica separado da janela (decisão 004), roda em segundo plano com a janela fechada (bandeja do sistema, CA20) e fala com provedores externos apenas pelos CLIs oficiais do usuário (`az` e `claude`, do Claude Code), nunca por credencial herdada do ambiente do dev (regras inegociáveis 2 e 3).

Este TSR traduz as decisões de arquitetura do ADR (portas e adaptadores, decisão 003; isolamento por sistema, decisão 005; licenciamento como porta, decisão 006; modo de autenticação como dado, decisão 008) em stack tecnológica concreta para o núcleo (Rust) e a janela (web dentro do Tauri).

---

## 2. Decisão de stack

Rust + Tauri 2.x já está decidido (decisão 004). Alternativas como Electron e Java foram descartadas lá; este TSR não as reavalia nem usa matriz com notas.

---

## 3. Stack definida

### 3.1. Núcleo (backend): Rust

| Camada | Tecnologia | Justificativa |
|--------|------------|---------------|
| Linguagem | Rust stable (edition 2024), toolchain fixada via `rust-toolchain.toml` na versão instalada (1.100.0 em 2026-11-18) | Decisão 004. Segurança de memória, concorrência sem data races, binário único por SO, sem runtime. |
| Runtime assíncrono | Tokio | Padrão de fato no ecossistema Rust; suporte a `tokio::process` para filhos restritos. |
| Portas e adaptadores | Traits Rust + injeção manual de dependência | O núcleo conhece traits (portas); adaptadores são implementações concretas (ADR seção 2). |
| Banco de estado | SQLite embutido com `rusqlite` | Arquivo único na pasta de dados do app, nunca dentro do clone do dev. ACID, consultas SQL, sem servidor (regra 1, decisão 004). |
| Serialização | serde + serde_json | Estruturas internas e comunicação com a janela. |
| Formato de configuração | TOML | Arquivo `projeto.toml` na pasta de dados do app, sem segredos (seção 11). |
| Keyring | crate `keyring` | Cofre nativo de cada sistema. O cofre guarda o valor da credencial; o banco guarda só `tipo` e `local`, nunca o valor. Usado de verdade a partir da fatia 2, no modo endereço e chave (decisão 008). |
| Processos filhos | `tokio::process::Command` com `env_clear()` e lista explícita | Sem `clap`. Argumentos como vetor, sem shell e sem concatenação de texto (CA21, CA31, ADR seção 3). |
| CLI Azure | `az` (binário do usuário, via `az login`) | Processo filho; nenhum token do Azure guardado pelo app (decisão 002). |
| CLI `claude` | `claude` (binário do usuário) | Processo filho; login normal do Claude Code em diretório de configuração próprio do app (seção 6.2). Opções confirmadas com `claude --help` e pelo spike, versão 2.1.312. |
| Filtro de segredos | Módulo próprio do núcleo (regex + allowlist) | Remove tokens, chaves e connection strings de logs antes de qualquer envio ao modelo (CA2). A partir da fatia 2 também mascara o formato da chave cadastrada (CA33). |
| Testes | `cargo test` + adaptadores falsos | Adaptador falso de Azure e de `claude` testa o fluxo sem rede real (CA19). |
| Checagem de licenças | `cargo-deny` | Bloqueia GPL e AGPL (CA27, decisão 006). |

### 3.2. Janela (frontend), dentro do Tauri 2.x

| Camada | Tecnologia | Justificativa |
|--------|------------|---------------|
| Framework web | React + Vite (SPA, sem SSR) | Compatível com Tauri; ecossistema maduro e templates oficiais. |
| Linguagem | TypeScript | Tipagem e manutenção. |
| Gerenciador de pacotes | pnpm | Lockfile determinístico, rápido. |
| State | Zustand (opcional, só se justificar) | Só se a complexidade da interface exigir. |
| Estilização | Tailwind CSS (opcional, só se justificar) | Só se o design exigir. |
| Data fetching | Nenhum | O polling de PRs e runs é feito pelo núcleo em Rust. A janela chama comandos Tauri e recebe eventos Tauri. |
| Janela ↔ núcleo | Comandos Tauri (`invoke`) + eventos Tauri (`emit`) | A janela chama o núcleo; o núcleo avisa a janela por eventos. |

### 3.3. Framework web da janela: justificativa

1. Tauri serve o front como arquivos estáticos e expõe comandos e eventos via `@tauri-apps/api`; qualquer SPA funciona, e React é o mais maduro nesse ecossistema.
2. SPA não precisa de SSR nem de Node na máquina do usuário; o Vite gera os estáticos e o Tauri os empacota.
3. Vue/Nuxt e Angular foram considerados e não trazem ganho para este caso.
4. **Time:** o dono já trabalha com TypeScript/React nos seus próprios produtos (histórico de memória), reduzindo ramp-up.

---

## 4. Banco de estado

- Localização: pasta de dados do app (`app_data_dir` do Tauri). Nunca dentro do clone do dev nem do worktree.
- Formato: SQLite embutido com `rusqlite`. Arquivos JSON foram rejeitados: SQLite dá ACID, consultas estruturadas (histórico, PRs tratadas, runs) e leitura e escrita concorrentes, sem servidor (regra 1, decisão 004).
- Tabelas: projetos, ocorrências (estados CA3 a CA15), worktrees criados, histórico de runs, configuração por projeto.
- Credenciais: o cofre do sistema guarda o valor; o banco guarda apenas `tipo` e `local`.

---

## 5. Credenciais e segredos

- O banco nunca guarda valor de credencial; só `tipo` e `local`. O valor fica no cofre do sistema via `keyring`. Nunca em arquivo, nunca em linha de comando (argumento de processo é legível por outros processos do mesmo usuário) e nunca lido de variável de ambiente herdada: a única passagem permitida é o app injetá-lo no ambiente limpo do filho, no instante da chamada.
- Na fatia 1 o app não guarda credencial de provedor: usa `az login` (sessão do dev) e o login normal do Claude Code, feito no diretório de configuração do app (regra 3, decisão 001). O app nunca herda variável de credencial de provedor do próprio ambiente (CA32). O modo endereço e chave (decisão 008), em que o app guarda no cofre a chave cadastrada pelo dev e define as variáveis de endereço e de chave do adaptador, entra na fatia 2.
- Na v1 não há segredos de assinatura: não há assinatura nem notarização. Chaves de assinatura e notarização só entram na fase de lançamento.
- Segredos do produto (chave de licença futura) nunca entram no repositório nem no app.
- Filtro de segredos: logs de CI são filtrados antes de qualquer envio a um provedor, oficial ou cadastrado pelo dev (CA2, regra 6).

---

## 6. Processos filhos e isolamento de worktree

### 6.1. Chamada do `git`

O núcleo invoca `git` por `tokio::process::Command`, com argumentos em vetor, sem shell e sem concatenação (CA21). O `current_dir` é limitado ao worktree.

- `git worktree add <worktree_dir> <commit>`: cria o worktree isolado.
- `git branch <nome>`: cria branch local.
- `git commit -m "<mensagem>"`: commit local, sem push. É feito pelo app, não pelo modelo.

Não há push nem abertura de PR no código (CA5, regra 1). A revisão confere por busca.

### 6.2. Chamada do CLI `claude` (Claude Code)

O núcleo invoca `claude` por `tokio::process::Command`, com `current_dir` no worktree, `env_clear()` e só as variáveis da lista explícita (mínimo: `PATH`, e as que o diretório de configuração exigir), sem nenhuma variável de credencial herdada do ambiente do app. No modo endereço e chave (fatia 2) o adaptador acrescenta as variáveis de endereço e de chave daquele projeto, cujos nomes pertencem ao adaptador e nunca ao arquivo de configuração, com o valor da chave lido do cofre no instante da chamada. O perfil de rede do sandbox é derivado do modo de autenticação (ADR seção 8.1), não fixo no adaptador.

**Opções confirmadas por `claude --help` e pelo spike de 2026-11-18 (versão 2.1.312).** Vetor de argumentos, sem shell, um argumento por item:

- `-p`
- `--output-format json`
- `--permission-mode acceptEdits`
- `--tools <lista mínima de ferramentas de arquivo>` (sem Bash, sem web; nomes exatos a confirmar no spike D)
- `--strict-mcp-config` (sem MCP)
- `--max-budget-usd <valor>`
- `--no-session-persistence`
- `--add-dir <diretório>` (se necessário)
- `--setting-sources` e `--settings` (se necessário)

**`--permission-mode`:** o spike mostrou que `acceptEdits` e `auto` editam arquivos e que `dontAsk` NEGA as edições. Padrão do app: `acceptEdits`. `bypassPermissions` e `--dangerously-skip-permissions` nunca são usados.

**`--tools`:** um nome de ferramenta inválido não gera erro visível. O app valida os nomes da lista contra os nomes conhecidos e confere na resposta quais ferramentas ficaram ativas (CA29).

**`--max-budget-usd`:** é uma medida do próprio Claude Code e vale como melhor esforço. Não há garantia de que um endereço cadastrado pelo dev a respeite, então o controle duro de consumo é a contagem de chamadas e de tentativas feita pelo app (CA35, ADR seção 7).

**`--restricted`:** confina Read, Edit e Write ao diretório de trabalho, mas NÃO confina Bash, e falhou a autenticação no ambiente do dono. Não é usado como mecanismo de isolamento; o isolamento vem do Seatbelt. Reavaliar no spike D se pode ser somado sem quebrar o login.

**Configuração dedicada:** o app chama o `claude` com um diretório de configuração próprio na pasta de dados do app, para o filho não herdar MCP, plugins, hooks e variáveis pessoais do dev (isso travava o `claude` dentro do sandbox no spike). O dev faz o login normal do Claude Code nesse diretório uma vez. O mecanismo exato (variável de ambiente ou opção do CLI) e o funcionamento do login nesse diretório são confirmados no spike D (CA32).

**Escopo:** o diretório de trabalho do processo filho é convenção, não isolamento. A mitigação forte vem do adaptador de isolamento do macOS (Seatbelt), válida somente após o teste CA9 passar (ADR seções 8.1 e 8.2). Windows e Linux só têm mitigação até receberem seus adaptadores.

**Tempo limite:** o app impõe tempo limite e encerra o processo filho que não responde (CA12).

**Versão:** verificar `claude --version` e as opções na instalação, pois podem mudar entre versões. Nenhuma opção é usada sem essa conferência.

---

## 7. Esteira de build: GitHub Actions, matriz macOS, Windows e Linux

**Provedor:** GitHub Actions (o repositório está no GitHub). Azure Pipelines não constrói o produto.

**Arquivo:** `.github/workflows/build.yml`.

- Matriz: macOS (macos-latest), Windows (windows-latest), Linux (ubuntu-latest). Compilar e testar o núcleo nos 3 sistemas desde cedo (CA22).
- Job Linux: instala as dependências de sistema do Tauri (webkit2gtk, libssl etc.) antes de compilar.
- Job `build-test-matrix`: instala Rust com a versão do `rust-toolchain.toml` (número fixado), `cargo build --release`, `cargo test` (adaptadores falsos), `cargo deny check`, build do front (Vite) e build do Tauri (`cargo tauri build`).
- Gatilho: push e PR na branch principal.
- Agentes hospedados do GitHub bastam na v1.
- Falha em qualquer um dos 3 sistemas bloqueia o merge. O que só existe no Mac fica atrás de trait com adaptador "não suportado" nos outros.

---

## 8. Checagem de licenças: cargo-deny

- Bloqueia GPL e AGPL no binário distribuído (CA27, decisão 006). O produto é proprietário.
- Step `cargo deny check` no job `build-test-matrix`; falha o build se houver licença incompatível. Relatório como artefato.
- Escopo: todas as dependências, diretas e transitivas, de `core`, `adapters`, `src-tauri` e do front.

---

## 9. Distribuição v1

- `.dmg` simples para macOS, uso do dono.
- Sem assinatura e sem notarização na v1; não há job de assinatura nem segredos de assinatura.
- Atualização automática fora da v1 (conflita com CA25): sem plugin de updater e sem aviso de atualização.
- Instaladores Windows (`.msi`) e Linux (`.deb`, `.rpm`, AppImage), assinatura e notarização ficam para a fase de lançamento, com a conta de desenvolvedor Apple.

---

## 10. Estrutura de crates (proposta)

```
squad-bots/
├── crates/
│   ├── core/       # traits (portas), entidades, regras, adaptadores falsos (teste)
│   └── adapters/   # um crate com módulos: azure, claude_code, keyring, storage, isolation, notification (separar depois, se precisar)
├── src-tauri/      # app Tauri (janela, comandos, eventos, bandeja), capabilities
├── front/          # SPA React + Vite (TypeScript)
├── .github/workflows/build.yml
├── Cargo.toml      # workspace
└── rust-toolchain.toml
```

- `core` não depende de adaptador. `adapters` depende de `core`. `src-tauri` depende dos dois, expõe comandos e injeta as implementações na inicialização.
- Não existem crates `tauri-core` nem `tauri-app` separados na fatia 1.

---

## 11. Formato de configuração

- Arquivo local sem segredos, por projeto (decisão 003): `projeto.toml` na pasta de dados do app.
- Formato: TOML.
- Chaves: `nome`, `id`, `hospedagem` (tipo Azure DevOps, organização e projeto), `repositorios` (caminho_local, pipelines, branches monitoradas), `intervalo_prs`, `intervalo_run`, `limite_espera_run`, `teto_tentativas`, `limite_diario_chamadas_modelo` (100 por projeto por dia; obrigatório no modo endereço e chave), `variaveis_ambiente_filho` (lista explícita das variáveis repassadas ao processo filho; CA31), `comando_verificacao` (opcional), `memoria` (opcional), `agents` (lista com provedor, modo de autenticação e modelo). No modo endereço e chave, o projeto guarda o endereço e uma referência à entrada do cofre, nunca o valor da chave, e nunca o nome da variável de ambiente, que pertence ao adaptador.
- O diretório de configuração do `claude` fica na pasta de dados do app, gerenciado pelo app (não é uma chave editável do projeto).
- Nenhum valor de cliente ou empresa fixo no código (CA18). O endereço do provedor é configuração do usuário, nunca constante do produto.
- Serialização com `serde`.

---

## 12. Armazenamento local

- Pasta de dados do app: banco `estado.db`, histórico de ocorrências, worktrees criados, diretório de configuração do `claude`, logs locais filtrados.
- Nunca dentro do clone do dev. Estado e histórico ficam locais, nunca em servidor do produto (regras 1 e 5, decisões 004 e 005).

---

## 13. Núcleo em segundo plano com janela fechada

- Bandeja do sistema: o ícone permanece quando a janela fecha e o núcleo continua acompanhando PRs e esteiras (CA20).
- Só encerra quando o dev escolhe Sair na bandeja; fechar a janela apenas a esconde.
- Ao reabrir a janela, o núcleo re-sincroniza o estado (PRs concluídas com o app fechado).
- O núcleo roda no crate `core`, independente da janela, acionado por timers.

---

## 14. Interface recebe avisos

- `invoke`: janela para núcleo (listar projetos, ligar ou desligar agent, ver ocorrência).
- `emit`: núcleo para janela (nova ocorrência, run falhou, correção aplicada, teto atingido, notificação).
- Notificação nativa do sistema, quando disponível.
- Estados da ocorrência: `PR_ACOMPANHADA`, `AGUARDANDO_RUN`, `RUN_EM_ANDAMENTO`, `RUN_OK`, `DIAGNOSTICANDO`, `CORRIGIDA_LOCAL`, `NAO_CORRIGIVEL`, `TETO_ATINGIDO`, `DESCARTADA`.

---

## 15. Estratégia de testes com adaptador falso

- Teste do fluxo de correção com adaptador falso no lugar do Azure e do `claude` (CA19).
- Falso de Azure: simula PRs concluídas, runs ok ou com falha e logs de CI com segredos injetados (testa o filtro, CA2).
- Falso de `claude`: simula `CORRIGIVEL` e `NAO_CORRIGIVEL` e o diff, sem chamar o modelo.
- Teste de isolamento (CA9): acesso fora do worktree, `../` e link simbólico para fora são bloqueados.
- Teste de rede (CA28): porta 80 e outras portas falham; no modo login oficial só a 443 conecta. Na fatia 2, o modo loopback também recusa uma segunda porta de loopback.
- Teste do filtro de segredos: amostras não chegam ao modelo nem são gravadas (CA2).
- Teste do ambiente do filho (CA31 e CA32): variáveis sentinela, inclusive de credencial de provedor, não chegam ao processo filho em nenhum modo.
- Fatia 2: teste de que a chave cadastrada não aparece em arquivo, banco, log, aviso nem linha de comando (CA33), e teste com provedor falso que ignora o orçamento informado ao CLI, confirmando que teto e limite diário continuam valendo (CA35).
- `cargo test` nos 3 sistemas na esteira.

---

## 16. Riscos e mitigações

| Risco | Mitigação |
|-------|-----------|
| Curva de Rust | Decisão 004 fixa Rust; revisão focada em `unwrap` em produção, erros tratados e processos sem concatenação de texto. |
| Tauri 2.x relativamente novo | Plugins oficiais cobrem bandeja e notificação; manter a versão fixada. |
| Isolamento só mitigação em Windows e Linux na v1 | Decisão 005 aceita; adaptadores entram depois pela mesma porta. |
| Licenças GPL ou AGPL no binário | `cargo-deny` bloqueante na esteira (CA27). |
| `claude` ou `az` deslogado, expirado ou sem resposta | Aviso claro, tempo limite, sem loop (CA12). |
| Opções do `claude` mudarem | Confirmadas na 2.1.312; conferir a versão instalada. |
| `--tools` com nome inválido passa em silêncio | O app valida os nomes e confere as ferramentas ativas na resposta (CA29). |
| Diretório de configuração dedicado ainda não validado com login e sandbox | Spike D antes da implementação do adaptador do `claude` (CA32). |
| Rede: só filtro por porta no Seatbelt | Aceito na v1 pelo dono nos modos login oficial e endereço remoto (CA28); mitigado por modelo sem Bash e sem web, ambiente limpo e revisão do diff. Proxy com lista de domínios (testado no spike) no lançamento. No modo loopback a rede do filho já fica fechada. |
| Teto por dólar não garantido por endereço cadastrado | `--max-budget-usd` é medida do Claude Code; um endereço cadastrado pode ignorá-lo. O controle duro passa a ser a contagem de chamadas e de tentativas pelo app (CA35); `limite_diario_chamadas_modelo` obrigatório nesse modo. |
| Gateway cadastrado vê o conteúdo enviado ao modelo | Aviso explícito com confirmação no cadastro e endereço visível na tela do projeto (CA34); filtro de segredos continua obrigatório (CA2, regra 6). |
| `sandbox-exec` (Seatbelt) obsoleto na Apple | Funciona hoje e pode mudar; não cobre falha do SO nem fuga do sandbox; acompanhar a Apple e prever adaptador alternativo. |

---

## 17. Dependências do TSR com o ADR vigente

- Isolamento no macOS é mitigação forte via Seatbelt, válida somente após o teste CA9 passar (ADR seção 8.2). O spike de 2026-11-18 passou o teste de arquivos.
- Rede do processo filho: perfil derivado do modo de autenticação (ADR seção 8.1). No modo login oficial, TCP 443 mais DNS, limite aceito pelo dono (CA28).
- O processo filho recebe só as variáveis de uma lista explícita por projeto (CA31, ADR seção 8.3) e nunca credencial herdada do ambiente do app (CA32).
- Limite diário de chamadas ao modelo: 100 por projeto por dia, contado pelo app e válido nos dois modos (ADR seção 7, CA35).
- Critérios citados vão até CA35 (CA33 a CA35 definidos na decisão 008 e na spec 001 v6, implementação na fatia 2).

---

## 18. Roadmap de evolução da stack

| Fase | Escopo | Stack relevante |
|------|--------|-----------------|
| **Fatia 1 (v1, agora)** | Devops vigilante, Azure, macOS, só o modo login oficial | Rust + Tauri 2.x + React/Vite + SQLite + keyring + `.dmg` + GitHub Actions (3 sistemas) |
| **Fatia 2** | Modo sob demanda por projeto, agents de outras áreas, modo endereço e chave e modelo reserva | Mesmo stack; uso efetivo do cofre; sem GitHub nem GitLab |
| **Fatia 3** | Adaptadores GitHub e GitLab | Mesmo stack; novos adaptadores por trait |
| **Depois** | Trial, licença, instaladores Windows e Linux, assinatura e notarização, proxy com filtro de domínio, lançamento | Adaptador de licença como porta (decisão 006); `.dmg` assinado e notarizado |

---

## 19. Conclusão

Rust + Tauri 2.x para núcleo e janela, React + Vite (SPA) no front, SQLite embutido (`rusqlite`), TOML para configuração, `keyring` para o cofre, `tokio::process` (sem `clap`, com ambiente limpo) para chamar `git` e `claude` restritos ao worktree, GitHub Actions com matriz de 3 sistemas, `cargo-deny` bloqueando GPL e AGPL, e distribuição v1 como `.dmg` sem assinatura, sem notarização e sem atualização automática. Compatível com o ADR, as regras inegociáveis e os critérios CA1 a CA35.

---

## 20. Histórico

- Criação (tech-lead): stack, estrutura de crates, esteira GitHub Actions, distribuição `.dmg`, roadmap em fatias.
- Revisão do dono: remoção de conteúdo interno e da matriz de decisão; chamada do `claude` por vetor de argumentos com opções confirmadas; roadmap na ordem do dono; v1 sem assinatura nem notarização; alinhamento com o ADR (CA28 a CA31).
- Consolidação do revisor: nome do provedor corrigido para Claude Code; isolamento descrito como convenção mais Seatbelt validado pelo CA9; chaves `limite_diario_chamadas_modelo` e `variaveis_ambiente_filho` incluídas na configuração.
- 2026-11-17: aprovado pelo dono. Status "aprovado".
- 2026-11-18: revisão da seção 6.2 após o spike, com decisões do dono: `acceptEdits` no lugar de `dontAsk`; modelo sem Bash; `--restricted` não usado como isolamento; diretório de configuração dedicado e login normal; CA28 como TCP 443 mais DNS; Rust fixado em 1.100.0; CA32 incluído.
- 2026-12-04: decisão 008 aprovada pelo dono. Seção 5 passa a proibir chave em arquivo e em linha de comando e a prever o modo endereço e chave na fatia 2; seção 6.2 descreve as variáveis construídas pelo adaptador, o perfil de rede derivado do modo e o `--max-budget-usd` como melhor esforço; seção 11 ganha `modo de autenticação`, endereço e referência ao cofre; seção 15 ganha os testes de CA33 e CA35; seção 16 ganha os riscos de teto não garantido e de gateway que vê o conteúdo; seção 17 passa a citar CA35; roadmap da fatia 2 inclui o modo endereço e chave.
