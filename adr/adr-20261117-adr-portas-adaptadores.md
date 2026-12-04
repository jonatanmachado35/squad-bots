# Portas e adaptadores (hexagonal) para o squad-bots

**Tipo:** adr | **Status:** proposto | **Cliente:** Dono | **Projeto:** squad-bots | **Repo:** squad-bots | **Autor:** arquiteto | **Data:** 2026-11-17 | **Relacionados:** [decisions/001-formato-e-primeira-fatia.md, decisions/002-ambiente-azure-e-avisos.md, decisions/003-multi-projeto-sem-acoplamento.md, decisions/004-tauri-rust-e-nucleo-separado.md, decisions/005-multiplataforma-e-produto-publico.md, decisions/006-produto-proprietario-com-trial.md, decisions/007-squad-por-projeto-qualquer-area.md, specs/001-fatia-devops-esteira.md]

**Tags:** [adr, decisao, arquitetura, cliente/dono, projeto/squad-bots, repo/squad-bots, status/proposto]

---

## 1. Contexto

O squad-bots é um aplicativo de desktop (Tauri com Rust desde a v1, decisão 004) que roda na máquina do desenvolvedor, sem servidor, nuvem, Postgres, Redis ou fila externa. O núcleo (regras, agents, rodadas de correção, adaptadores) é separado da janela e não depende dela. O app é multi-projeto (decisão 003): cada projeto é uma entidade de primeira classe com estado, histórico e escopo isolados.

O produto não é específico de Azure (decisão 003 e 005): a primeira hospedagem é Azure DevOps (decisão 002), mas o núcleo fala com interfaces (traits), não com implementações concretas. O dono é o primeiro usuário; o desenho é multiplataforma desde já (macOS, Windows, Linux), embora a v1 entregue apenas o adaptador de isolamento do macOS (decisão 005).

Este ADR define a arquitetura de portas e adaptadores do squad-bots, o modelo de ameaças sobre conteúdo de terceiros (logs de CI e conteúdo de PR), o formato de agent, a entidade Projeto com pacote de contexto, o licenciamento como porta, a concorrência, o isolamento de escopo (CA9) e a matriz de rastreabilidade a CA1–CA27 e às 7 regras inegociáveis.

---

## 2. Decisão

O squad-bots adota o padrão de **portas e adaptadores** (hexagonal) como estrutura conceitual do núcleo:

- **Porta (trait/interface):** define o contrato de uma capacidade do núcleo sem expor como ela é realizada. Exemplos: provedor de IA, hospedagem de código e esteira, notificação, armazenamento, memória, isolamento de processo filho, licenciamento.
- **Adaptador:** implementa o contrato da porta para uma tecnologia concreta. O núcleo nunca depende de um adaptador; depende apenas da porta.
- **Direção da dependência:** o núcleo conhece as portas. Os adaptadores conhecem as portas. O núcleo não conhece adaptadores.

Cada porta tem exatamente um adaptador ativo na v1, salvo onde explicitado. O formato de agent e o pacote de contexto por projeto são parte desse desenho, ainda que a implementação de alguns itens fique para fatia 2.

---

## 3. Modelo de ameaças - injeção de instrução (CA26)

O app lê conteúdo de terceiros (logs de CI, títulos, descrições e código de PR) e o entrega a um modelo de linguagem que pode executar ações no sistema. Esse conteúdo é vetor de injeção de instrução: um atacante pode tentar que o modelo ignore as instruções do agent e execute comandos não intencionais.

### 3.1. Injeção via log de CI

**Ameaça:** logs de CI podem conter instruções embutidas direcionadas ao modelo (por exemplo, comentários em output de build que pedem ao agent para editar arquivos fora do escopo ou expor segredos).

**Defesas:**

| Defesa | Como funciona | Critério de aceite testável |
|--------|--------------|-----------------------------|
| Filtro de segredos antes do envio | Logs de CI são filtrados para remover tokens, chaves e connection strings antes de qualquer envio ao modelo | CA2: nenhum segredo, token ou senha vai ao modelo; teste automatizado do filtro com amostras |
| Escopo técnico do agent | O agent só enxerga e altera o que o projeto liberou (worktree, repositórios, esteiras configuradas) | CA4: PRs de outras pessoas nunca são acompanhadas; CA9: nada fora do worktree/escopo |
| Lista de ações permitidas | O devops pode, por padrão, ler log da esteira, editar arquivos de CI e configuração de build, rodar testes e build locais, fazer commit local. Qualquer outra ação pede confirmação do dev | Regra inegociável 7; CA21: nenhuma ação de texto livre no sistema |
| Sem push, sem abertura de PR | O agent nunca executa push nem abre PR | CA5: nenhum comando de push nem de abertura de PR no código |
| Teto de tentativas | Passou do teto (3), o app para e avisa; não há loop gastando token | Regra inegociável 5; CA8: depois do teto, para e não tenta mais |

