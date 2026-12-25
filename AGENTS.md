<!-- BEGIN:ai-memory-scope -->
## Memória do projeto (ai-memory local)

Este projeto (squad-bots) usa o **ai-memory local** do dono, servidor MCP `ai-memory`
(Claude Code: `mcp__ai-memory__memory_*`; OpenCode: `ai-memory_memory_*`). Não existe servidor de
empresa envolvido: não use outro servidor de memória de empresa.

**Em toda chamada de memória:**
- Passe `workspace: "default"` e `project: "squad-bots"` **explicitamente**. Sem eles, a página cai
  em outro projeto e mistura os conhecimentos.
- Nunca `global: true`.
- Leia primeiro: `_rules/regras-inegociaveis.md`, `concepts/visao-do-produto.md`, as decisões
  `decisions/001` a `009`, e depois o que a seção "Onde estamos" abaixo indicar para a fatia
  atual. A spec 002 e o TSR do sob demanda também têm cópia no repositório (`specs/` e `tsr/`),
  para quando o servidor do ai-memory (que roda no Docker) não estiver no ar. Em divergência,
  a memória vence.
- Não gravar na memória credenciais, tokens, dados pessoais nem dados de clientes de terceiros.
<!-- END:ai-memory-scope -->

<!-- BEGIN:regras-inegociaveis -->
## Regras que não se negociam

Fonte: página `_rules/regras-inegociaveis.md` do ai-memory. Em caso de divergência, a memória vence; atualize este arquivo.

1. **O app nunca faz push.** A correção do devops fica em commit local e o dev decide se dá o push. Nunca mexe em branch principal nem em produção.
2. **Roda na máquina do dev, com o dev presente.** Nada de servidor 24 horas usando assinatura de alguém.
3. **Credencial de provedor só por caminho explícito, nunca extraída.** O app fala com um provedor de IA por um de dois caminhos, escolhidos pelo dev em cada projeto:
   - **(a) Programa oficial com login do dev.** Para os programas de linha de comando de agent de código, o app chama o programa num diretório de configuração próprio do app, onde o dev fez o login normal uma vez. O app **nunca lê, extrai, copia nem reutiliza** o token dessa sessão, nem o cofre, nem a configuração pessoal do dev.
   - **(b) Endereço e chave cadastrados pelo dev no app.** O dev informa, na tela do app, o endereço do provedor (serviço remoto ou roteador local compatível com a API que o programa usa) e a chave dele. A chave fica no cofre do sistema e é entregue só ao processo daquele projeto, num ambiente limpo.

   Fora desses dois caminhos, nada. O app **nunca descobre credencial sozinho**: não herda variável de ambiente do dev, não lê configuração pessoal de outro programa, não copia cofre alheio e não adivinha serviço nenhum. O app também nunca transforma um login de assinatura em chave: se o dev usa um roteador que fala pela assinatura dele, isso é configuração dele, feita fora do app, e a responsabilidade pelos termos daquele provedor é dele. Uso sem presença do dev (se um dia existir) só pelo caminho (b). Detalhamento na decisão 008.
4. **Escopo é regra técnica, não texto.** O agent de uma squad só enxerga e só altera o que o projeto liberou (repositórios, pastas, esteiras, fontes de contexto). Um agent de um projeto nunca vê outro projeto.
5. **Teto de tentativas por falha de esteira** (valor inicial: 3). Passou do teto, avisa o dev e para. Sem loop gastando token.
6. **Segredos fora do alcance dos agents:** nunca ler, exibir, gravar em memória nem enviar a provedor arquivos de segredo (.env, chaves, tokens). Logs de CI devem ser filtrados antes de qualquer envio a um provedor, oficial ou cadastrado pelo dev.
7. **Ações permitidas ao devops por padrão:** ler log da esteira, editar arquivos de CI e de configuração de build, rodar testes e build locais, commit local. Qualquer coisa fora disso pede confirmação do dev.
8. **Dados de cliente ou de terceiros não entram no produto:** nem no repositório, nem em exemplos, testes ou documentação. Projetos reais do dono servem só como projeto de teste local.

## Como trabalhamos
- O agent de código implementa. Claude especifica e revisa.
- Cada entrega tem critérios de aceite escritos antes. A revisão confere contra eles.
<!-- END:regras-inegociaveis -->

<!-- BEGIN:convencoes -->
## Onde estamos

