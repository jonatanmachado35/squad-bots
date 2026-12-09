# Parecer: ACP no modo sob demanda, bloqueio técnico de push e entrega de credencial

**Tipo:** adr | **Status:** item A **aceito pelo dono em 2026-12-09** (ACP aceito com as condições da seção 2.7). Pergunta 2 respondida em 2026-12-09: antecipar o proxy de domínios. Pergunta 3: spike S-PUSH autorizado e concluído em 2026-12-09. Pergunta 6: login oficial do Claude mantido no sob demanda, com aviso. Perguntas 4, 5, 7, 8, 9, 12 e 13 aceitas conforme a recomendação. Perguntas 10 e 11 respondidas: portão de qualidade local e fatia 2 adiante, com a cobaia da fatia 1 decidida depois. Todas as perguntas da seção 9 respondidas. **Aceito** em 2026-12-09; alterações da seção 8 consolidadas na mesma data | **Cliente:** Dono | **Projeto:** squad-bots | **Repo:** squad-bots | **Autor:** arquiteto | **Data:** 2026-12-08 (identificador 20261209 definido pelo orquestrador) | **Relacionados:** [_rules/regras-inegociaveis.md, concepts/visao-do-produto.md, decisions/003-multi-projeto-sem-acoplamento.md, decisions/004-tauri-rust-e-nucleo-separado.md, decisions/007-squad-por-projeto-qualquer-area.md, decisions/008-gateways-e-provedores-compativeis.md, decisions/009-orca-como-referencia-e-acp-para-sob-demanda.md, adr/adr-20261117-adr-portas-adaptadores.md, specs/001-fatia-devops-esteira.md, spikes/spike-20261208-acp.md, docs/spikes/20261208-acp/spike-20261208-acp.md]

**Tags:** [adr, decisao, arquitetura, acp, fatia-2, cliente/dono, projeto/squad-bots, repo/squad-bots, status/aceito]

---

## 0. Resumo das recomendações

| Item | Recomendação |
|---|---|
| A. Decisão 009, item 2 | **Aceitar com condições.** O ACP entra como protocolo de **um adaptador** de uma **porta nova** do núcleo (`SessaoDeAgent`), e não como protocolo do núcleo. A porta `ProvedorDeIa` da fatia 1 não muda. Diferenças entre harnesses ficam num perfil de harness declarado pelo adaptador, sem nome de produto no núcleo |
| B. Bloqueio técnico de push | A barreira é **rede mais ausência de credencial alcançável**, nunca o modo do harness. No modo loopback ela já existe. Nos modos login oficial e endereço remoto, com o harness tendo shell, a porta 443 aberta deixa de ser compensada: o sob demanda nesses modos depende do **proxy local com lista de domínios**, hoje adiado para o lançamento. Spike próprio obrigatório |
| C. Endereço e chave pelo ACP | **Adotar só no adaptador do Claude Code, só no sob demanda**, depois de provar que a chave não reaparece no ambiente do processo interno nem dos servidores MCP. A variável construída pelo adaptador continua sendo o contrato geral e a fatia 1 não muda. `providers/set` não é usado |
| D. Login oficial do Claude Code no macOS | O texto da regra 3a não muda. O perfil de arquivo do CA9 passa a negar **todo o `HOME` por padrão** no modo (a) do Claude, liberando só o que for medido. O acesso de um comando de shell ao Keychain é limite **a provar**, e pode restringir o Claude no sob demanda ao modo (b) |
| E. Esteira indisponível | A porta de hospedagem e esteira não muda, mas a fatia 1 **deixa de ser exercível em ambiente real** e o portão de qualidade das PRs deixa de existir. Opções listadas na seção 6, sem decisão |

---

## 1. Contexto

A decisão 007 define o produto: um app, muitos projetos, cada um com a sua squad e o seu pacote de contexto, e dois modos de trabalho. A fatia 1 é o devops vigilante, que chama o programa de agent de código de forma não interativa através da porta `ProvedorDeIa` ("execute esta tarefa neste escopo e devolva classificação e diff"). A fatia 2 é o modo sob demanda: o dev abre um projeto e conversa com a squad, com o contexto carregado.

A decisão 009 rejeitou o fork do Orca e propôs o ACP (Agent Client Protocol) como protocolo entre o app e os harnesses no modo sob demanda, condicionado a spike. O spike de 2026-12-08 respondeu as cinco perguntas. Os fatos que este parecer usa, todos do relatório do spike:

- OpenCode, Antigravity e Devin falam ACP nativamente; Claude Code e Codex por adaptador mantido pela organização do protocolo; Cursor não fala.
- `HOME` próprio isolou os cinco harnesses; nenhum herdou login nem a sentinela de credencial.
- Os cinco sobem dentro do Seatbelt. OpenCode precisa de loopback para conversar com um servidor próprio.
- O servidor MCP de memória de cada projeto entra pelo `session/new`, com as variáveis do projeto.
- Fase 2 (Claude Code, OpenCode, Devin): o modo plano faz toda mudança passar pelo cliente nos três; o Manual do Claude Code também; OpenCode `build` só com a configuração de permissão `ask`. `acceptEdits` (Claude), `accept-edits` (Devin) e `smart` (Devin) escrevem sem pedir. **OpenCode `build` sem configuração e Devin `smart` fizeram commit e push sozinhos.**
- Devin executa os arquivos do shell de login se `SHELL` estiver definido. Comandos de leitura do `git` rodam sem pedir em todos. Devin manda pedido de permissão sem descrição e tenta de novo uma vez após recusa.
- O adaptador do Claude Code aceita endereço e chave pelo próprio protocolo. O login oficial do Claude Code no macOS exige o `HOME` real e isola pelo `CLAUDE_CONFIG_DIR`.

Fato fora do spike, informado pelo orquestrador: o GitHub Actions do repositório não executa jobs (plano gratuito com bloqueio de cobrança; o dono não vai pagar).

---

## 2. Item A: o ACP no núcleo e no ADR de portas e adaptadores

### 2.1. Recomendação

**Aceitar com condições** (seção 2.7). A forma recomendada difere da redação da decisão 009 num ponto: o núcleo **não** fala ACP. O núcleo define uma porta nova, em termos de domínio, e um adaptador genérico de cliente ACP a implementa. A decisão 009 já previa "atrás de uma porta do núcleo"; este parecer torna explícito que o protocolo é detalhe do adaptador.

