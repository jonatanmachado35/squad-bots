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
  `decisions/001` a `008` e `specs/001-fatia-devops-esteira.md` (v6).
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
