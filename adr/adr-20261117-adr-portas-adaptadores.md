# Portas e adaptadores (hexagonal) para o squad-bots

**Tipo:** adr | **Status:** aceito (aprovado pelo dono em 2026-11-17; seções 3.1 e 8 ajustadas em 2026-11-18 após o spike; seções 3.1, 8.1, 8.3, 9, 10 ajustadas em 2026-12-04 pela decisão 008; seções 2, 3.1, 9, 10 ajustadas em 2026-12-05 pela revisão de escopo da decisão 008; seções 1, 3.1, 5, 8.3, 9, 10, 11 e 12 ajustadas em 2026-12-07 pela troca de hospedagem da fatia 1 para GitHub, decisão 002 revista; seção 2.1 criada e seções 2, 4, 9, 11 e 12 ajustadas em 2026-12-07 pela decisão do dono sobre provedores de IA: um único programa de agent de código na fatia 1, campo `modelo` implementado, e o contrato de adaptador de CLI documentado agora; **seções 8.1 e 12 ajustadas em 2026-12-07 pela evidência do S-D2 sobre a sintaxe de rede do Seatbelt: a pendência da seção 8.1 está RESOLVIDA e o perfil de loopback usa `localhost:<porta>`**; **seções 2.1, 2.2, 3.1, 8.1, 8.2, 8.3, 9, 11 e 12 ajustadas em 2026-12-09 pelo parecer `adr/adr-20261209-acp-modo-sob-demanda.md`, com todas as perguntas respondidas pelo dono e a evidência do spike S-PUSH: porta nova `SessaoDeAgent` para o modo sob demanda da fatia 2**) | **Cliente:** Dono | **Projeto:** squad-bots | **Repo:** squad-bots | **Autor:** arquiteto (texto consolidado pelo revisor) | **Data:** 2026-11-17 | **Relacionados:** [decisions/001-formato-e-primeira-fatia.md, decisions/002-ambiente-azure-e-avisos.md, decisions/003-multi-projeto-sem-acoplamento.md, decisions/004-tauri-rust-e-nucleo-separado.md, decisions/005-multiplataforma-e-produto-publico.md, decisions/006-produto-proprietario-com-trial.md, decisions/007-squad-por-projeto-qualquer-area.md, decisions/008-gateways-e-provedores-compativeis.md, specs/001-fatia-devops-esteira.md, tsr/tsr-20261117-tsr-rust-tauri.md, pdp/pdp-20261204-fatia-1-devops-esteira.md, spikes/spike-20261118-isolamento-e-claude.md]

---

## 1. Contexto

O squad-bots é um aplicativo de desktop (Tauri com Rust desde a v1, decisão 004) que roda na máquina do desenvolvedor, sem servidor, nuvem, Postgres, Redis ou fila externa. O núcleo (regras, agents, rodadas de correção, adaptadores) é separado da janela e não depende dela. O app é multi-projeto (decisão 003): cada projeto é uma entidade de primeira classe com estado, histórico e escopo isolados.

O produto não é específico de nenhuma hospedagem (decisões 003 e 005): a primeira hospedagem é **GitHub** (decisão 002, revista em 2026-12-07), mas o núcleo fala com interfaces (traits), não com implementações concretas. **Azure DevOps vira adaptador futuro pela mesma porta, e essa troca em 2026-12-07 não exigiu mudança de assinatura de porta alguma — é a prova prática de que a porta de hospedagem estava no lugar certo.** O dono é o primeiro usuário; o desenho é multiplataforma desde já (macOS, Windows, Linux), embora a v1 entregue apenas o adaptador de isolamento do macOS (decisão 005).

Este ADR define a arquitetura de portas e adaptadores, o contrato que um adaptador de programa de linha de comando deve cumprir (seção 2.1), o modelo de ameaças sobre conteúdo de terceiros (logs de CI e conteúdo de PR), o formato de agent, a entidade Projeto com pacote de contexto, o licenciamento como porta, a concorrência, o isolamento de escopo (CA9) e a rastreabilidade a CA1 a CA36 e às 8 regras inegociáveis.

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

Não existe variante com nome de produto ou de empresa: o que existe é um endereço que o dev digitou, o que satisfaz a decisão 003 e o CA18 por construção. O adaptador do CLI traduz o modo em dois efeitos: quais variáveis entram no ambiente do filho (seção 8.3) e qual perfil de rede sai para a porta de isolamento (seção 8.1). Duas implementações separadas da trait foram consideradas e rejeitadas: cerca de 90% do código seria idêntico (montagem de argumentos, tempo limite, validação de `--tools`, leitura da resposta) e a duplicação criaria o risco de uma delas receber uma correção de segurança e a outra não. As duas variantes são implementadas na fatia 1 (revisão de escopo de 2026-12-05, decisão 008 seção 6).

**Qual modelo responde é dado, não porta (decisão do dono de 2026-12-07).** O campo `modelo` da configuração do agent é **parâmetro da chamada**, repassado pelo adaptador ao programa, e **não altera a assinatura da porta `ProvedorDeIa`**. A porta continua recebendo "execute esta tarefa neste escopo" e devolvendo classificação e diff; o modelo entra junto com o escopo, como dado da configuração daquele agent, da mesma forma que o modo de autenticação. Três consequências que valem registrar, porque são o que torna essa decisão barata:

1. **Usar modelos de fornecedores diferentes não exige programa novo.** Com o modo endereço e chave apontando para um endpoint compatível que sirva vários modelos, trocar de modelo é trocar um dado (decisão 008 seções 1.3 e 5.4). É o caminho previsto para "quero usar outro LLM" na fatia 1.
2. **Trocar de modelo não toca no perfil de rede.** O destino continua sendo o mesmo endereço, então o CA28 não é reaberto; no modo loopback, continua valendo o ganho descrito na decisão 008 seção 0.
3. **Trocar de modelo não afeta os limites.** Teto de tentativas e limite diário são contados pelo app, independentes de qual modelo responde (seção 7, CA35).