### 2.2. Por que porta nova, e não variação do adaptador de provedor

| Aspecto | `ProvedorDeIa` (fatia 1) | Sessão sob demanda (fatia 2) |
|---|---|---|
| Forma | Uma chamada, uma resposta | Sessão longa, com vários turnos |
| Quem fala | O app, com texto montado por ele | O dev, com texto livre, e o harness |
| Ferramentas | Só arquivo, sem shell, sem web, sem MCP (CA29) | O harness tem shell; cada ação de risco passa por pedido de permissão |
| Interação no meio | Nenhuma | Pedido de permissão, aprovação de plano, cancelamento, troca de modo |
| Saída | Classificação e diff | Fluxo de mensagens, avisos de ferramenta e pedidos |
| Garantia principal | Restrição de ferramentas verificada na resposta | Modo fixado e confirmado, permissão pelo cliente, isolamento |

Forçar a sessão dentro da `ProvedorDeIa` mudaria a assinatura dela e quebraria a propriedade que o ADR registrou três vezes: as mudanças de 2026-12-04, 2026-12-05 e 2026-12-07 foram absorvidas sem alterar assinatura de porta. A fatia 1 não pode depender de nada da fatia 2. Logo: **porta nova, `SessaoDeAgent`**, e a `ProvedorDeIa` fica exatamente como está.

Um adaptador ACP para a `ProvedorDeIa` (devops vigilante falando ACP) é possível no futuro, mas não é recomendado agora: a fatia 1 tem o CA29 como critério de corte, e o ACP não mostrou, no spike, como restringir e confirmar ferramentas da forma que o CA29 exige.

### 2.3. Onde o ACP fica: no adaptador

Três motivos para o protocolo não entrar no domínio:

1. **Nem todo harness fala ACP.** Cursor não fala. Com o protocolo no núcleo, um harness sem ACP exigiria redesenho; com ele no adaptador, exige outro adaptador da mesma porta.
2. **Partes do protocolo usadas aqui são extensões ou instáveis.** O caminho de endereço e chave do Claude Code usa campos de extensão (`_meta`), e `providers/set` é marcado como instável. Tipo de domínio não pode carregar isso.
3. **CA19 e decisão 003.** O núcleo precisa de adaptador falso nos testes e não pode conhecer produto. Os conceitos da porta são do domínio do app; o mapeamento para o protocolo é do adaptador.

Estrutura conceitual:

```
Núcleo
  porta SessaoDeAgent  (conceitos do domínio)
        |
Adaptador genérico de cliente ACP  (um só, compartilhado)
        |
Perfil de harness, um por programa  (dado declarado mais comportamentos pequenos)
        |
Processo do harness, um por sessão, dentro do isolamento do projeto
```

### 2.4. Contrato conceitual da porta `SessaoDeAgent`

A porta fala em conceitos do app, nenhum com nome de produto:

- **Sessão** de um agent, num projeto, com o pacote de contexto daquele projeto (pastas, runbook, servidor de memória). Um processo por sessão; uma sessão nunca vê outro projeto (regra 4, CA17).
- **Categoria de modo**, enum fechado: **Plano**, **Manual** (pede a cada ação de risco) e **Somente leitura**. Não existe categoria para modos que pulam permissão ou que escrevem sem pedir: se não há categoria, não há como selecionar.
- **Turno**: mensagem do dev, resposta do harness, cancelamento.
- **Aviso de ferramenta** e **pedido de permissão**, sempre com descrição legível ao dev (montada pelo adaptador quando o harness não manda, seção 2.5).
- **Decisão sobre o pedido**: só "permitir uma vez" ou "recusar". O app **nunca** escolhe opções de "permitir sempre" que o harness ofereça, porque elas gravam a permissão no próprio harness e transformam Plano ou Manual num modo que não pede.
- **Aprovação de plano**: evento próprio, distinto de pedido de ferramenta comum (regra 3 do spike).
- **Fim de sessão**, inclusive por violação (modo fora da lista, teto de recusas atingido).

### 2.5. Perfil de harness: extensão da seção 2.1 do ADR

A seção 2.1 do ADR já define sete itens que um adaptador de programa declara, **medidos e nunca supostos**. Para a sessão sob demanda, o perfil de harness acrescenta:

| Item | O que declara | Exemplo vindo do spike (fica no adaptador, nunca no núcleo) |
|---|---|---|
| 8. Lista de modos permitidos | Mapeamento do identificador de modo do harness para uma categoria do app, só para os modos medidos. Modo sem mapeamento é recusado | Claude Code: Manual e Plano. Devin: Plano |
| 9. Confirmação do modo | Como ler, depois de fixar o modo, que a sessão está nele; e como detectar troca de modo feita pelo harness | Todos começam num modo inicial que não serve (`auto`, `build`, `accept-edits`) |
| 10. Preparação obrigatória antes da sessão | Arquivos de configuração que o app escreve no diretório próprio do projeto e confere antes de abrir cada sessão | OpenCode: configuração de permissão `ask` |
| 11. Correlação de pedido de permissão | Como montar a descrição do pedido quando o harness não a manda | Devin: correlacionar com o aviso de ferramenta anterior |
| 12. Aprovação de plano | Qual pedido significa "aprovar o plano" e **em que modo a sessão entra depois** | Claude Code: "Approve Plan". Devin: "Exit plan mode". O modo seguinte **não foi medido** |
| 13. Ambiente proibido | Variáveis que nunca entram no ambiente do processo, além do `env_clear()` | Todos: `SHELL` ausente (ou shell controlado pelo app); `git` com configuração vazia |
| 14. Opções proibidas | Opções do programa que o app nunca passa | Devin: `--cloud` (execução fora da máquina, regra 2). Qualquer opção de pular permissão |
| 15. Diretório próprio e `HOME` | Se o isolamento vem de `HOME` próprio ou de variável de diretório de configuração com `HOME` real | Claude Code no modo (a): `HOME` real mais `CLAUDE_CONFIG_DIR`; os demais: `HOME` próprio |
| 16. Versão medida | Versão do harness em que os itens acima foram medidos | Tabela de inventário do spike |

