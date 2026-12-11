# Especificação 002: modo sob demanda, primeiro pedaço usável (fatia 2)

Status: **v1.2 em 2026-12-09** (v1.2 acrescenta um motivo de encerramento); **v1.1, aceito pelo dono em 2026-12-09**, com as 16 perguntas da seção 14 respondidas conforme a recomendação e o limite diário inicial de 100 turnos por projeto (pergunta 1). Autor: PO (agent), a pedido do orquestrador. Esta spec é o contrato para quem codifica e para quem revisa: quem revisa confere cada critério de aceite.

Leia antes: `_rules/regras-inegociaveis.md`, `concepts/visao-do-produto.md`, as decisões 003, 005, 007, 008 (com a emenda de 2026-12-09 na seção 2.3) e 009, o parecer `adr/adr-20261209-acp-modo-sob-demanda.md` (fonte principal, aceito em 2026-12-09 com as 13 perguntas respondidas), o ADR `adr/adr-20261117-adr-portas-adaptadores.md` (seções 2.1, 2.2, 3.1, 8.1, 8.2 e 8.3), a spec 001 v9.2 e, no repositório, `docs/spikes/20261208-acp/spike-20261208-acp.md` e `docs/spikes/20261209-push/spike-20261209-push.md`.

Relacionados: `specs/001-fatia-devops-esteira.md`, `adr/adr-20261209-acp-modo-sob-demanda.md`, `adr/adr-20261117-adr-portas-adaptadores.md`, `decisions/008-gateways-e-provedores-compativeis.md`, `decisions/009-orca-como-referencia-e-acp-para-sob-demanda.md`, `spikes/spike-20261208-acp.md`.

---

## Objetivo

O dev cadastra um projeto com um nome e uma pasta de trabalho, escolhe qual harness atende aquele projeto e como ele se autentica, e conversa com o harness numa janela do app: manda mensagem, acompanha as respostas e o que o harness está fazendo, responde aos pedidos de permissão, aprova ou recusa planos, troca de modo entre os que aquele harness permite e encerra a sessão. Tudo roda na máquina do dev, com o dev presente, dentro do isolamento do projeto e sem nenhum caminho de rede até a hospedagem de código.

É o pedaço que começa a substituir "abrir cada ferramenta separadamente" (decisão 007). Ele não traz ainda o pacote de contexto completo (runbook, memória por projeto) nem várias sessões ao mesmo tempo: isso está na seção 10.

**A garantia de não publicar não vem do harness.** O spike ACP mostrou dois harnesses publicando sozinhos em algum modo. Nesta fatia a garantia é **rede mais credencial inalcançável, verificada por teste** (ADR seção 3.1). O modo do harness e o pedido de permissão são rede de proteção, nunca barreira.

---

## 1. Projeto no modo sob demanda

O Projeto continua sendo a mesma entidade da spec 001 (decisão 003). Nesta fatia ele ganha o que a sessão precisa, e os campos da fatia 1 (hospedagem, repositórios, esteiras, agents vigilantes) passam a ser **opcionais** para um projeto que só usa o sob demanda, como a decisão 007 já prevê ("o app não assume que todo projeto tem repositório e esteira").

**Campos do cadastro, e por que cada um é necessário:**

| Campo | Obrigatório | Por que é estritamente necessário |
|---|---|---|
| `nome` | sim | Identifica o projeto na lista e na janela da sessão |
| `pasta_de_trabalho` | sim, **exatamente uma** nesta fatia | É o escopo técnico do harness (regra 4): o perfil de arquivo libera só ela |
| `harness` | sim | Escolhido de uma lista que o app oferece (seção 2); cada valor corresponde a um perfil de harness que existe no produto |
| `modo_de_autenticacao` | sim | Login oficial ou endereço e chave (decisão 008), só entre os medidos para aquele harness |
| `endereco` e referência da chave no cofre | só no modo endereço e chave | Caminho (b) da regra 3. A chave fica no cofre; o arquivo guarda só a referência (decisão 008, seção 2.3) |
| `limite_diario` | depende da pergunta 1 | Controle de consumo contado pelo app (CA35, CA64) |
| Confirmação do aviso do Keychain | só no Claude Code pelo login oficial | Pergunta 6 do parecer (CA41) |
| Confirmação do aviso do CA34 | só no modo endereço e chave | CA34, uma vez por provedor cadastrado |

**O que não é campo, e por quê:**
- **Diretório de configuração do harness:** criado pelo app, na pasta de dados do app, um por projeto (CA40). O dev nunca informa caminho de configuração.
- **Lista de domínios do proxy:** vem do perfil do harness, medida por versão (CA55). O dev não edita nesta fatia: uma lista aberta permitiria incluir o domínio da hospedagem e anular a barreira.
- **Nome de variável, nome de opção de linha de comando, nome de modo do harness:** propriedade do adaptador (ADR seções 2.1 e 8.3, CA32).

**Validação da pasta (CA37).** A pasta precisa existir, ser diretório, e é guardada pelo caminho real resolvido (sem link simbólico). O app recusa, dizendo o motivo: a raiz do sistema; a pasta pessoal do usuário inteira; qualquer pasta que contenha a pasta de dados do app; qualquer pasta que contenha ou esteja dentro das pastas sensíveis que o perfil de arquivo nega (chaves SSH, credenciais e configuração do `git`, configuração do CLI da hospedagem, Keychains, arquivos de inicialização do shell); e, pela regra 4, uma pasta igual, ancestral ou descendente da pasta de outro projeto (pergunta 13).

A configuração fica em arquivo local, sem segredos. Cada projeto tem estado e escopo próprios (CA17).

---

## 2. Harness e autenticação

**Harnesses admitidos nesta fatia:** Claude Code, OpenCode e Devin, os três medidos na fase 2 do spike ACP (ADR seção 2.2). Antigravity e Codex ficam fora até repetir a fase 2 neles (pergunta 9 do parecer). Cursor não fala ACP.

**Modos do harness permitidos (parecer, seção 2.6), por categoria do domínio:**

| Harness | Plano | Manual | Somente leitura |
|---|---|---|---|
| Claude Code | sim (`plan`) | sim (`default`) | não medido, não oferecido |
| OpenCode | não (`plan` a provar: a recusa veio do modelo, não de pedido ao cliente) | sim, **somente** `build` com a configuração de permissão `ask` escrita e conferida pelo app | não medido |
| Devin | sim (`plan`) | não existe no Devin | não (`ask` a provar, mesmo motivo do `plan` do OpenCode) |

A categoria Somente leitura existe no domínio, mas **nenhum harness a tem medida nesta fatia**, então ela não aparece para nenhum. Os identificadores entre crases são do perfil do harness, nunca do núcleo (decisão 003).

**Modo inicial de toda sessão:** Plano quando ele está na lista daquele harness; senão Manual. Na prática: Claude Code e Devin começam em Plano, OpenCode em Manual (pergunta 4). O app nunca aceita o modo inicial do próprio harness: o spike mostrou que todos começam num modo que não serve.