O **nome da opção de linha de comando** que entrega o modelo ao programa é propriedade do adaptador, nunca do arquivo de configuração, pelo mesmo motivo dos nomes das variáveis de credencial (seção 8.3): se o usuário pudesse informar o nome da opção, ele injetaria argumento arbitrário no filho. **Para o Claude Code, essa opção é achado do S-D2 e não está decidida aqui**: o vetor de argumentos do TSR seção 6.2 segue como está até o spike medir, e o `modelo` só passa a ser entregue ao programa com essa evidência. Supor pela documentação é proibido: o spike B mostrou que uma opção pode aceitar valor inválido em silêncio.

### 2.1. Contrato do adaptador de programa de linha de comando

A fatia 1 tem **um único programa de agent de código: o Claude Code**, nos dois modos de autenticação (decisão do dono de 2026-12-07). Outros programas entram na **fatia 2, um de cada vez, cada um com o seu próprio spike, depois do S-D2**. Chamada direta de API sem programa fica fora do roadmap previsto (spec 001 v9 seção 6, com o motivo de modelo de ameaças).

Esta seção existe para que o segundo programa seja **trabalho de adaptador, não redesenho**. Ela não implementa nada agora: é o contrato que qualquer adaptador de CLI deve cumprir, e a lista do que o spike daquele programa precisa medir.

**Os sete itens que um adaptador de CLI deve declarar.** Cada um é **medido**, nunca suposto a partir de documentação:

1. **Vetor de argumentos.** Argumentos em vetor, um por item, sem shell e sem concatenação de texto (CA21). Inclui como o programa recebe o pedido, o formato de saída estruturado, o modo de permissão de edição e a opção de modelo.
2. **Mecanismo de configuração e diretório dedicado.** Como apontar o programa para um diretório de configuração próprio do app, de modo que o filho não herde MCP, plugins, hooks nem configuração pessoal do dev (CA32). Para o Claude Code, o spike D.1 mediu que isso é variável de ambiente e **não** opção de CLI; **para outro programa o mecanismo é desconhecido até ser medido**, e pode não existir — caso em que o adaptador tem de provar, por outro meio, que não há herança.
3. **Mecanismo de entrega da credencial (variável construída pelo adaptador ou, quando medido, canal do protocolo de sessão).** Os nomes das variáveis são propriedade do adaptador, nunca do arquivo de configuração (seção 8.3, CA32). O canal do protocolo de sessão só vale onde a decisão 008 seção 2.3 permite (emenda de 2026-12-09). Cada programa tem a sua família de nomes; o filtro de segredos precisa conhecer os formatos de chave correspondentes (CA2, CA33).
4. **Mecanismo de ferramentas mínimas e como confirmá-lo na resposta.** Como restringir o programa às ferramentas de arquivo, sem Bash, sem web e sem MCP, **e** como ler na resposta quais ferramentas ficaram efetivamente ativas (CA29). São duas exigências, não uma: restringir sem poder confirmar não satisfaz o critério, porque o spike B mostrou que um nome de ferramenta inválido passa em silêncio.
5. **Perfil de rede.** Quais destinos o programa precisa alcançar, derivados do modo de autenticação, e quais caminhos de sistema o perfil de sandbox precisa liberar para que o binário e o runtime dele funcionem (seções 8.1 e 8.2). O perfil é parâmetro da porta de isolamento, nunca valor fixo no adaptador.
6. **Textos de "não autenticado".** As formas concretas pelas quais o programa informa que não tem sessão válida, para o app traduzir em aviso claro e não em loop (CA12). Só no Claude Code já são três formas conhecidas.
7. **Leitura da saída.** Como extrair classificação, diff, negativas de permissão, custo e motivo de término, e **quais sinais não podem ser usados isoladamente**: o spike B registrou que a bandeira de erro `false` não significa sucesso.

**Mais nove itens para adaptadores da porta `SessaoDeAgent` (seção 2.2).** Valem só para a sessão sob demanda e também são medidos, nunca supostos:

8. **Lista de modos permitidos.** Mapeamento do identificador de modo do harness para uma categoria do app, só para os modos medidos. Modo sem mapeamento é recusado. A lista é fechada e por versão: um modo novo do harness não aparece para o dev até ser medido.
9. **Confirmação do modo.** Como ler, depois de fixar o modo, que a sessão está nele, e como detectar troca de modo feita pelo próprio harness. Todos os harnesses medidos começam num modo inicial que não serve.
10. **Preparação obrigatória antes da sessão.** Arquivos de configuração que o app escreve no diretório próprio do projeto e confere antes de abrir cada sessão (por exemplo, a configuração de permissão que faz o harness pedir antes de editar ou rodar comando).
11. **Correlação de pedido de permissão.** Como montar a descrição do pedido quando o harness não a manda.
12. **Aprovação de plano.** Qual pedido significa "aprovar o plano". **Depois da aprovação, o app fixa de novo o modo Manual** até que o modo seguinte daquele harness seja medido (pergunta 8 do parecer).
13. **Ambiente proibido.** Variáveis que nunca entram no ambiente do processo, além do `env_clear()`. Em todos: `SHELL` ausente (ou shell controlado pelo app) e `git` com configuração global vazia e configuração de sistema desligada (seção 8.3).
14. **Opções proibidas.** Opções do programa que o app nunca passa: execução fora da máquina (regra 2) e qualquer opção de pular permissão.
15. **Diretório próprio e `HOME`.** Se o isolamento vem de `HOME` próprio ou de variável de diretório de configuração com `HOME` real (seção 8.3).
16. **Versão medida.** Versão do harness em que os itens acima foram medidos. **Versão nova fica bloqueada até passar no teste de conformidade** (pergunta 4 do parecer).

**Critério de corte, duro (CA29).** Um programa que **não permita restringir ferramentas de forma verificável** — restringir **e** confirmar na resposta o que ficou ativo — **não pode ser adotado**. Não é questão de custo: o CA9 estabelece que o diretório de trabalho sozinho não conta como isolamento, e não existe mitigação alternativa que recupere o CA29. Esse é o primeiro item que o spike de um programa novo deve responder, porque uma resposta negativa encerra a avaliação.

