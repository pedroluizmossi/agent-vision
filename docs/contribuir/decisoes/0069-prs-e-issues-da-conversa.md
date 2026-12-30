# 0069. PRs e issues da conversa, vinculados pelo daemon

- **Estado:** aceita; a [0071](0071-provedores-por-capacidade.md) levou a detecção e a consulta a todo provedor com a capacidade `links`
- **Data:** 2026-12-25

## Contexto

A tarefa isolada acompanha um pull request, o que sai da worktree dela ([0038](0038-pull-request-da-tarefa.md)). A conversa que roda
na pasta do projeto não tinha onde mostrar o PR que o agent abriu, e o item de origem e os relacionados são escolhidos à mão. Uma
conversa também mexe com vários PRs e issues, às vezes de repositórios diferentes.

Pedir ao agent que registre cada vínculo gastaria tokens e dependeria de ele lembrar.

## Decisão

1. **O daemon acha os vínculos no fim de cada turno**, no que já está gravado: o endereço que o `gh pr create`, o `gh issue create` ou
   a ferramenta equivalente de um MCP devolveu, os endereços nas mensagens do usuário e as issues que um PR criado na conversa fecha.
   O que o agent só leu ou citou não entra, para a lista não encher.
2. **Só GitHub, de qualquer repositório, e só pelo endereço completo.** Um `#123` solto não diz de qual repositório é.
3. **A lista é própria** (`Task.github_links`) e só lê do GitHub. O item de origem, que recebe comentários, e o PR da worktree não mudam.
4. **O que o usuário tira fica marcado e não volta sozinho.** Ele também pode vincular outro pelo endereço.
5. **O estado vem da vigia dos pull requests das tarefas**, com teto de consultas por volta, só do que está aberto (e do PR mesclado cujo CI ainda roda) e só nas conversas
   com atividade nos últimos sete dias. `AV_CONVERSATION_LINKS=0` (antes, `AV_GITHUB_LINKS`) desliga a detecção e a consulta periódica.

## Consequências

- A detecção relê a conversa e pode repetir sem duplicar: uma conversa antiga ganha os vínculos no próximo turno.
- Uma forma nova de criar PR ou issue precisa entrar em `creates`, em `crates/core/src/conversation_links.rs`.
- Sem o `gh` logado, o vínculo aparece com o endereço e sem título, estado ou checks.
- Azure DevOps fica de fora por enquanto.