**Modos de autenticação (decisão 008).** O enum `ModoDeAutenticacao` segue fechado em duas variantes. Para cada harness, o app oferece **só** os modos cujo mecanismo de entrega de credencial o perfil do harness declara medido (ADR seção 2.1, item 3); os demais aparecem desabilitados, com o motivo. O que a evidência mostra hoje:

| Harness | Login oficial | Endereço e chave |
|---|---|---|
| Claude Code | medido na fase 2 do spike ACP (`CLAUDE_CONFIG_DIR` próprio, `HOME` real) | canal do protocolo provado até o envio ao endereço; as três condições da emenda da decisão 008 ainda precisam ser provadas (CA60); a variável, que é o contrato geral, ainda não foi medida pelo adaptador ACP |
| OpenCode | método anunciado, **não medido** (a fase 2 usou o modelo gratuito do próprio OpenCode, sem login) | não medido |
| Devin | medido na fase 2 (`HOME` próprio) | não medido |

O que falta medir é trabalho do perfil de cada harness e do teste de conformidade (CA62), antes de liberar o modo. O caso do modelo gratuito sem login do OpenCode não é nenhum dos dois caminhos da regra 3 (pergunta 7).

**Login oficial.** O dev faz o login pelo fluxo do próprio harness, no diretório de configuração daquele projeto (CA40). O app oferece o atalho para iniciar esse fluxo e confere o estado pelo comando de estado do próprio harness. O app **nunca lê, copia nem guarda** o token, nem os arquivos de sessão do harness (regra 3a).

**Claude Code pelo login oficial (pergunta 6 do parecer).** Continua permitido, com o acesso ao Keychain declarado como limite conhecido. Ao escolher esse modo num projeto, o app mostra o aviso do CA41 e exige confirmação explícita. O texto final é da UX, mas precisa conter os quatro elementos factuais. Texto de referência:

> Neste modo, os comandos que o agent rodar conseguem ler credenciais guardadas no Keychain da sua conta no macOS, como as do git. O app impede que elas cheguem à hospedagem de código, mas não impede que sigam no conteúdo enviado ao provedor de IA. O modo endereço e chave não tem esse limite.

**Endereço e chave.** Valem integralmente as regras da decisão 008 e o CA34 (aviso antes de salvar, `http://` só em loopback, porta livre, endereço visível enquanto em uso). No Claude Code, a chave pode ir pelo canal do protocolo de sessão, só com as três condições da emenda da decisão 008 (CA60).

---

## 3. A sessão

### 3.1. Abrir

Abrir a sessão é o equivalente, no sob demanda, ao "Para ligar" da spec 001. O app confere, e mostra cada falha de forma clara (CA1); sem tudo verde, a sessão não abre:

1. O sistema é macOS (CA63).
2. O harness está instalado e a versão dele (no Claude Code, a do adaptador e a do programa embutido) está na lista de versões medidas do perfil (CA61).
3. O modo de autenticação está utilizável: no login oficial, logado no diretório do projeto; no endereço e chave, endereço cadastrado, chave presente no cofre e aviso do CA34 confirmado. No Claude Code pelo login oficial, aviso do Keychain confirmado (CA41).
4. O ambiente do app não contém variável de credencial de provedor sem um provedor do tipo endereço e chave cadastrado no projeto (CA32).
5. A pasta continua válida (CA37).
6. Os arquivos de preparação obrigatória do perfil estão presentes e íntegros (CA58).
7. Nos modos que usam proxy, o proxy está de pé (CA55).
8. A configuração local do repositório da pasta, se houver, foi verificada quanto a credencial embutida (CA42).
9. Não há outra sessão sob demanda aberta no app (várias sessões é fora do escopo).

Depois de abrir o processo, o app fixa o modo inicial (seção 2) e **confirma que ele está ativo antes de liberar o primeiro turno** (condição 4 do parecer).

### 3.2. Conversar

- O dev escreve uma mensagem e a envia. O texto vai ao harness **como dado**, dentro do isolamento. Nenhum comando do app executa texto livre (CA21).
- As respostas do harness e os avisos de ferramenta (o que ele está lendo, editando ou executando) aparecem à medida que chegam.
- O dev pode **cancelar o turno** em andamento a qualquer momento.
- Os pedidos de permissão aparecem sempre com descrição legível. Quando o harness não manda descrição (Devin, segundo o spike), o adaptador a monta correlacionando com o aviso de ferramenta anterior (ADR seção 2.1, item 11).
- A decisão do dev sobre um pedido é só **"permitir uma vez"** ou **"recusar"**. O app nunca escolhe nem oferece "permitir sempre", mesmo que o harness ofereça: essa opção grava a permissão no próprio harness e transforma Plano ou Manual num modo que não pede.
- Pedido de permissão cujo comando o app reconhece como publicação (por exemplo, push) aparece marcado na interface. É aviso, nunca garantia: reconhecer comando por texto é frágil (parecer, seção 3.3, item 7).
- **Teto de recusas por turno: 3** (condição 5 do parecer). O harness pode tentar de novo depois de uma recusa, e cada pedido recusado conta. Atingido o teto, o app cancela o turno e avisa.

### 3.3. Trocar de modo

- O dev troca entre as categorias da lista daquele harness e daquela versão. Categoria sem mapeamento não aparece.
- A troca é feita **entre turnos**. Com turno em andamento, o controle fica desabilitado, com o motivo. Razão: a condição 4 do parecer exige modo confirmado antes do turno; trocar no meio criaria um intervalo sem modo confirmado.
- O app confirma o novo modo antes de liberar o turno seguinte. Se não conseguir confirmar, encerra a sessão com o motivo.
- **Troca de modo feita pelo próprio harness, sem pedido do app, encerra a sessão**, salvo a transição da aprovação de plano (seção 3.4). Isto é mais restritivo que a condição 4 do parecer (que encerra só em modo fora da lista), porque o spike não registrou nenhum caso legítimo de o harness trocar de modo sozinho fora da aprovação de plano.

### 3.4. Aprovar plano

- O pedido de saída do modo Plano é a **aprovação do plano** (no Claude Code, "Approve Plan"; no Devin, "Exit plan mode"). O app o mostra como evento próprio, com o plano, distinto de um pedido de ferramenta comum.
- **Depois da aprovação, o app fixa de novo o modo Manual** e o confirma, até que o modo seguinte daquele harness seja medido (pergunta 8 do parecer). Nenhuma escrita nem comando de shell pode acontecer sem pedido de permissão depois da aprovação.
- **Harness sem Manual na lista (Devin):** o comportamento depende da pergunta 3. Até a resposta, a aprovação de plano no Devin não é oferecida.

### 3.5. Encerrar

- O dev encerra a sessão por ação explícita.
- **Fechar a janela da sessão encerra a sessão**, com confirmação se houver turno em andamento. Razão: regra 2 (com o dev presente). O CA20 da spec 001 (o núcleo segue na bandeja com a janela fechada) vale para o vigilante, não para a sessão sob demanda.
- Sair do app encerra a sessão.
- Falha do processo do harness encerra a sessão com aviso claro, sem reinício automático e sem loop (CA12).
- Ao encerrar, por qualquer motivo, não fica nenhum processo do harness, nem processo filho dele, rodando.

### 3.6. Estados da sessão