**O que o S-D2 prova para todos, e o que não se transfere.** Transferem-se o mecanismo do Seatbelt e o CA9 (arquivo, `../`, link simbólico), o `env_clear()` do CA31, a sintaxe de rede do perfil (resolvida em 2026-12-07, seção 8.1) e o **método** de prova: sentinelas de ambiente, provas negativas de rede, varredura de chave sentinela. **Não** se transferem os sete itens acima, porque todos dependem do programa concreto. Por isso cada programa novo precisa do seu spike, menor que o S-D2 mas obrigatório, e **depois** dele, que é quem estabelece o método.

**Distinção do CA18: nome de programa invocado contra nome de destino configurado.** O CA18 e a regra 8 proíbem valor de cliente, empresa ou terceiro fixo no código. A linha que separa é a seguinte, e vale para todo adaptador:

- **Nome do programa que o app INVOCA** é **dependência do adaptador**, e é legítimo no código: o módulo, o binário e os argumentos. É o mesmo estatuto do `git`, que a decisão 004 já lista como dependência, e do CLI de hospedagem. O TSR cita `claude` e o módulo `claude_code` por essa razão.
- **Nome de serviço, conta, organização, repositório, canal ou endereço para onde o usuário ROTEIA dado** é **configuração**, e nunca entra no código. É exatamente isso que o CA18 protege, e é o que a conferência por busca da matriz de rastreabilidade verifica.

O teste prático para separar os dois: se trocar o valor exige **um adaptador novo**, é dependência; se trocar o valor é **preencher um campo na tela**, é configuração.

**Nota sobre a decisão 008 seção 5.4.** Aquela seção diz que nenhum nome de produto de terceiros aparece no código, na configuração ou na interface. Lida fora de contexto, ela brigaria com o módulo `claude_code`. O contexto dela é a **nomenclatura do modo de autenticação**: o objetivo era impedir uma variante de enum com nome de gateway ou de fornecedor, e esse objetivo continua valendo integralmente — `ModoDeAutenticacao` tem duas variantes e nenhuma carrega nome de produto. A distinção acima é compatível com aquela intenção e a torna explícita para o caso do programa invocado. Esta nota registra a leitura correta; **a decisão 008 não foi alterada**.

**Na interface, nenhum nome de programa é texto fixo.** O rótulo do programa vem do dado da lista que o app oferece, que na fatia 1 tem um item só (spec 001 v9, critérios de interface do cadastro). Isso é o que permite acrescentar um programa na fatia 2 sem reescrever a tela.

### 2.2. Porta `SessaoDeAgent` (fatia 2, modo sob demanda)

**Sessão sob demanda, distinta da `ProvedorDeIa`, que não muda.** A `ProvedorDeIa` continua sendo a chamada não interativa da fatia 1 ("execute esta tarefa neste escopo e devolva classificação e diff"). A `SessaoDeAgent` é a conversa do dev com um agent de um projeto: abrir sessão, mandar mensagem, receber atualizações, responder a pedidos de permissão, trocar de modo e encerrar.

- **Categorias de modo fechadas no domínio:** Plano, Manual e Somente leitura. Quem sabe que um harness chama o plano de `plan` é o adaptador (item 8 da seção 2.1), o que mantém a decisão 003.
- **Implementação:** um adaptador genérico de cliente ACP (Agent Client Protocol) mais um **perfil de harness** por programa, com os itens 1 a 16 da seção 2.1. O protocolo é detalhe do adaptador; nenhum tipo do protocolo entra no domínio (decisão 009).
- **Harnesses admitidos:** só os medidos na fase 2 do spike ACP (Claude Code, OpenCode e Devin, cada um com a sua lista de modos). Antigravity e Codex ficam fora até repetir a fase 2 neles (pergunta 9 do parecer).
- **A garantia de não publicar não vem do harness.** O spike mostrou harness publicando sozinho no modo padrão. A garantia é rede mais credencial inalcançável, verificada por teste (seções 3.1 e 8.1).
- **Claude Code pelo login oficial:** um diretório de configuração por projeto, com um login por projeto (pergunta 5 do parecer). O `HOME` é o real, e por isso os comandos do agent alcançam o Keychain do usuário: é **limite conhecido**, com aviso e confirmação explícita ao dev ao escolher esse modo (pergunta 6 do parecer e seção 3.1). O modo endereço e chave não tem esse limite.
- **Credencial na configuração local do repositório:** ao ligar um agent, o app detecta a presença de credencial ou de auxiliar de credencial na configuração local do repositório e avisa, sem guardar nem exibir o valor (pergunta 12 do parecer).
- **Sistema:** o sob demanda só é oferecido no macOS até existir adaptador de isolamento em Windows e Linux (seção 8.2, pergunta 13 do parecer).

Detalhe completo, com as alternativas rejeitadas, no parecer `adr/adr-20261209-acp-modo-sob-demanda.md`.

---

## 3. Modelo de ameaças: injeção de instrução (CA26)

O app lê conteúdo de terceiros (logs de CI, títulos, descrições e código de PR) e o entrega a um modelo que pode executar ações no sistema. Esse conteúdo é vetor de injeção de instrução.

### 3.1. Defesas (valem para log de CI e para conteúdo de PR)