### 3.2. Injeção via conteúdo de PR (título, descrição, código)

**Ameaça:** título, descrição ou código de uma PR podem conter instruções ocultas para o modelo, tentando desviar o comportamento do agent (por exemplo, instruções em comentários de código que pedem ao agent para ler arquivos externos ou modificar a configuração do projeto).

**Defesas:**

| Defesa | Como funciona | Critério de aceite testável |
|--------|--------------|-----------------------------|
| Acompanhamento só de PRs do próprio dev | O agent acompanha apenas PRs criadas pelo desenvolvedor identificado, com destino em branches configuradas | CA4: PRs de outras pessoas nunca são acompanhadas |
| Isolamento por worktree | A correção é feita em worktree fora do clone principal, a partir do commit exato da run que quebrou | CA6: worktree fora do clone principal; alterações não commitadas do dev permanecem intactas |
| Classificação da correção | O devops classifica como CORRIGIVEL ou NAO_CORRIGIVEL; NAO_CORRIGIVEL não altera arquivo algum | CA7: NAO_CORRIGIVEL não altera arquivo |
| Comando de verificação opcional | Se houver `comando_verificacao`, ele é rodado localmente para provar a correção; sem ele, o aviso diz que não foi provado | Spec 001, item 3.5 |
| Sem credenciais em variável de ambiente | O app nunca armazena credenciais em variável de ambiente; provedores são chamados via programa oficial do usuário, logado na conta do próprio dev | Contexto obrigatório 3; regra inegociável 3 |

Cada defesa acima aponta para pelo menos um critério de aceite testável (CA2, CA4, CA5, CA6, CA7, CA8, CA9, CA21), satisfazendo o CA26.

---

## 4. Agent: formato e carregamento (fatia 2, decisão 007)

Um **agent** é uma definição em arquivo, independente de área (desenvolvimento, QA, devops, edição de vídeo, redação, atendimento, etc.). Cada agent é composto por:

- **Papel:** o que o agent faz no contexto do squad (ex.: devops, orquestrador, qa).
- **Instruções:** o que o agent deve fazer e como se comportar (prompt do sistema).
- **Modelo:** qual provedor/modelo de IA o agent usa (ex.: Claude Code na fatia 1).
- **Permissões:** o que o agent tem autorização para acessar (arquivos, esteira, memória, ferramentas externas).
- **Ferramentas:** quais ferramentas o agent pode invocar.

**De onde o app carrega o agent:** o app lê a definição do agent de um arquivo local, dentro do pacote de contexto do projeto. O agent não é embutido no código do produto. O app traz modelos prontos por área, e o usuário pode criar os seus próprios. Modelos de squads de empresas de terceiros não são copiados nem embutidos no app (decisão 007, "Cuidados").

**Dois modos de trabalho (decisão 007):**

1. **Sob demanda:** o dev escolhe o projeto e conversa com a squad ou com o orquestrador, com o contexto do projeto já carregado.
2. **Vigilante (gatilho):** o agent age quando algo acontece (ex.: devops que segue a esteira depois do merge, spec 001).

A implementação do carregamento e execução do agent fica para a fatia 2; este ADR fixa apenas o formato e o princípio de que o agent é um arquivo carregado pelo app, configurável por projeto.

---

## 5. Entidade Projeto e pacote de contexto (decisões 003 e 007)

O **Projeto** é a entidade de primeira classe e a unidade de configuração do squad-bots. Cada projeto cadastrado tem:

- `nome` e `id` local.
- `hospedagem`: adaptador substituível (na v1, Azure DevOps).
- `repositorios`: lista de repositórios, cada um com caminho local, pipelines e branches monitoradas.
- **pacote de contexto** (itens opcionais, declarados pelo projeto):
  - **Pastas de trabalho:** diretórios onde o agent pode ler e escrever.
  - **Runbook:** documentos de referência e procedimentos do projeto.
  - **Memória:** servidor, workspace e projeto de memória (opcional; pode ficar vazio; o app nunca assume um servidor de memória).
  - **Grafo:** grafo estrutural do código (opcional).
  - **Repositórios:** código-fonte do projeto (opcional; nem todo projeto tem repositório - decisão 007).
  - **Esteira:** pipeline de CI/CD associada (opcional).

**Squad por projeto:** cada projeto tem sua própria squad, uma lista de agents com papéis, permissões e ferramentas configuradas para aquele projeto. O mesmo agent pode estar em vários projetos com configurações diferentes. Um agent ligado no projeto A não enxerga o projeto B (CA17).

O app não acopla nenhum valor de cliente ou empresa ao código: servidor de memória, regras internas, canais de aviso e padrões vêm de configuração (CA18).

---

## 6. Licenciamento como porta (decisão 006, CA25)

O **licenciamento é uma porta (trait)**, como as demais capacidades: a regra do trial (duração, recursos liberados) não fica espalhada pelo núcleo.

- **Adaptador na v1:** "sem restrição" (uso do dono). Não há validação ativa de licença na v1.
- **Validação de licença é a única chamada de rede permitida ao produto** (CA25, decisão 006). Se houver validação de licença futura, ela deve enviar o mínimo (identificador da licença e versão do app, nunca dado do usuário) ou ser feita offline com chave assinada.
- **Sem telemetria nem chamada de rede para servidor do produto**, com a única exceção possível da validação de licença (CA25, decisão 005).
- Nenhuma dependência de licença copyleft forte (GPL/AGPL) pode entrar no binário distribuído (decisão 006; CA27 é bloqueante).

---

## 7. Concorrência (CA5, regra inegociável 5)

- **Uma correção por vez por projeto:** o app não processa correções concorrentes para o mesmo projeto. Uma nova correção só começa após a anterior terminar (sucesso, teto atingido, não corrigível ou descarte).
- **Limite diário de chamadas ao modelo:** o núcleo impõe um teto diário para chamadas ao modelo de IA por projeto, evitando consumo descontrolado de tokens e custos imprevisíveis. Valor inicial proposto: 100 chamadas por projeto por dia (a confirmar pelo dono). Local de configuração: arquivo de configuração do projeto, chave `limite_diario_chamadas_modelo` (proposta do arquiteto, a confirmar pelo dono).
- **Teto de tentativas por falha de esteira:** valor inicial 3. Passou do teto, o app avisa o dev e para. Sem loop gastando token (regra inegociável 5; CA8).

---

## 8. Isolamento como porta (CA9, decisão 005)

**O diretório de trabalho sozinho NÃO impede leitura fora do escopo.** Limitar o diretório de trabalho do processo filho é apenas uma convenção; um processo pode acessar arquivos fora desse diretório por caminhos absolutos, links simbólicos, variáveis de ambiente ou chamadas do sistema.

O isolamento de escopo é modelado como uma **porta com um adaptador por sistema** (decisão 005). A v1 implementa o adaptador do macOS. Windows e Linux entram depois, pela mesma interface.

### 8.1. Como o isolamento é forçado

O isolamento é obtido pela combinação de três camadas:

1. **Permissões do próprio CLI:** o CLI do provedor de IA (ex.: Claude Code) é executado com as permissões da conta do usuário logado, respeitando os controles de acesso do sistema de arquivos desse usuário.
2. **Diretórios e ferramentas permitidos:** o núcleo restringe quais diretórios e ferramentas o agent pode acessar, com base na configuração do projeto (pastas de trabalho, repositórios, esteiras).
3. **Restrição do sistema operacional:** o adaptador de isolamento impõe limites do SO (sandbox, perfil de execução, restrições de caminho) para que o processo filho não alcance fora do escopo declarado.

**Risco (macOS):** o mecanismo `sandbox-exec` (Seatbelt) está obsoleto na Apple - ainda funciona, mas pode mudar em versões futuras. Ele filtra rede por IP e porta, NÃO por domínio. Por isso, a defesa "rede limitada aos endpoints declarados" não vale como afirmação de mitigação forte: o CA28 é reescrito abaixo e o mecanismo exato precisa de uma prova de conceito (spike) antes da implementação.

### 8.2. O que é mitigação forte versus o que é mitigação, por sistema