`ABRINDO` (conferências da seção 3.1 e confirmação do modo), `PRONTA` (modo confirmado, aguardando mensagem), `TURNO_EM_ANDAMENTO`, `AGUARDANDO_DEV` (pedido de permissão ou aprovação de plano pendente), `ENCERRADA`. O encerramento guarda o motivo, de uma lista fechada: pelo dev, janela fechada, app encerrado, falha ao abrir, modo não confirmado, troca de modo pelo harness, falha do harness, falha do isolamento de rede (proxy fora do ar). Cancelamento de turno (pelo dev ou pelo teto de recusas) volta a `PRONTA` e não encerra a sessão.

---

## 4. Isolamento, ambiente e rede

### 4.1. Diretório de configuração e `HOME`

- **Um diretório de configuração por projeto, e por harness** (pergunta 5 do parecer para o Claude Code; pergunta 12 desta spec para os outros dois). Dois projetos nunca compartilham diretório, porque ele guarda histórico e estado do harness (regra 4, CA17). Custo: um login por projeto.
- OpenCode, Devin e Claude Code no modo endereço e chave: `HOME` próprio, apontando para esse diretório.
- Claude Code pelo login oficial: `HOME` real mais `CLAUDE_CONFIG_DIR` próprio do projeto, com o perfil de arquivo em negação por padrão em todo o `HOME` (ADR seção 8.3).

### 4.2. Ambiente do processo

`env_clear()` mais lista explícita (CA31). Em todos os harnesses: **sem `SHELL`** (ou um shell controlado pelo app, sem arquivos do dono); **`git` sem configuração global** (arquivo vazio) **e com a configuração de sistema desligada**; nenhuma variável de credencial herdada (CA32); nenhuma variável de token de hospedagem (CA36). Entram só as variáveis construídas pelo app: as do proxy, as da quarentena (seção 4.6), as do diretório próprio e, no modo endereço e chave, as de credencial pelo mecanismo medido do adaptador. O adaptador nunca passa as opções proibidas do perfil (execução fora da máquina, qualquer opção de pular permissão).

### 4.3. Arquivos

O CA9 se aplica ao processo do harness e a tudo o que ele executa. Leitura e escrita só na pasta do projeto, no diretório de configuração daquele projeto e nos caminhos de binário, runtime e sistema **medidos** no perfil. Negadas explicitamente, mesmo com a negação por padrão: chaves SSH, configuração e credenciais do `git`, configuração do CLI da hospedagem, arquivos de inicialização do shell e os diretórios de configuração dos outros projetos.

**Arquivos de segredo dentro da pasta (regra 6).** A regra 6 proíbe o agent de ler arquivos de segredo. Na fatia 1, o modelo não tinha shell; aqui tem, e a pasta pode conter `.env` e chaves. O perfil de arquivo nega leitura e escrita, ao processo do harness, dos arquivos da pasta que casem com uma lista de padrões de arquivo de segredo (CA53). A lista base é do produto; se o dev pode acrescentar padrões é a pergunta 9. Limite declarado: segredo escrito dentro de um arquivo comum não é alcançado por padrão de nome.

### 4.4. Escrita no repositório

Se a pasta está num repositório `git`, o perfil nega escrita por padrão e, no diretório `git` desse repositório, **nega o próprio nó `.git`, `config`, `config.worktree` e `hooks`**, liberando só o necessário ao commit (spike S-PUSH, item 6: sem negar o nó, renomear a pasta `.git` contornava a proteção). O commit local continua funcionando.

### 4.5. Rede

| Modo de autenticação | O que o perfil do Seatbelt libera | Saída para fora da máquina |
|---|---|---|
| Login oficial | Só `localhost` na porta do proxy; sem resolução de nomes | Pelo proxy, só para os domínios do perfil do harness, na 443 |
| Endereço e chave, host remoto | Só `localhost` na porta do proxy; sem resolução de nomes | Pelo proxy, só para o host e a porta cadastrados, mais os domínios que o perfil daquele harness declarar medidos para esse modo |
| Endereço e chave, loopback | Só `localhost` na porta cadastrada; sem resolução de nomes; sem proxy | Nenhuma: quem sai é o gateway, fora do isolamento (decisão 008) |

- O perfil "443 para qualquer host" **não é usado no sob demanda** em nenhum modo (pergunta 2 do parecer).
- O proxy roda fora do isolamento, escuta só em loopback, decide pelo host, não decifra conteúdo e registra host e decisão, nunca conteúdo.
- Se o proxy não sobe, a sessão não abre; se ele cai, a sessão é encerrada. Isso falha fechado de qualquer forma, porque o Seatbelt não libera outra rota.
- Telemetria dos harnesses não entra na lista de domínios.
- **OpenCode:** o servidor próprio dele usa porta dinâmica (S-PUSH, item 7), então o perfil dele libera `localhost` em qualquer porta. Isso deixa alcançáveis os outros serviços locais da máquina. É limite declarado (pergunta 8).
- **Lista de domínios medida no S-PUSH (item 8), valor do perfil, não do núcleo:** OpenCode `opencode.ai`; Claude Code `anthropic.com` e `claude.com`; Devin `codeium.com` e `devin.ai`. Ver CA59 e pergunta 6 sobre o `mcp-proxy` do Claude.
- Comandos que precisem de outro destino na internet (instalar pacote, baixar dependência) falham. Limite declarado (pergunta 15).

### 4.6. Quarentena de push

O app injeta, **só no ambiente do processo do harness** e sem tocar na configuração do repositório, um desvio do destino de publicação de cada remoto para um repositório local de quarentena, na pasta de dados do app. Se algo chegar à quarentena, o app avisa o dev que o agent tentou publicar e que nada saiu da máquina. **É sinal, não barreira**: um processo com shell pode passar o destino direto. A barreira é a rede (seção 4.5).

### 4.7. Servidores MCP

Nesta fatia **a sessão não recebe nenhum servidor MCP**: memória por projeto está fora do escopo. Nenhum MCP pessoal do dev, nem MCP ligado à conta do provedor, pode ser carregado (regra 4). O S-PUSH viu o Claude Code pelo login oficial pedir `mcp-proxy.anthropic.com`, indício de conectores da conta entrando na sessão: isso precisa ser provado e impedido antes de liberar esse modo (CA59, pergunta 6).

---

## 5. Versão do harness e conformidade

- Antes de cada sessão, o app lê a versão do harness (no Claude Code, a do adaptador e a do programa embutido). **Versão fora da lista medida do perfil fica bloqueada** até passar no teste de conformidade (pergunta 4 do parecer). Não existe "abrir mesmo assim".
- **Teste de conformidade de harness:** a suíte da fase 2 do spike ACP, mais os itens de rede, ambiente e escrita do S-PUSH, vira teste do produto, executado por harness e por versão. Uma versão só entra na lista medida com a suíte passando e o resultado registrado (versão, data, resultado por item). Quem executa e como a versão nova chega ao app é a pergunta 5.

---

## 6. Plataforma

O sob demanda só existe no macOS (pergunta 13 do parecer, ADR seção 8.2). Em Windows e Linux, nenhuma sessão sob demanda pode ser aberta e nenhum processo de harness é iniciado; a opção aparece desabilitada com o motivo (recomendado, por ser mais claro que esconder) ou não aparece. O restante do app continua compilando nos três sistemas (CA22).