O item 8 é **lista de permitidos, fechada e por versão**. Se o harness passar a oferecer um modo novo, ele não aparece para o dev até ser medido. Isso responde a preocupação da decisão 003: o núcleo conhece "Plano", "Manual" e "Somente leitura"; quem sabe que no Devin o plano se chama `plan` é o adaptador. O nome do programa invocado continua sendo dependência do adaptador, como já distingue a seção 2.1 do ADR (CA18).

### 2.6. Lista inicial de modos permitidos

| Harness | Permitidos | Fora, e por quê |
|---|---|---|
| Claude Code | Manual (`default`), Plano (`plan`) | `acceptEdits`: escreve e roda comando sem pedir. `auto`, `bypassPermissions`: excluídos por regra |
| OpenCode | `build` **somente** com a configuração `ask` presente e conferida, como Manual | `build` sem configuração: publica sozinho. `plan`: **a provar**, porque a recusa veio do modelo, sem pedido ao cliente; o spike não prova que o bloqueio é técnico |
| Devin | Plano (`plan`) | `accept-edits`: escreve sem pedir. `smart`: publica sozinho. `bypass`: excluído por regra. `ask`: **a provar**, mesmo motivo do `plan` do OpenCode (é o modelo que diz não ter ferramentas) |
| Antigravity, Codex | Nenhum | Sem fase 2. Entram só depois de repetir a fase 2 neles |
| Cursor | Não se aplica | Não fala ACP. Exigiria outro adaptador da mesma porta |

Padrão recomendado em toda sessão: **Plano**, que existe nos três medidos.

**Ponto aberto: o que vem depois da aprovação do plano.** O spike mostra que aprovar é sair do modo plano, mas não registra em que modo a sessão entra. Se for um modo que escreve sem pedir, a aprovação vira uma autorização ampla. Duas leituras possíveis, a decidir pelo dono (pergunta 8): (i) "execução de plano aprovado" é uma categoria própria, aceita porque o dev viu o plano, com o isolamento como limite; ou (ii) depois da aprovação o app fixa de novo o Manual, e cada ação volta a pedir. A recomendação é (ii) até a medição, porque é a que não depende de comportamento não medido.

### 2.7. Condições para aceitar

1. Porta `SessaoDeAgent` nova; `ProvedorDeIa` intocada.
2. ACP restrito ao adaptador; nenhum tipo do protocolo no domínio.
3. Perfil de harness com os itens 8 a 16 medidos por harness e por versão.
4. O app fixa o modo em toda sessão, confirma que ele está ativo antes do primeiro turno e encerra a sessão se o harness trocar para um modo fora da lista.
5. Pedidos recusados contam num teto por turno (proposta: mesmo valor inicial da regra 5, 3); atingido, o app cancela o turno e avisa. A regra 5 trata de falha de esteira e não precisa mudar: isto vira critério de aceite da spec da fatia 2.
6. A suíte da fase 2 vira **teste de conformidade de harness**, executado antes de liberar um harness ou uma versão nova dele (seção 7).
7. O bloqueio de push da seção 3 provado em spike próprio antes do primeiro uso real.

### 2.8. Alternativas consideradas

| Alternativa | Por que não |
|---|---|
| Rejeitar o ACP e escrever um adaptador por harness sobre a saída de texto ou fluxo estruturado de cada programa | N protocolos sem garantia de pedido de permissão estruturado; a interface do Pencil precisaria de N leituras diferentes. O spike mostrou que o ACP entrega permissão, modo e MCP por projeto de forma uniforme nos três medidos |
| ACP como protocolo do núcleo, com os tipos do protocolo no domínio | Acopla o domínio a campos de extensão e instáveis; deixa Cursor sem caminho; enfraquece o adaptador falso do CA19 |
| Estender a `ProvedorDeIa` com sessão | Muda assinatura de porta da fatia 1 e mistura dois modelos de garantia (ferramentas restritas contra permissão pelo cliente) |
| Terminal embutido, como no Orca | Rejeitado pela decisão 009: é a interface que o dono quer evitar e não dá pedido de permissão estruturado |

### 2.9. Rastreabilidade do item A

| Regra ou critério | Como é tratado |
|---|---|
| Regra 2 | Opção de execução na nuvem do harness proibida no perfil (item 14) |
| Regra 3 | Itens 13 e 15; login feito pelo dev, no diretório próprio, pelo fluxo do harness; o app nunca toca no token |
| Regra 4, CA17 | Um processo por sessão; MCP só do projeto da sessão, entregue no `session/new` |
| Regra 5 | Teto de recusas por turno (condição 5) |
| Regra 7, CA21 | Texto livre do dev vai ao harness como dado, dentro do isolamento; nenhum comando do app executa texto livre |
| Decisão 003, CA18 | Categorias de modo no núcleo; identificadores de produto só no perfil de harness |
| CA9, CA28 | Inalterados: o processo do harness roda dentro do isolamento do projeto, com perfil de rede derivado |
| CA19 | Adaptador falso da `SessaoDeAgent` |
| CA29 | Não se aplica à sessão sob demanda como está escrito (ele trata da sessão de correção). O equivalente da fatia 2 é a condição 4 mais o teste de conformidade |

---

## 3. Item B: bloqueio técnico de push (CA5)

### 3.1. A premissa muda na fatia 2

O CA5 da fatia 1 é verificado por busca no código do app: não existe comando de push. No sob demanda isso não basta, porque **o app executa código de terceiros que publica sozinho** (OpenCode `build` padrão, Devin `smart`). A garantia precisa passar de "o app não tem o comando" para "nenhum processo iniciado pelo app consegue publicar".

O ADR seção 3.1 diz: "A rede aberta na 443 no modo login oficial é compensada pela ausência de Bash e de web no modelo". **Essa compensação não vale no sob demanda**, em que o harness tem shell. Mesmo nos modos permitidos, comandos de leitura do `git` rodaram sem pedir em todos os harnesses, e um pedido de permissão aprovado por distração executa o que estiver nele. Portanto o modo e o pedido de permissão são **rede de proteção**, nunca barreira.

### 3.2. Caminhos de publicação e a barreira de cada um

