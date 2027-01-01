# Webhook

O agent-vision pode fazer um POST numa URL (Slack, Discord, ntfy, um script seu) quando uma tarefa termina
ou passa a esperar você. Quem manda é o plugin **Webhook**, que vem com o app. Esta página cobre a configuração, os filtros e o formato do aviso.

## Configuração

Em **Configurações → Integrações → Webhook → Configurações**:

| Opção | Padrão |
| --- | --- |
| **Mandar avisos** | desligado |
| **URL** (`http://` ou `https://`) | vazia |
| **Formato**: JSON ou texto | JSON |
| Quando uma tarefa termina | sim |
| Quando fica pronta para revisar | sim |
| Quando falha | sim |
| Quando é cancelada | não |
| Quando um agent faz uma pergunta a você | não |
| Quando um agent precisa de uma permissão para continuar | não |
| Quando o Assistente ou um bot pede a sua aprovação | não |
| Também as subtarefas | não |
| Projetos | todos |
| Etiquetas | todas |

- **Testar conexão** manda um aviso de exemplo com o que está na tela, antes de salvar.
- Com os avisos ligados, a URL precisa começar com `http://` ou `https://`; senão a configuração é recusada.
- A URL é a senha do seu canal: quem a tem pode publicar nele. Ela fica no banco do daemon, e não aparece no log.
- O aviso sai do daemon, então chega mesmo com o app fechado, desde que o daemon
  [siga rodando](../../comecar/daemon-e-app.md#ao-fechar-a-janela).

Quem usava o webhook antes de ele virar plugin não precisa fazer nada: a configuração passa para o plugin ao atualizar.

## Quando avisa

Sem as três últimas opções de **Quando**, o aviso sai só quando o trabalho acaba; uma tarefa em `waiting` ou `blocked` não avisa, e mesclar a que estava
em `review` também não. Uma atualização de uma tarefa que já tinha terminado
(uma anotação, por exemplo) não avisa de novo.

O plugin segue o [feed de mudanças](../../conceitos/armazenamento.md#feed-de-mudanças), e o daemon guarda até onde ele
foi. Assim:

- O que terminou com o daemon parado (ou enquanto ele estava ocupado) é avisado quando ele volta.
- Na primeira vez, o cursor começa no fim: o histórico não é reenviado. Com o webhook desligado o
  cursor anda do mesmo jeito, então ligar depois não despeja o passado.
- Uma mudança com mais de 24 horas é descartada (o daemon ficou parado muito tempo).
- Cada mudança é avisada uma vez, na ordem em que aconteceu.
- A tarefa que falhou e já voltou a trabalhar quando o aviso ia sair não avisa a falha: o aviso sai quando ela acabar. É o
  caso da que o reinício do daemon interrompeu e ele mesmo continuou (`AV_RESUME_INTERRUPTED`).

| Evento      | Quando                                                     |
| ----------- | ---------------------------------------------------------- |
| `completed` | concluiu                                                   |
| `review`    | concluiu com a worktree ainda aberta (pronta para revisar) |
| `failed`    | falhou                                                     |
| `cancelled` | foi cancelada                                              |
| `question`  | um agent [perguntou algo](../app/tarefa.md#perguntas-do-agent) a você |
| `permission` | um agent parou no meio do turno, à espera de uma permissão |
| `approval`  | o [Assistente](../app/assistente.md#níveis), um [bot](../app/bots.md#pedidos-de-aprovação) ou uma [orquestração direta](../app/assistente.md#orquestração-direta) pediu a sua aprovação |

### O que espera você

`question`, `permission` e `approval` vêm desligados. Ligados:

- Cada pergunta ou pedido avisa uma vez, também depois de o daemon reiniciar. O que você já respondeu quando o aviso ia sair não avisa.
- A pergunta conta como `question` de qualquer jeito que o agent a faça: registrada enquanto ele trabalha, parado no meio do turno ou na
  resposta final. Quando a resposta final é a pergunta, o aviso dela vai no lugar do `completed` ou do `review`.
- `permission` é raro: hoje os agents rodam sem pedir permissão para cada ferramenta, e o que precisaria dela é negado na hora.
- O pedido do `@assistente` conta como sendo da conversa que o chamou, inclusive nos filtros.
- O **Não perturbe** do app não cala o webhook.

Filtros:

- **Subtarefas**: desligado, só avisa das tarefas do usuário, não das delegadas por agents.
- **Projetos**: só tarefas na pasta de um dos marcados, ou abaixo dela. Vazio vale tudo.
- **Etiquetas**: só tarefas com alguma delas, por exemplo `urgente`. Vazio vale tudo.

## Formato

O texto do aviso é:

```text
Tarefa do <agent> <concluiu|falhou|foi cancelada|terminou e aguarda revisão>: <título> [causa: …] (US$ 0.50)
<resumo>
```

- O título é a função da tarefa ou, sem ela, a primeira linha do prompt (até 80 caracteres).
- `[causa: …]` só nas falhas com causa conhecida: limite de uso, CLI sem login, rede, contexto esgotado ou
  tempo máximo.
- O custo entra quando há; o resumo, cortado em 400 caracteres (com `…` no corte), vai na linha seguinte.

**Texto** (`format: "text"`) manda só esse texto, como `text/plain`; serve ao ntfy.

**JSON** (`format: "json"`) manda `application/json` com o texto em `text` (Slack) e em `content`
(Discord), mais os dados da tarefa:

```json
{
  "text": "Tarefa do Codex concluiu: corrigir o login (US$ 0.50)\nfeito",
  "content": "Tarefa do Codex concluiu: corrigir o login (US$ 0.50)\nfeito",
  "event": "completed",
  "task": {
    "id": "…",
    "agent": "codex",
    "title": "corrigir o login",
    "role": null,
    "prompt": "corrigir o login",
    "cwd": "/home/eu/projeto",
    "labels": ["urgente"],
    "parent_id": null,
    "status": "completed",
    "failure": null,
    "cost_usd": 0.5,
    "summary": "feito",
    "branch": null
  }
}
```

O título é o mesmo do texto. `parent_id` é a tarefa que delegou esta, e `failure`, a causa conhecida de uma falha (`rate_limit`,
`auth`, `network`, `context`, `timeout`...).

O POST tem 10 s de limite. Em erro de rede (inclusive o limite estourado), resposta `5xx` ou `429`, o plugin
tenta de novo até 3 vezes no total, esperando 2 s e depois 8 s. No `429`, espera o que o serviço pedir em
`Retry-After`, se couber no prazo do aviso. Outra resposta fora de `2xx` (um `404`,
por exemplo) não se repete. Um aviso segura os seguintes por no máximo um minuto; depois disso, ou na
última falha, ele fica só no log do plugin.

### Quando a tarefa espera você

O texto diz quem pergunta (o Assistente, o bot, o agent salvo ou a CLI), o título da tarefa e o começo da pergunta, cortado em 300 caracteres:

```text
Revisor perguntou: corrigir o login
Mesclo agora ou espero a revisão?
```

De uma permissão vai só o nome da ferramenta, e de um pedido de aprovação, só o tipo da mudança (`Assistente pede a sua aprovação para mesclar o
trabalho de uma tarefa: …`). O comando, o caminho e os argumentos ficam no app, porque podem levar um segredo. O que parece senha ou token no
título e na pergunta vira `[segredo removido]`, pelas mesmas regras dos [avisos do app](../app/notificacoes.md#quando-o-app-avisa).

No JSON, `task` é mais curta (sem `prompt`, `cwd` nem `summary`) e vem um `ask`:

```json
{
  "text": "Revisor perguntou: corrigir o login\nMesclo agora ou espero a revisão?",
  "content": "Revisor perguntou: corrigir o login\nMesclo agora ou espero a revisão?",
  "event": "question",
  "task": { "id": "…", "agent": "codex", "title": "corrigir o login", "labels": ["urgente"], "parent_id": null, "status": "running" },
  "ask": { "who": "Revisor", "text": "Mesclo agora ou espero a revisão?", "tool": null }
}
```

`tool` é a ferramenta que precisa da permissão ou a mudança que o pedido faz, e `text` é nulo nesses dois casos.

## API

A configuração é a do plugin: `GET` e `PUT /api/plugins/webhook/config`. O aviso de exemplo é
`POST /api/providers/webhook/test` ([API REST](../../referencia/api-rest.md#plugins)).

## Outro serviço de avisos

Um plugin seu pode avisar em outro formato, ou em mais de um canal, do mesmo jeito que este: declare
`contributes.events` e o escopo `tasks:read`, receba as [mudanças](../../referencia/plugins.md#changes) e leia a tarefa em
`GET /api/tasks/{id}/brief`, que já traz o título e o resumo em texto simples.
