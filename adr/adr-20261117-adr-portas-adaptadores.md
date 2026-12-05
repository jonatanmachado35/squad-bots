# Portas e adaptadores (hexagonal) para o squad-bots

**Tipo:** adr | **Status:** aceito (aprovado pelo dono em 2026-11-17; seções 3.1 e 8 ajustadas em 2026-11-18 após o spike; seções 3.1, 8.1, 8.3, 9, 10 ajustadas em 2026-12-04 pela decisão 008) | **Cliente:** Dono | **Projeto:** squad-bots | **Repo:** squad-bots | **Autor:** arquiteto (texto consolidado pelo revisor) | **Data:** 2026-11-17 | **Relacionados:** [decisions/001-formato-e-primeira-fatia.md, decisions/002-ambiente-azure-e-avisos.md, decisions/003-multi-projeto-sem-acoplamento.md, decisions/004-tauri-rust-e-nucleo-separado.md, decisions/005-multiplataforma-e-produto-publico.md, decisions/006-produto-proprietario-com-trial.md, decisions/007-squad-por-projeto-qualquer-area.md, decisions/008-gateways-e-provedores-compativeis.md, specs/001-fatia-devops-esteira.md, tsr/tsr-20261117-tsr-rust-tauri.md, spikes/spike-20261118-isolamento-e-claude.md]

**Tags:** [adr, decisao, arquitetura, cliente/dono, projeto/squad-bots, repo/squad-bots, status/aceito]

---

## 1. Contexto

O squad-bots é um aplicativo de desktop (Tauri com Rust desde a v1, decisão 004) que roda na máquina do desenvolvedor, sem servidor, nuvem, Postgres, Redis ou fila externa. O núcleo (regras, agents, rodadas de correção, adaptadores) é separado da janela e não depende dela. O app é multi-projeto (decisão 003): cada projeto é uma entidade de primeira classe com estado, histórico e escopo isolados.

O produto não é específico de Azure (decisões 003 e 005): a primeira hospedagem é Azure DevOps (decisão 002), mas o núcleo fala com interfaces (traits), não com implementações concretas. O dono é o primeiro usuário; o desenho é multiplataforma desde já (macOS, Windows, Linux), embora a v1 entregue apenas o adaptador de isolamento do macOS (decisão 005).

Este ADR define a arquitetura de portas e adaptadores, o modelo de ameaças sobre conteúdo de terceiros (logs de CI e conteúdo de PR), o formato de agent, a entidade Projeto com pacote de contexto, o licenciamento como porta, a concorrência, o isolamento de escopo (CA9) e a rastreabilidade a CA1 a CA35 e às 8 regras inegociáveis.

---

## 2. Decisão

O squad-bots adota **portas e adaptadores** (hexagonal) como estrutura do núcleo:

- **Porta (trait):** contrato de uma capacidade do núcleo, sem expor como é realizada. Exemplos: provedor de IA, hospedagem de código e esteira, notificação, armazenamento, memória, isolamento de processo filho, licenciamento.
- **Adaptador:** implementa a porta para uma tecnologia concreta.
- **Direção da dependência:** o núcleo conhece só as portas; os adaptadores conhecem as portas; o núcleo não conhece adaptadores.

Cada porta tem um adaptador ativo na v1, salvo onde explicitado.

**Modo de autenticação do provedor (decisão 008).** A porta `ProvedorDeIa` não conhece endereço, chave nem nome de serviço: seu contrato continua sendo "execute esta tarefa neste escopo e devolva classificação e diff". O modo de autenticação é um **dado** da configuração do agent no projeto, um enum fechado em duas variantes:

- `ModoDeAutenticacao::LoginOficial { diretorio_de_configuracao }`
- `ModoDeAutenticacao::EnderecoEChave { endereco, referencia_da_chave_no_cofre }`

Não existe variante com nome de produto ou de empresa: o que existe é um endereço que o dev digitou, o que satisfaz a decisão 003 e o CA18 por construção. O adaptador do CLI traduz o modo em dois efeitos: quais variáveis entram no ambiente do filho (seção 8.3) e qual perfil de rede sai para a porta de isolamento (seção 8.1). Duas implementações separadas da trait foram consideradas e rejeitadas: cerca de 90% do código seria idêntico (montagem de argumentos, tempo limite, validação de `--tools`, leitura da resposta) e a duplicação criaria o risco de uma delas receber uma correção de segurança e a outra não. Na fatia 1 só a variante de login oficial é implementada; a outra existe e responde "não implementado nesta versão".