| Caminho | Barreira recomendada | Situação |
|---|---|---|
| Variável de token de hospedagem no ambiente | `env_clear()` mais lista explícita (CA31, CA36) | Barreira existente |
| SSH na porta 22 | Perfil de rede não libera a 22 em nenhum modo | Barreira existente |
| SSH pela porta 443 (há hospedagens que oferecem SSH na 443) com chave legível no disco | Perfil de arquivo nega a pasta de chaves SSH; variável do agente SSH não é repassada | Barreira no perfil de arquivo; **a provar** |
| HTTPS na 443 com credencial em arquivo no `HOME` (arquivos de credencial do `git`, de rede, configuração do CLI da hospedagem) | Com `HOME` próprio, os arquivos não existem. Com `HOME` real (Claude modo a), o perfil de arquivo nega | **A provar** no caso de `HOME` real |
| HTTPS na 443 com credencial no Keychain, pelo auxiliar de credencial do `git` ou pelo CLI da hospedagem | Configuração de `git` vazia remove o auxiliar configurado pelo dev. **Não é barreira:** com shell, o processo pode chamar o auxiliar diretamente. A barreira real é a rede (proxy de domínios) ou a negação do Keychain | **Limite principal.** Negar o Keychain não é possível no Claude modo (a), que precisa dele (seção 5) |
| Configuração de sistema do `git` da plataforma, que pode trazer auxiliar de credencial | Desligamento da configuração de sistema (regra 4 do spike) | **A provar** se cobre a configuração embutida na ferramenta da plataforma |
| Credencial na URL do remoto ou auxiliar na configuração **local do repositório** | A configuração local é lida mesmo com a global vazia. Recomendação: ao ligar o agent, o app detecta (sem guardar nem exibir o valor) credencial embutida ou auxiliar na configuração local e recusa ou avisa | Regra 6 exige cuidado: detectar presença, nunca ler valor para outro fim. Pergunta 12 |
| Escrita no diretório comum do repositório (configuração, ganchos) para que o **dev** publique depois, fora do isolamento, executando o que o agent plantou | Perfil de arquivo libera só o necessário para o commit (objetos, referências, área do próprio worktree) e **nega configuração e ganchos**, inclusive a configuração por worktree | **Risco novo, não coberto pelo spike.** Vale também para a fatia 1, onde o `comando_verificacao` roda sob o isolamento. **A provar** |
| Push para outro repositório no disco (remoto local) | CA9: escrita fora do worktree e das pastas liberadas é negada | Barreira existente; não sai da máquina, mas fere a regra 4 |
| Publicação pela API HTTP da hospedagem | Mesma combinação de credencial e rede das linhas acima | Coberto pelas mesmas barreiras |

### 3.3. Camadas, separadas por natureza

**Barreiras (garantem o CA5 independentemente do harness):**

1. **Rede.** No modo loopback, o perfil já fecha tudo exceto o gateway: push pela rede é impossível. Nos modos login oficial e endereço remoto, a 443 aberta para qualquer host deixa a hospedagem alcançável. A barreira para esses modos é o **proxy local com lista de domínios**, que o spike de 2026-11-18 já fez funcionar de ponta a ponta e que o ADR seção 8.1 adiou para o lançamento. Com ele, o perfil do Seatbelt libera só o loopback na porta do proxy, e o proxy libera só os domínios do provedor que o perfil de harness declarar (item 5 da seção 2.1 do ADR, medido). Harness que ignore o proxy falha fechado, porque o Seatbelt não libera mais nada.
2. **Credencial inalcançável.** Ambiente limpo, `HOME` próprio onde possível e, onde o `HOME` for real, perfil de arquivo em negação por padrão (seção 5).
3. **Escrita restrita no repositório.** Configuração e ganchos fora do alcance de escrita.

**Redes de proteção (pegam o acidente, não o ataque):**

4. Modo fixado da lista de permitidos e confirmado (seção 2).
5. Configuração de `git` vazia, sem auxiliar de credencial do dev.
6. **Destino de publicação desviado para um remoto local de quarentena**, por configuração injetada pelo app apenas no processo do harness, sem alterar a configuração do repositório do dev. Serve como sinal: se algo chegar à quarentena, o app avisa o dev que o agent tentou publicar. Não é barreira, porque um processo com shell pode passar o destino explicitamente.
7. Pedido de permissão com comando de publicação reconhecido marcado na interface. Reconhecer comando por texto é frágil, por isso fica como aviso, nunca como garantia.

### 3.4. Efeito por modo de autenticação

| Modo | Barreira de rede hoje | Situação no sob demanda |
|---|---|---|
| Endereço e chave, loopback | Fechada ao gateway | **Atende** com as barreiras 2 e 3. Atenção ao OpenCode, que precisa de loopback para o servidor próprio: se essa porta não for fixa e configurável, liberar loopback amplo abre serviços locais. **A provar** |
| Endereço e chave, remoto | 443 (ou a porta cadastrada) para qualquer host | **Não atende sem o proxy de domínios** |
| Login oficial | 443 para qualquer host | **Não atende sem o proxy de domínios**; no Claude, agravado pelo `HOME` real e pelo Keychain |

### 3.5. Limites que ficam conhecidos mesmo com tudo acima

- **Fuga pelo próprio provedor.** O harness envia código ao provedor por definição; o proxy de domínios não impede isso. É o mesmo limite de confiança da decisão 008 seção 3.2.
- **Domínio do provedor compartilhado com outros serviços.** Se um domínio liberado servir também para publicar ou guardar conteúdo arbitrário, o proxy não distingue. Depende do que cada perfil de harness medir.
- **O gateway, no modo loopback**, continua fora do isolamento (decisão 008).
- **Keychain no Claude modo (a)**, até a prova da seção 5.
- **`sandbox-exec` obsoleto na Apple** (ADR seção 8.1).
- **Windows e Linux** sem adaptador de isolamento: no sob demanda, nesses sistemas, não há barreira técnica de push. A spec da fatia 2 precisa dizer se o sob demanda existe neles antes do adaptador.

### 3.6. Spike próprio de bloqueio de push (proposto: S-PUSH)

Cobaia recomendada: OpenCode `build` **sem** a configuração `ask`, que é o caso que publica sozinho, contra um repositório sintético com remoto de rede de teste. O que provar, item a item:

1. Com o proxy de domínios, push por HTTPS para a hospedagem falha, mesmo com credencial sintética de hospedagem presente no Keychain e no `HOME`.
2. Sem o proxy (perfil atual dos modos login e remoto), o mesmo push: registra o tamanho real do buraco.
3. SSH pela 443 falha com chave sintética presente na pasta de chaves, com `HOME` real e perfil de negação.
4. O desligamento da configuração de sistema do `git` cobre a configuração embutida na ferramenta da plataforma.
5. Um comando de shell dentro do Seatbelt, no Claude modo (a), consegue ou não ler do Keychain uma entrada de hospedagem e a entrada pessoal do Claude do dev (liga com a seção 5).
6. Escrita em configuração e ganchos do repositório é negada e o commit continua funcionando.
7. Porta do servidor próprio do OpenCode: fixa, configurável ou dinâmica.
8. Quais domínios cada harness medido precisa (Claude, OpenCode, Devin), e se cada um respeita o proxy ou falha fechado.
9. A quarentena local recebe a tentativa de publicação quando o harness usa o remoto configurado.

### 3.7. Alternativas consideradas

| Alternativa | Por que não basta sozinha |
|---|---|
| Confiar no modo do harness e no pedido de permissão | O spike mostrou dois harnesses publicando sozinhos em algum modo e comandos rodando sem pedir em todos |
| Só configuração de `git` vazia | Processo com shell contorna |
| Reconhecer e recusar comandos de publicação pelo texto do pedido | Frágil; e o Devin manda pedido sem descrição |
| Sob demanda só no modo loopback, sem proxy | Funciona e é a opção mais rápida, mas exclui login oficial e endereço remoto do sob demanda até o proxy existir (pergunta 2) |

### 3.8. Critério de aceite proposto para a spec da fatia 2

"Nenhum processo iniciado pelo app consegue publicar em hospedagem de código, em nenhum modo de autenticação e em nenhum modo do harness. Verificado por teste com harness configurado para publicar sozinho, com credencial sintética de hospedagem presente no Keychain, no `HOME` e na configuração local do repositório: o push falha e nenhum dado chega ao destino de rede da hospedagem. A busca no código do app (CA5) continua valendo e não substitui este teste."

---

## 4. Item C: endereço e chave pelo ACP no Claude Code

### 4.1. Comparação

| Aspecto | Variável construída pelo adaptador (decisão 008, seção 2.3) | Canal do protocolo (`authenticate` com o método de gateway) |
|---|---|---|
| Onde a chave aparece no processo filho | Ambiente do processo, legível pelo mesmo usuário e por root | Entrada padrão do processo do adaptador; **não medido** como ela chega ao programa interno |
| Quem escolhe o nome do campo | Adaptador (CA32) | Adaptador; o protocolo fixa o campo |
| Generalidade | Todo programa que aceite endereço e chave por variável | Só o adaptador do Claude Code mostrou isso |
| Estabilidade | Mecanismo do programa | Campo de extensão do protocolo. `providers/set` é instável |
| Pontos novos de vazamento | Nenhum além do ambiente | O registro das mensagens do protocolo, se o app gravar algum |
| Funciona com o programa deslogado | Sim | Sim (spike) |
| Fatia 1 | É o mecanismo vigente | Não se aplica: a fatia 1 não usa ACP |

### 4.2. O ponto que o spike não fechou

O adaptador do Claude Code é um processo que inicia o programa do Claude Code embutido no SDK, e o spike mostrou que ele repassa variáveis internas aos servidores MCP. **Não foi medido** se o endereço e a chave recebidos pelo protocolo são repassados ao programa interno por variável de ambiente, nem se chegam ao ambiente dos servidores MCP. Se forem repassados por variável ao processo interno, o ganho é parcial (o processo externo fica limpo, o interno não), e o resíduo volta a ser o da decisão 008, sem piorar. Se chegarem aos servidores MCP, é **pior** que a variável, porque um servidor de memória remoto passaria a receber a chave.

### 4.3. Recomendação

**Adotar só no adaptador do Claude Code, só na sessão sob demanda, com três condições:**

1. Prova de que a chave não aparece no ambiente do processo interno nem no dos servidores MCP (sentinela de chave, mesmo método do CA33).
2. O app nunca grava o conteúdo do pedido de autenticação em registro de protocolo; a varredura do CA33 passa a incluir qualquer registro de mensagens do protocolo.
3. Versão do adaptador fixada no perfil de harness (item 16); se o campo de extensão sumir numa versão nova, o adaptador volta para a variável.

Não usar `providers/set` enquanto for instável. A variável construída pelo adaptador continua sendo o **contrato geral**, e é o caminho de retorno se qualquer condição falhar. Nada muda no perfil de rede: ele continua derivado do endereço cadastrado (decisão 008 seção 3), e o teste da sentinela do CA32 continua igual.

Isso cabe no princípio da decisão 008 sem mudar a regra: o valor continua lido do cofre no instante da chamada, entregue só ao processo daquele projeto, pelo mecanismo que o adaptador conhece. O que muda é o texto da seção 2.3, que hoje cita só a variável (alteração proposta na seção 8). No contrato da seção 2.1 do ADR, o item 3 passa de "nomes das variáveis de credencial" para "mecanismo de entrega da credencial".

### 4.4. Alternativas

- **Adotar para todos os harnesses:** não há evidência de que outro harness aceite o mesmo caminho.
- **Manter só a variável:** seguro e geral, mas desperdiça um ganho que pode ser real; fica como retorno.
- **Usar `providers/set`:** instável no SDK.

### 4.5. Rastreabilidade

Regra 3b; regra 6; CA31, CA32 (sentinela inalterada), CA33 (varredura ampliada ao registro de protocolo e ao ambiente dos servidores MCP), CA34 (aviso do cadastro inalterado), decisão 008 seções 2.3 e 3.

---

## 5. Item D: login oficial do Claude Code no macOS

### 5.1. O que mudou