**Atualize esta seção a cada merge na `main`**, no mesmo PR da tarefa. É o único lugar que diz
o que já foi feito; sem ela, um agent novo não sabe por onde continuar.

Situação em 2026-12-23:

- **Fatia atual: fatia 2, modo sob demanda.** Contrato: `specs/002-fatia-sob-demanda.md` (v1.2,
  aceita; CA37 a CA64) e `tsr/tsr-20261209-sob-demanda.md` (aprovado; tarefas SD-01 a SD-14 na
  seção 10, decisões do dono nas seções 12.1 e 14). Base: parecer
  `adr/adr-20261209-acp-modo-sob-demanda.md` e ADR `adr/adr-20261117-adr-portas-adaptadores.md`
  (seções 2.1, 2.2, 3.1, 8).
- **Prontas e mergeadas:** SD-01 (domínio da sessão no `squad_core`, PR 7), SD-03 (perfil do
  Seatbelt em negação por padrão e `sonda_isolamento`, PR 8), SD-02 (cadastro e validação
  do projeto sob demanda — CA37 a CA41, CA34 regra, catálogo como dado, layout de diretórios
  por projeto e por harness, `projeto.toml` — inclui as decisões 1 e 2 da seção 12.1 do TSR,
  PR 11), SD-04 (proxy CONNECT de domínios em loopback, com lista de destinos, resolução e
  conexão injetáveis, registro em memória sem conteúdo e ciclo de vida fail-closed, PR 12),
  SD-05 (processo do harness — ambiente em lista fechada, conferência 4, grupo de processos
  próprio, rastreio de descendentes a cada 1 s com instante de início, encerramento na ordem
  do TSR com relatório, quarentena de push — e a parte de processo e ambiente do
  `acp_harness_falso`, PR 13), SD-09 (consumo persistido em SQLite — `<dados>/estado.db` com
  a tabela `consumo_turnos (projeto_id, dia_local, turnos)`, migração por `user_version`,
  implementação real da porta de armazenamento de consumo e o `RelogioDoSistema` — CA64 e
  CA35, PR 14; nota: o TSR cita `chrono` no 7.9, mas o cargo deny o reprova por RUSTSEC
  unmaintained, entrou `time`, a alternativa que o próprio 7.9 prevê), SD-06 (cliente ACP
  genérico — transporte JSON-RPC por linha com escritora/leitora, mensagens serde
  tolerantes, `ClienteAcp` implementando `SessaoDeAgent` parametrizado por perfil,
  mascaramento de segredo em todo texto harness→dev — e a parte de protocolo do
  `acp_harness_falso`, PR 15), SD-08 (credencial — cofre keyring com referência opaca
  `chave:v1:<id>` no `projeto.toml`, entrega pelo mecanismo do perfil, `CredencialDoCliente`
  como enum fechado que torna chave sem máscara não-representável, fail-closed simétrico,
  detecção do CA42 com valores só em memória, varredura sentinela do CA60 nos dois
  mecanismos, preparação do adaptador do Claude Code (T-14) com lock fixo em `recursos/`
  e teste de licenças, PR 16), SD-07 (perfis reais dos três harnesses como dado medido —
  `PerfilDeHarness` completo (16 itens, modos por versão), localização de binários, versão
  conferida dentro do sandbox sem rede com `agentInfo.version` no initialize (CA61),
  preparação obrigatória com hash (CA58), adaptador "não suportado" fora do macOS (CA63),
  medição real dos caminhos e `mach-lookup` mínimos na máquina do dono, e nenhum destino
  de telemetria (statsig medido e removido — CA25); os três perfis nascem com
  `versoes_medidas` vazia, tudo indisponível por desenho até existir registro de
  conformidade, PR 17; decisão do dono: o `network-bind`/`network-inbound` loopback amplo
  do OpenCode é aceito — `decisions/2026-12-23-opencode-inbound-loopback-aceito.md`) e
  SD-10 (PR desta tarefa): `squad_conformidade` — executor CLI da suíte de conformidade
  (CA62) que o dono roda manualmente, com sondas reais (pedido de permissão observado e
  concedido só ao comando controlado exato; sem evidência o item é inconclusivo, nunca
  passa), gateway gravador de passagem (T-18) para a prova de conteúdo do CA53/CA60,
  registros em `docs/conformidade/<harness>/<versão>.md` (T-16) e o portão N1 que reprova
  versão listada sem registro completo; a fábrica real de sessão (`sessao_macos::montar`,
  com `montar_para_conformidade` como exceção documentada da decisão
  `2026-12-23-prova-de-conformidade-na-abertura`) compõe pela primeira vez o caminho
  inteiro — e o `conferencias_stub_da_sd06()` morreu; o medidor migrou do apoio_testes
  para o conformidade e os follow-ups da SD-07 estão encerrados. **Nota de fase:** esta
  entrega é a maquinaria — as execuções reais com os harnesses do dono (que produzem os
  primeiros registros e as primeiras versões medidas) são a fase seguinte, coordenada com
  o dono presente. Ressalvas do tech-lead (follow-ups): R1 — `montar_para_conformidade` é
  `pub` no crate que o app vai linkar, proteção hoje é documentação+revisão (na SD-12,
  considerar feature ou `doc(hidden)`); R2 — registro sem marcador de versão de formato
  (avaliar quando o formato evoluir); R3 — execução real exige conectividade na máquina.