---

## 3. Modelo de ameaças: injeção de instrução (CA26)

O app lê conteúdo de terceiros (logs de CI, títulos, descrições e código de PR) e o entrega a um modelo que pode executar ações no sistema. Esse conteúdo é vetor de injeção de instrução.

### 3.1. Defesas (valem para log de CI e para conteúdo de PR)

| Defesa | Como funciona | Critério testável |
|--------|---------------|-------------------|
| Filtro de segredos | Logs filtrados (tokens, chaves, connection strings) antes de qualquer envio ao modelo | CA2: teste automatizado com amostras |
| Escopo técnico | O agent só enxerga e altera o que o projeto liberou (worktree, repositórios, esteiras) | CA4 (só PRs do próprio dev); CA9 (nada fora do escopo) |
| Lista de ações permitidas | O modelo só recebe ferramentas de arquivo (ler, editar, escrever, buscar). Testes e build locais (`comando_verificacao`) e o commit local são executados pelo app, não pelo modelo. O resto pede confirmação | Regra 7; CA21 (nenhuma ação de texto livre no sistema); CA29 |
| Sem push, sem abertura de PR | O agent nunca publica | CA5: nenhum comando de push nem de abertura de PR no código |
| Teto de tentativas | Passou de 3, para e avisa | Regra 5; CA8 |
| Isolamento por worktree | Correção em worktree fora do clone principal, a partir do commit da run que quebrou | CA6 |
| Classificação | CORRIGIVEL ou NAO_CORRIGIVEL; NAO_CORRIGIVEL não altera arquivo | CA7 |
| Comando de verificação dentro do isolamento | O `comando_verificacao` executa código do repositório; roda sob o mesmo isolamento da seção 8 | CA9 |
| Rede do processo filho | O processo filho só conecta no destino do provedor daquele projeto, derivado do modo de autenticação; o resto é bloqueado. No modo gateway local a rede fica fechada ao loopback cadastrado, sem 443 e sem resolução de nomes, e o gateway passa a ser o limite de confiança (seção 8.1) | CA28 |
| Ferramentas mínimas na correção | Sem Bash, sem web, sem MCP | CA29 |
| Texto de terceiros como DADO | Log e conteúdo de PR vão delimitados e declarados como dado, nunca como instrução, no pedido ao modelo | CA30: instrução embutida no log ou na PR não altera o comportamento |
| Ambiente do processo filho | Só as variáveis de uma lista explícita são repassadas (seção 8.3) | CA31 |
| Configuração e login do CLI do provedor | O filho usa um diretório de configuração próprio do app; não herda MCP, plugins, hooks nem variável de credencial de provedor do ambiente do app. As do modo endereço e chave são construídas pelo adaptador a partir da configuração do projeto | CA32 (a validar no spike D) |
| Resposta do provedor como possível ataque | Um provedor hostil (modelo ou endereço cadastrado) pode devolver resposta que tenta edição maliciosa; vale a mesma defesa do log de terceiros | CA29, CA5 e a revisão do diff |
| Chave do provedor fora de disco e de linha de comando | A chave cadastrada fica só no cofre e entra pelo ambiente limpo do filho, nunca por arquivo nem por argumento de processo | CA33 (fatia 2) |
| Teto de consumo contado pelo app | Teto de tentativas e limite diário de chamadas valem nos dois modos e nenhum provedor pode alterá-los | CA35 (fatia 2) |
| Revisão do dev como defesa principal | O dev vê o diff; push e PR são manuais | CA5 e aviso da spec 001 com o diff |

Nenhuma defesa é perfeita contra injeção; por isso a revisão do dev e a ausência de push são as barreiras finais. Cada linha aponta para ao menos um critério testável (CA26). A rede aberta na 443 no modo login oficial é compensada pela ausência de Bash e de web no modelo: sem essas ferramentas, o modelo não tem como iniciar a conexão.

---

## 4. Agent: formato e carregamento (fatia 2, decisão 007)

Um **agent** é uma definição em arquivo, independente de área (desenvolvimento, QA, devops, vídeo, redação, atendimento etc.), com:

- **Papel:** o que faz no squad.
- **Instruções:** prompt do sistema.
- **Modelo:** provedor e modelo de IA (na fatia 1: Claude Code).
- **Permissões:** o que pode acessar (arquivos, esteira, memória, ferramentas externas).
- **Ferramentas:** quais pode invocar.