| Sistema | Isolamento após teste CA9 | Mitigação (reduz o risco, não elimina) |
|---------|--------------------------|----------------------------------------|
| **macOS (v1)** | Mitigação forte do isolamento de arquivos e rede via adaptador do núcleo (ativo na v1); valida somente se o teste CA9 passar | Ataques que bypassam o sandbox do SO (ex.: vulnerabilidades de kernel, links simbólicos não resolvidos pelo adaptador) |
| **Windows** | Adaptador a ser implementado; até lá não há isolamento por parte do app | Apenas mitigação via diretório de trabalho e permissões do CLI |
| **Linux** | Adaptador a ser implementado; até lá não há isolamento por parte do app | Apenas mitigação via diretório de trabalho e permissões do CLI |

**Resumo:** o diretório de trabalho limitado é mitigação. O isolamento de escopo vem da porta com adaptador por sistema; na v1 apenas o macOS tem esse isolamento implementado, como mitigação forte validada somente após o teste CA9 passar. Para Windows e Linux, o isolamento é apenas mitigação até que os respectivos adaptadores sejam entregues.

### 8.3. Variáveis de ambiente do processo filho (ligado a regra inegociável 6)

O processo filho recebe apenas as variáveis de ambiente da lista explícita, declarada na configuração do projeto, e nunca o ambiente inteiro do app. Isso impede que segredos, tokens ou configuração interna vazem para o provedor de IA ou para qualquer outro processo filho. A lista explícita é definida por projeto e somente as variáveis nela constantes são injetadas no ambiente de execução do processo filho.

Critério correspondente (proposta): CA31 (matriz abaixo).

---

## 9. Matriz de rastreabilidade - CA1 a CA28 e CA31 (proposta)

| Critério / Regra | Onde é abordado neste ADR | Como é garantido |
|------------------|---------------------------|------------------|
| CA1 | Configuração incompleta impede o agent de ligar | Seção 5 (projeto com validação); decisão 001 |
| CA2 | Filtro de segredos | Seção 3.1 e 3.2; modelo de ameaças |
| CA3 | Uma ocorrência por PR concluída | Spec 001, item 2.5 |
| CA4 | PRs de outras pessoas não acompanhadas | Seção 3.2; decisão 002 |
| CA5 | Sem push nem abertura de PR | Seção 3.1; regra inegociável 1; CA5 |
| CA6 | Worktree fora do clone principal | Seção 3.2; spec 001, item 3.1 |
| CA7 | NAO_CORRIGIVEL não altera arquivo | Seção 3.2; spec 001, item 3.4 |
| CA8 | Teto de tentativas | Seção 7; regra inegociável 5 |
| CA9 | Isolamento de escopo (não só diretório de trabalho) | Seção 8; decisão 005 |
| CA10 | Agent desligado não consulta nem chama modelo | Decisão 001; especificação de agent |
| CA11 | Descarte remove o worktree | Spec 001, estados da ocorrência |
| CA12 | Falha de rede/sessão gera aviso, não loop | Spec 001, item 5 (CA12) |
| CA13 | Consulta leve de PRs sem runs | Spec 001, item 5 (CA13) |
| CA14 | Merge com app fechado tratado na reabertura | Spec 001, item 2.5 e 5 (CA14) |
| CA15 | Run não iniciada gera um único aviso | Spec 001, item 5 (CA15) |
| CA16 | Segundo projeto sem alterar código | Seção 5 (multi-projeto); decisão 003 |
| CA17 | Isolamento entre projetos | Seção 5; CA17 |
| CA18 | Nenhum valor de cliente fixo no código | Seção 5; decisão 003 e 005 |
| CA19 | Núcleo fala por interfaces (traits) | Seção 2; teste com adaptador falso |
| CA20 | Janela fechada, núcleo continua | Decisão 004; especificação de segundo plano |
| CA21 | Permissões mínimas do Tauri; sem texto livre | Seção 3.1; decisão 004 |
| CA22 | Compila em macOS, Windows, Linux | Decisão 005; porta/adaptador por sistema |
| CA23 | Sem caminho/comando/variável específica de sistema fora de adaptador | Decisão 005; seção 8 |
| CA24 | Funciona para usuário qualquer sem alterar código | Decisão 003 e 005; CA24 |
| CA25 | Sem rede para servidor do produto; exceção só licença | Seção 6; decisão 006 |
| CA26 | Modelo de ameaças com defesa → CA testável | Seção 3 (este ADR) |
| CA27 | Relatório de licenças sem incompatíveis | Decisão 006; CA27 |
| CA28 | Processo filho alcança apenas a rede necessária para o provedor de IA; qualquer outra tentativa de rede é bloqueada | Seção 8.1; risco sandbox-exec; mecanismo exato exige spike antes da implementação |
| CA31 | Processo filho recebe apenas as variáveis de ambiente da lista explícita; nunca o ambiente inteiro do app | Seção 8.3 (nova); ligada a regra inegociável 6; proposta (CA31) |

