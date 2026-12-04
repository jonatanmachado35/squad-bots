# TSR squad-bots: stack Rust + Tauri 2.x

**Tipo:** tsr | **Status:** aprovado | **Cliente:** Dono | **Projeto:** squad-bots | **Repo:** squad-bots | **Autor:** tech-lead | **Data:** 2026-11-17 | **Relacionados:** [decisions/004-tauri-rust-e-nucleo-separado.md, decisions/005-multiplataforma-e-produto-publico.md]

**Tags:** [tsr, stack, tecnologia, cliente/dono, projeto/squad-bots, repo/squad-bots, status/aprovado]

---

## 1. Resumo executivo

O squad-bots é um aplicativo de desktop multiplataforma (macOS na v1, Windows e Linux no desenho) construído com **Tauri 2.x** para a janela e **Rust** para o núcleo. Não há servidor, nuvem, Postgres, Redis nem fila externa. O núcleo fica separado da janela (decisão 004), roda em segundo plano com a janela fechada (bandeja do sistema, CA20) e fala com provedores externos apenas pelos CLIs oficiais do usuário (`az`, `claude` do Claude Code), nunca por token extraído de variável de ambiente (regras inegociáveis 2 e 3).

Este TSR traduz as decisões de arquitetura do ADR (portas e adaptadores, decisão 003; isolamento por sistema, decisão 005; licenciamento como porta, decisão 006) em stack tecnológica concreta e viável para backend (Rust) e frontend (janela web dentro do Tauri).

---

## 2. Matriz de decisão (critérios do TSR)

| Critério | Peso | Rust + Tauri | Alternativa Electron + Node | Alternativa Java + JavaFX |
|----------|------|--------------|-----------------------------|---------------------------|
| Time Expertise | 30% | 4 (Rust exigível pela decisão 004; curva de ramp-up esperada) | 5 (se o time souber JS/TS) | 3 |
| Ecosystem Maturity | 20% | 4 (Tauri 2.x maduro, crates estáveis, keyring, cargo-deny) | 5 | 4 |
| Pattern Fit | 20% | 5 (traits = portas, adaptadores naturais, sem dependência do núcleo em janela) | 3 (janela e lógica misturadas) | 3 |
| Performance/Cost | 15% | 5 (binário nativo, leve, sem runtime pesado, multi-SO desde cedo) | 3 (Electron pesa RAM) | 4 |
| Hiring Market | 10% | 3 (Rust menos abundante, mas suficiente para produto de dono) | 5 | 4 |
| Maintenance | 5% | 5 (estabilidade, sem quebra frequente, sem servidor para manter) | 4 | 4 |
| **TOTAL** | 100% | **4.45** | **4.05** | **3.65** |

**Decisão:** Rust + Tauri 2.x. Já decidido no ADR (decisão 004); a matriz confirma que não há razão técnica para mudar.

---

## 3. Stack definida

### 3.1. Núcleo (backend) — Rust

| Camada | Tecnologia | Justificativa |
|--------|------------|---------------|
| Linguagem | Rust 1.8x+ (edition 2024) | Decisão 004. Segurança de memória, concorrência sem data races, binário único por SO, sem runtime. |
| Runtime assíncrono | Tokio | Padrão de fato no ecossistema Rust; suporte a `tokio::process` para filhos restritos (requisito 5 do TSR). |
| DI / portas e adaptadores | Traits Rust + injeção manual de dependência | O núcleo conhece traits (portas). Adaptadores são implementações concretas. Nenhuma dependência do núcleo em adaptador (ADR seção 2). |
| Banco de estado | SQLite embutido (rusqlite ou sqlx com SQLite) | Arquivo único na pasta de dados do app (Tauri app data dir), nunca dentro do clone do dev. ACID, consultas SQL, zero dependência de servidor externo (regra inegociável 1, decisão 004). |
| Serialização | serde + serde_json | Formato de configuração local (arquivo, sem segredos). |
| Keyring | crate `keyring` | Cofre nativo de cada sistema (macOS Keychain, Windows Credential Manager, Linux Secret Service). Só tipo e local, nunca valor de segredo (requisito 2 do TSR). |
| Processos filhos | `tokio::process::Command` | Sem `clap` para processo filho (requisito 5). Diretório de trabalho limitado ao worktree do projeto; sem montagem de comando por concatenação de texto (CA21, ADR seção 3). |
| CLI Azure | `az` (binário do usuário, via `az login`) | Chamado como processo filho; nenhum token do Azure guardado pelo app (decisão 002). |
| CLI Claude Code | `claude` (binário do usuário, logado) | Chamado como processo filho; conta do próprio dev (regra inegociável 3, decisão 001). |
| Filtro de segredos | crate próprio do núcleo (regex + allowlist) | Remove tokens/chaves/connection strings de logs de CI antes de qualquer envio ao modelo (CA2, ADR seção 3.1). |
| Testes | `cargo test` + mocks/adaptadores falsos | Adaptador falso de Azure e de `claude` para testar o fluxo de correção sem rede real (CA19). |
| Checagem de licenças | `cargo-deny` | Bloqueia GPL e AGPL (CA27, decisão 006). Integrado na esteira (seção 6.2). |