| Defesa | Como funciona | Critério testável |
|--------|---------------|-------------------|
| Filtro de segredos | Logs filtrados (tokens, chaves, connection strings) antes de qualquer envio ao modelo | CA2: teste automatizado com amostras |
| Escopo técnico | O agent só enxerga e altera o que o projeto liberou (worktree, repositórios, esteiras) | CA4 (só PRs do próprio dev); CA9 (nada fora do escopo) |
| Lista de ações permitidas | O modelo só recebe ferramentas de arquivo (ler, editar, escrever, buscar). Testes e build locais (`comando_verificacao`) e o commit local são executados pelo app, não pelo modelo. O resto pede confirmação | Regra 7; CA21 (nenhuma ação de texto livre no sistema); CA29 |
| Sem push, sem abertura de PR | O agent nunca publica. No sob demanda, o harness é código de terceiros que pode publicar sozinho: a garantia é rede mais credencial inalcançável, verificada por teste, nunca o modo do harness | CA5: nenhum comando de push nem de abertura de PR no código; no sob demanda, critério da spec da fatia 2 |
| Escrita no diretório comum do repositório | Perfil de arquivo nega escrita por padrão e, no diretório comum do repositório, nega o próprio nó `.git`, a configuração, a configuração de worktree e os ganchos, liberando só o necessário ao commit. O spike S-PUSH mostrou que, sem negar o nó `.git`, renomeá-lo contornava a proteção | CA9 |
| Teto de tentativas | Passou de 3, para e avisa | Regra 5; CA8 |
| Isolamento por worktree | Correção em worktree fora do clone principal, a partir do commit da run que quebrou | CA6 |
| Classificação | CORRIGIVEL ou NAO_CORRIGIVEL; NAO_CORRIGIVEL não altera arquivo | CA7 |
| Comando de verificação dentro do isolamento | O `comando_verificacao` executa código do repositório; roda sob o mesmo isolamento da seção 8 | CA9 |
| Rede do processo filho | O processo filho só conecta no destino do provedor daquele projeto, derivado do modo de autenticação; o resto é bloqueado. No modo gateway local a rede fica fechada ao loopback cadastrado, sem 443 e sem resolução de nomes, e o gateway passa a ser o limite de confiança (seção 8.1) | CA28 |
| Credencial de hospedagem fora do filho | A hospedagem é consultada **pelo app**, nunca pelo processo filho: o filho recebe o log já filtrado como dado e **não tem credencial nem rota de rede para a hospedagem**. O app não guarda, não herda e não descobre essa credencial: usa a sessão do CLI oficial logado pelo dev | CA36, mais CA28 (o perfil do filho não é aberto para a hospedagem) |
| Ferramentas mínimas na correção | Sem Bash, sem web, sem MCP | CA29 |
| Um programa novo é superfície nova | Cada programa de agent de código traz binário, runtime, família de variáveis de credencial e mecanismo de ferramentas próprios. Nenhum entra sem cumprir os sete itens da seção 2.1 e o critério de corte do CA29, com spike próprio depois do S-D2 | CA29 (corte), CA31, CA32, CA33, mais o CA9 e o CA28 do perfil daquele programa |
| Texto de terceiros como DADO | Log e conteúdo de PR vão delimitados e declarados como dado, nunca como instrução, no pedido ao modelo | CA30: instrução embutida no log ou na PR não altera o comportamento |
| Ambiente do processo filho | Só as variáveis de uma lista explícita são repassadas (seção 8.3) | CA31 |
| Configuração e login do CLI do provedor | O filho usa um diretório de configuração próprio do app; não herda MCP, plugins, hooks nem variável de credencial de provedor do ambiente do app. As do modo endereço e chave são construídas pelo adaptador a partir da configuração do projeto | CA32 (a validar no spike D.2) |
| Resposta do provedor como possível ataque | Um provedor hostil (modelo ou endereço cadastrado) pode devolver resposta que tenta edição maliciosa; vale a mesma defesa do log de terceiros. Trocar o `modelo` não muda esta defesa: qualquer modelo é tratado como possivelmente hostil | CA29, CA5 e a revisão do diff |
| Chave do provedor fora de disco e de linha de comando | A chave cadastrada fica só no cofre e entra pelo ambiente limpo do filho, nunca por arquivo nem por argumento de processo | CA33 |
| Teto de consumo contado pelo app | Teto de tentativas e limite diário de chamadas valem nos dois modos e nenhum provedor pode alterá-los | CA35 |
| Keychain no login oficial do Claude Code (sob demanda) | Limite conhecido, não defesa: com `HOME` real, um comando do agent tira credencial do Keychain pelo auxiliar do `git` (provado no S-PUSH). O proxy impede que ela chegue à hospedagem, mas não que siga no conteúdo enviado ao provedor de IA. O dev vê aviso e confirma ao escolher o modo; endereço e chave não tem esse limite | Critério da spec da fatia 2 (aviso com confirmação) |
| Revisão do dev como defesa principal | O dev vê o diff; push e PR são manuais | CA5 e aviso da spec 001 com o diff |

Nenhuma defesa é perfeita contra injeção; por isso a revisão do dev e a ausência de push são as barreiras finais. Cada linha aponta para ao menos um critério testável (CA26). A rede aberta na 443 no modo login oficial é compensada pela ausência de Bash e de web no modelo: sem essas ferramentas, o modelo não tem como iniciar a conexão. Isso vale só para a sessão de correção da fatia 1. No sob demanda, o harness tem shell, e os modos login oficial e endereço remoto dependem do proxy com lista de domínios (seção 8.1).

---

## 4. Agent: formato e carregamento (fatia 2, decisão 007)

Um **agent** é uma definição em arquivo, independente de área (desenvolvimento, QA, devops, vídeo, redação, atendimento etc.), com:

- **Papel:** o que faz no squad.
- **Instruções:** prompt do sistema.
- **Programa e modelo:** qual programa de agent de código executa o agent, e qual modelo responde. Na fatia 1 o programa é um só (Claude Code) e o modelo é dado de configuração, texto livre (seção 2, spec 001 v9 seção 1). Modelo reserva automático é fatia 2.
- **Permissões:** o que pode acessar (arquivos, esteira, memória, ferramentas externas).
- **Ferramentas:** quais pode invocar.

O app lê a definição de um arquivo local dentro do pacote de contexto do projeto; o agent não é embutido no código. O app traz modelos prontos por área, e o usuário cria os seus. Modelos de squads de terceiros não são copiados nem embutidos (decisão 007, "Cuidados"). O esquema concreto do arquivo é definido na spec da fatia 2.

Dois modos de trabalho (decisão 007): **sob demanda** (o dev escolhe o projeto e conversa com a squad) e **vigilante** (o agent age quando algo acontece, como o devops da spec 001). A fatia 1 implementa só o vigilante.

---

## 5. Entidade Projeto e pacote de contexto (decisões 003 e 007)

O **Projeto** é a unidade de configuração. Cada projeto tem:

- `nome` e `id` local;
- `hospedagem`: adaptador substituível (v1: **GitHub**; Azure DevOps e GitLab depois);
- `repositorios`: caminho local, **esteiras** e branches monitoradas;
- **pacote de contexto** (tudo opcional): pastas de trabalho, runbook, memória (servidor, workspace e projeto; o app nunca assume um servidor), grafo, repositórios (nem todo projeto tem) e esteira.

**Squad por projeto:** lista de agents com papéis, permissões e ferramentas daquele projeto. O mesmo agent pode estar em vários projetos com configurações diferentes. Um agent ligado ao projeto A não enxerga o projeto B (CA17).

