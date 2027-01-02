---
id: formato-workflows
title: Formato dos workflows
title_en: Workflow format
category: reference
order: 70
icon: FileCode
keywords: [yaml]
---

# Formato dos workflows

O YAML de um [workflow](../guias/app/workflows.md): um arquivo por workflow, com o nome do arquivo igual ao `name`. O daemon
recusa campo desconhecido e diz a linha. Os tipos ficam em `crates/core/src/workflows/spec.rs`.

```yaml
version: 3
name: revisar-modulo
title: Revisar um módulo
inputs:
  - { id: modulo, prompt: Qual módulo, type: string, required: true }
limits: { max_duration: 60m, max_parallel: 2 }
steps:
  - id: revisar
    level: strong
    permission: read-only
    output: { format: json }
    prompt: |
      Revise {{ inputs.modulo }}. Responda {"aprovado": true ou false, "problemas": [...]}.
  - id: corrigir
    level: standard
    permission: full
    worktree: true
    when: steps.revisar.json.aprovado == false
    prompt: |
      Corrija:
      {{ steps.revisar.json.problemas }}
```

## O arquivo

| Campo | O que é |
| --- | --- |
| `version` | `3` (o `2` também é aceito) |
| `name` | minúsculas, dígitos e hífen, até 64 |
| `title`, `description` | o que a biblioteca mostra |
| `command` | o [comando da conversa](#comando-da-conversa) que o roda |
| `inputs` | o que perguntar ao rodar: `id`, `prompt`, `type` (`string`, `text`, `path`, `choice` com `choices`, `bool`), `required` e `default` |
| `limits.max_duration` | prazo da execução, como `90m`; o tempo esperando você não conta |
| `limits.max_parallel` | passos ao mesmo tempo, de 1 a 4 (padrão 2) |
| `steps` | os passos |

## Comando da conversa

Com `command`, o workflow também roda de uma [conversa](../guias/app/chat.md#comandos-do-agent-vision), por `/av:<nome>`.

```yaml
command: { name: traduzir, input: pedido, conversation: contexto }
inputs:
  - { id: pedido, prompt: O que traduzir, type: text, required: true }
  - { id: contexto, type: text }
```

| Campo | O que é |
| --- | --- |
| `name` | minúsculas, dígitos e hífen, até 32. Só com ele, `command: traduzir` basta |
| `input` | a entrada que recebe o texto escrito depois do comando. Sem ela, o comando não aceita texto. Uma entrada obrigatória sem `default` torna o texto obrigatório |
| `conversation` | a entrada que recebe as últimas mensagens da conversa (até 12, com 12.000 caracteres ao todo), já entre `<data>` e `</data>` |

As outras entradas obrigatórias precisam de `default`. O nome de um comando que vem com o app toma o lugar dele. Dois workflows com o mesmo
nome de comando não rodam por ele até um mudar.

Rodando de uma conversa com worktree, onde esta página diz a pasta do projeto vale a worktree da conversa: os passos sem `worktree`, os com
`worktree: false`, `project.dir` e `git.diff`. Um passo com `worktree: true` abre uma cópia que parte dela.

## Campos de todo passo

| Campo | O que é |
| --- | --- |
| `id` | minúsculas, dígitos e `_`, começando por letra, até 40 |
| `name` | o nome mostrado |
| `needs` | de quem depende. Sem `needs` em nenhum passo, cada um espera o anterior |
| `when` | condição para rodar; falsa, o passo é pulado |
| `on_error` | `fail` (padrão), `continue` ou `default`, com as saídas em `defaults` |
| `outputs` | saídas com tipo (`text`, `number`, `bool`, `json`, `list`) |

## Tipos de passo

O tipo vem de `type` ou do campo que só ele tem.

**`agent`** abre uma tarefa.

| Campo | O que é |
| --- | --- |
| `level` | `light`, `standard` ou `strong` ([níveis](../guias/niveis-de-modelo.md)); no lugar de `agent` e `model` |
| `agent`, `model`, `effort` | `claude`, `codex`, `omp` ou `antigravity`, com o modelo e o esforço |
| `preset` | o nome de um preset |
| `permission` | `read-only` (padrão) ou `full`. `edit` e `unattended` são lidos como `full` |
| `worktree` | `true`: cópia isolada nova; `false`: pasta do projeto; sem o campo: segue o passo anterior ([worktrees](../conceitos/worktrees.md#passos-de-workflow)) |
| `machine`, `machine_project` | a máquina em que o passo roda e o nome do projeto nela ([passo em outra máquina](#passo-em-outra-máquina)) |
| `prompt` | o pedido |
| `attachments` | `false`: o passo e quem o revisa não recebem os arquivos anexados ao pedido. Sem o campo, cada passo recebe todos |
| `skills` | skills da biblioteca |
| `timeout` | prazo do passo |
| `output` | `format: json`, `schema`, `max_chars` e `corrections`: quantas vezes pedir de novo a resposta fora do formato (padrão 2, até 5) |
| `for_each` | a lista de uma resposta anterior; o passo roda uma vez por item, com `max_items` (obrigatório, até 200), `parallel` (até 4) e `on_item_error` (`fail`, `continue` ou `drop`) |
| `item_id`, `item_needs` | só no `for_each`: o campo do item com o nome dele e o campo com os nomes de quem ele espera ([itens que esperam outros](#itens-que-esperam-outros)) |
| `review` | quem confere o trabalho antes de o passo acabar ([revisão no passo](#revisão-no-passo)) |
| `retry` | novas tentativas depois de limite de uso, rede ou prazo: `max`, `wait`, `factor`, `max_wait`, `on` |

### Revisão no passo

```yaml
  - id: fazer
    level: standard
    permission: full
    worktree: true
    prompt: "{{ inputs.pedido }}"
    review:
      level: strong
      prompt: Rode os testes e procure casos que faltam.
```

Quando quem fez termina, outro agent confere na mesma pasta e responde com a
[ficha da revisão](../guias/app/backlog.md#ficha-da-revisão). Com um problema grave ou médio, os problemas voltam a quem fez, na mesma
conversa, e a revisão confere de novo. O passo só acaba com isso resolvido. Num laço, vale para cada item.

| Campo | O que é |
| --- | --- |
| `level`, `agent`, `preset`, `model`, `effort` | quem revisa, como no passo. Tem o mesmo acesso do passo revisado |
| `prompt` | o que conferir, além do pedido original. Aceita as referências do passo |
| `rounds` | quantas vezes pedir correção (padrão 2, de 0 a 5) |
| `on_reject` | se ainda houver problema, ou se a revisão não se resolver: `ask` (padrão) pergunta a você, `fail` falha o passo e `continue` segue como está |
| `confirm` | `true`: depois de aprovado pelo agent, espera também a sua aprovação. Sem dizer quem revisa, só você revisa |
| `timeout` | prazo de cada turno da revisão |

A pergunta a você tem **Aprovar**, **Refazer** (o comentário vai a quem fez) e **Rejeitar**, como a de um `confirm`. Rejeitar
falha o passo, ou o item, pelo `on_error` ou `on_item_error`. O trabalho isolado continua na worktree em qualquer dos casos.

### Passo em outra máquina

Com `machine`, o passo roda em uma das suas [outras máquinas](../guias/outras-maquinas.md). Aqui, um passo define o contrato, dois o
implementam ao mesmo tempo em computadores diferentes, e o último testa as duas partes juntas, neste:

```yaml
version: 3
name: tela-e-api
title: Tela e API em duas máquinas
inputs:
  - { id: pedido, prompt: O que fazer, type: text, required: true }
  - { id: maquina_da_api, prompt: Em que máquina fazer a API, default: servidor }
limits: { max_duration: 3h, max_parallel: 2 }
steps:
  - id: contrato
    agent: claude
    permission: full
    worktree: true
    needs: []
    prompt: "Escreva só o contrato entre a tela e a API: {{ inputs.pedido }}"
  - id: tela
    agent: claude
    machine: escritorio
    permission: full
    worktree: true
    needs: [contrato]
    prompt: Faça a tela pelo contrato.
  - id: api
    agent: claude
    machine: "{{ inputs.maquina_da_api }}"
    machine_project: loja-api
    permission: full
    worktree: true
    needs: [contrato]
    prompt: Faça a API pelo contrato.
  - id: integrar
    agent: claude
    permission: full
    worktree: true
    needs: [tela, api]
    prompt: Rode os testes com as duas partes e conserte o que não encaixar.
```

| Campo | O que é |
| --- | --- |
| `machine` | o nome, o id ou o começo do id (ao menos 4 caracteres), ou uma entrada inteira, como `{{ inputs.maquina }}`. Vazio, o passo roda aqui |
| `machine_project` | o nome ou o id do projeto na máquina. Sem o campo, o de mesmo nome do projeto daqui |

Antes de começar, a execução confere no último catálogo de cada máquina que o projeto está liberado e tem git, com `talk`, `code` e, se o
passo escreve, acesso completo. O `agent`, o `model` e o `preset` precisam existir lá: `preset` é o da máquina, e `level` é resolvido com os
[níveis](../guias/niveis-de-modelo.md) daqui. A máquina pode estar desligada: o passo espera por ela, e o `limits.max_duration` continua
correndo. O `timeout` do passo só conta o tempo em que a máquina confirmou que o agent trabalhava. No fim dele, o daemon pergunta a ela na
hora.

Sem `worktree`, o passo que escreve em outra máquina continua na worktree do anterior, como os outros. Ele ganha uma própria, que nasce com o
trabalho de quem ele depende, quando:

- outro passo que escreve parte do mesmo trabalho, e nenhum dos dois depende do outro. Assim os dois rodam ao mesmo tempo. Vale para dois em
  outras máquinas e para um de outra com um daqui, e o daqui continua na do anterior;
- ele é um `for_each` com `parallel` maior que 1: cada item ganha a dele;
- nenhum trabalho isolado chega a ele.

O passo que junta os dois diz onde roda, com `worktree: true`. Quando ainda assim um passo precisa esperar a worktree que outro usa, a linha dele
diz qual.

O código vai e volta em commits, com o mesmo SHA ([como a worktree funciona](../conceitos/worktrees.md#passos-em-outra-máquina)). O passo só
acaba quando o trabalho está aqui. Se um passo só de leitura sai da pasta do projeto com mudanças sem commit, a linha dele avisa. Não vão junto as mudanças sem commit do projeto, os arquivos ignorados pelo git, as `skills` nem os anexos
do pedido. Um passo que escreve não aceita `worktree: false`.

A revisão do `review` roda neste computador, sobre os commits que chegaram. O pedido de correção volta à mesma conversa na máquina.
Se você pedir algo nessa conversa antes de o passo acabar, ele busca o resultado e o revisa de novo, também quando o agent ainda está
trabalhando na hora em que a revisão ou você aprova. Se esse turno falhar durante a revisão, o passo falha, como num passo daqui.

| O que aconteceu | O que o passo faz |
| --- | --- |
| A ligação caiu, ou o projeto deixou de ser liberado | espera, e a linha do passo diz por quê |
| O agent pergunta ou pede uma confirmação | espera você, com o prazo da execução parado |
| O pedido saiu e ficou sem resposta (`unsure`) | espera você decidir na tarefa remota. Se você reenviar, o passo segue a tarefa nova |
| A máquina recusou o pedido ou o código, ou foi removida | falha com o motivo |
| A revisão deixou arquivos soltos na worktree daqui | eles vão para um commit à parte, que o aviso do passo cita, e a correção entra |
| Você mudou, na worktree daqui, um arquivo que a correção também muda | pergunta a você, com a pasta e os arquivos. Nada seu é trocado |
| Você cancelou a execução | pede o cancelamento à máquina. Até ela confirmar, o erro da execução diz quais passos faltam |

O que você pede na conversa da máquina depois que o passo acabou também vem para a worktree daqui, quando o agent termina. O passo continua
como acabou, e a execução não reabre. É assim que se acerta um conflito entre duas máquinas: peça o acerto na conversa de um dos passos e
retome a execução, que espera esse trabalho chegar antes de juntar. Enquanto ele não chega, mesclar ou publicar a worktree é recusado.

Nada é trazido se a worktree daqui já foi encerrada ou se tem commits ou mudanças feitos aqui. O passo avisa que aquilo não voltou.

### Itens que esperam outros

```yaml
    for_each: "{{ steps.dividir.json.partes }}"
    max_items: 8
    parallel: 2
    item_id: nome
    item_needs: depende_de
```

Com a lista `[{"nome": "API"}, {"nome": "Tela", "depende_de": ["API"]}]`, a Tela só abre depois que a API terminou bem. Com
`worktree: true`, a worktree da Tela já nasce com o trabalho da API. Se a API falhar, a Tela não abre e conta como falha.

O nome precisa ser único. Nome repetido, espera por quem não está na lista ou em círculo falha o laço antes de abrir qualquer tarefa.
Quando a lista vem da resposta de um passo de agent, o daemon a confere assim que ele responde e pede outra a ele, pelas `corrections`.

**`confirm`** espera você: `message` e, em `reviews`, o passo cuja resposta você revisa e pode mandar refazer. Se essa resposta é a lista
de um `for_each`, o app a mostra em cartões e deixa você mudá-la antes de aprovar. A sua versão passa pelo mesmo `schema` e pela mesma
conferência de nomes e ordem. O `item_id` dá o nome do cartão, o `item_needs` diz de quem ele espera, e um campo com `enum` no `schema`
vira uma lista de opções.

**`tool`** chama a ferramenta de um plugin, sem modelo: `tool: <plugin>__<ferramenta>`, `inputs` com os argumentos e
`timeout` (até 2 minutos).

**`reduce`** junta respostas sem modelo. `from` lista as referências, e `op` diz o que fazer: `concat` (com `separator`),
`collect`, `merge`, `count`, `pick` (com `path`), `template` (com `template`) ou `filter` (com `where`).

**`http`** e **`command`** fazem parte do formato, mas o daemon ainda não os executa: o workflow com um deles é recusado
antes de começar. Use um passo de agent ou de plugin.

## Referências

Entre `{{ }}`, num texto do passo:

| Referência | Valor |
| --- | --- |
| `inputs.<id>` | uma entrada |
| `steps.<id>.output` | a resposta do passo |
| `steps.<id>.json.<campo>` | um campo da resposta em JSON |
| `steps.<id>.outputs.<nome>` | uma saída com tipo; num `reduce`, também `result`; num laço, só `result`, a lista com o resultado de cada item |
| `item`, `item.<campo>`, `item_index` | o item da vez, num passo com `for_each` (no `when` não: ele é avaliado uma vez, antes do laço) |
| `git.diff`, `git.diff_stat` | as mudanças sem commit do projeto; rodando de uma conversa com worktree, tudo o que mudou desde que ela partiu, com os commits |
| `project.dir`, `run.id` | a pasta do projeto e a execução |

A resposta de um passo entra no pedido do seguinte como dado, entre `<data>` e `</data>`. Os filtros são `basename`,
`dirname`, `trim` e `json` (o valor em JSON: o texto ganha aspas; a lista e o número ficam como são).

`when` usa as mesmas referências sem as chaves, com `==`, `!=`, `<`, `<=`, `>`, `>=`, `in`, `and`, `or`, `not` e as funções
`contains`, `exists`, `length` (o tamanho de um texto ou de uma lista), `lower` (o texto em minúsculas), `failed('id')`,
`succeeded('id')` e `skipped('id')`: `when: length(steps.dividir.json.partes) > 1`. Uma entrada `bool` já é verdadeira ou falsa:
`when: inputs.testar` ou `when: inputs.testar == false`. Sozinha num argumento de `tool`, ela também vai como booleano, e
não como o texto `"true"`; para mandar o texto, declare a entrada como `text`.
