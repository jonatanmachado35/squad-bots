# TSR squad-bots: stack Rust + Tauri 2.x

**Tipo:** tsr | **Status:** aprovado (pelo dono em 2026-11-17; revisão da seção 6.2 em 2026-11-18, após o spike; seções 5, 6.2, 11, 15, 16 e 17 revistas em 2026-12-04 pela decisão 008; seções 3.1, 5, 6.2, 15, 17 e 18 revistas em 2026-12-05 pela revisão de escopo da decisão 008; seções 1, 3.1, 5, 7, 10, 11, 15, 16, 18, 19 e 20 revistas em 2026-12-07 pela troca de hospedagem da fatia 1 para GitHub, decisão 002 revista; seções 3.1, 6.2, 10, 11, 15, 16, 17, 18 e 20 revistas em 2026-12-07 pela decisão do dono sobre provedores de IA: um único programa de agent de código na fatia 1, campo `modelo` implementado, contrato de adaptador de CLI no ADR seção 2.1; **seções 6.2, 15, 16, 17 e 20 revistas em 2026-12-07 pela evidência do S-D2: perfil de loopback com `localhost:<porta>`, `--model` e o campo `tools` da resposta provados, e o retry do programa medido**) | **Cliente:** Dono | **Projeto:** squad-bots | **Repo:** squad-bots | **Autor:** tech-lead (texto consolidado pelo revisor) | **Data:** 2026-11-17 | **Relacionados:** [decisions/004-tauri-rust-e-nucleo-separado.md, decisions/005-multiplataforma-e-produto-publico.md, decisions/008-gateways-e-provedores-compativeis.md, adr/adr-20261117-adr-portas-adaptadores.md, specs/001-fatia-devops-esteira.md, pdp/pdp-20261204-fatia-1-devops-esteira.md, spikes/spike-20261118-isolamento-e-claude.md]

---

## 1. Resumo executivo

O squad-bots é um aplicativo de desktop multiplataforma (macOS na v1, Windows e Linux no desenho) construído com Tauri 2.x para a janela e Rust para o núcleo. Não há servidor, nuvem, Postgres, Redis nem fila externa. O núcleo fica separado da janela (decisão 004), roda em segundo plano com a janela fechada (bandeja do sistema, CA20) e fala com serviços externos apenas pelos CLIs oficiais do usuário (**o CLI do GitHub** e `claude`, do Claude Code), nunca por credencial herdada do ambiente do dev (regras inegociáveis 2 e 3).

Este TSR traduz as decisões de arquitetura do ADR (portas e adaptadores, decisão 003; isolamento por sistema, decisão 005; licenciamento como porta, decisão 006; modo de autenticação como dado, decisão 008; contrato de adaptador de CLI, ADR seção 2.1) em stack tecnológica concreta para o núcleo (Rust) e a janela (web dentro do Tauri).

---

## 2. Decisão de stack

Rust + Tauri 2.x já está decidido (decisão 004). Alternativas como Electron e Java foram descartadas lá; este TSR não as reavalia nem usa matriz com notas.

---

## 3. Stack definida

### 3.1. Núcleo (backend): Rust

| Camada | Tecnologia | Justificativa |
|--------|------------|---------------|
| Linguagem | Rust stable (edition 2024), toolchain fixada via `rust-toolchain.toml` na versão instalada (1.100.0 em 2026-11-18) | Decisão 004. Segurança de memória, concorrência sem data races, binário único por SO, sem runtime. |
| Runtime assíncrono | Tokio | Padrão de fato no ecossistema Rust; suporte a `tokio::process` para filhos restritos. **Revisto em 2026-12-09 (TSR do sob demanda, pergunta 1, aprovada pelo dono):** o sob demanda usa `std::thread` e canais, sem Tokio; o Tokio só entra na fatia 1 se a T13 provar necessidade. |
| Portas e adaptadores | Traits Rust + injeção manual de dependência | O núcleo conhece traits (portas); adaptadores são implementações concretas (ADR seção 2). |
| Banco de estado | SQLite embutido com `rusqlite` | Arquivo único na pasta de dados do app, nunca dentro do clone do dev. ACID, consultas SQL, sem servidor (regra 1, decisão 004). |
| Serialização | serde + serde_json | Estruturas internas e comunicação com a janela. |
| Formato de configuração | TOML | Arquivo `projeto.toml` na pasta de dados do app, sem segredos (seção 11). |
| Keyring | crate `keyring` | Cofre nativo de cada sistema. O cofre guarda o valor da credencial; o banco guarda só `tipo` e `local`, nunca o valor. Usado de verdade já na fatia 1, no modo endereço e chave (decisão 008, revisão de 2026-12-05). |
| Processos filhos | `tokio::process::Command` com `env_clear()` e lista explícita | Sem `clap`. Argumentos como vetor, sem shell e sem concatenação de texto (CA21, CA31, ADR seção 3). |
| CLI de hospedagem | CLI oficial do GitHub (binário do usuário, sessão criada por ele) | Processo filho. **Os dados são pedidos pela API do GitHub através desse CLI**, para ter contrato versionado sem o app custodiar token. **Nenhum token de hospedagem é guardado, herdado ou descoberto pelo app** (decisão 002 revista, CA36). O app usa a sessão do dev e **não cria diretório de configuração próprio** para esse CLI: aqui, diferente do provedor de IA, quem chama é o app e não um filho isolado. |
| CLI de agent de código | `claude` (binário do usuário) | **Único programa de agent de código da fatia 1** (decisão do dono de 2026-12-07). Processo filho, em diretório de configuração próprio do app, nos dois modos de autenticação (seção 6.2). Opções confirmadas com `claude --help` e pelo spike, versão 2.1.312. Outros programas entram na fatia 2, um por vez, cumprindo o contrato de adaptador de CLI do ADR seção 2.1 e o critério de corte do CA29. |
| Filtro de segredos | Módulo próprio do núcleo (regex + allowlist) | Remove tokens, chaves e connection strings de logs antes de qualquer envio ao modelo (CA2), **inclusive os formatos de token da hospedagem em uso**. Também mascara o formato da chave cadastrada (CA33), já na fatia 1. Cada programa novo da fatia 2 traz a sua família de formatos de chave para este módulo conhecer (ADR seção 2.1, item 3). |
| Testes | `cargo test` + adaptadores falsos | Adaptador falso **de hospedagem** e de `claude` testa o fluxo sem rede real (CA19). |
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