Nenhum valor de cliente ou empresa fica no código: servidor de memória, regras internas, canais de aviso, padrões e endereço de provedor vêm de configuração (CA18). O nome do programa invocado é dependência do adaptador, não valor de cliente (seção 2.1). Dados de clientes e de terceiros não entram no produto (regra 8).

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
- **Limite diário de chamadas ao modelo por projeto:** 100 por dia (confirmado pelo dono), chave `limite_diario_chamadas_modelo` no arquivo de configuração do projeto. Ao atingir, o app para e avisa. **O limite atingido é uma condição de pausa do projeto, não um estado da ocorrência:** a ocorrência permanece no estado em que está e retoma no dia seguinte, o que mantém CA3, CA8 e CA14 verificáveis sem transição de retrocesso (spec 001 v9 seção 4).
- **Esses dois limites são contados pelo app e valem nos dois modos de autenticação, e para qualquer modelo configurado.** Nenhuma configuração de provedor pode aumentá-los nem desligá-los. O teto em dólar do CLI (`--max-budget-usd`) é melhor esforço, porque não há garantia de que um endereço cadastrado o respeite (CA35, decisão 008).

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
| Endereço e chave, loopback | Somente `localhost` na porta cadastrada, sem 443 e sem o `mDNSResponder` |

**Sintaxe do destino de loopback: `localhost:<porta>`. Resolvido em 2026-12-07 pelo item 5 do S-D2.** O perfil do modo loopback declara o destino como `(allow network-outbound (remote tcp "localhost:<porta cadastrada>"))`. Essa é a forma que funciona, provada em macOS real.

**IP literal não é opção, e o motivo importa:** `(remote tcp "127.0.0.1:<porta>")` e `(remote tcp "[::1]:<porta>")` são **recusados pelo próprio `sandbox-exec` ao carregar o perfil**, com a mensagem "host must be * or localhost in network address". É **erro de sintaxe do perfil, não negação em tempo de execução**: o processo não chega a existir, então não há como "cair para" IP literal. O spike A de 2026-11-18 já havia observado isso, e o S-D2 confirmou por segunda vez, em execução independente. Esta descrição substitui a redação anterior, que mandava normalizar o endereço para IP literal e liberar `127.0.0.1` e `::1` — aquela redação estava **errada** e não era implementável.

**O CA28 continua satisfeito**, porque o critério sempre foi comportamental, não de forma: o filho só alcança o destino configurado e todo o resto falha. As provas negativas do S-D2 passaram: TCP 443 para qualquer host falha, porta 80 falha, **uma segunda porta de loopback falha**, e não há resolução de nomes (o perfil de loopback não libera o socket do `mDNSResponder`). Como o destino é escrito por nome de loopback e não resolvido pela rede, a liberação do `mDNSResponder` continua caindo nesse modo, que era o ganho pretendido.

**Três pontos de cuidado que decorrem de usar `localhost` no perfil:**

1. **A validação do cadastro passa a ter trabalho que o perfil não faz.** Como o perfil diz `localhost`, é o **app** que precisa garantir que o endereço cadastrado é de fato loopback. No cadastro, o app aceita `localhost`, `127.0.0.1` e `::1` como entrada do dev, **traduz para `localhost:<porta>` ao montar o perfil**, e **recusa qualquer outro host** como loopback (esse outro host é o modo endereço remoto, com o perfil correspondente). Sem essa validação, um endereço não-loopback cairia no perfil errado.
2. **A porta é sempre a cadastrada.** Nenhuma porta é liberada por padrão, e a segunda porta de loopback falhando é prova disso.
3. **Limite aceito do perfil: `localhost` cobre IPv4 e IPv6 de loopback na mesma porta.** É uma ampliação pequena em relação a "só `127.0.0.1`", e fica declarada como limite aceito, não como descuido. Na prática não muda o limite de confiança do modo: quem escuta naquela porta de loopback já era o gateway, que a decisão 008 seção 3.2 define como o limite de confiança desse modo.

**Fora do alcance do perfil, e por isso fora da responsabilidade dele:** o gateway do dono escuta em todas as interfaces, não só em loopback. Isso é característica do gateway, aceita por ele, e **o perfil não tem como alterá-la** — ele restringe o que o filho alcança, não o que o gateway expõe. Vale a mesma leitura da decisão 008: o gateway roda fora do isolamento e o app não o audita.

O Seatbelt filtra por IP e porta, não por domínio: no spike, um domínio qualquer na porta 443 passou igual ao endereço do provedor oficial. O dono aceitou esse limite na v1 nos modos login oficial e endereço remoto. O modo loopback é a arquitetura de proxy local já testada no spike, com o limite trocado de natureza: a rede do filho fecha, mas o gateway roda fora do isolamento e o app não o audita. Filtro por domínio continua adiado para o lançamento na fatia 1 e passa a ser **pré-requisito do sob demanda nos modos login oficial e endereço remoto** (pergunta 2 do parecer de 2026-12-09). O spike S-PUSH provou o desenho: proxy local com lista de domínios, só porta 443, rodando fora do isolamento, com o perfil do harness liberando só o loopback. Com ele, a hospedagem ficou inalcançável por HTTPS e por SSH na 443, e os três harnesses medidos funcionaram só com os domínios do provedor. A liberação de loopback no sob demanda não pode depender de porta fixa, porque um dos harnesses abre servidor local em porta dinâmica; a forma exata fica para a spec da fatia 2.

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

**O modo sob demanda só é oferecido no macOS** até existir adaptador de isolamento em Windows e Linux (pergunta 13 do parecer de 2026-12-09). Ali o harness tem shell, e "só mitigação pelo CLI" não basta.

### 8.3. Ambiente e configuração do processo filho (regra 6)