### 3.2. Janela (frontend) — dentro do Tauri 2.x

| Camada | Tecnologia | Justificativa |
|--------|------------|---------------|
| Framework web da janela | **React + Vite** (SPA, sem SSR) | Justificativa detalhada na seção 4. Lovable não se aplica (requisito 4). |
| Linguagem do front | TypeScript | Tipagem, manutenção, alinhamento com o ecossistema do dono. |
| Gerenciador de pacotes | pnpm | Workspaces, lockfile determinístico, rápido. |
| State | Zustand (leve) ou React Context | Estado simples da UI (lista de projetos, ocorrências, avisos). |
| Data fetching | TanStack Query (React Query) | Cache, sincronia com comandos Tauri, polling de PRs/run (espec 001 itens 2 e 3). |
| Estilização | Tailwind CSS | Rápido, consistente, sem dependência de biblioteca de componentes pesada. |
| Ícones | Lucide React | Leve, consistente. |
| Comunicação Janela ↔ Núcleo | Comandos Tauri (`invoke`) + eventos Tauri (`emit`) | A janela chama o núcleo via comandos; o núcleo avisa a janela via eventos (bandeja, notificações, estados de ocorrência). |
| Build do front | Vite | Build rápido, saída estática servida pelo Tauri. |

**Por que não Lovable:** Lovable gera interfaces visuais para Next.js/Vue/Angular hospedadas na web. O squad-bots é um app de desktop local, instalável, sem servidor, com janela dentro do Tauri. O front é construído pelo time como SPA dentro do Tauri, não por Lovable.

---

## 4. Framework web da janela — justificativa (requisito 4)

**Escolha:** React + Vite (SPA), dentro do Tauri 2.x.

**Justificativa:**

1. **Compatibilidade com Tauri:** Tauri serve o front como arquivos estáticos e expõe comandos/eventos via JS (`@tauri-apps/api`). Qualquer SPA funciona; React é a escolha mais madura nesse ecossistema (templates oficiais do Tauri, exemplos abundantes).
2. **Ecossistema:** maior comunidade, mais bibliotecas (TanStack Query, Zustand, Tailwind, Lucide), facilidade de encontrar docs e profissionais.
3. **Sem servidor:** SPA não precisa de SSR nem de Node rodando na máquina do usuário. O Vite builda uma vez; o Tauri empacota os arquivos estáticos no binário.
4. **Time:** o dono já trabalha com TypeScript/React no ecossistema de produtos do dono (histórico de memória), reduzindo ramp-up.
5. **Lovable não se aplica:** Lovable é uma ferramenta de geração de UI web (Next.js/Vue/Angular hospedada). O squad-bots é um app desktop local, instalável, sem servidor, com janela renderida pelo WebView do SO via Tauri. O front é desenvolvido pelo time, não gerado por Lovable.

**Alternativa avaliada e rejeitada:** Vue/Nuxt e Angular. São válidos, mas adicionam curva de aprendizado para um produto de dono com time pequeno, sem ganho de pattern fit com Tauri.

---

## 5. Banco de estado (requisito 1)

- **Localização:** pasta de dados do app (Tauri app data dir, `app_data_dir` da API do Tauri). Nunca dentro do clone do dev nem dentro do worktree do projeto.
- **Formato:** SQLite embutido (arquivo único `.db` ou `.sqlite`). Alternativa de arquivos JSON foi avaliada e rejeitada: SQLite dá ACID, consultas estruturadas (histórico de ocorrências, PRs tratadas, runs), suporte a concorrência leitura/escrita e zero servidor externo (regra inegociável 1, decisão 004).
- **Tabelas:** projetos, ocorrências (estados CA3-CA15), worktrees criados, histórico de runs, configuração por projeto.
- **Sem tabela de segredos com valor** (requisito 2): se houver registro de credencial, grava apenas `tipo` (ex: `keyring`) e `local` (ex: `cofre do sistema`), nunca o valor.