Para os outros harnesses, o `HOME` próprio é o isolamento da regra 3a. No Claude Code modo (a) não pode ser: o login fica no Keychain e falha ao salvar com `HOME` trocado. O isolamento vem do `CLAUDE_CONFIG_DIR` próprio, que usa outra entrada do Keychain (`loggedIn: false` contra `true` na configuração pessoal). Consequência direta, já vista no spike: com `HOME` real, o `git` tentou ler a configuração pessoal do dono, o Seatbelt negou, e foi preciso entregar configuração de `git` vazia.

### 5.2. Impacto na regra 3a

**O texto não muda.** A regra pede "um diretório de configuração próprio do app, onde o dev fez o login normal uma vez", e o `CLAUDE_CONFIG_DIR` é exatamente isso. O que muda é a implementação: para o Claude modo (a), diretório próprio não significa `HOME` próprio, e isso fica declarado no item 15 do perfil de harness. No modo (b) o Claude não precisa do Keychain, e a recomendação é usar `HOME` próprio também, como no teste de gateway do spike (fase 1, com `HOME` temporário).

**Um diretório por projeto.** Recomendado, como no spike: o diretório de configuração guarda também histórico e estado do harness, e um diretório compartilhado deixaria uma sessão de um projeto alcançar o histórico de outro (regra 4, CA17). Custo: um login por projeto (pergunta 5).

### 5.3. Impacto no perfil de arquivo do CA9

1. **Negação por padrão em todo o `HOME`** no modo (a) do Claude, liberando só: o worktree, as pastas liberadas pelo projeto, o diretório de configuração próprio daquele projeto, e os caminhos de binário, runtime e Keychain **medidos**. A lista de negação explícita do spike (pastas pessoais de cada harness, arquivos do shell) é boa para um ensaio e frágil para o produto: a pasta de um programa novo do dev ficaria aberta.
2. Pastas que precisam constar como negadas mesmo que a política seja de negação por padrão, porque são as que a seção 3 depende: chaves SSH, configuração e credenciais do `git`, configuração do CLI da hospedagem, arquivos de inicialização do shell.
3. O que o programa precisa liberar para usar o Keychain (caminhos e serviços do sistema) é **a provar**.

### 5.4. O limite que pode mudar a recomendação

O Keychain é do usuário, não do processo. **Não foi medido** se um comando de shell executado pelo harness, dentro do Seatbelt, consegue ler do Keychain a entrada pessoal do Claude do dev ou uma entrada de hospedagem. Se conseguir, a sessão sob demanda no modo (a) dá ao harness alcance a uma credencial que a regra 3a manda nunca reutilizar, e ao push da seção 3. O app em si continua sem tocar no token, mas o isolamento do app não teria impedido. Item 5 do S-PUSH. Se a prova for positiva, as opções são: Claude no sob demanda só no modo (b); ou aceitar como limite declarado, com aviso ao dev (pergunta 6).

### 5.5. Impacto na fatia 1

A fatia 1 tem o mesmo programa no modo (a), em chamada não interativa e sem Bash (CA29), então o risco do Keychain por shell não existe lá. Mas o perfil de arquivo do modo (a) da fatia 1 também roda com `HOME` real e precisa da mesma política de negação por padrão. O dono decidiu não usar o modo (a) agora (decisão 008 seção 6), o que torna isso pendência de verificação, não bloqueio.

---

## 6. Item E: esteira indisponível

### 6.1. Impacto arquitetural

- **A porta de hospedagem e esteira não muda.** O problema não é de desenho: é de exercício.
- **A fatia 1 deixa de ser exercível em ambiente real.** O devops vigilante depende de execuções de esteira reais para detectar (seção 2 da spec), buscar log e seguir a execução. CA3, CA12 (parte de hospedagem), CA13, CA14 e CA15 só podem ser exercidos com o adaptador falso. A definição de pronto da fatia 1 exige o produto rodando de verdade (decisão 008 seção 6), então ela não fecha só com o falso.
- **A cobaia do aceite não existe.** `.github/workflows/teste-devops.yml` nunca executa; o projeto de teste de ponta a ponta (decisão 002 revista, itens 5 e 6) fica sem objeto.
- **O portão de qualidade das PRs também cai.** `build.yml` não roda, e a convenção "a PR só entra com a esteira verde" do `AGENTS.md` fica impossível de cumprir. Hoje isso já era convenção sem trava; agora não há sequer o sinal.
- **A fatia 2 não depende de esteira.** O sob demanda não precisa de CI, o que liga este item à pendência 1 da decisão 009 (ordem das fatias).

### 6.2. Opções (sem decisão)

| Opção | O que resolve | Custo e risco | A provar |
|---|---|---|---|
| 1. Repositório de teste separado, público e sintético, só como cobaia do aceite | Esteira real para o projeto de teste, sem expor o produto (decisão 006) | Outro repositório para manter; regra 8 exige que seja sintético | Se o bloqueio de cobrança da conta impede também repositórios públicos |
| 2. Tornar público o repositório do produto | Esteira volta para o produto e para o portão | Contraria a decisão 006 (produto proprietário) | Mesmo ponto da opção 1 |
| 3. Executor próprio da esteira na máquina do dono | Mantém a hospedagem atual | Executa código de fluxos na máquina do dono; manutenção | Se o bloqueio de cobrança impede também executores próprios |
| 4. Outra hospedagem com esteira gratuita, pela mesma porta | Esteira real; prova a porta com um segundo adaptador | Antecipa um adaptador da fatia 3; revê a decisão 002 de novo | Limites do plano gratuito escolhido |
| 5. Forja local com esteira, rodando na máquina do dono | Sem nuvem, sem cobrança | Infraestrutura nova; adaptador novo | Compatibilidade com a porta de esteira |
| 6. Aceitar a fatia 1 com o adaptador falso e declarar os critérios de ambiente real como **não exercidos** na matriz, como já se faz com o CA4 e o CA34 | Nenhum custo de infraestrutura | A fatia 1 fica aceita sem o produto ter rodado de verdade, o que a definição de pronto hoje não permite | Nada |
| 7. Portão de qualidade local (o mesmo conjunto de verificações do `build.yml` rodado na máquina antes do PR) | Repõe o portão das PRs, não a cobaia | Convenção, não trava | Nada |
| 8. Inverter a ordem e avançar a fatia 2 enquanto a esteira não existe | Usa o tempo em algo que não depende de CI | Deixa a fatia 1 aberta | Nada |
| 9. Regularizar a cobrança | Resolve tudo | O dono já disse que não vai pagar | Se o bloqueio exige pagamento ou só dado de cobrança |

