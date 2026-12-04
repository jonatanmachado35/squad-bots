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
  `decisions/001` a `007` e `specs/001-fatia-devops-esteira.md`.
- Não gravar na memória credenciais, tokens, dados pessoais nem dados de clientes de terceiros.
<!-- END:ai-memory-scope -->