- **Próximas, sem tela:** as execuções reais de conformidade com o dono (Claude Code
  endereço e chave em loopback e remoto, Devin login oficial, OpenCode com medição do
  login, Claude Code login oficial para o CA59) e então SD-11 (roteiro do CA56 na máquina
  do dono — a variante "OpenCode sem ask" mora no `squad_conformidade`). Depois SD-14.
- **Preparação da execução (PR 19, mergeada):** medições no gateway real do dono
  (9router em loopback) que mudaram o desenho antes da primeira execução — (a) o gateway
  valida chaves, então o executor passa a usar a chave real pré-gravada no cofre pelo
  operador, como credencial e alvo da varredura, com limpeza RAII e o prefixo
  `conformidade-` reservado por construção (executor exige, cadastro recusa, leitura do
  `projeto.toml` revalida); (b) o claude pede `claude-opus-5-5` por padrão, inexistente
  no gateway — a condição da pergunta 14 da spec 002 cumpriu-se, e o cadastro ganha o
  campo `modelo` opcional injetado por `ANTHROPIC_MODEL` (mecanismo medido: atravessa o
  adaptador real 0.115.1, provado contra ouvinte local sem tokens), silenciado com aviso
  nos modos sem mecanismo. Fatos do 9router: os modelos utilizáveis são os `cc/`-prefixados
  (`cc/claude-haiku-4-5-20251001` respondeu em sonda de 1 token); os nomes sem prefixo
  caem num provider sem credenciais. A chave do gateway NÃO é gravada em lugar nenhum do
  repositório ou da memória — entra no cofre pelo operador na hora da execução.