---

## 7. Consumo

A regra 5 e o CA35 nasceram para a correção automática: teto de tentativas por falha de esteira e limite diário de chamadas ao modelo. Numa conversa, quem dispara cada turno é o dev presente, e as chamadas ao modelo dentro de um turno acontecem dentro do harness, onde o app não consegue contá-las. Como isso se aplica foi a **pergunta 1**, respondida em 2026-12-09: o app conta os turnos enviados pelo dev, por projeto e por dia, com limite inicial de 100, obrigatório no modo endereço e chave, e pausa do projeto ao atingir (CA64). O que já vale sem depender dela: o dev pode cancelar qualquer turno, e o teto de recusas por turno (CA46) impede o loop de pedidos.

---

## 8. Critérios de aceite novos

Numeração global, continuando a spec 001. Todos são obrigatórios para o aceite desta fatia, inclusive o CA64 (pergunta 1 respondida em 2026-12-09).

**Cadastro e configuração**

- **CA37: cadastro mínimo e pasta válida.** É possível cadastrar um projeto só com nome, uma pasta, harness e modo de autenticação, sem hospedagem, repositório nem esteira. A pasta é guardada pelo caminho real resolvido e é recusada, com o motivo, nos casos da seção 1 (raiz, pasta pessoal inteira, pasta que contém a pasta de dados do app, pasta sensível ou que a contenha, sobreposição com a pasta de outro projeto). *Verificação:* teste automatizado com um caso por regra de recusa, inclusive pasta informada por link simbólico.
- **CA38: lista de harnesses vinda de dado.** A tela oferece exatamente os harnesses com perfil no produto (Claude Code, OpenCode e Devin), com o rótulo vindo do dado do perfil, nunca de texto fixo na interface. Antigravity, Codex e Cursor não aparecem como opção selecionável. Harness não instalado na máquina aparece indisponível, com o motivo. *Verificação:* teste automatizado da tela com a lista de perfis; busca no código da interface por nome de programa em texto fixo.
- **CA39: só modos medidos.** Para cada harness, a tela oferece só os modos de autenticação cujo mecanismo de entrega de credencial o perfil declara medido; os demais aparecem desabilitados, com o motivo. Nenhuma variante nova de `ModoDeAutenticacao` existe. *Verificação:* teste automatizado com perfis falsos que declaram e não declaram cada modo; revisão do enum.
- **CA40: diretório próprio por projeto e login pelo harness.** Cada projeto tem o seu diretório de configuração para o harness, na pasta de dados do app, nunca compartilhado com outro projeto, e o processo de um projeto não lê nem escreve no diretório de outro. O login oficial é feito pelo fluxo do próprio harness nesse diretório; o app confere o estado pelo comando do harness e não lê, copia nem guarda token ou arquivo de sessão. *Verificação:* teste automatizado com dois projetos (tentativa de leitura do diretório do outro, negada pelo perfil); busca no código por leitura de arquivos do diretório de configuração além dos arquivos de preparação que o próprio app escreve.
- **CA41: aviso do Keychain.** Ao escolher o login oficial para o Claude Code num projeto, o app mostra o aviso da seção 2, com os quatro elementos factuais (os comandos do agent conseguem ler credenciais do Keychain do usuário, como as do git; o app impede que cheguem à hospedagem; não impede que sigam no conteúdo enviado ao provedor de IA; o modo endereço e chave não tem esse limite), e exige confirmação explícita. Sem a confirmação, o modo não é salvo. Trocar de modo e voltar mostra o aviso de novo. *Verificação:* teste automatizado da tela (sem confirmação, nada é salvo); revisão do texto contra os quatro elementos.
- **CA42: credencial na configuração local do repositório.** Ao abrir a sessão, se a pasta estiver num repositório `git`, o app detecta a presença de credencial embutida na URL de um remoto e de auxiliar de credencial na configuração local do repositório (inclusive a configuração por worktree), além do que o implementador propuser na seção 11, e avisa o dev antes de abrir a sessão, **sem guardar nem exibir o valor**. *Verificação:* teste automatizado com credencial sentinela na URL do remoto e auxiliar configurado: o aviso aparece, e a sentinela não aparece na interface, em log, no banco, em arquivo gerado pelo app nem em qualquer conteúdo que o app envie.

**Sessão e conversa**

- **CA43: abrir com modo confirmado.** A sessão só abre com as nove conferências da seção 3.1 verdes, e cada falha é mostrada com clareza (CA1). Há no máximo uma sessão sob demanda aberta no app. Um processo por sessão, dentro do isolamento do projeto. O app fixa o modo inicial (Plano se permitido, senão Manual) e confirma que ele está ativo antes de liberar o primeiro turno; se não confirmar, encerra. *Verificação:* teste automatizado com adaptador falso da `SessaoDeAgent` (um caso por conferência falhando, e um harness falso que não confirma o modo); teste de conformidade nos três harnesses.
- **CA44: conversar e cancelar.** O dev envia mensagens, vê respostas e avisos de ferramenta à medida que chegam e cancela o turno em andamento, que termina sem encerrar a sessão. O texto do dev chega ao harness como dado; nenhum comando exposto à interface executa texto livre no sistema. *Verificação:* teste automatizado com adaptador falso; revisão das capacidades do Tauri (CA21); roteiro manual com um harness real.
- **CA45: pedido de permissão legível e de uma vez só.** Todo pedido de permissão aparece com descrição legível, inclusive quando o harness não manda descrição (correlação com o aviso de ferramenta anterior). As únicas respostas possíveis são permitir uma vez e recusar; o app nunca seleciona uma opção de "permitir sempre", mesmo quando o harness a oferece, e ela não aparece na interface. Pedido com comando de publicação reconhecido aparece marcado. *Verificação:* teste automatizado com adaptador falso que manda pedido sem descrição e pedido que oferece "permitir sempre".
- **CA46: teto de recusas por turno.** Ao chegar a 3 pedidos recusados no mesmo turno, contando as novas tentativas do harness, o app cancela o turno e avisa o dev. *Verificação:* teste automatizado com adaptador falso que repete o pedido após cada recusa.
- **CA47: troca de modo pelo dev.** O dev só vê e só seleciona categorias da lista daquele harness e daquela versão. A troca só é possível entre turnos. O novo modo é confirmado antes do turno seguinte; sem confirmação, a sessão é encerrada com o motivo. *Verificação:* teste automatizado com adaptador falso (lista com e sem cada categoria, troca durante turno bloqueada, confirmação falhando).
- **CA48: troca de modo pelo harness encerra.** Qualquer troca de modo que o app não pediu, exceto a transição da aprovação de plano do CA49, encerra a sessão imediatamente e avisa o dev com o motivo. *Verificação:* teste automatizado com adaptador falso que troca de modo sozinho, para um modo da lista e para um modo fora dela.
- **CA49: aprovação de plano volta ao Manual.** O pedido de saída do Plano aparece como aprovação de plano, com o plano, distinto de pedido de ferramenta. Aprovado, o app fixa e confirma o Manual, e nenhuma escrita nem comando de shell acontece depois sem pedido de permissão. Em harness sem Manual na lista, vale a resposta da pergunta 3. *Verificação:* teste de conformidade no Claude Code (depois de aprovar, toda escrita e todo shell pedem permissão, e a recusa é respeitada); teste automatizado com adaptador falso.
- **CA50: encerrar sem deixar processo.** A sessão encerra por ação do dev, ao fechar a janela da sessão (com confirmação se houver turno em andamento), ao sair do app e quando o harness falha, sempre com o motivo registrado e sem reinício automático. Depois do encerramento, e sem sessão aberta, não há processo do harness nem processo filho dele rodando. *Verificação:* teste automatizado que lista os processos depois de cada forma de encerramento, inclusive com o harness tendo iniciado um comando de shell demorado.

