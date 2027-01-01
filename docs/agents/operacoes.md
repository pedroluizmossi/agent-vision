---
id: operacoes-agents
title: Operações para agents
title_en: Operations for agents
category: operations
order: 502
icon: Terminal
keywords: [operações, comandos, tarefas, estados, json, operations]
---

# Operações para agents

Use esta página para agir sobre tarefas pela CLI `av` fora de uma tarefa do agent-vision. Dentro de uma
(`AV_TASK` no ambiente), use as [ferramentas MCP](delegacao.md). Nos exemplos, `1f81` é o começo do ID de uma tarefa.

## Consultar antes de agir

Estes comandos só leem:

```sh
av daemon status             # sai com 1 se o daemon estiver parado
av projects                  # projetos e estado de pausa
av ps --project . --json     # tarefas ativas do projeto desta pasta
av show 1f81                 # estado, motivo da espera e resultado
av logs 1f81 -n 20           # últimos 20 eventos
av diff 1f81 --stat          # arquivos mudados, se ela rodou isolada
```

`av ps` mostra só as ativas. Acrescente `-a` para ver também as encerradas.

## Decidir pelo estado

| Estado | O que fazer |
| --- | --- |
| `queued` | Veja em `av show` o que ela espera: horário, dependência, pausa ou vaga. |
| `running` | Acompanhe. Ela pode esperar uma resposta ou um comando em segundo plano. |
| `waiting` | Nada: ela aguarda as subtarefas. |
| `blocked` | [Libere a entrega retida](recuperacao-de-erros.md#entrega-retida). |
| `review` | Leia o diff. O trabalho ainda **não está** na pasta do projeto. |
| `completed` | Leia o resultado. |
| `failed` | [Ache a causa](recuperacao-de-erros.md#tarefa-falhou) antes de reenviar. |
| `cancelled` | Leia o motivo. Não recrie a tarefa sem um pedido. |

As transições estão em [Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md#estados).

## Criar uma tarefa e esperar

Uma análise, sem editar nem rodar comandos:

```sh
av run claude -C ~/projeto -a read-only "Liste as rotas sem teste, com arquivo e linha" -f
```

Uma mudança isolada, com prazo para cada turno:

```sh
av run codex -C ~/projeto -w --timeout 30m "Corrija a validação de e-mail e rode o teste dela"
av wait 1f81 --timeout 40m   # troque 1f81 pelo ID que o comando anterior mostrou
```

`av wait` sai com `0` se todas terminaram bem, `1` se alguma falhou ou foi cancelada (ou o comando deu erro) e `2`
se o tempo acabou. O código `2` não cancela a tarefa. Um `0` também não aprova a mudança: falta [validar](validacao.md).

O `--timeout` de `av run` encerra o turno do agent. O de `av wait` só encerra a espera.

## Continuar ou reenviar

| Situação | Comando |
| --- | --- |
| Falta um ajuste e a conversa serve | `av send 1f81 "Inclua o caso do e-mail vazio" -f` |
| O agent deixou uma pergunta aberta | `av answer 1f81` mostra; `av answer 1f81 b` responde |
| É preciso recomeçar com a mesma especificação | `av retry 1f81 -f`, que cria uma tarefa nova |
| A worktree já foi mesclada ou descartada | Crie uma tarefa nova |

## Ações que pedem autorização

Confira o que o usuário autorizou antes de executar os comandos abaixo. Com acesso suficiente, a CLI pode
aplicar a mudança sem outra confirmação.

| Comando | Efeito |
| --- | --- |
| `av merge 1f81` | Leva o trabalho para a branch de destino e remove a worktree |
| `av discard 1f81` | Apaga a worktree e a branch. O que não foi mesclado se perde |
| `av kill 1f81` | Cancela a tarefa e as subtarefas dela |
| `av start 1f81` | Fura a fila, a dependência e a pausa do projeto |
| `av rm 1f81`, `av prune` | Apagam tarefas, eventos e worktrees. **O trabalho não mesclado se perde**, inclusive alterações parciais de tarefas que falharam ou foram canceladas |
| `av daemon stop`, `av daemon restart` | Param os agents e os serviços em andamento |

Antes de limpar, use `av prune -d 30 -n` para contar as tarefas que seriam apagadas com esse prazo.
O `prune` preserva as que aguardam revisão, exceto quando você inclui `--include-review`.

`av kill` é um pedido. Confirme com `av wait 1f81`, que sai com `1` quando ela termina cancelada.

## Automatizar

Use `--json` para ler campos, e não a tabela. Com `-f`, a saída vem com um evento JSON por linha:

```sh
av ps -a --project . --status failed --json
av logs 1f81 -f --json
```

Para criar tarefas por HTTP sem duplicar num reenvio, mande `client_ref`. Veja [Automação pela API](../guias/automacao.md).
As opções de cada comando estão na [referência da CLI](../referencia/cli.md).
