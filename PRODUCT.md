# squad-bots

Aplicativo de desktop (macOS na v1) que mantém um devops vigilante por projeto: acompanha PRs do próprio dev, segue a esteira disparada pelo merge, diagnostica falhas e propõe correção local. O dev publica por conta própria — o app nunca faz push.

## Onde este documento se encaixa

Este documento cobre a **fatia 1** (devops vigilante). A visão completa do app está na decisão 007 e em `concepts/visao-do-produto.md` (ai-memory): um app só para trabalhar em muitos projetos com vários harnesses, cada projeto com o seu pacote de contexto (runbook, memória própria, pastas, repositórios) e troca rápida entre projetos em paralelo. O modo sob demanda, que é o uso diário principal, é a fatia 2.

A decisão 009 registra que o Orca foi avaliado como base e rejeitado (fica só como referência de código), e propõe o ACP como protocolo do núcleo com os harnesses na fatia 2, ainda dependente de spike.

## Para quem

Dev solo (o dono do produto), inicialmente. O app é multi-projeto: cada projeto (repositório GitHub) tem seu próprio devops, configuração e estado, isolados entre si.

## O trabalho que a pessoa faz

1. Cadastra um projeto: nome, proprietário no GitHub, um ou mais repositórios (caminho local, esteiras monitoradas, branches), intervalos e limites.
2. Escolhe como o devops fala com o provedor de IA: login oficial do Claude Code, ou endereço e chave de um gateway/endpoint compatível.
3. Liga o agent no projeto.
4. Quando uma PR dele é concluída (merge) numa branch monitorada, o devops segue a execução da esteira. Se falhar, diagnostica e, quando possível, aplica correção local numa branch nova (`fix/pipeline-<runId>`).
5. O dev é avisado (na janela e por notificação do sistema), revisa o diff completo, e publica a branch e abre a PR por conta própria — o app nunca publica nada.

## O que o produto torna possível

- Ver o estado de cada ocorrência (PR + esteira) numa linha do tempo clara, com o diff completo e o resultado do comando de verificação.
- Ligar/desligar o devops por projeto sem reiniciar o app; desligado, zero chamada de hospedagem ou de modelo.
- Trabalhar com mais de um projeto ao mesmo tempo, cada um com seu modo de autenticação.

## Restrições (vêm de `_rules/regras-inegociaveis.md` e da spec)

- O app nunca faz `git push` nem abre PR. Nenhum botão de publicar existe na interface; no máximo um comando para o dev copiar e rodar.
- Roda só na máquina do dev, só enquanto ele está presente. Sem servidor 24 horas.
- Credencial de provedor de IA só por dois caminhos explícitos: login oficial do CLI num diretório de configuração próprio do app, ou endereço+chave cadastrados pelo dev (cofre do sistema, nunca exibidos de novo).
- Credencial de hospedagem nunca é guardada pelo app: a autenticação é a sessão do CLI oficial do GitHub, logado pelo dev.
- Nenhum dado de cliente ou de terceiro aparece no produto (telas, exemplos, documentação). Dados sintéticos: `conta-exemplo`, `projeto-exemplo`, `repositorio-api`.
- A interface nunca oferece um campo que receba texto livre para o núcleo (sem console, sem comando arbitrário).

## Plataforma

Tauri (Rust) + front React. Multiplataforma por desenho; **a entrega da v1 é só macOS** (barra de menus, bandeja do sistema, convenções do macOS).

## Acessibilidade

- Contraste de texto mínimo AA (4.5:1 corpo, 3:1 texto grande/ícone).
- Alvos de toque/clique de pelo menos 44px de altura em controles primários.
- Navegação e ativação de controles por teclado (ver `DESIGN.md`, seção de foco).
- Sem informação transmitida só por cor: todo selo de estado tem texto, todo ícone de validação tem rótulo ao lado.

## Terminologia do produto (usar sempre esses termos nas telas)

| Termo na interface | Não usar |
|---|---|
| Esteira monitorada | "pipeline" (vocabulário de uma hospedagem só) |
| Ocorrência | "incidente", "ticket" |
| Corrigida local | "resolvida", "fixed" |
| Não corrigível | "falha permanente" |
| Teto de tentativas atingido | "esgotado", "falhou de vez" |
| Descartada | "arquivada", "fechada" |

## Tom de voz

Direto, factual, sem hype. Mensagens de erro dizem o que fazer, não só o que deu errado (ver o checklist "Para ligar o agent" na tela de cadastro). Sem ponto de exclamação. Sem emoji como ícone — ícones vêm de um único conjunto (lucide).

## Pendências para o dono confirmar

- Nome público do produto (hoje "squad-bots" é nome de trabalho interno; não sabemos se é o nome final a aparecer na interface).
- Se o app deve ter ícone de app próprio (hoje gerado por código, conforme decisão da T1) refletido também nas telas de onboarding.