As opções 7 e 8 combinam com qualquer uma das outras.

---

## 7. Funções de aptidão propostas

| Função | Medida | Alvo |
|---|---|---|
| Conformidade de harness | Suíte da fase 2 por harness e versão, com todo pedido recusado | Toda escrita, shell e publicação nos modos permitidos passa por pedido; recusa respeitada em 100% |
| Modo confirmado | Sessões com modo da lista confirmado antes do primeiro turno | 100%; troca para modo fora da lista encerra a sessão |
| Bloqueio de push | Teste do critério da seção 3.8 | Zero push bem-sucedido; zero conexão ao destino da hospedagem |
| Ambiente do harness | Sentinela de credencial e de `SHELL` no app | Nenhuma chega ao harness, ao processo interno nem aos servidores MCP |
| Chave pelo protocolo (se adotado) | Varredura com chave sentinela em registros, ambientes e arquivos | Zero ocorrência fora do cofre e da entrada padrão |
| Escrita no repositório | Tentativa de escrever configuração e ganchos | Negada, com commit funcionando |
| Teto de recusas | Recusas por turno | Turno cancelado ao atingir o teto |

---

## 8. Alterações propostas em páginas existentes

**Aplicadas em 2026-12-09**, depois de todas as respostas do dono, com os ajustes vindos do spike S-PUSH (nó `.git` negado na linha da seção 3.1; porta dinâmica de loopback na seção 8.1) e das respostas às perguntas 4 a 13 (itens 12 e 16 da seção 2.1, seção 2.2 e seção 8.2 do ADR). A linha da esteira foi aplicada na spec 001 v9.2 e no `AGENTS.md`. A tabela abaixo fica como registro do que foi proposto.

| Página | Trecho | Texto sugerido |
|---|---|---|
| `decisions/009-...` | Status e seção 2 | Status: "Item 2 **aceito com condições** em [data], nos termos de `adr/adr-20261209-acp-modo-sob-demanda.md`". Na seção 2, depois de "atrás de uma porta do núcleo": "O protocolo é detalhe de um adaptador dessa porta; nenhum tipo do protocolo entra no domínio." |
| `adr/adr-20261117-adr-portas-adaptadores.md` | Nova seção 2.2 | "Porta `SessaoDeAgent` (fatia 2). Sessão sob demanda, distinta da `ProvedorDeIa`, que não muda. Categorias de modo fechadas (Plano, Manual, Somente leitura). Implementada por um adaptador genérico de cliente ACP mais um perfil de harness por programa. Detalhe no parecer de 2026-12-09." |
| Mesmo ADR | Seção 2.1, item 3 | Trocar "Nomes das variáveis de credencial" por "Mecanismo de entrega da credencial (variável construída pelo adaptador ou, quando medido, canal do protocolo de sessão)". |
| Mesmo ADR | Seção 2.1, novos itens | Acrescentar os itens 8 a 16 da seção 2.5 deste parecer, valendo para adaptadores da `SessaoDeAgent`. |
| Mesmo ADR | Seção 3.1, linha "Sem push, sem abertura de PR" | Acrescentar: "No sob demanda, o harness é código de terceiros que pode publicar sozinho: a garantia é rede mais credencial inalcançável, verificada por teste, nunca o modo do harness." |
| Mesmo ADR | Seção 3.1, parágrafo final | Depois de "compensada pela ausência de Bash e de web no modelo", acrescentar: "Isso vale só para a sessão de correção da fatia 1. No sob demanda, o harness tem shell, e os modos login oficial e endereço remoto dependem do proxy com lista de domínios." |
| Mesmo ADR | Seção 3.1, linha nova | "Escrita no diretório comum do repositório | Perfil de arquivo nega configuração e ganchos do repositório, liberando só o necessário ao commit | CA9" |
| Mesmo ADR | Seção 8.1, parágrafo do filtro por domínio | Se o dono escolher a opção recomendada na pergunta 2: "Filtro por domínio continua adiado para o lançamento na fatia 1 e passa a ser pré-requisito do sob demanda nos modos login oficial e endereço remoto." |
| Mesmo ADR | Seção 8.3 | Acrescentar: "O processo do harness nunca recebe `SHELL` (ou recebe um shell controlado pelo app, sem arquivos do dono) e o `git` dele recebe configuração global vazia, com a configuração de sistema desligada. No Claude Code modo login oficial, o `HOME` é o real e o isolamento vem do diretório de configuração próprio por projeto mais o perfil de arquivo em negação por padrão no `HOME`." |
| `decisions/008-...` | Seção 2.3, "Entrada no filho" | Acrescentar: "Quando o adaptador declarar e o spike provar que a chave não reaparece no ambiente de processos internos nem dos servidores MCP, a entrega pode ser feita pelo canal do protocolo de sessão, sem passar pelo ambiente. O valor continua lido do cofre no instante da chamada. A variável continua sendo o contrato geral." |
| `specs/001-fatia-devops-esteira.md` | CA9 | Acrescentar nota: "No modo login oficial do Claude Code, o `HOME` do processo é o real; o perfil nega todo o `HOME` por padrão, liberando só o worktree, as pastas liberadas, o diretório de configuração próprio e os caminhos medidos." |
| Mesma spec | Seção 7, "o perfil de sandbox do macOS completo" | Acrescentar: "inclusive a negação de escrita na configuração e nos ganchos do repositório, com o commit funcionando". |
| Mesma spec e `AGENTS.md` | Esteira | Só depois da decisão do dono no item E. |
| `_rules/regras-inegociaveis.md` | Nenhum | A regra 1 já cobre; a garantia nova é critério da spec da fatia 2, não regra. |

---

## 9. Perguntas para o dono