---

## 6. Credenciais e segredos (requisitos 2 e 3)

- **Nenhuma tabela de segredos com valor.** Se algo for registrado, somente `tipo` e `local` (ex: `tipo=keyring`, `local=cofre do sistema`).
- **Credenciais só por keyring** (crate `keyring`), que usa o cofre nativo de cada sistema (macOS Keychain, Windows Credential Manager, Linux Secret Service). Nunca variável de ambiente.
- **Na v1 o app não guarda credencial:** usa `az login` (sessão ativa do dev) e o login do CLI do provedor de IA (conta logada do próprio usuário, regra inegociável 3, decisão 001).
- **Segredos do produto** (chaves de assinatura, chave de licença futura) nunca entram no repositório nem no app; a esteira de build os recebe por cofre (decisão 006, item 4).
- **Filtro de segredos:** logs de CI são filtrados (tokens, chaves, connection strings) antes de qualquer envio ao modelo (CA2, ADR seção 3.1).

---

## 7. Processos filhos e isolamento de worktree (requisito 5)

- **Sem `clap`.** Para processo filho com Tokio, usar `tokio::process::Command`.
- **Chamada do `git`:** `git worktree add <worktree_dir> <commit>` com `current_dir` limitado ao worktree do projeto. O worktree fica **fora** do clone principal (CA6, espec 001 item 3.1).
- **Chamada do CLI do Claude Code (`claude`):** invocado como processo filho com `current_dir` no worktree. Sem montagem de comando por concatenação de texto (CA21). Argumentos passados como vetor (`args`), não como string de shell.
- **Restrição de escopo:** o diretório de trabalho do processo filho é limitado ao worktree. Isso é mitigação; a garantia de isolamento vem da porta de isolamento com adaptador por sistema (decisão 005, seção 9): na v1, adaptador macOS implementado; Windows e Linux são mitigação até receberem adaptadores.
- **Nenhum comando de push nem de abertura de PR** no código (CA5, regra inegociável 1). Revisão confere por busca.

---

## 8. Esteira de build — Azure Pipelines, 3 sistemas desde cedo (requisito 6, CA22)

**Provedor:** Azure Pipelines (agentes Microsoft-hosted e/ou self-hosted).

**Motivo:** o primeiro adaptador de hospedagem/esteira é Azure DevOps (decisão 002); usar Azure Pipelines mantém o ecossistema do piloto. O desenho não acopla o produto ao Azure (decisão 003): a esteira só constrói e testa; o app não depende da esteira para rodar.

**Configuração (`azure-pipelines.yml`):**

- **Matriz de sistemas:** macOS (macOS-latest), Windows (windows-latest), Linux (ubuntu-latest). Compilar e rodar testes do núcleo nos 3 desde cedo (CA22).
- **Jobs:**
  1. `build-test-matrix`: matriz `vmImage` nos 3 SO. Steps: instalar Rust (rustup stable), `cargo build --release`, `cargo test` (núcleo, com adaptadores falsos), `cargo-deny` (licenças, seção 8.2), build do front (Vite) e build do Tauri (`cargo tauri build`).
  2. `sign-and-package` (somente macOS na v1): assinatura do `.dmg` e notarização (seção 9).
- **Gatilho:** push e PR na branch principal.
- **Self-hosted vs Microsoft-hosted:** começar com Microsoft-hosted (sem infra para manter, regra inegociável 1: sem servidor 24h). Migrar para self-hosted apenas se houver necessidade de keyring/cofre ou assinatura de código em macOS que exija chave local protegida.
- **Quebra cedo:** qualquer falha de compilação ou teste em qualquer um dos 3 SO bloqueia o merge. Funcionalidade que só existe no Mac fica atrás de trait com adaptador "não suportado" nos outros SO (CA22, decisão 005).

---

## 9. Checagem de licenças — cargo-deny (requisito 7, CA27)

- **Ferramenta:** `cargo-deny`.
- **Regras:** bloquear licenças GPL e AGPL (copyleft forte) no binário distribuído (CA27, decisão 006). O produto é proprietário/código fechado (decisão 006).
- **Integração na esteira:** step no job `build-test-matrix` (`cargo deny check`) que falha o build se encontrar licença incompatível. Relatório gerado como artefato do pipeline.
- **Escopo:** todas as dependências diretas e transitórias do crate do núcleo e dos crates do Tauri/front.

---

## 10. Distribuição v1 (requisito 8)