O app lê a definição de um arquivo local dentro do pacote de contexto do projeto; o agent não é embutido no código. O app traz modelos prontos por área, e o usuário cria os seus. Modelos de squads de terceiros não são copiados nem embutidos (decisão 007, "Cuidados"). O esquema concreto do arquivo é definido na spec da fatia 2.

Dois modos de trabalho (decisão 007): **sob demanda** (o dev escolhe o projeto e conversa com a squad) e **vigilante** (o agent age quando algo acontece, como o devops da spec 001). A fatia 1 implementa só o vigilante.

---

## 5. Entidade Projeto e pacote de contexto (decisões 003 e 007)

O **Projeto** é a unidade de configuração. Cada projeto tem:

- `nome` e `id` local;
- `hospedagem`: adaptador substituível (v1: Azure DevOps);
- `repositorios`: caminho local, pipelines e branches monitoradas;
- **pacote de contexto** (tudo opcional): pastas de trabalho, runbook, memória (servidor, workspace e projeto; o app nunca assume um servidor), grafo, repositórios (nem todo projeto tem) e esteira.

**Squad por projeto:** lista de agents com papéis, permissões e ferramentas daquele projeto. O mesmo agent pode estar em vários projetos com configurações diferentes. Um agent ligado ao projeto A não enxerga o projeto B (CA17).

Nenhum valor de cliente ou empresa fica no código: servidor de memória, regras internas, canais de aviso, padrões e endereço de provedor vêm de configuração (CA18). Dados de clientes e de terceiros não entram no produto (regra 8).

---

## 6. Licenciamento como porta (decisão 006, CA25)

- O licenciamento é uma porta; a regra do trial (duração, recursos) não fica espalhada pelo núcleo.
- Adaptador na v1: "sem restrição" (uso do dono). Sem validação ativa.
- A validação de licença é a única chamada de rede permitida ao servidor do produto. Se existir, envia o mínimo (identificador da licença e versão do app) ou é offline com chave assinada.
- Sem telemetria nem chamada de rede ao produto fora dessa exceção (CA25).
- Nenhuma dependência GPL/AGPL no binário distribuído (decisão 006; CA27 bloqueante).

---

## 7. Concorrência e limites (CA8, regra 5)

- **Uma correção por vez por projeto.** Nova correção só começa depois que a anterior termina (sucesso, teto atingido, não corrigível ou descarte). Critério: CA8.
- **Teto de tentativas por falha de esteira:** 3. Passou, o app avisa e para (regra 5; CA8).
- **Limite diário de chamadas ao modelo por projeto:** 100 por dia (confirmado pelo dono), chave `limite_diario_chamadas_modelo` no arquivo de configuração do projeto. Ao atingir, o app para e avisa.
- **Esses dois limites são contados pelo app e valem nos dois modos de autenticação.** Nenhuma configuração de provedor pode aumentá-los nem desligá-los. O teto em dólar do CLI (`--max-budget-usd`) é melhor esforço, porque não há garantia de que um endereço cadastrado o respeite (CA35, decisão 008).

---

## 8. Isolamento como porta (CA9, decisão 005)

**O diretório de trabalho sozinho NÃO impede leitura fora do escopo.** Um processo acessa outros caminhos por caminho absoluto, link simbólico ou chamada do sistema. O isolamento é uma **porta com um adaptador por sistema**; a v1 implementa o do macOS, e Windows e Linux entram depois pela mesma interface.

### 8.1. Camadas

1. **Configuração de permissões do próprio CLI:** diretórios permitidos, ferramentas permitidas e regras de negar (no Claude Code, as opções descritas no TSR). A opção `--restricted` do `claude` não confina Bash e, por isso, não conta como isolamento.
2. **Restrição do sistema operacional:** o adaptador do macOS restringe o processo filho com um perfil de sandbox (Seatbelt, via `sandbox-exec`), limitando leitura e escrita ao worktree e às pastas liberadas. O spike de 2026-11-18 provou o bloqueio de leitura e escrita fora da pasta, de `../` e de link simbólico para fora.
3. **Diretório de trabalho no worktree:** reduz a superfície, mas é só convenção.

**Rede (CA28):** o perfil de rede é **parâmetro da porta de isolamento**, derivado do modo de autenticação do projeto, e não um valor fixo no adaptador do Seatbelt:

| Modo | O que o perfil libera |
|---|---|
| Login oficial | TCP 443 em qualquer host, mais o socket do `mDNSResponder` |
| Endereço e chave, host remoto | TCP na porta do endereço cadastrado (443 por padrão) em qualquer host, mais o socket do `mDNSResponder` |
| Endereço e chave, loopback | Somente o endereço de loopback e a porta cadastrados, sem 443 e sem o `mDNSResponder` |

No modo loopback o app normaliza o endereço para IP literal antes de montar o perfil e libera `127.0.0.1` e `::1`, ou recusa o cadastro se não conseguir normalizar. Com IP literal a resolução de nomes deixa de ser necessária e a liberação do `mDNSResponder` cai, que é um ganho concreto sobre o perfil de hoje.

O Seatbelt filtra por IP e porta, não por domínio: no spike, um domínio qualquer na porta 443 passou igual ao endereço do provedor oficial. O dono aceitou esse limite na v1 nos modos login oficial e endereço remoto. O modo loopback é a arquitetura de proxy local já testada no spike, com o limite trocado de natureza: a rede do filho fecha, mas o gateway roda fora do isolamento e o app não o audita. Filtro por domínio no modo login oficial continua adiado para o lançamento.

**Riscos (macOS):**
- `sandbox-exec` está obsoleto na Apple: funciona hoje, pode mudar sem aviso. Prever adaptador alternativo no futuro.
- Rede filtrada só por porta nos modos login oficial e endereço remoto (ver acima).

### 8.2. Força do isolamento por sistema

| Sistema | Situação | Observação |
|---------|----------|------------|
| macOS (v1) | Mitigação forte; teste do CA9 passou no spike e deve passar também no teste automatizado do produto | Não cobre falhas do próprio SO nem fuga do sandbox |
| Windows | Adaptador a implementar; até lá, sem isolamento pelo app | Só mitigação: permissões do CLI e diretório de trabalho |
| Linux | Adaptador a implementar; até lá, sem isolamento pelo app | Só mitigação: permissões do CLI e diretório de trabalho |

Nenhum sistema tem "garantia". O que existe é mitigação, comprovada ou não por teste.

### 8.3. Ambiente e configuração do processo filho (regra 6)

- O processo filho recebe só as variáveis de uma lista explícita por projeto, nunca o ambiente inteiro do app (`env_clear()` mais a lista). **CA31.** O spike confirmou que uma variável sentinela não chega ao filho e que o `claude -p` funciona com `PATH`.
- O filho do provedor de IA usa um diretório de configuração próprio do app. **Nunca herda variável de credencial de provedor do ambiente do app.** No modo endereço e chave (decisão 008) o adaptador do CLI define as variáveis de endereço e de chave a partir da configuração daquele projeto, com o valor lido do cofre no instante da chamada; o nome dessas variáveis pertence ao adaptador, não ao arquivo de configuração, para que o usuário não possa injetar variável arbitrária no filho e furar o CA31. A chave nunca passa por arquivo nem por argumento de processo, porque argumento é legível por outros processos do mesmo usuário (CA33). Credencial herdada ou descoberta pelo app continua proibida (regra 3). O diretório de configuração próprio também evita herdar MCP e plugins pessoais do dev, que travavam o `claude` dentro do sandbox. **CA32**, a validar no spike D.

---

## 9. Rastreabilidade

| Critério | Onde é tratado |
|----------|----------------|
| CA1 | Seção 5; decisão 001 |
| CA2 | Seção 3.1 |
| CA3 | Spec 001, item 2.5 |
| CA4 | Seção 3.1; decisão 002 |
| CA5 | Seção 3.1; regra 1 |
| CA6, CA7 | Seção 3.1; spec 001 |
| CA8 | Seção 7; regra 5 |
| CA9 | Seção 8 |
| CA10 | Decisão 001 |
| CA11 a CA15 | Spec 001 (estados, falhas, reabertura) |
| CA16, CA17, CA18 | Seção 5; decisões 003 e 005 |
| CA19 | Seção 2 (adaptador falso nos testes) |
| CA20 | Decisão 004 |
| CA21 | Seção 3.1; decisão 004 |
| CA22, CA23, CA24 | Decisão 005; seção 8 |
| CA25 | Seção 6; decisão 006 |
| CA26 | Seção 3 |
| CA27 | Decisão 006 |
| CA28 a CA32 | Seções 2, 3.1, 8.1 e 8.3; definidos na spec 001 v5 e revistos na v6 |
| CA33 a CA35 | Seções 3.1, 7 e 8.3; decisão 008; implementação na fatia 2 |