---

## 4. Banco de estado

- Localização: pasta de dados do app (`app_data_dir` do Tauri). Nunca dentro do clone do dev nem do worktree.
- Formato: SQLite embutido com `rusqlite`. Arquivos JSON foram rejeitados: SQLite dá ACID, consultas estruturadas (histórico, PRs tratadas, runs) e leitura e escrita concorrentes, sem servidor (regra 1, decisão 004).
- Tabelas: projetos, ocorrências (estados CA3 a CA15), worktrees criados, histórico de runs, configuração por projeto.
- Credenciais: o cofre do sistema guarda o valor; o banco guarda apenas `tipo` e `local`.

---

## 5. Credenciais e segredos

- O banco nunca guarda valor de credencial; só `tipo` e `local`. O valor fica no cofre do sistema via `keyring`. Nunca em arquivo, nunca em linha de comando (argumento de processo é legível por outros processos do mesmo usuário) e nunca lido de variável de ambiente herdada: a única passagem permitida é o app injetá-lo no ambiente limpo do filho, no instante da chamada.
- Na fatia 1 o app atende os dois modos de autenticação (decisão 008, revisão de 2026-12-05). No modo login oficial não guarda credencial de provedor: usa **a sessão do CLI do GitHub criada pelo dev** e o login normal do Claude Code no diretório de configuração do app (regra 3, decisão 001). No modo endereço e chave guarda no cofre a chave cadastrada pelo dev e define as variáveis de endereço e de chave do adaptador. Em qualquer modo, o app nunca herda variável de credencial de provedor do próprio ambiente (CA32). A implementação do cofre passa por revisão de segurança dedicada antes de entrar (CA33).
- **Credencial de hospedagem: zero custódia.** O app não a guarda no cofre, não a lê do arquivo de configuração nem do cofre do CLI, e **não usa variável de ambiente de token de hospedagem** do ambiente do dev. Ela não entra no ambiente do processo filho e não abre rota no perfil de rede dele (CA36). O app também não configura remoto nem credencial de publicação: o push continua sendo do dev, com o que ele já tem (regra 1).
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

O núcleo invoca `claude` por `tokio::process::Command`, com `current_dir` no worktree, `env_clear()` e só as variáveis da lista explícita (mínimo: `PATH`, e as que o diretório de configuração exigir), sem nenhuma variável de credencial herdada do ambiente do app. No modo endereço e chave, implementado já na fatia 1, o adaptador acrescenta as variáveis de endereço e de chave daquele projeto, cujos nomes pertencem ao adaptador e nunca ao arquivo de configuração, com o valor da chave lido do cofre no instante da chamada. **O S-D2 confirmou em execução real que o filho enxerga somente as variáveis que o app construiu: as sentinelas injetadas no ambiente do pai não chegaram (CA31 e CA32), e nenhum servidor MCP pessoal apareceu (`mcp_servers: []`).** O perfil de rede do sandbox é derivado do modo de autenticação (ADR seção 8.1), não fixo no adaptador.

**Opções confirmadas por `claude --help` e pelo spike de 2026-11-18 (versão 2.1.312).** Vetor de argumentos, sem shell, um argumento por item:

- `-p`
- `--output-format json`
- `--permission-mode acceptEdits`
- `--tools <lista mínima de ferramentas de arquivo>` (sem Bash, sem web; nomes exatos a confirmar no spike D.2)
- `--strict-mcp-config` (sem MCP)
- `--max-budget-usd <valor>`
- `--no-session-persistence`
- `--add-dir <diretório>` (se necessário)
- `--setting-sources` e `--settings` (se necessário)

**`--model`: provado no S-D2, entra na T13.** O S-D2 mediu que **`--model` escolhe o modelo e o modelo efetivo aparece no campo `model` da resposta**, o que dá ao app a confirmação do que foi usado em vez de confiança no que foi pedido. A opção **não foi acrescentada à lista acima nesta revisão**: quem a inclui no vetor é a T13, junto com a leitura do campo `model`, para que a lista permaneça exatamente o que o adaptador implementa. O **nome da opção é propriedade do adaptador**, nunca do `projeto.toml` (ADR seções 2 e 8.3): o dev informa o modelo, nunca o nome da opção. **O comportamento do gateway com um nome de modelo inexistente ainda não foi provado** e segue dependendo da reexecução do S-D2; até lá, vale o CA12 (aviso claro, sem troca automática) como contrato, sem afirmação sobre a forma concreta da recusa.