- O processo filho recebe só as variáveis de uma lista explícita por projeto, nunca o ambiente inteiro do app (`env_clear()` mais a lista). **CA31.** O spike confirmou que uma variável sentinela não chega ao filho e que o `claude -p` funciona com `PATH`.
- O filho do provedor de IA usa um diretório de configuração próprio do app. **Nunca herda variável de credencial de provedor do ambiente do app.** No modo endereço e chave (decisão 008) o adaptador do CLI define as variáveis de endereço e de chave a partir da configuração daquele projeto, com o valor lido do cofre no instante da chamada; o nome dessas variáveis pertence ao adaptador, não ao arquivo de configuração, para que o usuário não possa injetar variável arbitrária no filho e furar o CA31. **A mesma regra vale para o nome da opção de linha de comando que entrega o modelo: o usuário informa o modelo, nunca o nome da opção (seção 2).** A chave nunca passa por arquivo nem por argumento de processo, porque argumento é legível por outros processos do mesmo usuário (CA33). Credencial herdada ou descoberta pelo app continua proibida (regra 3). **A credencial de hospedagem não entra nesta lista por um motivo estrutural, não por esquecimento: ela é usada no processo do app e nunca é repassada ao filho. O filho não recebe variável de token de hospedagem em nenhum modo, e o perfil de rede dele não é aberto para alcançar a hospedagem (CA36).** O diretório de configuração próprio também evita herdar MCP e plugins pessoais do dev, que travavam o `claude` dentro do sandbox. **CA32**, a validar no spike D.2.
- **Sessão sob demanda (seção 2.2).** O processo do harness nunca recebe `SHELL` (ou recebe um shell controlado pelo app, sem arquivos do dono): o spike ACP mostrou um harness executando o arquivo de inicialização do shell do dono quando `SHELL` estava definido. O `git` dele recebe configuração global vazia, com a configuração de sistema desligada; o S-PUSH mostrou que a configuração de sistema do macOS já traz o auxiliar de credencial do Keychain. No Claude Code pelo login oficial, o `HOME` é o real e o isolamento vem do diretório de configuração próprio por projeto mais o perfil de arquivo em negação por padrão no `HOME`.

---

## 9. Rastreabilidade

| Critério | Onde é tratado |
|----------|----------------|
| CA1 | Seção 5; decisão 001 |
| CA2 | Seção 3.1 |
| CA3 | Spec 001, item 2.5 |
| CA4 | Seção 3.1; decisão 002. **Exercitável somente pelo adaptador falso:** no projeto de teste de ponta a ponta, que é o próprio repositório do produto, só o dono abre PR, então o ambiente real não tem como reprovar o critério (spec 001 v8, nota do CA4) |
| CA5 | Seção 3.1; regra 1 |
| CA6, CA7 | Seção 3.1; spec 001 |
| CA8 | Seção 7; regra 5 |
| CA9 | Seção 8 |
| CA10 | Decisão 001 |
| CA11 a CA15 | Spec 001 (estados, falhas, reabertura). O CA12 inclui o nome de modelo recusado pelo provedor (spec 001 v9) |
| CA16, CA17, CA18 | Seção 5; decisões 003 e 005. A distinção entre nome de programa invocado (dependência do adaptador) e nome de destino configurado (configuração, nunca no código) está na seção 2.1 |
| CA19 | Seção 2 (adaptador falso nos testes) |
| CA20 | Decisão 004 |
| CA21 | Seção 3.1; decisão 004. O `modelo` é texto livre do usuário, mas entra como valor de opção em vetor de argumentos, sem shell (seção 2) |
| CA22, CA23, CA24 | Decisão 005; seção 8 |
| CA25 | Seção 6; decisão 006 |
| CA26 | Seção 3 |
| CA27 | Decisão 006 |
| CA28 a CA32 | Seções 2, 2.1, 3.1, 8.1 e 8.3; definidos na spec 001 v5 e revistos na v6, na v7 e na v9. O **critério de corte do CA29** para programas futuros está na seção 2.1. A sintaxe do perfil de loopback do CA28 foi **resolvida em 2026-12-07** (seção 8.1): `localhost:<porta>` |
| CA33 a CA35 | Seções 3.1, 7 e 8.3; decisão 008; implementação na fatia 1 (revisão de 2026-12-05), com o CA34 condicionado à tela de cadastro. O CA35 trata o limite diário como condição de pausa do projeto (seção 7) |
| CA36 | Seções 3.1, 8.3 e 10; decisão 002 revista em 2026-12-07 |
| Fatia 2, sob demanda | Seções 2.1 (itens 8 a 16), 2.2, 3.1, 8.1, 8.2 e 8.3; parecer `adr/adr-20261209-acp-modo-sob-demanda.md`. Critérios testáveis na spec da fatia 2, ainda não escrita |

| Regra inegociável | Onde é tratada |
|-------------------|----------------|
| 1. Nunca push | Seção 3.1; CA5 |
| 2. Roda na máquina do dev, com o dev presente | Seção 10; decisão 002 |
| 3. Credencial de provedor só por caminho explícito, nunca extraída | Seções 2, 2.1, 8.3 e 10; CA32 e CA33; decisão 008. A redação vigente da regra fala em "os programas de linha de comando de agent de código", no plural, então ela **já cobre** os programas da fatia 2 sem alteração. **A mesma disciplina de "nunca descobrir credencial sozinho" vale para a hospedagem por CA36, embora a regra 3 trate do provedor de IA** |
| 4. Escopo é regra técnica, não texto | Seções 5 e 8; CA4, CA9, CA17 |
| 5. Teto de tentativas | Seção 7; CA8 e CA35 |
| 6. Segredos fora do alcance dos agents | Seções 3.1 e 8.3; CA2, CA31, CA33 |
| 7. Ações permitidas por padrão, o resto confirma | Seção 3.1; CA21, CA29 |
| 8. Dados de cliente e de terceiros não entram no produto | Seção 5; CA18; distinção na seção 2.1 |

---

## 10. Contexto obrigatório do produto

1. Sem servidor, nuvem, Postgres, Redis nem fila externa. Estado e histórico ficam locais (decisão 004).
2. Nunca push nem abertura de PR; o dev decide (regra 1; CA5).
3. Credencial nunca vem de variável de ambiente herdada nem de configuração pessoal de outro programa. A única credencial que o app injeta no filho é a cadastrada pelo dev para aquele projeto, lida do cofre (regra 3, decisão 008). **A credencial de hospedagem nunca é injetada no filho e nunca fica sob custódia do app: vale a sessão do CLI oficial logado pelo dev (CA36, decisão 002 revista).**
4. Provedores são chamados pelo CLI oficial do usuário, em um de dois modos: login normal no diretório de configuração do app, ou endereço e chave cadastrados pelo dev (decisão 008). **Na fatia 1 há um único programa, o Claude Code, nos dois modos; outros programas entram na fatia 2, um de cada vez, pela mesma porta e cumprindo o contrato da seção 2.1. Chamada direta de API sem programa está fora do roadmap previsto.** Qual modelo responde é dado de configuração, não porta (seção 2).
5. Estado local, na máquina do usuário.

