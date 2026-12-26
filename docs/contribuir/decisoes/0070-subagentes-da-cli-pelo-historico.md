# 0070. Subagentes da CLI nas tarefas, lidos do histórico

- **Estado:** aceita
- **Data:** 2026-12-25

## Contexto

O agent de uma tarefa abre subagentes da própria CLI, e não dava para acompanhar o trabalho deles: os passos apareciam soltos no
meio do chat, e o Ao vivo não os mostrava. O indexador de sessões pula a sessão de uma tarefa e as filhas dela, porque o uso já
conta na tarefa. A mesma marca as tirava de toda leitura, inclusive das que só mostram.

O índice também não serviria: a busca por arquivos novos roda a cada 60 segundos, e um subagente curto acaba antes. A tarefa
isolada roda numa worktree fora dos projetos cadastrados, que o índice não lê.

## Decisão

1. **O daemon parte da sessão da tarefa e lê os arquivos dos subagentes na hora do pedido** (`sessions/subagents.rs`), sem passar
   pelo índice. A regra de custo não muda: o indexador continua a pular essas sessões.
2. **Um subagente só abre pelo id que está na lista da tarefa.** Nenhum caminho nem id vindo de fora vira arquivo.
3. **A linha da conversa acha o subagente pela chave que a CLI dá**: a chamada (Claude Code), a sessão que ela abriu (Codex,
   Antigravity) ou o nome do arquivo, que a resposta informa (Oh My Pi).
4. **O histórico diz se ele acabou; a tarefa diz se o que não acabou ainda trabalha.** Um subagente que parou sem gravar o fim
   conta como terminado quando a chamada que o abriu já teve resposta e ele não gravou mais nada: em segundo plano a resposta só
   avisa o começo, e um que já acabou pode ser retomado. Sem o fim gravado, ele só conta como
   trabalhando se gravou algo neste turno ou se a CLI o tem em segundo plano.
5. **O app relê a lista a cada 3 segundos com a tarefa rodando**, e a conversa só quando a lista muda. O daemon guarda o resumo de
   cada arquivo e só reabre o que mudou.
6. **Os detalhes abrem ao lado da conversa**, com um botão para a tela inteira, e ficam na URL (`?subagent=`).

O subagente continua sendo da CLI: não vira tarefa, não ganha worktree e não conta nos limites de subtarefas.

**Para delegar, o agent é orientado a preferir o agent-vision** (2026-12-25, `DELEGATE_GUIDE`). Em duas semanas, as tarefas do Claude
Code chamaram a `Agent` 23 vezes e a `delegate` 4: a primeira já vem carregada, e a segunda ficava atrás do `ToolSearch`. Agora
`delegate` e `list_agents` vêm sempre carregadas (`anthropic/alwaysLoad`). Os subagentes da CLI não foram desligados, porque a
subtarefa não recebe o contexto da conversa nem, na worktree, o que ainda não tem commit.

## Alternativas

- **Tirar a marca das sessões puladas e filtrar o custo em cada consulta.** Todo ponto de uso teria de lembrar do filtro, e ainda
  faltariam o atraso da varredura e as worktrees.
- **Mandar os passos pelos eventos da tarefa.** Cada CLI manda uma parte, o Codex não manda nenhuma, e o log cresceria com uma
  cópia do que já está em disco.

## Consequências

- Uma CLI nova precisa dizer, em `sessions/subagents.rs`, onde ficam os filhos e como se lê o fim de um.
- Sem o histórico da CLI no disco, a linha volta a ser só a chamada.
- As mensagens entre o agent e o subagente não entram no fio da aba Comunicação: elas dependem do índice.