**`--permission-mode`:** o spike mostrou que `acceptEdits` e `auto` editam arquivos e que `dontAsk` NEGA as edições. Padrão do app: `acceptEdits`. `bypassPermissions` e `--dangerously-skip-permissions` nunca são usados.

**`--tools`: o mecanismo de confirmação agora é conhecido.** Um nome de ferramenta inválido **não gera erro**: o S-D2 mediu que `--tools ""` com nome inválido resulta em **lista vazia, em silêncio**. O mecanismo de confirmação é o **campo `tools` do JSON de saída**, que informa as ferramentas efetivamente ativas. O app, portanto, faz as duas coisas que o CA29 exige: valida os nomes da lista contra os nomes conhecidos **antes** de chamar, e **confere o campo `tools` da resposta** depois. Os nomes exatos das ferramentas de arquivo continuam a confirmar na reexecução do S-D2.

**`--max-budget-usd`:** é uma medida do próprio Claude Code e vale como melhor esforço. Não há garantia de que um endereço cadastrado pelo dev a respeite, então o controle duro de consumo é a contagem de chamadas e de tentativas feita pelo app (CA35, ADR seção 7).

**`--restricted`:** confina Read, Edit e Write ao diretório de trabalho, mas NÃO confina Bash, e falhou a autenticação no ambiente do dono. Não é usado como mecanismo de isolamento; o isolamento vem do Seatbelt. Reavaliar na reexecução do S-D2 se pode ser somado sem quebrar a autenticação — **ainda não medido**.

**Configuração dedicada:** o app chama o `claude` com um diretório de configuração próprio na pasta de dados do app, para o filho não herdar MCP, plugins, hooks e variáveis pessoais do dev (isso travava o `claude` dentro do sandbox no spike). No modo login oficial o dev faz o login normal nesse diretório uma vez; no modo endereço e chave a autenticação vem do endereço e da chave cadastrados. O mecanismo exato é variável de ambiente, medido no spike D.1, e o S-D2 confirmou que nenhum MCP pessoal é carregado com ele (CA32).

**Escopo:** o diretório de trabalho do processo filho é convenção, não isolamento. A mitigação forte vem do adaptador de isolamento do macOS (Seatbelt), válida somente após o teste CA9 passar (ADR seções 8.1 e 8.2). Windows e Linux só têm mitigação até receberem seus adaptadores.

**Tempo limite: o app precisa do seu próprio, e precisa matar o filho.** O S-D2 mediu que o `claude` **faz retry com backoff exponencial, até 10 tentativas, sem desistir antes de cerca de 3 minutos**. Consequência direta para o CA12: o tempo limite do app **não pode** ser "esperar o programa desistir", porque o programa demora demais e pode nem desistir; o app impõe o seu próprio prazo e **encerra o processo filho**. O valor concreto do prazo se calibra com o tempo de uma edição real, que ainda não foi medido.

**Versão:** verificar `claude --version` e as opções na instalação, pois podem mudar entre versões. Nenhuma opção é usada sem essa conferência.

**Esta seção descreve um programa concreto, não o contrato geral.** O que qualquer adaptador de CLI precisa declarar (vetor de argumentos, mecanismo de configuração, nomes de variáveis, mecanismo de ferramentas e como confirmá-lo, perfil de rede, textos de "não autenticado", leitura da saída) está no ADR seção 2.1, junto com o critério de corte do CA29. Quando um segundo programa entrar na fatia 2, ele ganha uma seção irmã desta, medida pelo spike dele.

---

## 7. Esteira de build: GitHub Actions, matriz macOS, Windows e Linux

**Provedor:** GitHub Actions (o repositório está no GitHub).

**Separação obrigatória, nova em 2026-12-07.** Como o projeto de teste do devops passou a ser o próprio repositório do produto, **duas esteiras distintas convivem aqui e não podem ser a mesma**: (i) o fluxo de qualidade das PRs do produto, descrito nesta seção, que **nunca é quebrado de propósito**; e (ii) um fluxo **dedicado ao teste do devops**, que **roda somente nas branches de teste**, nunca em `main` nem em `dev`, e que é o que o dono quebra para exercer o aceite. O **projeto de teste de ponta a ponta é o próprio repositório do produto** (decisão 002 revista, item 5). Usar o fluxo (i) como cobaia deixaria o produto sem portão de qualidade exatamente durante o aceite.

**Arquivo:** `.github/workflows/build.yml`.