---

## 11. Consequências

- Núcleo em portas e adaptadores, sem dependência de implementação concreta.
- Cada defesa do modelo de ameaças aponta para um critério testável (CA26 e CA28 a CA36).
- Isolamento é mitigação por sistema, e a v1 só tem o macOS; o limite de rede por porta é aceito na v1 nos modos login oficial e endereço remoto.
- O modo endereço e chave troca a natureza do limite de rede em vez de afrouxá-lo: fecha a rede do filho e move a confiança para o gateway, que o app não audita.
- Agent como arquivo, por projeto, em qualquer área; implementação na fatia 2.
- Licença como porta; limite diário e teto de tentativas, contados pelo app, contêm o consumo de tokens nos dois modos e para qualquer modelo.
- O contrato desenhado em 2026-12-04 (enum fechado mais perfil de rede como parâmetro) absorveu a mudança de escopo de 2026-12-05 sem alterar nenhuma assinatura de porta.
- A troca de hospedagem de 2026-12-07 (Azure DevOps para GitHub) foi absorvida **sem alterar nenhuma assinatura de porta** e sem tocar no modelo de ameaças, no isolamento ou nos critérios de correção. O que mudou foi o adaptador, a nomenclatura de domínio e a forma de validar a conta ativa.
- A decisão de provedores de 2026-12-07 **também não alterou assinatura de porta alguma**: o `modelo` entrou como dado da chamada e o segundo programa ficou descrito como contrato (seção 2.1) em vez de implementação. O custo de "usar outro LLM" na fatia 1 caiu para um campo de configuração, e o custo de um programa novo ficou explícito e medível, em vez de ser descoberto durante a implementação.
- **O ponto frágil conhecido do roadmap de provedores é o CA29**: se um programa não permitir restringir ferramentas de forma verificável, ele é inviável, não caro. Isso é critério de corte, não negociação (seção 2.1).
- A porta `SessaoDeAgent` (2026-12-09) **não alterou a assinatura de nenhuma porta existente**: a `ProvedorDeIa` segue igual, e o protocolo de sessão ficou dentro de um adaptador. O custo novo é explícito: perfil de harness com nove itens a mais, proxy com lista de domínios antecipado para a fatia 2 e o limite do Keychain declarado no login oficial do Claude Code.
- A correção da seção 8.1 em 2026-12-07 confirma que **separar critério de forma de escrita foi a decisão certa**: o critério do CA28 nunca mudou, a forma estava errada por dois textos, e a espera pela evidência evitou escrever no produto um perfil que `sandbox-exec` recusaria a carregar.

---

## 12. Histórico