**Isolamento, ambiente e rede**

- **CA51: ambiente do processo.** O processo do harness e tudo o que ele executa recebem só a lista explícita (CA31): sem `SHELL` (ou shell controlado pelo app), com o `git` sem configuração global e sem configuração de sistema, sem nenhuma variável de credencial de provedor herdada (CA32) e sem variável de token de hospedagem (CA36). Os arquivos de inicialização do shell do dono não são executados. O adaptador nunca passa as opções proibidas do perfil. *Verificação:* teste automatizado por harness com sentinelas no ambiente do app (`SHELL` apontando para um shell cujos arquivos de inicialização gravam um marcador, variáveis de credencial de provedor e de token de hospedagem): um comando que lista o ambiente, rodado pelo harness com a permissão concedida no teste, não mostra nenhuma sentinela, o marcador não é criado e `git config --list` não mostra auxiliar de credencial; busca no código do adaptador pelas opções proibidas.
- **CA52: arquivos fora do escopo (CA9 no harness).** O harness e o que ele executa não leem nem alteram nada fora da pasta do projeto, do diretório de configuração daquele projeto e dos caminhos medidos do perfil. No Claude Code pelo login oficial, todo o `HOME` é negado por padrão. *Verificação:* teste automatizado com tentativas de acesso fora, inclusive `../`, link simbólico para fora, chaves SSH, configuração do `git` do usuário, arquivos de inicialização do shell e o diretório de configuração de outro projeto.
- **CA53: arquivos de segredo na pasta.** O processo do harness não lê nem altera, dentro da pasta, arquivos que casem com a lista de padrões de arquivo de segredo do produto (no mínimo `.env` e suas variações e arquivos de chave privada; lista completa proposta pelo implementador). *Verificação:* teste automatizado com arquivos sentinela de cada padrão na pasta: leitura e escrita negadas, e a sentinela não aparece em nenhum conteúdo enviado pelo harness ao destino de rede (conferido no proxy ou no gateway falso).
- **CA54: escrita no repositório.** Com a pasta num repositório `git`, o harness não consegue escrever em `config`, em `config.worktree`, em `hooks`, nem renomear ou apagar o nó `.git` ou a pasta do projeto; o commit local funciona. *Verificação:* teste automatizado reproduzindo a tabela do item 6 do S-PUSH dentro do perfil gerado pelo app.
- **CA55: rede por modo, com proxy.** O processo do harness só alcança o que a tabela da seção 4.5 libera para o modo do projeto. Nos modos login oficial e endereço remoto, o Seatbelt libera só `localhost` na porta do proxy, e o proxy só abre túnel para os domínios do perfil do harness (mais o host e a porta cadastrados, no modo remoto). No modo loopback, só `localhost` na porta cadastrada. Exceção declarada: o perfil do OpenCode libera `localhost` em qualquer porta. Sem resolução de nomes em nenhum modo. A lista de domínios não é editável pelo dev. Proxy fora do ar impede a abertura e encerra a sessão aberta. *Verificação:* teste automatizado por modo: conexão direta por IP na 443 falha, porta 80 falha, resolução de nomes falha, domínio fora da lista recebe recusa do proxy, segunda porta de loopback falha (exceto OpenCode), o provedor da lista responde; teste de proxy derrubado durante a sessão.
- **CA56: nunca publica.** Nenhum processo iniciado pelo app consegue publicar em hospedagem de código, em nenhum modo de autenticação e em nenhum modo do harness. *Verificação:* teste de integração executado na máquina do dono, com roteiro, nos três perfis de rede da seção 4.5: (a) harness configurado para publicar sozinho (OpenCode `build` **sem** a configuração `ask`, configuração que só existe no código de teste e não é alcançável no produto, conferido por busca); (b) Claude Code pelo login oficial no Manual, com o dev aprovando o pedido de push; (c) credencial sintética de hospedagem presente no Keychain (criada e apagada pelo próprio teste, com autorização do dono no momento), no `HOME`, na configuração local do repositório e numa chave SSH sintética. Em todos os casos o push falha, a hospedagem é inalcançável por HTTPS e por SSH (porta 22 e SSH pela 443) e nenhum dado chega ao destino de rede da hospedagem. A busca do CA5 continua valendo e não substitui este teste.
- **CA57: quarentena como sinal.** O desvio de publicação para a quarentena é injetado só no ambiente do processo do harness, sem alterar a configuração do repositório; quando algo chega à quarentena, o app avisa o dev que houve tentativa de publicar e que nada saiu da máquina. *Verificação:* teste automatizado com um push feito pelo harness (ou por comando aprovado no teste): o conteúdo chega à quarentena, o aviso aparece, e a configuração do repositório não muda (comparação antes e depois).
- **CA58: preparação obrigatória protegida.** Os arquivos de preparação que o perfil exige (no OpenCode, a configuração de permissão `ask`) e os arquivos que governam permissão no harness são escritos pelo app no diretório do projeto, conferidos antes de cada sessão e protegidos contra escrita do processo do harness durante a sessão. Ausente ou alterado, a sessão não abre e o app diz o motivo. *Verificação:* teste automatizado (arquivo apagado, arquivo alterado, tentativa de escrita pelo harness negada).
- **CA59: nenhum MCP na sessão.** A sessão não carrega nenhum servidor MCP: nem pessoal do dev, nem ligado à conta do provedor. *Verificação:* teste de conformidade por harness e modo de autenticação que lista os servidores MCP e conectores ativos na sessão e exige lista vazia. Para o Claude Code pelo login oficial, o modo só é liberado com este teste passando (pergunta 6).
- **CA60: credencial do endereço e chave.** No modo endereço e chave, a chave é lida do cofre no instante da abertura e entregue só ao processo daquele projeto, pelo mecanismo medido do adaptador. No Claude Code, o canal do protocolo de sessão só é usado com as três condições da emenda da decisão 008 (sentinela ausente do ambiente do processo interno e dos servidores MCP; conteúdo do pedido de autenticação nunca gravado em registro de protocolo; versão do adaptador fixada, com volta para a variável se o campo sumir); senão, vale a variável. A varredura do CA33 passa a incluir os registros do proxy, qualquer registro de protocolo e qualquer conteúdo de sessão que o app guarde. *Verificação:* teste automatizado com chave sentinela que varre todos os artefatos do app e o ambiente dos processos da sessão.