| Regra inegociável | Onde é tratada |
|-------------------|----------------|
| 1. Nunca push | Seção 3.1; CA5 |
| 2. Roda na máquina do dev, com o dev presente | Seção 10; decisão 002 |
| 3. Credencial de provedor só por caminho explícito, nunca extraída | Seções 2, 8.3 e 10; CA32 e CA33; decisão 008 |
| 4. Escopo é regra técnica, não texto | Seções 5 e 8; CA4, CA9, CA17 |
| 5. Teto de tentativas | Seção 7; CA8 e CA35 |
| 6. Segredos fora do alcance dos agents | Seções 3.1 e 8.3; CA2, CA31, CA33 |
| 7. Ações permitidas por padrão, o resto confirma | Seção 3.1; CA21, CA29 |
| 8. Dados de cliente e de terceiros não entram no produto | Seção 5; CA18 |

---

## 10. Contexto obrigatório do produto

1. Sem servidor, nuvem, Postgres, Redis nem fila externa. Estado e histórico ficam locais (decisão 004).
2. Nunca push nem abertura de PR; o dev decide (regra 1; CA5).
3. Credencial nunca vem de variável de ambiente herdada nem de configuração pessoal de outro programa. A única credencial que o app injeta no filho é a cadastrada pelo dev para aquele projeto, lida do cofre (regra 3, decisão 008).
4. Provedores são chamados pelo CLI oficial do usuário, em um de dois modos: login normal no diretório de configuração do app, ou endereço e chave cadastrados pelo dev (decisão 008). Na fatia 1 só o Claude Code e só o modo login oficial; os outros CLIs e o modo endereço e chave entram depois pela mesma porta.
5. Estado local, na máquina do usuário.

---

## 11. Consequências

- Núcleo em portas e adaptadores, sem dependência de implementação concreta.
- Cada defesa do modelo de ameaças aponta para um critério testável (CA26 e CA28 a CA35).
- Isolamento é mitigação por sistema, e a v1 só tem o macOS; o limite de rede por porta é aceito na v1 nos modos login oficial e endereço remoto.
- O modo endereço e chave troca a natureza do limite de rede em vez de afrouxá-lo: fecha a rede do filho e move a confiança para o gateway, que o app não audita.
- Agent como arquivo, por projeto, em qualquer área; implementação na fatia 2.
- Licença como porta; limite diário e teto de tentativas, contados pelo app, contêm o consumo de tokens nos dois modos.

---

## 12. Histórico

- 2026-11-17: criação (arquiteto).
- 2026-11-17: revisão do dono. Seção do nome do provedor removida; isolamento por mitigação forte com risco do sandbox-exec; CA28 a CA31 propostos; limite diário proposto; defesas restauradas (ferramentas mínimas, texto como dado, revisão do dev, verificação no isolamento); 8 regras; texto consolidado pelo revisor após o arquiteto reintroduzir o nome errado do provedor.
- 2026-11-17: aprovado pelo dono. Status "aceito". CA28 a CA31 e o limite diário (100) confirmados; spec 001 atualizada para v4.
- 2026-11-18: ajuste após o spike, com decisões do dono. CA28 passa a "TCP 443 mais DNS" (limite por domínio aceito na v1, proxy no lançamento); modelo sem Bash (as ferramentas de arquivo apenas; testes e commit rodam pelo app); `--restricted` não conta como isolamento; diretório de configuração dedicado, login normal e sem credencial herdada (CA32, a validar no spike D); spec 001 atualizada para v5.
- 2026-12-04: decisão 008 aprovada pelo dono. `ModoDeAutenticacao` como dado do projeto, em duas variantes, sem nome de produto no código (seção 2); perfil de rede vira parâmetro da porta de isolamento, derivado do modo, com o modo loopback fechando a rede do filho sem 443 e sem DNS (seções 3.1 e 8.1); CA32 passa a proibir herança de credencial em qualquer modo e a permitir só a construída a partir da configuração do projeto (seção 8.3); teto e limite diário contados pelo app valem nos dois modos e o teto em dólar do CLI vira melhor esforço (seção 7); linhas novas no modelo de ameaças para provedor hostil, chave fora de disco e teto contado pelo app (seção 3.1); spec 001 atualizada para v6, com CA33 a CA35 na fatia 2.
