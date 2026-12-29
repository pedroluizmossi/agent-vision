# Webhook

O daemon pode fazer um POST numa URL (Slack, Discord, ntfy, um script seu) quando uma tarefa termina.
Esta página cobre a configuração, os filtros e o formato do aviso.

## Configuração

Em **Configurações → Webhooks**:

| Opção                          | Padrão     |
| ------------------------------ | ---------- |
| ligado                         | desligado  |
| URL (`http://` ou `https://`)  | vazia      |
| formato: JSON ou texto         | JSON       |
| concluída                      | sim        |
| falhou                         | sim        |
| cancelada                      | não        |
| pronta para revisar            | sim        |
| vale para subtarefas           | não        |
| projetos                       | todos      |
| etiquetas                      | todas      |

- **Enviar teste** manda um aviso de exemplo com o que está na tela, antes de salvar.
- Ligado, a URL precisa começar com `http://` ou `https://`; senão o daemon recusa a configuração.
- A configuração fica no banco do daemon (tabela `settings`, chave `webhook`). O aviso sai do daemon, então
  chega mesmo com o app fechado, desde que o daemon siga rodando (`av daemon`; o embutido termina com o app).

## Quando avisa

O aviso sai só quando o trabalho acaba; uma tarefa em `waiting` ou `blocked` não avisa, e mesclar a que estava
em `review` também não. Uma atualização de uma tarefa que já tinha terminado
(uma anotação, por exemplo) não avisa de novo.

O daemon decide o que avisar pelo [feed de mudanças](../../conceitos/armazenamento.md#feed-de-mudanças),
com um cursor guardado no banco (tabela `settings`, chave `webhook_cursor`). Assim:

- O que terminou com o daemon parado (ou enquanto ele estava ocupado) é avisado quando ele volta.
- Na primeira vez, o cursor começa no fim: o histórico não é reenviado. Com o webhook desligado o
  cursor anda do mesmo jeito, então ligar depois não despeja o passado.
- Uma mudança com mais de 24 horas é descartada (o daemon ficou parado muito tempo).
- Cada mudança é avisada uma vez, na ordem em que aconteceu.
- Com `AV_RESUME_INTERRUPTED`, a tarefa que o reinício do daemon interrompeu e ele mesmo continuou não avisa falha:
  o aviso sai quando ela acabar.

| Evento      | Quando                                                     |
| ----------- | ---------------------------------------------------------- |
| `completed` | concluiu                                                   |
| `review`    | concluiu com a worktree ainda aberta (pronta para revisar) |
| `failed`    | falhou                                                     |
| `cancelled` | foi cancelada                                              |

Filtros:

- **Subtarefas**: desligado, só avisa das tarefas do usuário, não das delegadas por agents.
- **Projetos**: só tarefas dentro das pastas marcadas (a pasta ou abaixo dela). Vazio vale tudo.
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
- O custo entra quando há; o resumo, cortado em 400 caracteres, vai na linha seguinte.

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
    "role": null,
    "prompt": "corrigir o login",
    "cwd": "/home/eu/projeto",
    "status": "completed",
    "cost_usd": 0.5,
    "summary": "feito",
    "branch": null
  }
}
```

O POST tem 10 s de limite. Em erro de rede (inclusive o limite estourado), resposta `5xx` ou `429`, o daemon
tenta de novo até 3 vezes no total, esperando 2 s e depois 8 s. No `429`, espera o que o serviço pedir em
`Retry-After`, se couber no prazo do aviso. Outra resposta fora de `2xx` (um `404`,
por exemplo) não se repete. Um aviso segura os seguintes por no máximo um minuto; depois disso, ou na
última falha, ele fica só no log do daemon.

## API

`GET`/`POST /api/webhook` lê e grava a configuração, e `POST /api/webhook/test` manda o aviso de exemplo
sem salvar. Os campos estão na [API REST](../../referencia/api-rest.md).