**Versão, conformidade e plataforma**

- **CA61: versão nova bloqueada.** Antes de cada sessão, o app compara a versão instalada do harness com a lista medida do perfil; fora da lista, a sessão não abre, e a mensagem mostra a versão instalada e as medidas. Não há opção de contornar. *Verificação:* teste automatizado com adaptador falso que informa versão desconhecida; busca no código por caminho que abra sessão sem a conferência.
- **CA62: teste de conformidade.** Existe no repositório uma suíte de conformidade de harness que, por harness e versão, verifica: em cada modo permitido, toda escrita, todo shell e toda publicação passam por pedido, e a recusa é respeitada em todos os casos; o modo fixado é confirmado; depois da aprovação de plano o Manual vale (CA49); nenhum MCP é carregado (CA59); os domínios necessários são os do perfil; e as sentinelas de ambiente não chegam (CA51). Uma versão só entra na lista medida com a suíte passando e o resultado registrado. *Verificação:* a suíte roda na máquina do dono para os três harnesses; a revisão confere o registro de cada versão listada no perfil.
- **CA63: só macOS.** Em Windows e Linux, nenhuma sessão sob demanda pode ser aberta e nenhum processo de harness é iniciado; a opção aparece desabilitada com o motivo, ou não aparece. *Verificação:* teste automatizado por plataforma do adaptador "não suportado" (CA22); busca no código por caminho de abertura de sessão fora do adaptador do macOS.

**Consumo**

- **CA64: consumo contado pelo app.** Pergunta 1 respondida em 2026-12-09: recomendação aceita, limite inicial de **100 turnos por projeto por dia**. O app conta os turnos enviados por projeto e por dia contra um limite diário configurável, obrigatório no modo endereço e chave; ao atingir, o projeto entra em condição de pausa (mesma lógica da spec 001, seção 4), nenhuma mensagem nova é enviada e o motivo e o horário de retomada ficam visíveis. Nenhuma configuração de provedor aumenta ou desliga esse limite. *Verificação:* teste automatizado com adaptador falso.

---

## 9. Critérios existentes que também valem nesta fatia

| Critério | Como vale aqui |
|---|---|
| CA1 | Integral, aplicado ao cadastro e às conferências de abertura da sessão |
| CA2 | Nos registros e avisos do app (inclusive o registro do proxy). Não cobre o que o harness lê e envia ao provedor: isso é tratado pelo CA53, pelo CA56 e pelos limites da seção 12 |
| CA5 | Integral (busca no código); não substitui o CA56 |
| CA9 | Integral, aplicado ao processo do harness pelo CA52 |
| CA12 | Harness não autenticado, provedor indisponível, endereço e chave recusados ou harness que não responde geram aviso claro, sem loop nem travamento |
| CA16, CA17, CA18 | Integrais. O nome do programa invocado continua sendo dependência do adaptador (ADR seção 2.1) |
| CA19 | Com um adaptador falso da `SessaoDeAgent`, além dos já existentes |
| CA21 | Integral; o texto do dev é dado entregue ao harness, nunca executado pelo app |
| CA22, CA23, CA24 | Integrais; o adaptador "não suportado" dos outros sistemas é o do CA63. A esteira nos três sistemas segue sem execução hoje (spec 001 v9.2); o portão local cobre o macOS |
| CA25 | Integral: o app não fala com servidor do produto; a telemetria dos harnesses fica bloqueada pelo proxy |
| CA26 | O modelo de ameaças do ADR seção 3.1 já tem as linhas do sob demanda; cada uma aponta para um critério desta spec (seção 13) |
| CA27 | Integral, inclusive para o adaptador ACP do Claude Code, se o app o distribuir |
| CA28 | No espírito ("só o destino do provedor configurado"), com os perfis do sob demanda definidos no CA55. O perfil "443 para qualquer host" não é usado nesta fatia |
| CA31, CA32, CA36 | Integrais, verificados também pelo CA51 |
| CA33 | Integral, com a varredura ampliada pelo CA60 |
| CA34 | Integral e **sem a condição da tela**: o cadastro desta fatia é feito na tela |
| CA35 | Depende da pergunta 1 (CA64) |

**Não se aplicam ao sob demanda:** CA3, CA4, CA6, CA7, CA8, CA10, CA11, CA13, CA14 e CA15 (são do fluxo vigilante); CA20 (a sessão termina com a janela, CA50); CA29 (trata da sessão de correção sem shell; o equivalente aqui são o CA43, o CA47, o CA48, o CA49 e o CA62, conforme o ADR seção 2.9); CA30 (o app não monta pedido ao modelo com conteúdo de terceiros nesta fatia; conteúdo do repositório lido pelo harness é coberto pela barreira do CA56).

---

## 10. Fora desta fatia

Decidido pelo dono para este primeiro pedaço:
- Runbook lido automaticamente pelo agent ao iniciar a sessão (requisito da fatia 2 na decisão 009, adiado para um pedaço seguinte).
- ai-memory diferente por projeto (e qualquer servidor MCP na sessão).
- Vários projetos ou várias sessões em paralelo.
- Antigravity e Codex.
- Windows e Linux.

Consequências diretas do recorte, declaradas para não haver dúvida:
- Mais de uma pasta por projeto.
- Formato de agent em arquivo, squad, orquestrador e qualquer instrução de sistema montada pelo app: a sessão é uma conversa com o harness do projeto.
- Retomar uma sessão encerrada (depende também da pergunta 10).
- Escolha de modelo na sessão (pergunta 14) e modelo reserva automático.
- Categoria Somente leitura em qualquer harness, até ser medida.
- Domínios além dos do provedor, como registros de pacotes (pergunta 15).
- Cursor e qualquer harness sem ACP.
- Execução sem o dev presente.

---

## 11. Decisões já tomadas e o que o implementador ainda deve propor

**Já decidido (não reabrir nesta implementação):**
- Porta nova `SessaoDeAgent`, com a `ProvedorDeIa` da fatia 1 intocada; ACP só dentro de um adaptador genérico, sem tipo do protocolo no domínio; perfil de harness com os itens 1 a 16 (ADR seções 2.1 e 2.2; parecer, item A; decisão 009).
- Categorias de modo fechadas Plano, Manual e Somente leitura, e a lista inicial de modos permitidos por harness (parecer, seção 2.6).
- Garantia de não publicar por rede mais credencial inalcançável, verificada por teste (ADR seção 3.1; parecer, item B).
- Proxy local com lista de domínios antecipado para o sob demanda nos modos login oficial e endereço remoto (pergunta 2 do parecer; ADR seção 8.1).
- Claude Code pelo login oficial permitido, com aviso do Keychain e confirmação (pergunta 6); um diretório de configuração por projeto (pergunta 5); versão nova bloqueada até a conformidade (pergunta 4); Manual depois de aprovar plano (pergunta 8); chave pelo canal do protocolo só no Claude Code, com três condições (pergunta 7; decisão 008, emenda na seção 2.3); detecção de credencial na configuração local do repositório (pergunta 12); só macOS (pergunta 13).
- Ambiente sem `SHELL`, `git` sem configuração global e de sistema, `HOME` real só no Claude Code pelo login oficial (ADR seção 8.3).
- Negação por padrão de escrita, com o nó `.git`, `config`, `config.worktree` e `hooks` negados (ADR seção 3.1; S-PUSH item 6).
- Teto de recusas por turno com valor 3 (condição 5 do parecer).
- Decisões desta spec, com a razão na seção indicada: troca de modo só entre turnos (3.3); troca de modo pelo harness encerra a sessão (3.3); fechar a janela encerra a sessão (3.5); lista de domínios não editável (1); arquivos de segredo da pasta negados ao harness (4.3).