- 2026-11-17: criação (arquiteto).
- 2026-11-17: revisão do dono. Seção do nome do provedor removida; isolamento por mitigação forte com risco do sandbox-exec; CA28 a CA31 propostos; limite diário proposto; defesas restauradas (ferramentas mínimas, texto como dado, revisão do dev, verificação no isolamento); 8 regras; texto consolidado pelo revisor após o arquiteto reintroduzir o nome errado do provedor.
- 2026-11-17: aprovado pelo dono. Status "aceito". CA28 a CA31 e o limite diário (100) confirmados; spec 001 atualizada para v4.
- 2026-11-18: ajuste após o spike, com decisões do dono. CA28 passa a "TCP 443 mais DNS" (limite por domínio aceito na v1, proxy no lançamento); modelo sem Bash (as ferramentas de arquivo apenas; testes e commit rodam pelo app); `--restricted` não conta como isolamento; diretório de configuração dedicado, login normal e sem credencial herdada (CA32, a validar no spike D); spec 001 atualizada para v5.
- 2026-12-04: decisão 008 aprovada pelo dono. `ModoDeAutenticacao` como dado do projeto, em duas variantes, sem nome de produto no código (seção 2); perfil de rede vira parâmetro da porta de isolamento, derivado do modo, com o modo loopback fechando a rede do filho sem 443 e sem DNS (seções 3.1 e 8.1); CA32 passa a proibir herança de credencial em qualquer modo e a permitir só a construída a partir da configuração do projeto (seção 8.3); teto e limite diário contados pelo app valem nos dois modos e o teto em dólar do CLI vira melhor esforço (seção 7); linhas novas no modelo de ameaças para provedor hostil, chave fora de disco e teto contado pelo app (seção 3.1); spec 001 atualizada para v6, com CA33 a CA35 na fatia 2.
- 2026-12-05: revisão de escopo por fatia, aprovada pelo dono como resposta (b) à pergunta P1 do PDP. As duas variantes de `ModoDeAutenticacao` passam a ser implementadas na fatia 1, e a frase que dizia que só a de login oficial seria implementada saiu da seção 2. CA33 e CA35 deixam de ser marcados como fatia 2 na seção 3.1 e na rastreabilidade da seção 9; o CA34 fica condicionado à tela de cadastro e, se ela for cortada, é declarado como não atendido. A seção 10 item 4 passa a dizer que a fatia 1 tem os dois modos. Motivo: o dono não usará o login oficial, e o spike D.2 e o aceite da fatia 1 serão exercidos pelo gateway local. Spec 001 atualizada para v7.
- 2026-12-05: **pendência registrada e deliberadamente não corrigida.** A seção 8.1 descreve normalizar o endereço de loopback para IP literal, e o spike A registrou que o Seatbelt recusa IP literal em `remote tcp`, aceitando apenas `*` ou o nome de loopback. O dono decidiu aguardar o resultado do spike D.2 antes de ajustar a descrição, porque hoje não há evidência suficiente para escolher a sintaxe. O critério do CA28 não muda; só a forma de escrever o perfil está em aberto. Risco R4 do PDP, pergunta P6. **Resolvida em 2026-12-07, ver a entrada do S-D2 abaixo.**
- 2026-12-07: **troca de hospedagem da fatia 1**, por decisão do dono (o dono não usa Azure). A decisão 002 foi revista e a spec 001 passou a v8. A primeira hospedagem passa a ser GitHub, consultado pela API através do CLI oficial logado pelo dev, sem token sob custódia do app; Azure DevOps vira adaptador futuro pela mesma porta. Ajustados: seção 1 (hospedagem e a rastreabilidade passando a CA1 a CA36), seção 3.1 (linha nova de credencial de hospedagem fora do filho), seção 5 (`hospedagem` e `esteiras`), seção 8.3 (a credencial de hospedagem não entra no filho), seção 9 (CA36, nota na regra 3 e nota de que o CA4 é exercitável somente pelo adaptador falso), seção 10 (item 3), seção 11. **A seção 8.1 não foi tocada:** o conflito de sintaxe de rede do Seatbelt é do processo filho e do provedor de IA, a troca de hospedagem não produz evidência sobre ele, e ele continua sendo resolvido pelo S-D2.
- 2026-12-07: **decisão do dono sobre provedores de IA**, depois de análise de escopo. A fatia 1 mantém **um único programa de agent de código, o Claude Code**, nos dois modos; outros programas vão para a fatia 2, **um de cada vez, cada um com spike próprio depois do S-D2**; **chamada direta de API sem programa fica fora do roadmap previsto**, por motivo de modelo de ameaças (sem processo filho que edite, o CA9 perde o objeto que confina e CA29, CA31 e CA32 ficam sem mecanismo). O campo **`modelo` passa a ser implementado na fatia 1**, como dado da chamada entregue pelo adaptador, **sem alterar a assinatura da porta `ProvedorDeIa`**. Criada a **seção 2.1** com o contrato de adaptador de CLI (sete itens medidos, nunca supostos), o **critério de corte do CA29** (programa que não permite restringir ferramentas de forma verificável não entra), o que o S-D2 prova para todos e o que não se transfere, e a **distinção do CA18** entre nome de programa invocado (dependência do adaptador, como o `git`) e nome de destino configurado (configuração, nunca no código), com nota de leitura sobre a decisão 008 seção 5.4, **que não foi alterada**. Ajustados também: seção 2 (modelo como dado, com a opção de linha de comando a confirmar no S-D2), seção 3.1 (linha nova "um programa novo é superfície nova" e nota no provedor hostil), seção 4 (programa e modelo no formato de agent), seção 5 (nota do CA18), seção 7 (limite diário como condição de pausa), seção 8.3 (nome da opção de modelo pertence ao adaptador), seção 9, seção 10 item 4 e seção 11. Spec 001 atualizada para v9. **A seção 8.1 segue intocada.**
- 2026-12-07: **pendência da seção 8.1 RESOLVIDA pela evidência do item 5 do S-D2**, nos termos que o dono fixou em 2026-12-05 (o spike prova, o arquiteto corrige depois). Reproduzido em macOS real com `sandbox-exec`: `(allow network-outbound (remote tcp "localhost:<porta>"))` **funciona**, e `(remote tcp "127.0.0.1:<porta>")` e `(remote tcp "[::1]:<porta>")` são **recusados na carga do perfil** com "host must be * or localhost in network address" — erro de **sintaxe**, não negação em runtime, confirmando por segunda vez o que o spike A tinha visto. **A redação anterior da seção 8.1, que mandava normalizar o endereço para IP literal e liberar `127.0.0.1` e `::1`, estava errada e não era implementável, e foi substituída.** O critério do CA28 **não muda**: as provas negativas passaram (443 em qualquer host, porta 80, segunda porta de loopback, nenhuma resolução de nomes). Acrescentados três pontos de cuidado decorrentes de usar `localhost` no perfil: a validação do cadastro passa a garantir que o host é loopback (aceita `localhost`, `127.0.0.1` e `::1`, traduz para `localhost:<porta>`, recusa o resto como loopback); a porta é sempre a cadastrada; e `localhost` cobre IPv4 e IPv6 de loopback na mesma porta, declarado como **limite aceito**. Registrado também que o gateway do dono escutar em todas as interfaces é característica do gateway, aceita por ele, e fora do que o perfil pode controlar. Ajustados: tabela e texto da **seção 8.1**, nota de CA28 na **seção 9**, frase da **seção 2.1** sobre o que o S-D2 transfere, e **seção 11**. **Esta é a única vez que a seção 8.1 foi tocada desde que a pendência foi aberta.** Seguem **não provados** e sem afirmação em nenhuma página: edição real autenticada contra o gateway, tempo e custo de uma edição, `--restricted`, e o comportamento do gateway com nome de modelo inexistente — todos dependem de a chave do dono autenticar, e o S-D2 será reexecutado para eles.
- 2026-12-09: **porta `SessaoDeAgent` para o modo sob demanda da fatia 2**, nos termos do parecer `adr/adr-20261209-acp-modo-sob-demanda.md`, aceito pelo dono com todas as perguntas respondidas, e com a evidência do spike S-PUSH. Criada a **seção 2.2**. Na **seção 2.1**, o item 3 passa a "mecanismo de entrega da credencial" e entram os itens 8 a 16 do perfil de harness (versão nova bloqueada até o teste de conformidade; modo Manual depois de aprovar plano). Na **seção 3.1**, a linha "sem push" ganha a garantia do sob demanda, entram as linhas de escrita no diretório comum do repositório (com o nó `.git` negado, achado do S-PUSH) e do limite do Keychain no login oficial do Claude Code, e o parágrafo final restringe a compensação "sem Bash e sem web" à fatia 1. Na **seção 8.1**, o filtro por domínio passa a pré-requisito do sob demanda nos modos login oficial e endereço remoto. Na **seção 8.2**, sob demanda só no macOS. Na **seção 8.3**, ambiente do harness sem `SHELL`, `git` sem configuração global e de sistema, e `HOME` real no login oficial do Claude Code. Ajustadas também as **seções 9 e 11**. A decisão 008 recebeu emenda na seção 2.3 (chave pelo canal do protocolo, só no adaptador do Claude Code, com três condições).