- Matriz: macOS (macos-latest), Windows (windows-latest), Linux (ubuntu-latest). Compilar e testar o núcleo nos 3 sistemas desde cedo (CA22).
- Job Linux: instala as dependências de sistema do Tauri (webkit2gtk, libssl etc.) antes de compilar.
- Job `build-test-matrix`: instala Rust com a versão do `rust-toolchain.toml` (número fixado), `cargo build --release`, `cargo test` (adaptadores falsos), `cargo deny check`, build do front (Vite) e build do Tauri (`cargo tauri build`).
- Gatilho: push e PR na branch principal.
- **Não há proteção de branch em `main` nem em `dev`** (o dono trabalha sozinho, decisão 002 revista item 4): a exigência de esteira verde para entrar é **convenção de processo**, não trava técnica. Nenhum critério de aceite do produto depende disso, porque a proibição de publicar é no código (CA5).
- Agentes hospedados do GitHub bastam na v1.
- Falha em qualquer um dos 3 sistemas bloqueia o merge por convenção. O que só existe no Mac fica atrás de trait com adaptador "não suportado" nos outros.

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
│   └── adapters/   # um crate com módulos: github, claude_code, keyring, storage, isolation, notification (separar depois, se precisar)
├── src-tauri/      # app Tauri (janela, comandos, eventos, bandeja), capabilities
├── front/          # SPA React + Vite (TypeScript)
├── .github/workflows/build.yml
├── Cargo.toml      # workspace
└── rust-toolchain.toml
```

- `core` não depende de adaptador. `adapters` depende de `core`. `src-tauri` depende dos dois, expõe comandos e injeta as implementações na inicialização.
- Não existem crates `tauri-core` nem `tauri-app` separados na fatia 1.
- O módulo da hospedagem da fatia 1 é `github` (era `azure` até 2026-12-07). Um módulo de Azure DevOps entra na fatia 3, pela mesma porta, sem reescrever o núcleo.
- **`claude_code` é o único módulo de adaptador de CLI de agent de código na fatia 1.** Um programa novo da fatia 2 entra como **módulo irmão** dentro de `adapters`, com o nome do programa que ele invoca, pela mesma porta `ProvedorDeIa` e sem alterar o `core`. O nome do programa no módulo é dependência do adaptador, não valor de cliente (ADR seção 2.1, distinção do CA18).

---

## 11. Formato de configuração

- Arquivo local sem segredos, por projeto (decisão 003): `projeto.toml` na pasta de dados do app.
- Formato: TOML.
- Chaves: `nome`, `id`, `hospedagem` (tipo GitHub e o proprietário dos repositórios), `repositorios` (caminho_local, **esteiras**, branches monitoradas), `intervalo_prs`, `intervalo_run`, `limite_espera_run`, `teto_tentativas`, `limite_diario_chamadas_modelo` (100 por projeto por dia; obrigatório no modo endereço e chave), `variaveis_ambiente_filho` (lista explícita das variáveis repassadas ao processo filho; CA31), `comando_verificacao` (opcional), `memoria` (opcional), `agents` (lista com **`programa`**, modo de autenticação e **`modelo`**).
- **Bloco `agents`, campos de provedor.** `programa` é um valor de uma lista fechada que o app oferece, correspondendo a um adaptador existente; na fatia 1 a lista tem um item (Claude Code). `modelo` é **texto livre** e opcional, validado por forma (não vazio quando informado, sem caractere de controle), nunca por existência: quem define os nomes aceitos é o provedor ou o gateway do outro lado (spec 001 v9 seção 1). No modo endereço e chave, o projeto guarda o endereço e uma referência à entrada do cofre, nunca o valor da chave, e **nunca o nome da variável de ambiente nem o nome da opção de modelo**, que pertencem ao adaptador.
- **Endereço no modo loopback.** O dev pode informar `localhost`, `127.0.0.1` ou `::1`, mais a porta; o app **valida que o host é de loopback** e o adaptador de isolamento monta o perfil como `localhost:<porta>`, que é a única forma que o `sandbox-exec` aceita (ADR seção 8.1, resolvido pelo S-D2). Qualquer outro host não é loopback e cai no modo endereço remoto, com o perfil correspondente.
- O diretório de configuração do `claude` fica na pasta de dados do app, gerenciado pelo app (não é uma chave editável do projeto).
- Nenhum valor de cliente ou empresa fixo no código (CA18). O endereço do provedor é configuração do usuário, nunca constante do produto, e o mesmo vale para o proprietário, o repositório e as esteiras da hospedagem. O nome do programa invocado é dependência do adaptador, caso distinto e descrito no ADR seção 2.1.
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
- Estados da ocorrência: `PR_ACOMPANHADA`, `AGUARDANDO_RUN`, `RUN_EM_ANDAMENTO`, `RUN_OK`, `DIAGNOSTICANDO`, `CORRIGIDA_LOCAL`, `NAO_CORRIGIVEL`, `TETO_ATINGIDO`, `DESCARTADA`. **São nove.** O limite diário atingido **não** é um décimo estado: é condição de pausa do projeto, emitida como evento próprio e exibida como faixa persistente na tela do projeto (spec 001 v9 seção 4, ADR seção 7). As outras execuções que falharam no mesmo merge também não são estado: são lista anexa à ocorrência, exibida como contexto quando não vazia.

---

## 15. Estratégia de testes com adaptador falso

- Teste do fluxo de correção com adaptador falso no lugar **da hospedagem** e do `claude` (CA19).
- Falso **de hospedagem**: simula PRs concluídas, execuções ok ou com falha e logs de CI com segredos injetados (testa o filtro, CA2). **Casos novos obrigatórios:** um merge que dispara **mais de uma execução monitorada**, com duas falhando (prova que vira **uma** ocorrência, CA3 e CA8); conta ativa **sem permissão** no repositório; sessão **expirada**; e **limite de uso da API atingido**, provando aviso claro e nenhum loop (CA12).
- Falso de `claude`: simula `CORRIGIVEL` e `NAO_CORRIGIVEL` e o diff, sem chamar o modelo. **Caso novo: nome de modelo recusado pelo provedor**, provando aviso claro que mostra o modelo configurado, sem loop e **sem troca automática de modelo** (CA12; modelo reserva é fatia 2).
- Teste de configuração do `modelo`: valor ausente (o adaptador não passa opção de modelo), valor válido, valor só com espaços e valor com caractere de controle são aceitos ou recusados conforme as regras da spec 001 v9 seção 1, com erro que nomeia o campo (CA1). Teste de que o `modelo` **não** é interpretado como comando: entra como valor de opção no vetor, sem shell (CA21). **Teste de confirmação do modelo efetivo:** o adaptador lê o campo `model` da resposta e o registra, em vez de assumir que o pedido foi atendido (provado no S-D2).
- **Teste de confirmação das ferramentas ativas (CA29):** o adaptador lê o campo `tools` da resposta e compara com a lista pedida. O S-D2 provou que um nome inválido resulta em **lista vazia sem erro**, então o caso "pedi quatro ferramentas e vieram zero" tem de falhar o teste, não passar em silêncio.
- Teste de isolamento (CA9): acesso fora do worktree, `../` e link simbólico para fora são bloqueados.
- Teste de rede (CA28): porta 80 e outras portas falham; no modo login oficial só a 443 conecta; no modo loopback, uma segunda porta de loopback também é recusada. Os três perfis são exercidos na fatia 1. **Trocar o `modelo` não altera o destino**, então não há perfil novo a testar por causa dele. **O perfil de loopback usa `localhost:<porta>`** (ADR seção 8.1): o teste do adaptador de isolamento deve incluir um caso que **falha ao montar o perfil** se alguém tentar IP literal, porque `sandbox-exec` recusa o perfil na carga e o erro precisa ser distinguível de "o comando falhou".
- Teste do filtro de segredos: amostras não chegam ao modelo nem são gravadas (CA2).
- Teste do ambiente do filho (CA31 e CA32): variáveis sentinela, inclusive de credencial de provedor, não chegam ao processo filho em nenhum modo. **Provado em execução real pelo S-D2**, inclusive a ausência de MCP pessoal; o teste automatizado reproduz o mesmo com o falso.
- Teste de credencial de hospedagem (CA36): variável de token de hospedagem sentinela injetada no ambiente do app **não é usada na chamada nem repassada ao filho**, e não aparece em arquivo, banco, log, aviso nem pedido ao modelo.
- Teste da chave cadastrada (CA33): varredura com chave sentinela prova que ela não aparece em arquivo, banco, log, aviso nem linha de comando. Teste de consumo (CA35): provedor falso que ignora o orçamento informado ao CLI confirma que teto e limite diário continuam valendo, **qualquer que seja o modelo configurado**. Os dois entram na fatia 1.
- **Teste de tempo limite (CA12):** o app encerra o filho no seu próprio prazo, **sem esperar o retry do programa**, que o S-D2 mediu como backoff exponencial de até 10 tentativas e não menos de cerca de 3 minutos. O teste usa um falso que não responde e confere que o processo foi morto pelo app.
- Teste da condição de pausa (CA35 mais CA14): ao atingir o limite diário, o estado da ocorrência **não muda**, o aviso sai uma vez, e depois de reiniciar o app a ocorrência continua do mesmo estado, sem duplicar nem perder (spec 001 v9 seção 4).
- `cargo test` nos 3 sistemas na esteira.

---

## 16. Riscos e mitigações

| Risco | Mitigação |
|-------|-----------|
| Curva de Rust | Decisão 004 fixa Rust; revisão focada em `unwrap` em produção, erros tratados e processos sem concatenação de texto. |
| Tauri 2.x relativamente novo | Plugins oficiais cobrem bandeja e notificação; manter a versão fixada. |
| Isolamento só mitigação em Windows e Linux na v1 | Decisão 005 aceita; adaptadores entram depois pela mesma porta. |
| Licenças GPL ou AGPL no binário | `cargo-deny` bloqueante na esteira (CA27). |
| `claude` ou **o CLI de hospedagem** deslogado, expirado, **logado na conta errada** ou sem resposta | Aviso claro que **nomeia a conta ativa**, tempo limite, sem loop (CA12). |
| Limite de uso da API da hospedagem | A consulta é periódica e por projeto. Mitigação: usar os pontos de listagem do repositório e **evitar busca global**, que tem limite muito menor; respeitar o cabeçalho de espera devolvido pelo serviço; CA13 já garante que a consulta de execução só acontece enquanto há execução sendo seguida. |
| Formato de saída do CLI de hospedagem mudar | Mitigação estrutural: **pedir os dados pela API através do CLI**, cujo contrato é versionado e documentado, em vez de depender da apresentação dos comandos de alto nível. O adaptador falha com mensagem clara, nunca com `panic`, quando um campo esperado não existir. |
| Um merge disparar várias execuções | Diferente do modelo anterior, em que um merge mapeava para uma execução. O devops monitora **só as esteiras da lista** e gera **uma** ocorrência por PR; caso coberto por teste (seção 15). |
| Opções do `claude` mudarem | Confirmadas na 2.1.312; conferir a versão instalada. |
| **O retry do programa é longo e mascara travamento** | O S-D2 mediu backoff exponencial, até 10 tentativas, não menos de cerca de 3 minutos. Se o app esperasse o programa desistir, uma falha de rede pareceria travamento. Mitigação: o app tem **tempo limite próprio e mata o filho** (CA12); o valor se calibra com o tempo de uma edição real, ainda não medido. |
| **Nome de modelo inválido só aparece na primeira chamada real** | A validação de ligar não testa o nome do modelo, de propósito (gastaria cota sem provar nada sobre a chamada seguinte). Mitigação: CA12 trata a recusa como provedor indisponível, com aviso que mostra o modelo configurado e o texto de recusa, sem troca automática. **A forma concreta da recusa pelo gateway ainda não foi medida** e sai na reexecução do S-D2. |
| **Cada programa novo da fatia 2 é superfície nova** | Binário, runtime, família de variáveis de credencial, mecanismo de ferramentas e formato de saída próprios. Mitigação: contrato de adaptador de CLI com sete itens medidos (ADR seção 2.1), spike próprio **depois** do S-D2, e **critério de corte do CA29** — programa que não permite restringir ferramentas de forma verificável não entra. O S-D2 transfere o método e a parte de sistema operacional, não os sete itens. |
| `--tools` com nome inválido passa em silêncio | **Medido no S-D2:** nome inválido resulta em lista vazia, sem erro. Mitigação em duas pontas: o app valida os nomes **antes** de chamar e **confere o campo `tools` da resposta** depois; lista vazia quando se pediu ferramentas é falha, não silêncio (CA29). |
| Diretório de configuração dedicado ainda não validado com autenticação e sandbox | O mecanismo está medido (spike D.1) e o S-D2 confirmou a ausência de MCP pessoal. **O que falta é a edição real autenticada**, que depende da chave do dono e sai na reexecução do S-D2 (CA32). |
| Rede: só filtro por porta no Seatbelt | Aceito na v1 pelo dono nos modos login oficial e endereço remoto (CA28); mitigado por modelo sem Bash e sem web, ambiente limpo e revisão do diff. Proxy com lista de domínios (testado no spike) no lançamento. No modo loopback a rede do filho já fica fechada. |
| **Perfil de loopback precisa de `localhost`, não de IP literal** | **Resolvido pelo S-D2 em 2026-12-07** (era o risco R4 do PDP). `(remote tcp "localhost:<porta>")` funciona; IP literal é recusado **na carga do perfil**, com erro de sintaxe. Consequências: o app **valida no cadastro** que o host é loopback e traduz para `localhost:<porta>`; o adaptador deve distinguir "perfil recusado" de "comando falhou"; e `localhost` cobrir IPv4 e IPv6 de loopback na mesma porta é **limite aceito** e declarado (ADR seção 8.1). |
| Teto por dólar não garantido por endereço cadastrado | `--max-budget-usd` é medida do Claude Code; um endereço cadastrado pode ignorá-lo. O controle duro passa a ser a contagem de chamadas e de tentativas pelo app (CA35); `limite_diario_chamadas_modelo` obrigatório nesse modo. |
| Gateway cadastrado vê o conteúdo enviado ao modelo | Aviso explícito com confirmação no cadastro e endereço visível na tela do projeto (CA34); filtro de segredos continua obrigatório (CA2, regra 6). |
| **O gateway do dono escuta em todas as interfaces** | Característica do gateway, aceita por ele, e **fora do que o perfil pode controlar**: o perfil restringe o que o filho alcança, não o que o gateway expõe. Vale a leitura da decisão 008: nesse modo o gateway é o limite de confiança e o app não o audita. |
| Cofre e tratamento da chave entram na fatia 1, antes de o produto amadurecer | Parte mais sensível do produto: revisão de segurança dedicada do QA, com busca da chave sentinela em todos os artefatos, antes de qualquer merge (decisão 008 seção 6). |
| `sandbox-exec` (Seatbelt) obsoleto na Apple | Funciona hoje e pode mudar; não cobre falha do SO nem fuga do sandbox; acompanhar a Apple e prever adaptador alternativo. |

---

## 17. Dependências do TSR com o ADR vigente

- Isolamento no macOS é mitigação forte via Seatbelt, válida somente após o teste CA9 passar (ADR seção 8.2). O spike de 2026-11-18 passou o teste de arquivos.
- Rede do processo filho: perfil derivado do modo de autenticação (ADR seção 8.1). No modo login oficial, TCP 443 mais DNS, limite aceito pelo dono (CA28). **A sintaxe do destino de loopback está resolvida: `localhost:<porta>`**, provada pelo S-D2 em 2026-12-07, com IP literal recusado na carga do perfil (ADR seção 8.1). O app valida no cadastro que o host é loopback e traduz para essa forma.
- O processo filho recebe só as variáveis de uma lista explícita por projeto (CA31, ADR seção 8.3) e nunca credencial herdada do ambiente do app (CA32) — provado em execução real pelo S-D2, inclusive a ausência de MCP pessoal. A credencial de hospedagem nunca entra no filho e nunca abre rota de rede para ele (CA36, ADR seções 3.1 e 8.3).
- Limite diário de chamadas ao modelo: 100 por projeto por dia, contado pelo app e válido nos dois modos e para qualquer modelo (ADR seção 7, CA35). O limite atingido é **condição de pausa do projeto**, não estado da ocorrência (ADR seção 7, spec 001 v9 seção 4).
- **Programa de agent de código:** um só na fatia 1, com o contrato geral de adaptador de CLI e o critério de corte do CA29 no **ADR seção 2.1**. O `modelo` é dado da chamada e **não altera a assinatura da porta `ProvedorDeIa`** (ADR seção 2); o nome da opção que o entrega pertence ao adaptador (ADR seção 8.3) e está medido (`--model`, com o campo `model` da resposta confirmando o modelo efetivo).
- Critérios citados vão até **CA36** (CA33 a CA35 definidos na decisão 008 e na spec 001, com implementação na fatia 1 pela revisão de 2026-12-05, e o CA34 condicionado à tela de cadastro; CA36 definido na decisão 002 revista e na spec 001 v8; a spec 001 v9 não criou critério novo).

---

## 18. Roadmap de evolução da stack

| Fase | Escopo | Stack relevante |
|------|--------|-----------------|
| **Fatia 1 (v1, agora)** | Devops vigilante, **GitHub**, macOS, **um único programa de agent de código (Claude Code)** nos dois modos de autenticação (login oficial e endereço e chave), com o campo `modelo` implementado e a tela de cadastro do provedor condicionada ao cronograma | Rust + Tauri 2.x + React/Vite + SQLite + keyring (uso efetivo) + `.dmg` + GitHub Actions (3 sistemas); módulo `claude_code` como único adaptador de CLI de agent |
| **Fatia 2** | Modo sob demanda por projeto, agents de outras áreas, **um segundo programa de agent de código por vez (Codex, depois Gemini CLI, na ordem que o dono definir), cada um com spike próprio depois do S-D2 e sujeito ao critério de corte do CA29**, modelo reserva automático, mais a tela de cadastro do provedor se ela tiver sido cortada da fatia 1 | Mesmo stack; módulo irmão de `claude_code` por programa, pela mesma porta; **sem Azure DevOps nem GitLab** |
| **Fatia 3** | Adaptadores **Azure DevOps** e GitLab | Mesmo stack; novos adaptadores por trait |
| **Depois** | Trial, licença, instaladores Windows e Linux, assinatura e notarização, proxy com filtro de domínio, lançamento | Adaptador de licença como porta (decisão 006); `.dmg` assinado e notarizado |

**Fora do roadmap previsto:** chamada direta de API sem programa de linha de comando (spec 001 v9 seção 6, por motivo de modelo de ameaças, não de esforço).

---

## 19. Conclusão

Rust + Tauri 2.x para núcleo e janela, React + Vite (SPA) no front, SQLite embutido (`rusqlite`), TOML para configuração, `keyring` para o cofre, `tokio::process` (sem `clap`, com ambiente limpo) para chamar `git` e `claude` restritos ao worktree, GitHub Actions com matriz de 3 sistemas, `cargo-deny` bloqueando GPL e AGPL, e distribuição v1 como `.dmg` sem assinatura, sem notarização e sem atualização automática. A hospedagem da fatia 1 é GitHub, consultada pela API através do CLI oficial logado pelo dev, sem token sob custódia do app. O provedor de IA da fatia 1 é um único programa, o Claude Code, nos dois modos de autenticação, com o modelo escolhido por configuração. Compatível com o ADR, as regras inegociáveis e os critérios **CA1 a CA36**.

---

## 20. Histórico

- Criação (tech-lead): stack, estrutura de crates, esteira GitHub Actions, distribuição `.dmg`, roadmap em fatias.
- Revisão do dono: remoção de conteúdo interno e da matriz de decisão; chamada do `claude` por vetor de argumentos com opções confirmadas; roadmap na ordem do dono; v1 sem assinatura nem notarização; alinhamento com o ADR (CA28 a CA31).
- Consolidação do revisor: nome do provedor corrigido para Claude Code; isolamento descrito como convenção mais Seatbelt validado pelo CA9; chaves `limite_diario_chamadas_modelo` e `variaveis_ambiente_filho` incluídas na configuração.
- 2026-11-17: aprovado pelo dono. Status "aprovado".
- 2026-11-18: revisão da seção 6.2 após o spike, com decisões do dono: `acceptEdits` no lugar de `dontAsk`; modelo sem Bash; `--restricted` não usado como isolamento; diretório de configuração dedicado e login normal; CA28 como TCP 443 mais DNS; Rust fixado em 1.100.0; CA32 incluído.
- 2026-12-04: decisão 008 aprovada pelo dono. Seção 5 passa a proibir chave em arquivo e em linha de comando e a prever o modo endereço e chave na fatia 2; seção 6.2 descreve as variáveis construídas pelo adaptador, o perfil de rede derivado do modo e o `--max-budget-usd` como melhor esforço; seção 11 ganha `modo de autenticação`, endereço e referência ao cofre; seção 15 ganha os testes de CA33 e CA35; seção 16 ganha os riscos de teto não garantido e de gateway que vê o conteúdo; seção 17 passa a citar CA35; roadmap da fatia 2 inclui o modo endereço e chave.
- 2026-12-05: revisão de escopo por fatia, aprovada pelo dono como resposta (b) à pergunta P1 do PDP. O modo endereço e chave passa a ser implementado na fatia 1: o `keyring` deixa de ser "usado a partir da fatia 2" e passa a ter uso efetivo na fatia 1 (seção 3.1); o filtro de segredos mascara a chave cadastrada já na fatia 1 (seção 3.1); a seção 5 passa a descrever os dois modos na fatia 1, com revisão de segurança dedicada do cofre; a seção 6.2 retira a marcação de fatia 2; a seção 15 passa a exercer os três perfis de rede e a incluir os testes de CA33 e CA35 na fatia 1; a seção 17 e o roadmap da seção 18 acompanham. Acrescentados dois riscos: a sintaxe do destino de loopback em aberto e a entrada antecipada do cofre. Motivo: o dono não usará o login oficial, e o spike D.2 e o aceite da fatia 1 serão exercidos pelo gateway local. Spec 001 atualizada para v7.
- 2026-12-07: **troca de hospedagem da fatia 1 para GitHub**, por decisão do dono. Ajustados: seção 1 (CLI de hospedagem no lugar do `az`), seção 3.1 (linha do CLI de hospedagem com a API através do CLI e zero custódia de token, filtro de segredos conhecendo o formato de token da hospedagem, e falso de hospedagem nos testes), seção 5 (marcador novo de zero custódia da credencial de hospedagem e a sessão do CLI do GitHub no modo login oficial), seção 7 (separação entre o portão de qualidade do produto e o fluxo dedicado ao teste que roda só em branches de teste, projeto de teste é o próprio repositório do produto, e a ausência de proteção de branch), seção 10 (módulo `github` no lugar de `azure`), seção 11 (`hospedagem` com o proprietário, `esteiras` no lugar de `pipelines`, e nenhum valor de hospedagem fixo no código), seção 15 (casos novos do falso de hospedagem e teste do CA36), seção 16 (três riscos novos: limite de uso da API, formato de saída do CLI e várias execuções por merge; um reescrito para a conta errada), seção 17 (CA36 e critérios até CA36), seção 18 (roadmap invertido: GitHub na fatia 1, Azure DevOps e GitLab na fatia 3), seção 19 (CA1 a CA36). A seção 6.2 não mudou: ela trata do provedor de IA.
- 2026-12-07: **decisão do dono sobre provedores de IA.** A fatia 1 mantém **um único programa de agent de código, o Claude Code**; Codex, Gemini CLI e outros vão para a fatia 2, **um por vez, cada um com spike próprio depois do S-D2**, sujeitos ao critério de corte do CA29; chamada direta de API sem programa fica fora do roadmap previsto. O campo **`modelo` passa a ser implementado na fatia 1**, texto livre, entregue ao programa pelo adaptador. Ajustados: seção 1 (contrato de adaptador de CLI entre as decisões traduzidas), seção 3.1 (linha do CLI de agent de código, única na fatia 1, e filtro de segredos recebendo as famílias de chave dos programas futuros), seção 6.2 (bloco novo sobre o modelo, declarando que **o vetor de argumentos não ganha opção de modelo antes do S-D2**, e nota de que esta seção descreve um programa concreto e não o contrato geral), seção 10 (`claude_code` como único módulo de adaptador de CLI, com programa novo entrando como módulo irmão), seção 11 (campo `programa`, campo `modelo` e a proibição de o TOML definir o nome da opção de modelo), seção 14 (os nove estados, com a pausa e as execuções extra declaradas como não estados), seção 15 (testes novos de modelo recusado, de validação do `modelo`, e da condição de pausa), seção 16 (três riscos novos: opção de modelo não medida, nome inválido só na primeira chamada, e cada programa novo como superfície nova), seção 17 (dependência nova com o ADR seção 2.1), seção 18 (roadmap com o segundo programa um por vez e o item fora do roadmap), seção 19. Spec 001 atualizada para v9; ADR ganhou a seção 2.1.
- 2026-12-07: **evidência do S-D2 aplicada.** O ADR seção 8.1 foi corrigido (a pendência da sintaxe de rede está resolvida) e este TSR acompanha. **Fatos provados que entraram:** o perfil de loopback usa **`localhost:<porta>`**, e IP literal é recusado **na carga do perfil** (seções 11, 15, 16 e 17); **`--model`** escolhe o modelo e o **campo `model` da resposta** confirma o modelo efetivo, com a inclusão da opção no vetor ficando para a **T13** (seção 6.2); o **campo `tools` da resposta** é o mecanismo de confirmação das ferramentas ativas, e nome inválido produz **lista vazia sem erro** (seções 6.2, 15 e 16); o filho enxerga só as variáveis construídas pelo app e **nenhum MCP pessoal** aparece (seções 6.2, 15 e 17); e o `claude` faz **retry com backoff exponencial, até 10 tentativas, não menos de cerca de 3 minutos**, do que decorre que o app precisa de **tempo limite próprio e matar o filho** (seções 6.2, 15 e 16). Acrescentado o risco do gateway escutar em todas as interfaces, como característica dele e fora do alcance do perfil. **O vetor de nove opções da seção 6.2 não foi alterado**, de propósito: ele continua sendo o que o adaptador implementa hoje. **Seguem não provados e sem afirmação:** edição real autenticada contra o gateway, tempo e custo de uma edição, `--restricted`, e o comportamento do gateway com nome de modelo inexistente — todos dependem de a chave do dono autenticar e saem na reexecução do S-D2.
- 2026-12-09: **linha do runtime assíncrono revista** pela pergunta 1 do TSR `tsr/tsr-20261209-sob-demanda.md`, aprovada pelo dono: o sob demanda não usa Tokio, e na fatia 1 ele só entra se a T13 provar necessidade. Nenhuma outra linha mudou.