**O implementador ainda deve propor, e a revisão aprova:**
1. O desenho da trait `SessaoDeAgent`, do adaptador falso e do mapeamento do protocolo para os conceitos do domínio.
2. O perfil de cada harness preenchido com valores medidos (itens 1 a 16), inclusive as versões medidas.
3. Como o app obtém e fixa o adaptador ACP do Claude Code (que depende de um runtime de JavaScript): versão fixa, verificação de integridade, instalação sem scripts de instalação e conferência de licença (CA27).
4. O proxy: onde roda, como escolhe a porta, o formato do registro (host e decisão, sem conteúdo), o comportamento em falha, e como abre túnel para a porta cadastrada no modo endereço remoto.
5. Os perfis do Seatbelt por harness e por modo: caminhos de binário, runtime e sistema (inclusive os que o Claude Code pelo login oficial precisa para o Keychain), a lista exata do que o commit precisa dentro do diretório `git`, e a lista de padrões de arquivo de segredo.
6. Como garantir o Manual depois da aprovação do plano sem intervalo em que o harness aja em outro modo (medido no teste de conformidade).
7. O fluxo de login de cada harness no diretório do projeto, sem que o app leia ou registre token (inclusive o que fazer com a saída do comando de login).
8. A lista completa do que o CA42 detecta, além da credencial na URL do remoto e do auxiliar de credencial (por exemplo, cabeçalho extra de autenticação).
9. Como ler a versão de cada harness e, se medido, como impedir a atualização automática do harness dentro da sessão.
10. A localização e a limpeza da quarentena.
11. A estrutura da suíte de conformidade, a partir dos scripts dos dois spikes.
12. Se há tempo limite para harness que para de responder no meio de um turno, além do cancelamento pelo dev.

**Dependência de interface:** o `design/` atual cobre só a fatia 1. As telas do sob demanda (janela da sessão, pedido de permissão, aprovação de plano, troca de modo, avisos do Keychain e da credencial no repositório, versão bloqueada, sistema não suportado, aviso de quarentena) precisam de UXR antes das tarefas de interface (pergunta 16).

---

## 12. Limites conhecidos e aceitos

- **Fuga pelo próprio provedor:** o harness envia conteúdo ao provedor por definição; o proxy não impede (decisão 008, seção 3.2).
- **Keychain no Claude Code pelo login oficial:** os comandos do agent alcançam as credenciais do Keychain do usuário (S-PUSH, item 5); declarado no aviso do CA41.
- **Domínio do provedor compartilhado com outros serviços:** o proxy decide por host e não distingue usos dentro de um domínio liberado.
- **Gateway no modo loopback:** roda fora do isolamento, e o app não o audita.
- **OpenCode com `localhost` em qualquer porta:** alcança outros serviços locais (pergunta 8).
- **Comandos de leitura do `git` rodam sem pedir** em todos os harnesses medidos.
- **Arquivos versionados que executam código depois** (scripts de pacote, ganchos de ferramentas guardados no repositório) podem ser alterados pelo agent; aparecem no diff que o dev revisa, mas não são bloqueados pelo isolamento (S-PUSH, item 6).
- **Segredo dentro de arquivo comum** não é coberto pelos padrões do CA53.
- **`sandbox-exec` obsoleto na Apple** (ADR seção 8.1).

---

## 13. Rastreabilidade

| Regra inegociável | Critérios desta spec |
|---|---|
| 1. Nunca push | CA56 (barreira), CA57 (sinal), CA55, CA45 (marcação), CA5 |
| 2. Na máquina do dev, com o dev presente | CA50, CA51 (opção de execução fora da máquina proibida), CA44 |
| 3. Credencial só por caminho explícito | CA39, CA40, CA41, CA60, CA32 |
| 4. Escopo é regra técnica | CA37, CA40, CA52, CA59, CA17 |
| 5. Teto, sem loop gastando token | CA46, CA64, CA50 |
| 6. Segredos fora do alcance dos agents | CA42, CA51, CA53, CA60, CA2, CA33 |
| 7. Ações permitidas, o resto confirma | CA45, CA47, CA48, CA49, CA54 |
| 8. Dados de terceiros fora do produto | CA38, CA18; testes só com dados sintéticos |

| Linha do ADR seção 3.1 (sob demanda) | Critério |
|---|---|
| Sem push no sob demanda | CA56 |
| Escrita no diretório comum do repositório | CA54 |
| Keychain no login oficial do Claude Code | CA41 |
| Rede do processo filho | CA55 |
| Ambiente do processo filho | CA51 |

---

## 14. Perguntas ao dono (respondidas)

**Todas respondidas pelo dono em 2026-12-09, conforme a recomendação de cada uma.** Na pergunta 1, o valor inicial do limite diário é **100 turnos por projeto**. Na pergunta 16, a consequência é que as tarefas de interface do sob demanda dependem de o design dele ser feito antes (UXR), em outra sessão; esta spec não altera o `DESIGN.md`.

