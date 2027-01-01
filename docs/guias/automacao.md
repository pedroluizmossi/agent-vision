---
id: automacao-api
title: Automação pela API
title_en: API automation
category: automation
order: 50
icon: Webhook
keywords: [token, integração]
---

# Automação pela API

Como um sistema externo (um pipeline de CI, um bot, um gerenciador de workflow seu) usa o daemon: com um
token só dele, envia tarefas sem duplicar, marca cada uma com os próprios dados e acompanha o que
acontece sem perder nada, mesmo desconectado. As rotas estão em [API REST](../referencia/api-rest.md); a
decisão, em [ADR 0011](../contribuir/decisoes/0011-plugins-fora-do-processo-e-identidades.md).

## 1. Crie um token com escopo

O token mestre (o de `av token show`) faz tudo, inclusive abrir um shell. Para um sistema externo, crie
um token que só alcança o que ele precisa:

```sh
av token create ci --scope tasks:read --scope tasks:write --scope events:read
```

O comando imprime o token (`avt_...`) uma única vez: o daemon guarda só o hash. Guarde-o no cofre de
segredos do sistema externo. `av token list` mostra os tokens (sem o valor), com o último uso, e
`av token revoke <id>` (aceita o começo do id) o invalida na hora. No app, o mesmo fica em
[Configurações → Tokens da API](../referencia/configuracoes-do-app.md#tokens-da-api). Os escopos e as rotas de cada um
estão na [tabela de escopos](../referencia/api-rest.md#escopos-dos-tokens). Uma rota fora dos escopos
do token responde `403` com `code: "forbidden"`; terminais, arquivos, serviços e configurações são só
do token mestre.

O token vai em `Authorization: Bearer <token>`:

```sh
export API=http://127.0.0.1:7317/api CI_TOKEN=avt_...
curl -H "Authorization: Bearer $CI_TOKEN" "$API/tasks?limit=5"
```

## 2. Envie com `client_ref`

`POST /api/tasks` aceita, ao lado dos campos da tarefa, um `client_ref` (de 1 a 128 caracteres,
`[A-Za-z0-9._:-]`) que torna o envio **idempotente**: repetir o mesmo envio devolve a tarefa que já
existe, com `200`, em vez de criar outra (a primeira vez responde `201`). Use uma referência estável do
seu lado, como o id do job e a tentativa: depois de um timeout ou de uma queda de rede, mande de novo sem
medo.

```sh
curl -X POST -H "Authorization: Bearer $CI_TOKEN" -H 'Content-Type: application/json' "$API/tasks" -d '{
  "agent": "claude_code", "prompt": "corrija o teste que falhou no build 812", "cwd": "/home/eu/api",
  "isolated": true, "client_ref": "ci:build-812",
  "meta": { "ci.build": "812", "ci.branch": "main" }
}'
```

A tarefa roda a CLI do agent com a autonomia pedida, como qualquer envio: o escopo `tasks:write` é, na
prática, poder de executar código.

## 3. Marque com `meta`

`meta` é um mapa pequeno de textos (até 20 chaves; chave `namespace.nome` em `[a-z0-9._-]`, até 64
bytes; valor até 1024 bytes) que o agent não vê. Use um namespace seu (`ci.*` acima) e guarde ali o que
precisar para ligar a tarefa ao seu sistema. Depois:

- **Mude** com `PUT /api/tasks/{id}/meta`, `{"set": {"ci.status": "revisado"}, "unset": ["ci.branch"]}`.
- **Filtre** a lista com `meta.<chave>=<valor>` (vários pares valem juntos) e `client_ref=`, ao lado dos
  outros filtros: `GET /api/tasks?meta.ci.build=812&status=failed`.

O reenvio de uma tarefa copia o `meta`; subtarefas e revisões nascem sem. Namespaces de plugins
instalados são reservados a eles.

## 4. Acompanhe pelo feed

O WebSocket do barramento é ao vivo e perde o que acontece com o cliente desconectado. Para não perder
nada, siga o **feed de mudanças** (escopo `events:read`):

```sh
curl -H "Authorization: Bearer $CI_TOKEN" "$API/changes?after=0&limit=100"
```

```json
{
  "changes": [
    { "seq": 41, "task_id": "…", "kind": "created", "from_status": null, "to_status": "queued", "at": "…" },
    { "seq": 42, "task_id": "…", "kind": "status", "from_status": "queued", "to_status": "running", "at": "…" }
  ],
  "next": 42,
  "reset": false
}
```

O laço do cliente:

1. Guarde o cursor `next` do seu lado (banco, arquivo) e peça sempre `after=<cursor>`. Página vazia
   devolve o mesmo cursor; espere um pouco e peça de novo.
2. Cada linha diz o que mudou (`created`, `status` com `from_status` → `to_status`, `deleted`). Para os
   detalhes, leia a tarefa (`GET /api/tasks/{id}`) ou filtre pelas suas marcas
   (`GET /api/tasks?meta.ci.build=812`).
3. Com `reset: true`, mudanças se perderam: o cursor ficou para trás da retenção (7 dias, até 100 000
   linhas) ou é de outro banco. Releia as listas que importam e siga a partir do `next` devolvido.

O feed não tem linha para o fim de um turno: uma tarefa continuada volta por `queued` e `running`, e a
volta a `review` ou `completed` aparece como mudança de estado.

## Quem coordena

Dependência entre várias tarefas fica com o cliente: ele observa o feed e envia a próxima quando as
anteriores terminam, com `client_ref` para que um reenvio depois de uma falha não duplique nada.
