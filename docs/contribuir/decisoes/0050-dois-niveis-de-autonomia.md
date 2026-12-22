# 0050. Dois níveis de autonomia: total e só leitura

- **Estado:** aceita
- **Data:** 2026-12-22

## Contexto

Havia quatro níveis (`read_only`, `edit`, `ask` e `full`), e o do meio, que era o padrão, não queria dizer a mesma coisa
em cada CLI. Em `edit`, o Claude Code negava todo comando que o preset não liberasse; o Antigravity negava todos e, com
uma lista, encerrava o turno no primeiro comando fora dela; o Oh My Pi editava sem sandbox e recusava comandos sem
terminal; só o Codex editava e testava dentro de uma sandbox. Na prática o agent editava e não conseguia rodar os
testes, e os presets padrão já compensavam com "qualquer comando", que no Claude Code e no Antigravity é quase o `full`.

Usar o modo automático de cada CLI foi considerado. Funciona sem terminal no Claude Code; no Codex e no Antigravity a
documentação não diz o que acontece sem terminal, e o Oh My Pi não avalia risco. Seria outra vez um nome só para quatro
comportamentos.

O nível `ask` só existia no Claude Code e só em tarefas do usuário sem pai.

## Decisão

- Dois níveis: `full`, o padrão em tudo, e `read_only`, para quando se quer só uma análise.
- O `full` vale também para revisões, subtarefas, bots, agendamentos, trabalho contínuo e o que os terminais delegam, sem
  configuração por item. Projeto e espaço de trabalho podem ter `full` como padrão.
- Saem os níveis `edit` e `ask`, a lista de comandos liberados dos presets, o teto dos vínculos na tela e o nível dos
  terminais, que vira ligado ou desligado.
- `edit` e `ask` continuam aceitos na leitura e valem `full`: bancos, pacotes, manifestos e clientes antigos abrem sem
  migração. O que estava em `read_only` continua em `read_only`, inclusive os tetos gravados antes.

## Consequências

- O agent roda testes e builds em qualquer CLI, e a escolha na tela tem duas opções.
- **O Codex perde a sandbox** que tinha em `edit`. A worktree separa as mudanças, mas não protege o resto da máquina.
- **Texto de fora pode virar comando.** Um bot que lê pull requests ou issues de outras pessoas roda em `full` se o preset
  dele for `full`; num repositório público, o preset deve ser de só leitura ([Segurança](../../conceitos/seguranca.md#autonomia-total)).
- Plugins já aprovados com teto `edit` passam a criar tarefas em `full`, sem nova aprovação.
- A revisão pode alterar a worktree que revisa: só as instruções pedem que não altere. Ela não delega nem mexe nos
  serviços do projeto.
- Ninguém aprova ferramentas: o pedido de permissão da CLI é negado na hora, menos a pergunta do agent
  ([0030](0030-perguntas-plano-e-fila-na-conversa.md)). Substitui a parte de aprovação da
  [0028](0028-sessao-viva-do-claude-code.md) e o teto de `edit` da [0020](0020-delegacao-pelas-sessoes-do-terminal.md) e da
  [0034](0034-bots-genericos-vinculos-e-agendamentos.md).