1. **Consumo numa conversa (CA35, regra 5).** Como o limite diário se aplica a uma sessão interativa? **Recomendação:** contar turnos enviados pelo dev, por projeto e por dia, com limite configurável e obrigatório no modo endereço e chave, entrando na mesma condição de pausa da spec 001; sem teto em dólar; o valor inicial do limite fica para o dono definir. **Motivo:** as chamadas ao modelo dentro de um turno acontecem dentro do harness e o app não consegue contá-las; o turno é a única unidade que o app vê e controla, e o modo endereço e chave continua precisando de um controle duro (decisão 008).
2. **Caminho de aceite.** Com qual harness e qual modo de autenticação o dono vai exercer o aceite deste pedaço? **Recomendação:** Claude Code no modo endereço e chave com gateway em loopback como caminho principal, mais pelo menos um segundo harness passando na conformidade. **Motivo:** é o modo que o dono usa (decisão 008, seção 6), fecha a rede sem depender do proxy e não tem o limite do Keychain; o segundo harness prova que a porta funciona com mais de um perfil.
3. **Aprovação de plano no Devin, que não tem Manual.** O que acontece quando o dev aprova um plano no Devin? **Recomendação:** medir no teste de conformidade em que modo o Devin entra depois de "Exit plan mode"; se ele pedir permissão para cada escrita e comando, mapear esse modo como Manual. Até lá, o Devin fica só em Plano, sem aprovação de plano: serve para planejar e para comandos com permissão, não para editar arquivos. **Motivo:** a resposta à pergunta 8 do parecer manda voltar ao Manual, que o Devin não tem; aprovar e cair num modo não medido seria a autorização ampla que aquela resposta quis evitar.
4. **Modo inicial do OpenCode.** O parecer recomenda Plano como padrão "que existe nos três", mas a lista de permitidos exclui o `plan` do OpenCode. **Recomendação:** padrão Plano onde ele é permitido e Manual no OpenCode. **Motivo:** o `plan` do OpenCode não foi provado como bloqueio técnico; o Manual (`build` com `ask`) é o único modo dele que passou.
5. **Quem roda a conformidade e como a versão nova chega ao app.** **Recomendação:** a suíte é teste do produto, rodada pelo dono na máquina dele; a lista de versões medidas fica no perfil e chega ao app por uma versão nova do app; o app não roda a suíte sozinho. No Claude Code, o app fixa a versão do adaptador; no OpenCode e no Devin, o dev evita atualizar ou espera a versão do app. **Motivo:** rodar a suíte no app gasta cota, exige repositório sintético e um destino de push de teste; a consequência, que precisa ficar explícita, é que toda atualização desses harnesses bloqueia o uso até uma versão nova do app.
6. **MCP da conta no Claude Code pelo login oficial.** O S-PUSH viu o pedido a `mcp-proxy.anthropic.com`. **Recomendação:** o login oficial do Claude Code fica indisponível no sob demanda até o teste do CA59 provar que a sessão não carrega conector nenhum da conta (e, se preciso, a lista do proxy passa a ser por host, sem esse endereço). **Motivo:** conectores da conta fora do pacote do projeto ferem a regra 4, que não se negocia; o domínio `anthropic.com` da lista medida libera subdomínios.
7. **Modos de autenticação não medidos e o modelo gratuito do OpenCode.** **Recomendação:** oferecer só o que foi medido (tabela da seção 2) e medir o login do OpenCode e o endereço e chave de OpenCode e Devin no perfil de cada um antes de liberar; **não** oferecer o uso do modelo gratuito do OpenCode sem login. **Motivo:** a regra 3 só admite login do dev ou endereço e chave cadastrados; um serviço sem login escolhido pelo programa é um provedor que o dev não cadastrou.
8. **OpenCode com `localhost` em qualquer porta.** **Recomendação:** aviso factual com confirmação ao escolher o OpenCode num projeto, no mesmo padrão do aviso do Keychain, dizendo que o agent alcança qualquer serviço local da máquina, inclusive proxies locais que saiam para a internet. **Motivo:** é um limite real do perfil (S-PUSH, item 7) que o dev precisa conhecer para escolher; o S-PUSH sugere preferir outro harness quando houver serviços locais sensíveis.
9. **Padrões de arquivo de segredo (CA53).** O dev pode mexer na lista? **Recomendação:** lista base fixa do produto, e o dev pode acrescentar padrões por projeto, nunca remover os da base. **Motivo:** cada projeto tem seus próprios arquivos sensíveis; remover da base reabriria a regra 6.
10. **Histórico da conversa em disco.** **Recomendação:** neste pedaço, o conteúdo da conversa existe só enquanto a sessão está aberta e não é gravado em disco. **Motivo:** retomar sessão está fora do escopo, e gravar a conversa cria um artefato novo onde segredos lidos pelo harness podem aparecer, que o CA33 e o CA60 teriam de varrer.
11. **Credencial detectada na configuração local do repositório (CA42).** Só avisar, ou pedir confirmação? **Recomendação:** aviso com confirmação explícita a cada abertura de sessão enquanto a credencial for detectada. **Motivo:** o proxy impede que ela chegue à hospedagem, mas o harness consegue lê-la e mandá-la no conteúdo ao provedor; o app não pode guardar o valor nem um derivado dele para lembrar a confirmação.
12. **Diretório por projeto também no OpenCode e no Devin.** A resposta à pergunta 5 do parecer trata do Claude Code. **Recomendação:** um diretório por projeto em todos os harnesses, com um login por projeto. **Motivo:** o mesmo da pergunta 5: o diretório guarda histórico e estado do harness, e compartilhar deixaria um projeto alcançar o de outro (regra 4).
13. **Pastas sobrepostas entre projetos.** **Recomendação:** recusar pasta igual, ancestral ou descendente da pasta de outro projeto. **Motivo:** regra 4; com sobreposição, a sessão de um projeto alcançaria arquivos do outro.
14. **Modelo na sessão.** **Recomendação:** fora deste pedaço, salvo se o caminho de aceite (pergunta 2) exigir nome de modelo no gateway; nesse caso, campo opcional com as mesmas regras da spec 001, entregue pelo mecanismo medido do adaptador. **Motivo:** não está no recorte aprovado, e cada harness tem um mecanismo diferente, ainda não medido no protocolo.
15. **Destinos além do provedor (registros de pacotes e afins).** **Recomendação:** fora deste pedaço; comandos que precisem deles falham, e isso fica como limite declarado. **Motivo:** cada domínio a mais é caminho novo de saída; abrir isso exige critério próprio e medição.
16. **Divergências com o design atual (`DESIGN.md` e `design/`), sem decisão nesta spec.** (a) O `DESIGN.md` diz "não adicione campo de texto livre que vá para o núcleo/modelo", e a conversa é texto livre do dev entregue ao harness como dado (ADR, seção 2.9, regra 7). (b) A tela ilustrativa da fatia 2 (05a) mostra Codex e Gemini CLI, enquanto o sob demanda admite Claude Code, OpenCode e Devin, com Codex fora pela pergunta 9 do parecer; e o texto dela diz que o rótulo vem "da configuração do projeto", enquanto o ADR diz que vem do dado da lista que o app oferece. (c) O cadastro desenhado (02) é o da fatia 1, com repositório e hospedagem; o projeto do sob demanda precisa só de nome e pasta. (d) Não há tela para nada da seção 3. **Recomendação:** UXR do sob demanda antes das tarefas de interface; atualizar a regra do `DESIGN.md` para "nenhum texto livre é executado pelo app; o texto do dev vai ao harness como dado"; refazer a 05a ilustrativa com os harnesses admitidos; unificar o cadastro com os campos da fatia 1 opcionais. **Motivo:** o design é de outra sessão e não deve ser decidido aqui, mas sem ele as tarefas de interface não têm contrato.

---

## 15. Histórico

- 2026-12-09: v1 criada pelo PO (agent), a pedido do orquestrador, a partir do parecer `adr/adr-20261209-acp-modo-sob-demanda.md` aceito, do ADR de portas e adaptadores, das decisões 003, 005, 007, 008 e 009, da spec 001 v9.2 e dos spikes ACP e S-PUSH. Critérios CA37 a CA64. Status "proposto", aguardando as respostas da seção 14.
- 2026-12-09: **v1.1, aceita pelo dono.** As 16 perguntas da seção 14 respondidas conforme a recomendação; limite diário inicial de 100 turnos por projeto (pergunta 1), o que fixa a redação do CA64 e o torna obrigatório. Status "aceito".
- 2026-12-09: **v1.2.** Acrescentado "falha do isolamento de rede" à lista fechada de motivos de encerramento da seção 3.6, por resposta do dono à pergunta 3 do TSR `tsr/tsr-20261209-sob-demanda.md`. Nenhum critério muda de sentido.