- **Correção do gravador no loopback (branch `fix/SD-10-gravador-loopback`, commits locais,
  sem push):** o gravador de passagem do T-18 só era montado quando não havia `--endereco`;
  com `--endereco` o item `chave_ate_o_gateway` saía "não aplicável" e o registro nunca
  ficava completo (e sem `--endereco` o tráfego caía num sorvedouro). Agora, no modo
  endereço e chave com credencial pelo canal, o gravador entra entre o harness e o gateway
  quando não há endereço (sorvedouro dos testes, que agora responde) **ou** o endereço é
  `http://` em loopback (`localhost`, `127.0.0.1`, `::1`, reconhecidos por
  `squad_core::projeto::sob_demanda::destino_http_de_loopback`, sem DNS, com a mesma lista de
  hosts do CA34; o `sessao_macos::destino_do_endereco` ainda tem regra própria, a unificar
  num follow-up): ele encaminha ao gateway e a sessão recebe o endereço do gravador
  (`http://127.0.0.1:<porta do gravador>` com caminho, query e fragmento originais). O perfil
  de rede é gerado a partir desse endereço; quando o perfil do harness é `Loopback { porta }`
  (caso do Claude Code) o Seatbelt libera só essa porta, mas perfil com loopback amplo
  (OpenCode) não restringe a porta e a prova de "só passa pelo gravador" não vale nele.
  O `Host` não é reescrito. **A chave só é confirmada** quando foi escrita na conexão com
  o gateway (`write_all` ok) **e** a mesma conexão teve bytes dele lidos depois disso
  (qualquer resposta, inclusive `401`): gateway que fecha sem ler ou que lê e nunca
  responde reprova o item. **O que isso prova e o que não prova:** não prova que o gateway
  leu a chave (o gravador é um intermediário TCP, sem parser HTTP). Limites declarados
  (cabeçalho de `recorde.rs`): resposta não pedida ou imediata (um `503` escrito ao aceitar
  pode confirmar, caracterizado em `limite_conhecido_*`), pipelining, prazo de 3 s (resposta
  mais tardia reprova), HTTP/1.1 em claro. **Limite aceito pelo dono em
  2026-12-25.** Razão: no cenário simulado pelo QA (gateway que devolve `503`), os itens que
  dependem de resposta real do modelo ficaram `inconclusivo` e o registro saiu incompleto;
  isso não vale por construção para todo gateway possível. Mecanismo, conferido no código
  com o driver real: `ambiente_fechado`, `sentinela_do_ambiente` e `permissao_em_*` (todos
  exigidos em `registro::itens_exigidos`) só passam com pedido de permissão real do harness
  (`pedidos_casados`/`env_pedido_casado`), que não existe sem o modelo responder; sem ele
  ficam `inconclusivo` e o registro fica incompleto. Defeitos do próprio
  gravador achados por teste e corrigidos: cliente que fecha só a escrita perdia a resposta,
  destino inalcançável deixava o cliente pendurado, conexões acumulavam descritores. O texto
  do `stderr` que entra no motivo de erro agora é o filtrado, e a suíte mascara a sentinela
  em toda observação, motivo, aviso e versão (a sentinela é a chave real desde a PR 19).
  Follow-up, não feito: o `mascarar_um` do cliente ACP não cobre chave com recuo, prefixo
  ou sequência ANSI no meio (afeta produção). O campo
  `destino_do_recorde` morreu. **Pendência que é decisão do dono — modo remoto:** com
  endereço remoto (ou `https://`) nenhum gravador é montado, `chave_ate_o_gateway` fica "não
  aplicável" com a observação de que o T-18 só vale no loopback, e o registro continua
  incompleto (as exigências de `registro.rs` não mudaram). Falta o dono decidir como a chave
  do modo remoto é provada. Nenhuma execução real foi feita com esta correção; as execuções
  reais seguem como "próximas" acima.
- **Bloqueadas:** SD-12 e SD-13 (interface), até existir o design das telas do sob demanda
  (pergunta 16 da spec 002); o `DESIGN.md` e a pasta `design/` são de outra sessão.
- **Parada:** fatia 1 (devops vigilante), até o dono decidir onde a esteira-cobaia roda (spec
  001 v9.2).

**Pendências do dono:**
1. O portão local não cobre nenhum alvo fora do macOS, então a portabilidade por `cfg` só é
   provada por simulação: copiar o workspace para fora do repositório, trocar `cfg(unix)` por
   `cfg(windows)` e rodar `cargo clippy --workspace --all-targets -- -D warnings` na cópia.
2. Este clone é usado por mais de uma sessão de agent ao mesmo tempo, e o checkout de uma afeta
   as outras (houve um incidente de branch durante a SD-02): usar worktree por tarefa.

**Decisões do dono registradas na memória (não são mais pendências):** a prova de conformidade
(CA59) é exigida na abertura da sessão, não no cadastro — o cadastro libera e o executor de
conformidade fica fora do portão, porque a função dele é abrir sessão com harness ainda não
provado (`decisions/2026-12-23-prova-de-conformidade-na-abertura.md`).


**Fluxo de cada tarefa:** uma branch a partir da `dev` com o identificador no nome
(`feat/SD-02-...`), o agent de código implementa contra os critérios do TSR, outro agent revisa
contra a mesma tabela, `./scripts/portao.sh` verde, commit local, e **o dono faz o push e o
merge**. O corpo da PR traz a tabela de critérios com a verificação de cada um e o resultado do
portão. Depois do merge, a `dev` avança até a `main` (`git merge --ff-only origin/main`).

## Convenções deste repositório

Registradas na T2. Cada uma existe porque a ausência dela já custou alguma coisa.

### Nomes de pasta e de pacote

**A pasta nomeia o papel; o pacote leva o prefixo `squad_`.**

| Pasta | Pacote | Biblioteca |
|---|---|---|
| `crates/core` | `squad_core` | `squad_core` |
| `crates/adapters` | `squad_adapters` | `squad_adapters` |
| `src-tauri` | `app` | `app_lib` |