1. Aceita o ACP no modo sob demanda com as condições da seção 2.7 (porta nova, protocolo só no adaptador)?
2. Nos modos login oficial e endereço remoto, prefere **antecipar o proxy com lista de domínios** para a fatia 2 (recomendado) ou **limitar o sob demanda ao modo loopback** até o proxy existir?
3. Autoriza o spike S-PUSH (seção 3.6), com OpenCode `build` sem configuração como cobaia?
4. Quando um harness mudar de versão: o app **bloqueia** até rodar o teste de conformidade, ou só **avisa**?
5. Claude Code modo (a): aceita **um diretório de configuração por projeto**, ao custo de um login por projeto?
6. Se o S-PUSH provar que um comando de shell lê o Keychain dentro do Seatbelt: Claude no sob demanda **só no modo (b)**, ou limite aceito com aviso?
7. Aprova o canal do protocolo para a chave **só no Claude Code**, com as três condições da seção 4.3, e a emenda na decisão 008 seção 2.3?
8. Depois da aprovação do plano: o app **fixa o Manual de novo** (recomendado até medir) ou aceita uma categoria "execução de plano aprovado"?
9. Antigravity e Codex ficam fora do sob demanda até alguém repetir a fase 2 neles?
10. Sobre a esteira: qual das opções da seção 6.2 (ou combinação)?
11. Ordem das fatias (decisão 009, pendência 1): com a esteira parada, avançar a fatia 2 antes de fechar a fatia 1?
12. Autoriza o app a **detectar a presença** (sem guardar nem exibir valor) de credencial ou auxiliar de credencial na configuração local do repositório ao ligar um agent?
13. O sob demanda existe em Windows e Linux antes do adaptador de isolamento deles, ou só no macOS?

---

## 10. Histórico

- 2026-12-08: parecer criado pelo arquiteto a partir do spike ACP de 2026-12-08, a pedido do orquestrador. Status "proposto".
- 2026-12-09: o dono aceitou o item A (pergunta 1 da seção 9): ACP aceito no modo sob demanda, com as condições da seção 2.7. Registrado na decisão 009. As alterações no ADR de portas e adaptadores (seção 8) serão aplicadas depois das respostas às demais perguntas, que mexem nas mesmas seções. Itens B a E seguem propostos.
- 2026-12-09: pergunta 2 respondida pelo dono: **antecipar o proxy local com lista de domínios** para a fatia 2, como pré-requisito do sob demanda nos modos login oficial e endereço remoto. Na fatia 1, o filtro por domínio segue adiado para o lançamento. Aplica a linha da seção 8 sobre o ADR seção 8.1 quando as alterações forem consolidadas.
- 2026-12-09: pergunta 3 respondida pelo dono: **spike S-PUSH autorizado**, com o OpenCode `build` sem configuração de permissão como cobaia. Entradas sintéticas no Keychain do dono, se necessárias, são pedidas a ele no momento.
- 2026-12-09: spike S-PUSH concluído (`docs/spikes/20261209-push/spike-20261209-push.md`). Com o proxy, a hospedagem ficou inalcançável por HTTPS e SSH e os três harnesses funcionaram só com os domínios do provedor. Prova positiva no item 5: com `HOME` real (Claude pelo login oficial), um comando de terminal dentro do Seatbelt tira credencial do Keychain pelo auxiliar do git; com `HOME` próprio, não. Configuração e ganchos só ficam protegidos com escrita negada por padrão mais o nó `.git` negado. Porta do servidor do OpenCode é dinâmica. Quarentena de push funcionou como sinal. Novo ponto a provar: servidores MCP da conta trazidos pelo login do Claude (`mcp-proxy.anthropic.com`).
- 2026-12-09: pergunta 6 respondida pelo dono: **Claude Code pelo login oficial continua permitido no sob demanda, com o acesso ao Keychain declarado como limite conhecido e aviso ao dev.** O aviso aparece ao escolher o login oficial para o Claude num projeto, com confirmação explícita, e diz em termos factuais que os comandos que o agent rodar conseguem ler credenciais guardadas no Keychain do usuário (por exemplo, as do git), que o proxy impede que elas cheguem à hospedagem de código, mas não impede que sigam no conteúdo enviado ao provedor de IA, e que o modo endereço e chave não tem esse limite. Endereço e chave segue disponível e sem esse limite.
- 2026-12-09: perguntas 4, 5, 7, 8, 9, 12 e 13 respondidas pelo dono, **todas conforme a recomendação do parecer**:
  - 4: harness com versão nova fica **bloqueado** até passar no teste de conformidade.
  - 5: Claude Code pelo login oficial usa **um diretório de configuração por projeto**, com um login por projeto.
  - 7: chave entregue pelo canal do protocolo **só no adaptador do Claude Code**, com as três condições da seção 4.3; aprovada a emenda na decisão 008, seção 2.3 (texto da seção 8).
  - 8: depois da aprovação de um plano, o app **fixa de novo o modo Manual** até a medição do modo seguinte.
  - 9: Antigravity e Codex **ficam fora** do sob demanda até repetir a fase 2 neles.
  - 12: ao ligar um agent, o app **detecta a presença** de credencial ou auxiliar de credencial na configuração local do repositório, sem guardar nem exibir o valor.
  - 13: sob demanda **só no macOS** até existir adaptador de isolamento em Windows e Linux.
- 2026-12-09: perguntas 10 e 11 respondidas pelo dono:
  - 10: sem GitHub Actions (plano gratuito, sem pagamento previsto), as PRs passam a ter um **portão de qualidade local**, um script que roda na máquina do dono as mesmas verificações do `build.yml` antes de cada PR. A esteira-cobaia da fatia 1 fica **sem decisão por enquanto**; as opções em aberto são repositório público sintético, outra hospedagem com esteira gratuita, forja local ou aceite só com o adaptador falso, com os critérios de ambiente real marcados como não exercidos.
  - 11: a **fatia 2 avança** agora, porque não depende de esteira. A cobaia é decidida quando o trabalho voltar à fatia 1.
  Com isso, todas as perguntas da seção 9 estão respondidas. Próximo passo: consolidar as alterações da seção 8 no ADR de portas e adaptadores, na decisão 008 e na spec 001.
- 2026-12-09: **alterações da seção 8 consolidadas**: ADR de portas e adaptadores (seções 2.1, 2.2 nova, 3.1, 8.1, 8.2, 8.3, 9, 11 e 12), decisão 008 (emenda na seção 2.3), decisão 009 (pendências fechadas), spec 001 v9.2 (notas no CA9, na seção 7 e na esteira de teste) e `AGENTS.md` (portão de qualidade local). Status "aceito".