- **Instalador v1:** `.dmg` simples para macOS.
- **Atualização automática:** incluída na v1.
- **Fora da v1:** notarização completa, instaladores Windows (`.msi`) e Linux (`.deb`/`.rpm`/AppImage). Estes entram quando o produto for lançado para outros SO.
- **Escolha entre plugin do Tauri e Sparkle:** **plugin de atualização do Tauri** (`@tauri-apps/plugin-updater`).
  - **Justificativa:** o Tauri já oferece um plugin oficial de atualização multiplataforma que funciona com o próprio binário do Tauri; não adiciona dependência externa do macOS (como o Sparkle, que é exclusivo do macOS e exigiria um segundo mecanismo para Windows/Linux no futuro). Como o desenho é multiplataforma desde já (decisão 005), usar um mecanismo único que funcione nos 3 SO é superior a escolher o Sparkle (apenas macOS) e ter que trocar depois. Notificação de atualização via evento Tauri para a janela.
- **Assinatura e notarização:** a assinatura do `.dmg` é feita na esteira (job `sign-and-package`). A notarização completa da Apple fica fora da v1 (requisito 8), mas a estrutura para assinar já existe.

---

## 11. Estrutura de crates (proposta) (requisito 9)

```
squad-bots/
├── crates/
│   ├── core/              # Núcleo: traits (portas), entidades, regras de negócio, adaptadores falsos (teste)
│   ├── adapters/
│   │   ├── azure/         # Adaptador Azure DevOps (az pipelines/repos)
│   │   ├── claude/        # Adaptador CLI Claude Code
│   │   ├── keyring/       # Adaptador de cofre de credenciais (keyring)
│   │   ├── storage/       # Adaptador SQLite embutido (armazenamento local)
│   │   ├── isolation/     # Adaptador de isolamento por SO (macOS na v1)
│   │   └── notification/  # Adaptador de notificação (app + sistema)
│   ├── tauri-core/        # Comandos Tauri, bridge janela ↔ núcleo, eventos Tauri
│   └── tauri-app/         # Crate principal do app Tauri (janela, front estático, bandeja)
├── src-tauri/             # Config Tauri (tauri.conf.json), capabilities, plugins
├── front/                 # SPA React + Vite (TypeScript, Tailwind, TanStack Query, Zustand)
├── azure-pipelines.yml    # Esteira (matriz 3 SO)
└── Cargo.toml             # Workspace Rust
```

**Regras de dependência (portas e adaptadores, ADR seção 2):**
- `core` não depende de nenhum adaptador.
- `adapters/*` dependem de `core` (implementam as traits).
- `tauri-core` depende de `core` e expõe comandos para a janela.
- `tauri-app` depende de `tauri-core` e dos adaptadores ativos (injeção manual na inicialização).

---

## 12. Formato de configuração (requisito 9)

- **Arquivo local** (sem segredos), por projeto (decisão 003): `projeto.toml` ou `projeto.json` dentro da pasta de dados do app (não dentro do clone do dev).
- Conteúdo: `nome`, `id`, `hospedagem` (tipo Azure DevOps + organização/projeto), `repositorios` (caminho_local, pipelines, branches monitoradas), `intervalo_prs`, `intervalo_run`, `limite_espera_run`, `teto_tentativas`, `comando_verificacao` (opcional), `memoria` (opcional, pode ficar vazio), `agents` (lista com provedor e modelo).
- **Sem valores de cliente/empresa fixos no código** (CA18, decisão 003/005): servidor de memória, canais de aviso, nomes vêm de configuração.
- Serialização com `serde` + `toml` (ou JSON).

---

## 13. Armazenamento local (requisito 9)

- **Pasta de dados do app** (Tauri `app_data_dir`): banco SQLite (`estado.db`), histórico de ocorrências, worktrees criados, logs locais filtrados.
- **Nunca dentro do clone do dev** (requisito 1, espec 001).
- Estado e histórico ficam locais, nunca em servidor do produto (regra inegociável 1 e 5, decisão 004/005).

---

## 14. Núcleo em segundo plano com janela fechada (requisito 9)

- **Bandeja do sistema (system tray):** o ícone permanece na bandeja quando a janela é fechada. O núcleo continua acompanhando PRs e esteiras (CA20, espec 001 item 5; decisão 004).
- **Encerramento explícito:** só fecha de verdade quando o dev escolhe sair (bandeja → Sair). Fechar a janela apenas minimiza para a bandeja.
- **Janela reaberta:** o núcleo re-sincroniza estado (PRs concluídas enquanto o app esteve fechado, CA14).
- **Implementação:** crate `tauri-app` usa o plugin de bandeja do Tauri; o núcleo roda no crate `core` independente da janela, acionado por timers/intervalos (espec 001 itens 2 e 3).