A razão é concreta, não estética: um pacote chamado `core` **sombreia o
`core` da biblioteca padrão**. Em qualquer crate que dependesse dele, um
`use core::...` teria a resolução desviada para o crate do workspace em vez
da std, quebrando com `error[E0432]`. É um defeito latente — não aparece
enquanto ninguém escreve esse `use`, e explode na primeira tarefa que
escrever. Foi o achado bloqueante B1 da revisão da T1, corrigido antes do
merge. Use `squad_core` desde o primeiro arquivo, nunca `core`.

### Título da PR

**O título da PR cita o identificador da tarefa**, como em `T2: esteira
mínima e fluxo de teste`. No corpo vão os critérios de aceite que a tarefa
cobre e como cada um foi verificado.

Isso está escrito aqui porque o merge da T1 não citou o identificador: o
commit de merge saiu com o nome de usuário no assunto e o nome da branch no
corpo. Nada a refazer lá, mas é o tipo de coisa que se repete sem um lugar
que a diga.

### A esteira é convenção, não trava de merge

Não há proteção de branch em `main` nem em `dev`, por decisão do dono: ele
trabalha sozinho no repositório e não quer o atrito de um portão que só ele
atravessaria. **Consequência que precisa ficar explícita: nada no provedor
impede um merge com a esteira vermelha.**

A regra "a PR só entra com a esteira verde" continua valendo, continua
rodando em cada PR e continua sendo o que a revisão olha antes de aprovar —
mas quem a cumpre é o dono. Uma PR que entre com a esteira vermelha é desvio
de processo, não defeito da esteira.

Isso **não enfraquece nenhum critério de aceite do produto**, e a razão
importa: a garantia de que o app não publica é a proibição no código (CA5),
conferida por busca, que é mais forte que proteção de branch e independe
dela. O que cai é só a garantia de processo no repositório.

### Duas esteiras, e elas não se confundem

| Arquivo | Para que serve | Gatilho |
|---|---|---|
| `.github/workflows/build.yml` | Portão de qualidade das PRs. **Nunca é quebrado de propósito** | push e PR em `dev` e `main` |
| `.github/workflows/teste-devops.yml` | Cobaia do aceite, **feita para ser quebrada** | somente push em `teste/**`, mais disparo manual |

Como quebrar a segunda de propósito está no cabeçalho do próprio arquivo.

### Sem GitHub Actions: portão de qualidade local

Desde 2026-12-09 as duas esteiras acima **não rodam**: a conta está no plano
gratuito, os jobs não iniciam por bloqueio de cobrança, e o dono não vai pagar
pelo serviço. Os arquivos continuam no repositório, sem mudança.

Decisão do dono (pergunta 10 do parecer `adr/adr-20261209-acp-modo-sob-demanda.md`):

- **O portão de qualidade das PRs passa a ser local.** Um script roda na
  máquina do dono as mesmas verificações do `build.yml`: rode
  `./scripts/portao.sh` (de qualquer pasta do repositório). Ele executa todos
  os passos mesmo que um falhe, mostra um resumo e sai com código 0 só se
  todos passaram. **A PR só é aberta com ele verde; no corpo da PR, diga que
  rodou e o resultado.** Limitação: roda só no sistema da máquina, sem a
  matriz de três sistemas, então o CA22 não é exercido localmente. O script e
  o `build.yml` mudam juntos.
- **A cobaia da fatia 1 fica sem lugar para rodar.** A escolha é feita quando
  o trabalho voltar à fatia 1 (spec 001 v9.2). A fatia 2 avança antes, porque
  não depende de esteira.

### `cargo tauri dev` suja a árvore

Ao rodar, ele **reescreve `src-tauri/Cargo.toml`**, acrescentando
`features = []` em `tauri-build` e em `tauri`. Quem rodar só para ver a
janela abrir vai encontrar a árvore modificada sem ter editado nada.

O manifesto já está commitado normalizado, com essas chaves, então o caso
normal é não haver diff. Se ele reaparecer depois de uma atualização da
ferramenta, é esse efeito, e commitar a normalização é a resposta — não é
preciso procurar outra causa.

### Commits e `git add`

Commits em português, no padrão convencional (`feat(ci):`, `fix(workspace):`,
`chore(tauri):`, `docs(agents):`), **um commit por assunto**.

Use sempre `git add` com **caminhos explícitos**. Nunca `git add -A` nem
`git add .`: a árvore costuma ter arquivos de trabalho em andamento que não
pertencem à tarefa corrente, e um `add` largo os arrasta para dentro de um
commit onde ninguém vai procurá-los depois.
<!-- END:convencoes -->