**Nota:** CA29 e CA30 não são usados neste ADR.

| Regra inegociável | Onde é abordada |
|-------------------|-----------------|
| 1. App nunca faz push | Seção 3.1; CA5; regra inegociável 1 |
| 2. Roda na máquina do dev, com o dev presente | Contexto obrigatório (seção 10); decisão 002 |
| 3. Assinaturas só pelo programa oficial | Contexto obrigatório (seção 10); regra inegociável 3 |
| 4. Escopo é regra técnica, não texto | Seção 4 e 5; CA4; CA9; CA17 |
| 5. Teto de tentativas (3) | Seção 7; CA8; regra inegociável 5 |
| 6. Segredos fora do alcance dos agents | Seção 3.1 e 3.2; CA2; regra inegociável 6 |
| 7. Ações permitidas por padrão; resto pede confirmação | Seção 3.1; CA21; regra inegociável 7 |

---

## 10. Contexto obrigatório do produto

São invariáveis do produto que todo ADR e implementação devem respeitar:

1. **Sem servidor, nuvem, Postgres, Redis nem fila externa.** Estado e histórico ficam locais (arquivos ou SQLite embutido - decisão 004).
2. **Nunca push nem abertura de PR.** O agent nunca publica; o dev decide (regra inegociável 1; CA5).
3. **Nunca credenciais em variável de ambiente.** Provedores são chamados via programa oficial do usuário, logado na conta do próprio dev (regra inegociável 3).
4. **Provedores chamados via programa oficial do usuário.** Claude Code, Codex e Claude Opus 5 são invocados pelos seus próprios CLIs, com a conta logada do dev (decisão 001). Na fatia 1, só o Claude Code; Codex e Claude Opus 5 entram depois pelas mesmas portas.
5. **Estado local.** Histórico e estado de execução ficam na máquina do usuário, nunca em servidor do produto.

---

## 11. Consequências

- O núcleo do squad-bots é estruturado em portas (traits) e adaptadores; nenhuma dependência do núcleo vaza para implementações concretas.
- O modelo de ameaças cobre injeção de instrução por log de CI e por conteúdo de PR, com cada defesa mapeada para critérios de aceite testáveis (CA26).
- O agent é um arquivo de definição (papel, instruções, modelo, permissões, ferramentas), carregado do pacote de contexto do projeto; independente de área; implementação na fatia 2.
- A entidade Projeto agrupa o pacote de contexto (pastas, runbook, memória, grafo, repositórios, esteira - opcionais) e sua squad de agents, isolados por projeto.
- O licenciamento é uma porta com adaptador "sem restrição" na v1; a validação de licença é a única chamada de rede permitida ao produto (CA25).
- A concorrência é limitada: uma correção por vez por projeto, teto diário de chamadas ao modelo e teto de tentativas de esteira (3).
- O isolamento de escopo é uma porta com adaptador por sistema; v1 implementa macOS; Windows e Linux são mitigação até receberem seus adaptadores (CA9).

---

## 12. Histórico

- 2026-11-17: criação inicial do ADR (arquiteto).
- 2026-11-17: revisão do dono (arquiteto): seção 8.2 passa de 'garantia' para 'mitigação forte' (válida só após o teste CA9 passar); risco do sandbox-exec registrado (obsoleto na Apple, filtra rede por IP e porta, não por domínio) e CA28 reescrito, com spike antes da implementação; nova seção 8.3 e CA31 (proposta) sobre variáveis de ambiente do processo filho; seção 7 com limite diário proposto (100 chamadas por projeto por dia, chave limite_diario_chamadas_modelo) a confirmar pelo dono; nome do provedor corrigido para Claude Code e seção de nome do provedor removida (isolamento passou a ser a seção 8); CA29 e CA30 não usados.