---

## 15. Interface recebe avisos (requisito 9)

- **Comandos Tauri (`invoke`):** janela → núcleo (ex: listar projetos, ligar/desligar agent, ver detalhes de ocorrência).
- **Eventos Tauri (`emit`):** núcleo → janela (ex: nova ocorrência, run falhou, correção aplicada, teto atingido, notificação do sistema).
- **Notificação do sistema:** quando disponível, notificação nativa do SO (espec 001 seção 4; Slack fica para segunda etapa, decisão 002).
- **Estados da ocorrência:** `PR_ACOMPANHADA`, `AGUARDANDO_RUN`, `RUN_EM_ANDAMENTO`, `RUN_OK`, `DIAGNOSTICANDO`, `CORRIGIDA_LOCAL`, `NAO_CORRIGIVEL`, `TETO_ATINGIDO`, `DESCARTADA` (espec 001 seção 4).

---

## 16. Estratégia de testes com adaptador falso (requisito 9, CA19)

- **CA19:** o núcleo fala com hospedagem, provedor de IA, notificação e armazenamento por interfaces (traits). Existe teste do fluxo de correção com adaptador falso no lugar do Azure e do `claude`.
- **Adaptador falso de Azure:** implementa a trait de hospedagem/esteira; simula `az repos pr` (PRs concluídas), `az pipelines runs` (run ok/falha), logs de CI com segredos injetados (para testar o filtro, CA2).
- **Adaptador falso de `claude`:** implementa a trait de provedor de IA; simula respostas do agent devops (`CORRIGIVEL`/`NAO_CORRIGIVEL`, diff de correção) sem chamar o modelo real.
- **Teste de isolamento (CA9):** tentativa de acesso fora do worktree é bloqueada/rastreada.
- **Teste de filtro de segredos:** amostras de tokens, chaves e connection strings não passam para o modelo nem são gravadas (CA2).
- **Execução:** `cargo test` nos 3 SO na esteira (CA22).

---

## 17. Riscos e mitigações

| Risco | Mitigação |
|-------|-----------|
| Time sem expertise Rust (curva de ramp-up) | Decisão 004 já fixa Rust; investir em treinamento inicial e revisão focada em `unwrap` em produção, erro tratado, processos sem concatenação de texto (ADR decisão 004, consequências). |
| Tauri 2.x ainda jovem (lançado 2024) | Ecossistema já maduro o suficiente para desktop; plugins oficiais (updater, keyring via crate, notificação, bandeja). |
| Isolamento apenas mitigação em Windows/Linux na v1 | Decisão 005 aceita isso explicitamente; adaptadores Windows/Linux entram depois pela mesma interface (trait). |
| Licenças GPL/AGPL no binário | `cargo-deny` na esteira, bloqueante (CA27). |
| Atualização automática sem notarização na v1 | Plugin do Tauri para atualização; notarização completa entra quando o produto for lançado para o público (decisão 006: trial entra em fatia própria antes do lançamento público). |
| `claude` ou `az` deslogado/expirado | Aviso claro, não loop (CA12, espec 001 item 5). |

---

## 18. Roadmap de evolução da stack

| Fase | Escopo | Stack relevante |
|------|--------|-----------------|
| **Fatia 1 (v1, agora)** | Devops vigilante, projeto piloto, Azure, macOS apenas | Rust + Tauri 2.x + React/Vite SPA + SQLite + keyring + `.dmg` + atualização Tauri |
| **Fatia 2** | Modo sob demanda por projeto, agentes de outras áreas | Mesmo stack; novos adaptadores (GitHub, GitLab) por trait |
| **Fatia 3+** | Outros provedores de IA, modelo reserva, trial/licença | Mesmo stack; adaptador de licença como porta (decisão 006); notarização e instaladores Windows/Linux |

---

## 19. Conclusão

O stack recomendado é **Rust + Tauri 2.x** para o núcleo e a janela, com **React + Vite (SPA)** como front da janela, **SQLite embutido** na pasta de dados do app, **keyring** para cofre de credenciais, **`tokio::process`** (sem `clap`) para chamar `git` e `claude` restritos ao worktree, **Azure Pipelines** com matriz de 3 sistemas desde cedo, **cargo-deny** bloqueando GPL/AGPL, e distribuição v1 como `.dmg` para Mac com atualização via plugin do Tauri (não Sparkle). Tudo compatível com o ADR de portas e adaptadores, as regras inegociáveis e os critérios CA1–CA27.
