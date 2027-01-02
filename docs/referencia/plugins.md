---
id: protocolo-plugins
title: Protocolo de plugins
title_en: Plugin protocol
category: reference
order: 80
icon: Puzzle
keywords: [manifesto, json-rpc]
---

# Plugins: manifesto e protocolo

A referência para quem escreve um plugin: o `plugin.toml` campo a campo, o protocolo JSON-RPC entre o
daemon e o plugin, a ponte para a API, os eventos, as ferramentas, a fonte de work items e os limites. Como instalar, ligar e
acompanhar um plugin está no guia [Plugins](../guias/plugins.md); o que ele alcança de fato, em
[Segurança](../conceitos/seguranca.md#o-que-um-plugin-alcança). A decisão de arquitetura é a
[0011](../contribuir/decisoes/0011-plugins-fora-do-processo-e-identidades.md).

O protocolo abaixo é o que qualquer linguagem fala. Há um SDK de um arquivo só para três delas, todos em
`crates/plugin-sdk`, que o `av plugin new` copia para dentro do plugin:

| Linguagem | Arquivo | Depende de |
| --------- | ------- | ---------- |
| Rust | `src/lib.rs` (crate `av-plugin-sdk`) | `serde` e `serde_json` |
| TypeScript | `ts/av-plugin-sdk.ts` | nada (o `node` 22.18 ou mais novo roda sem compilar) |
| Python | `python/av_plugin_sdk.py` | nada (a biblioteca padrão do `python3`) |

Nos três, um objeto `Plugin` tem um método por pedido do daemon (todos opcionais), o `Context` faz os pedidos
`api` e `log` e guarda a configuração, e `run` é o laço de leitura e escrita, com os pedidos atendidos ao mesmo
tempo (threads no Rust e no Python, promessas no TypeScript).

O `av plugin new` gera a pasta de um plugin novo sobre o SDK ([Escrever um plugin](../guias/escrever-um-plugin.md)).
Há também um plugin de exemplo completo, escrito sobre o SDK, em `crates/daemon/examples/plugin_exemplo.rs`, com o
manifesto e o esquema em `crates/daemon/examples/plugin-exemplo/`. Ele é o que os testes do hospedeiro
rodam no sandbox:

```sh
cargo build -p av-daemon --example plugin_exemplo
mkdir -p ~/.local/share/agent-vision/plugins/exemplo/bin
cp crates/daemon/examples/plugin-exemplo/* ~/.local/share/agent-vision/plugins/exemplo/
cp target/debug/examples/plugin_exemplo ~/.local/share/agent-vision/plugins/exemplo/bin/plugin
```

## O manifesto

```toml
id = "workflow"
name = "Gerenciador de workflow"
version = "0.1.0"
api = 1
description = "Move as tarefas pelo quadro do Azure DevOps."
command = ["bin/plugin", "--stdio"]

[contributes]
events = true
tools = true
settings = "settings.schema.json"

[permissions]
network = false
scopes = ["tasks:read", "tasks:write", "events:read"]
max_autonomy = "read_only"
```

Confira uma pasta antes de instalar com `av plugin validate <pasta>`: a mesma leitura do daemon, mais a regra
do interpretador do sandbox, sem executar nada ([Plugins](../guias/plugins.md#pela-cli)).

A leitura é estrita: um campo que o daemon não conhece invalida o manifesto. O `plugin.toml` tem até
64 KiB e não pode ser link simbólico.

| Campo | Obrigatório | Regra |
| ----- | ----------- | ----- |
| `id` | sim | `^[a-z][a-z0-9-]{1,31}$`, igual ao nome da pasta. `github`, `azure-devops`, `webhook` e `browser` são dos plugins que já vêm com o app. É também o prefixo das ferramentas e o namespace de `meta` do plugin. |
| `name` | sim | Até 80 caracteres, sem caracteres de controle. |
| `version` | sim | Até 32 caracteres entre letras, números, `.`, `+` e `-`. A versão entra no SHA-256. Veja [aprovação](../guias/plugins.md#aprovação). |
| `api` | sim | Versão do protocolo entre daemon e plugin. Hoje só `1`. |
| `description` | não | Até 300 caracteres. |
| `command` | sim | Programa e argumentos (até 32 itens). O programa é um caminho relativo **dentro** da pasta do plugin (sem `..`; seguindo os links simbólicos, continua dentro dela) ou um caminho absoluto, sem `..`, de um arquivo que existe. No sandbox, ele precisa ser da pasta do plugin ou do sistema (`/usr`...): um `node` em `~/.nvm` deixa o plugin bloqueado. |
| `contributes.actions` | não | [Ações sugeridas](extensoes.md#ações) para revisão pelo usuário. Não concede acesso automaticamente. |
| `contributes.events` | não | Recebe as mudanças das tarefas (pedido [`changes`](#changes)). Plugin com eventos sobe junto com o daemon. |
| `contributes.waiting` | não | Junto com `events`: recebe também as mudanças `waiting`, de quando uma tarefa [passa a esperar o usuário](#changes). Versões do agent-vision anteriores a este campo recusam o manifesto que o tem. |
| `contributes.tools` | não | Oferece ferramentas MCP aos agents ([`tools/list` e `tools/call`](#toolslist-e-toolscall)). Plugin só com ferramentas sobe sob demanda. |
| `contributes.settings` | não | Arquivo do esquema das configurações, dentro da pasta ([abaixo](#esquema-das-configurações)). |
| `contributes.work_items` | não | `{ label = "Jira" }`: o plugin é uma fonte de work items ([`work_items/*`](#fonte-de-work-items)), com o id dele como id da fonte e `label` (1 a 40 caracteres, sem controle) como nome na tela. Sobe sob demanda. É a forma curta de `[provides]`. |
| `contributes.triggers` | não | Os eventos que o plugin avisa e que podem [disparar um bot](#triggersfire): `[[contributes.triggers]]` com `id` (`^[a-z][a-z0-9_-]{0,63}$`), `label` e `description` opcional. Até 20. |
| `contributes.connections` | não | [Conexões MCP](../guias/conexoes.md) sugeridas: `[[contributes.connections]]` com `label`, `name`, `transport` e `credential` opcional, no formato de `POST /api/connections`. O diálogo de conexão nova começa preenchido, e nada é criado sem o usuário salvar. Até 10. Num plugin de fora, só `transport = { kind = "http", url = "…" }` e credencial em variável ou no cofre: um comando rodaria fora do sandbox. |
| `contributes.chat_commands` | não | [Comandos da conversa](#chatcommand) que só o usuário roda: `[[contributes.chat_commands]]`. Até 20. |
| `provides` | não | O [provedor](provedores.md) que o plugin é: as capacidades que atende (itens, pull requests, CI...) e as regras de endereço. |
| `rate_limit` | não | Em que cabeçalhos da resposta o serviço informa o limite de uso ([abaixo](#limite-de-uso-do-serviço)). |
| `secrets` | não | [Os segredos](#segredos) que o usuário preenche para o plugin: `[[secrets]]`. Até 8. |
| `http` | não | [Os sites](#segredos) que o daemon chama pelo plugin: `[[http]]`. Até 16. |
| `permissions.network` | não | No sandbox do Linux, rede ligada ou desligada (padrão desligada). No Windows o AV não restringe a rede. Não existe lista de domínios: o sandbox não teria como aplicar. |
| `permissions.scopes` | não | Escopos da API que o plugin usa ([abaixo](#escopos)). Escopo desconhecido invalida o manifesto. |
| `permissions.max_autonomy` | não | `read_only` ou `full` (`edit`, de manifestos antigos, vale `full`): teto da autonomia das tarefas que o plugin cria ou continua. Só vale com `tasks:write` (padrão `read_only`); sem ele, é erro. |

### Limite de uso do serviço

O daemon lê o limite nas respostas de [`http/request`](provedores.md#chamadas-com-o-login-do-usuário) e o mostra no
[cartão do plugin](../guias/plugins.md#saber-se-o-plugin-está-funcionando). O plugin não recebe esses cabeçalhos.

```toml
[rate_limit]
limit = "x-ratelimit-limit"
remaining = "x-ratelimit-remaining"
reset = "x-ratelimit-reset"
resource = "x-ratelimit-resource"
```

`limit` e `remaining` são obrigatórios. `reset` aceita o instante em segundos desde 1970 ou quantos segundos faltam. `resource`
separa limites diferentes do mesmo domínio. Os nomes vão em minúsculas, com letras, números e hífen, e precisam ter `limit` ou `quota`. Versões do agent-vision
anteriores a esta seção recusam o manifesto que a tem.

### Escopos

Os mesmos dos tokens com escopo; a tabela de rotas de cada um está na
[API REST](api-rest.md#escopos-dos-tokens). Rota fora da tabela responde `403` ao plugin.

| Escopo | O que permite |
| ------ | ------------- |
| `tasks:read` | Ler tarefas, eventos e conversas. |
| `tasks:write` | Criar tarefas, mandar mensagens, cancelar e reenviar. **Pode executar código**: o agent que o plugin dispara roda fora do sandbox, com a autonomia até `max_autonomy`. |
| `tasks:delete` | Apagar tarefas. |
| `worktrees:write` | Fazer merge e descartar as worktrees das tarefas. |
| `projects:read` | Ler os projetos cadastrados. |
| `projects:write` | Cadastrar, editar e remover projetos. |
| `projects:clone` | Clonar projetos dos servidores de `AV_CLONE_HOSTS`, com o login do Git do usuário, e buscar as novidades deles. |
| `files:read` | Ver os nomes dos arquivos e pastas dos projetos e o estado deles no git, sem o conteúdo. |
| `files:write` | Criar, renomear, mover e mandar para a lixeira arquivos e pastas dos projetos. Junto de `files:search`, só cria. |
| `files:search` | Pesquisar no texto dos arquivos dos projetos e ler as linhas encontradas, menos nos que o git ignora. |
| `files:replace` | Trocar texto dentro dos arquivos dos projetos, a partir de uma pesquisa, menos no `.gitignore`. |
| `presets:read` | Ler presets. |
| `presets:write` | Criar, editar e apagar presets. |
| `events:read` | Seguir o feed de mudanças das tarefas (`GET /api/changes`). O pedido `changes` não depende dele. |
| `work_items:read` | Ler os work items das integrações. |
| `work_items:write` | Comentar e mudar work items. |
| `workflows:read` | Ler os workflows e as execuções. |
| `workflows:run` | Rodar, cancelar e retomar workflows. **Pode executar código**, com a autonomia até `max_autonomy`: workflow que pede mais é recusado. Gravar um workflow e responder uma confirmação ficam de fora. |
| `changes:read` | Ler o diff do que uma tarefa mudou, com o conteúdo das linhas. |
| `pulls:read` | Ler os pull requests dos projetos e das tarefas, com o CI, pelo login do usuário no serviço. |
| `services:read` | Ver os serviços cadastrados e o estado deles, sem o comando, as variáveis e o log. |
| `services:control` | Subir, parar e reiniciar os serviços já cadastrados. **Executa código**: o comando é o do cadastro. |
| `stats:read` | Ler uso, custo e estatísticas. |

### Esquema das configurações

O arquivo de `contributes.settings` é JSON (até 64 KiB) num formato fechado, não JSON Schema:

```json
{
  "fields": [
    { "key": "board", "label": "Quadro", "type": "select",
      "options": [{ "value": "dev", "label": "Desenvolvimento" }, { "value": "ops", "label": "Operação" }],
      "default": "dev" },
    { "key": "limit", "label": "Tarefas por vez", "type": "number", "default": 2,
      "description": "Quantas tarefas o plugin cria em paralelo." },
    { "key": "dry_run", "label": "Só simular", "type": "boolean", "default": false },
    { "key": "prefix", "label": "Prefixo do título", "type": "text" }
  ]
}
```

- `key`: `^[a-z][a-z0-9_]{0,63}$`, sem repetir. `label` até 80 caracteres, `description` até 300.
- `type`: `text` (até 4096 caracteres), `number`, `boolean`, `select` (com 1 a 50 `options`; só ele as aceita), `projects` (o usuário marca
  projetos cadastrados, e o valor é a lista dos ids) ou `labels` (uma lista de etiquetas de tarefa). As listas têm até 200 itens, e um
  projeto apagado continua nela: trate um id que você não conhece como um projeto sem tarefas.
- `default`: opcional, do tipo do campo.
- `project_only`: `true` num campo que só faz sentido por projeto. Ele fica fora da configuração geral e vale na dos
  [projetos](extensoes.md).
- **Campo secreto é recusado** (`"secret": true`, `"type": "password"` e afins): a configuração fica no
  banco em texto claro e aparece na tela. Para autenticação, declare [segredos](#segredos).

## Segredos

O plugin declara a chave de que precisa e os sites onde ela vai. O usuário a preenche na configuração do plugin.

```toml
[[secrets]]
name = "API_KEY"
label = "Chave da API"
description = "Use uma chave só de leitura."
url = "https://exemplo.com/chaves"

[[http]]
host = "api.exemplo.com"
secret = "API_KEY"
scheme = { header = "X-Api-Key" }
```

| Campo de `secrets` | Regra |
| --- | --- |
| `name` | Letras maiúsculas, números e `_`, começando por letra, até 64 caracteres. Não pode ser `ID` nem `API`. |
| `label` | O nome do campo na tela. |
| `description` | Opcional. Uma ajuda curta. |
| `url` | Opcional. A página `https://` onde o usuário consegue o valor. |
| `required` | `true` por padrão: sem o valor, o plugin não abre, e a chamada diz o que falta. |

- **O processo recebe o valor em `AV_PLUGIN_<name>`**, como `AV_PLUGIN_API_KEY`. Um opcional sem valor não cria a variável. Gravar ou apagar reinicia o plugin.
- **Só ele lê.** O valor fica no chaveiro do sistema, fora do [Cofre](../guias/conexoes.md#cofre). O manifesto não consegue pedir o segredo de outro plugin, do Cofre nem do
  sistema.
- **`http`** libera o site para o [`http/request`](provedores.md#chamadas-com-o-login-do-usuário) sem outra configuração. `host` é um domínio público exato, e `secret`, um dos
  segredos declarados. `scheme` é `bearer` (o padrão), `basic` (o valor é `usuário:senha`) ou `{ header = "<nome>" }`. Sem `secret`, o pedido sai sem credencial.
- **Um segredo ou um site novo pede nova aprovação.** Atualizar o plugin mantém os valores. Remover o plugin os apaga.
- **O log do plugin** troca o valor por um aviso. Mesmo assim, não o escreva em respostas nem em arquivos.

## O processo

No Windows, `/usr/bin/python3` e `/usr/bin/node` dos pacotes oficiais são resolvidos como `python.exe`
e `node.exe` no PATH do daemon. A execução exige [confiança explícita](../guias/plugins.md#aprovação).
O AV define a pasta `data` como diretório de trabalho, mas o sistema permite acesso aos demais arquivos
e à rede com os privilégios da conta do daemon.

No Linux, o daemon abre o plugin dentro do sandbox ([Segurança](../conceitos/seguranca.md#sandbox-dos-plugins)):

- **Diretório de trabalho e `HOME`:** a pasta `data` do plugin, a única em que ele grava (além de um
  temporário privado em `TMPDIR`). A pasta do plugin fica só para leitura. Os argumentos do `command` vão
  como estão: um script ao lado do manifesto é `../main.ts` (`command = ["/usr/bin/node", "../main.ts"]`).
- **Programa do próprio plugin:** um caminho dentro da pasta, como `bin/nome`. No Windows, `bin/nome.exe` ao lado dele tem preferência, então o mesmo
  pacote serve aos dois sistemas. Instalado pela loja, só o programa do `command` vira executável.
- **Ambiente:** só `PATH`, `HOME`, `TMPDIR` e as variáveis do protocolo:

  | Variável | Valor |
  | -------- | ----- |
  | `AV_PLUGIN_ID` | O `id` do plugin. |
  | `AV_PLUGIN_API` | A versão do protocolo (`1`). |
  | `AV_PLUGIN_<name>` | O valor de cada [segredo](#segredos) preenchido. |

- **Canais:** a entrada e a saída padrão são o JSON-RPC; a saída de erro vai para o log do plugin, linha a
  linha (cada linha até 16 KiB).

## O protocolo

JSON-RPC 2.0, **uma mensagem por linha** (JSON sem quebra de linha dentro, terminado por `\n`), nos dois
sentidos. Os dois lados mandam pedidos sem esperar a resposta do anterior: as respostas são casadas pelo
`id`, em qualquer ordem. O daemon usa `id` numérico; o plugin pode usar número ou texto.

- Uma linha do plugin passa de **1 MiB**: é descartada e registrada no log. Linha que não é JSON-RPC
  válido também é registrada e ignorada; **20 seguidas** (contando as longas) encerram o plugin.
- O plugin atende no máximo **8 pedidos ao mesmo tempo** vindos dele (o método `api`); acima disso, a
  resposta é o erro `-32002` na hora.
- Resposta a um `id` que o daemon não espera mais (passou do prazo) só vai para o log.
- Notificação do plugin com método desconhecido vai para o log; pedido com método desconhecido recebe
  `-32601`.

Códigos de erro do agent-vision, além dos do JSON-RPC (`-32600`, `-32601`, `-32602`, `-32603`):

| Código | Quando |
| ------ | ------ |
| `-32000` | A conexão fechou antes da resposta. |
| `-32001` | O outro lado não respondeu no prazo. |
| `-32002` | Pedidos demais ao mesmo tempo, ou fila de mensagens cheia. |
| `-32003` | A ponte recusou o pedido `api` (caminho, método, tamanho, prazo). |

Para um erro do próprio plugin (estado recusado, item que o serviço não aceita), use um código fora da faixa
reservada do JSON-RPC (de `-32768` a `-32000`): o SDK em Rust usa `1`. O daemon não olha o código, só a
mensagem. Os códigos `400`, `404`, `409` e `410` têm sentido próprio nos pedidos de um [provedor](provedores.md#os-pedidos).

### Do daemon para o plugin

#### `initialize`

O primeiro pedido, logo depois de abrir o processo. O plugin tem **10 s** para responder com um objeto
compatível. Erro, versão incompatível, resposta que não é objeto, processo que sai ou prazo vencido
deixam o plugin `crashed` sem reiniciar.

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"api":1,"plugin":{"id":"exemplo","version":"0.1.0"},"config":{"recusar_mudancas":false},"data_dir":"/home/u/.local/share/agent-vision/plugins/exemplo/data"}}
{"jsonrpc":"2.0","id":1,"result":{"name":"plugin-exemplo","implements":["changes","tools"]}}
```

`config` é a configuração efetiva, com os padrões do esquema. `data_dir` indica a pasta gravável.

O manifesto mantém `api = 1`. Além dos campos acima, o hospedeiro envia em `params.protocol` o objeto abaixo.

```json
{"version":"1.1","capabilities":["event_ack","schedule_ack","ui_blocks","mcp_apps"]}
```

Em `result.protocol`, devolva a versão e o subconjunto de capacidades aceito. Omitir o objeto mantém 1.0, sem capacidades. Versões desconhecidas, capacidades fora da oferta ou capacidades na versão 1.0 falham tanto na partida quanto em `check --run`. Os SDKs novos aceitam a oferta 1.1 por padrão e permitem personalizar a resposta de `initialize`. A negociação não concede permissões. Veja [entregas e painéis](extensoes.md).

#### `changes`

Só com `contributes.events`. Um **pedido** (não notificação), com até **100** mudanças do
[feed](api-rest.md#feed-de-mudanças), no formato de `GET /api/changes`:

```json
{"jsonrpc":"2.0","id":7,"method":"changes","params":{"changes":[{"seq":42,"task_id":"0193…","kind":"status","from_status":"running","to_status":"completed","at":"2026-11-28T12:00:00Z"}],"next":42,"reset":false}}
{"jsonrpc":"2.0","id":7,"result":{}}
```

- **Responder sem erro confirma o lote**: só então o cursor do plugin avança para `next`. Com `{"confirmed": 42}` no resultado, avança só até
  esse `seq`, e o resto volta depois de **5 s**: serve a quem fala com um serviço lento e não termina o lote no prazo. Responder com
  erro (ou não responder em **30 s**) faz o daemon repetir o mesmo lote depois de **5 s**. O plugin deve
  tratar uma mudança repetida como já vista (pelo `seq`).
- O cursor de cada plugin fica no banco (`settings`, chave `plugin-cursor:<id>`), separado da
  configuração. **Na primeira vez, começa no fim do feed**: o plugin recebe só o que acontece depois de
  ligado. Parado, desligado ou com o daemon fora do ar, ele não perde nada dentro da retenção do feed.
- `reset: true` quer dizer que o cursor ficou para trás da retenção (mudanças se perderam): releia as
  listas pela API antes de seguir.
- Os lotes vão um por vez, na ordem do feed. Sem mudança nova, o daemon acorda com o barramento e relê o
  feed pelo menos a cada 5 s.

Com `contributes.waiting`, o lote traz também as mudanças de quando uma tarefa passa a esperar o usuário. Sem ele, o feed é o de sempre: essas
linhas não chegam, e o `seq` só pula.

```json
{"seq":43,"task_id":"0193…","kind":"waiting","from_status":null,"to_status":null,"at":"2026-11-28T12:00:00Z","wait":{"kind":"question","id":"3"}}
```

`wait.kind` é `question`, `permission` ou `approval`. A linha conta que a espera começou, não que ela continua: antes de avisar alguém, leia
`GET /api/tasks/{id}/brief` e procure em `waits` a de mesmo `kind` e `id`. Se ela não está lá, já foi respondida.

#### `tools/list` e `tools/call`

Só com `contributes.tools`, quando uma tarefa autorizada abre o MCP do daemon
([Ferramentas](#ferramentas)). Mesmo formato do MCP:

```json
{"jsonrpc":"2.0","id":3,"method":"tools/list","params":{"context":{"project_id":"0193…","preset_id":null}}}
{"jsonrpc":"2.0","id":3,"result":{"tools":[{"name":"eco","description":"Devolve o texto recebido.","inputSchema":{"type":"object","properties":{"texto":{"type":"string"}}}}],"instructions":"Ferramentas de exemplo."}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"eco","arguments":{"texto":"olá"}}}
{"jsonrpc":"2.0","id":4,"result":{"content":[{"type":"text","text":"olá"}]}}
```

O `tools/list` tem **10 s** (contando a subida do plugin sob demanda) e o `tools/call`, **120 s**. O
catálogo fica guardado por 60 s, por projeto, enquanto o plugin roda.

Os dois recebem o `context` ([Ferramentas](#ferramentas)). Num [provedor](provedores.md), ele traz também `project`, no formato dos
pedidos `work_items/*`. Diga em `annotations.readOnlyHint` se a ferramenta só consulta: a que vem com `false` não chega à tarefa que só lê.

Para receber uma **imagem da tarefa**, marque o argumento de texto com `"x-av-image": true` no `inputSchema`. O agent manda o caminho
(relativo à pasta dele, ou absoluto dentro dela), e o daemon entrega o conteúdo em `context.images`, pelo nome do argumento:

```json
{"foto": {"mime_type": "image/png", "data": "<base64>"}}
```

Só vale no primeiro nível dos argumentos: até 4 imagens por chamada, de até 4 MB cada, em PNG, JPEG, GIF, WebP, AVIF ou SVG. Um caminho de
fora da pasta, um link ou outro tipo de arquivo volta como erro ao agent, sem chegar ao plugin. Numa chamada sem tarefa, como a de um passo de
workflow, `images` não vem. Com imagens, a linha passa de 1 MiB (decisão
[0084](../contribuir/decisoes/0084-imagem-da-tarefa-para-um-plugin.md)).

#### `chat/command`

O usuário rodou na conversa um comando de `[[contributes.chat_commands]]`, como `/jira:sync`.

```toml
[[contributes.chat_commands]]
id = "sync"
label = "Sincronizar"
description = "Traz os itens novos do quadro."
text = "optional"
hint = "Qual quadro"
```

```json
{"jsonrpc":"2.0","id":8,"method":"chat/command","params":{"id":"sync","text":"só os meus","task_id":"0193…","project_id":"0193…","autonomy":"full"}}
{"jsonrpc":"2.0","id":8,"result":{"text":"3 itens novos."}}
```

| Campo | Regra |
| --- | --- |
| `id` | `^[a-z0-9][a-z0-9-]{0,31}$`. Na conversa, o nome é `/<id do plugin>:<id>`. |
| `label`, `description`, `hint` | O nome, o que ele faz e o que escrever depois dele. |
| `text` | `optional` (o padrão), `required` ou `none`: o texto depois do comando. |
| `workflow` | Roda este workflow da biblioteca do usuário, e o plugin não recebe `chat/command`. Pede o escopo `workflows:run`, e vale o menor acesso entre o da conversa e `max_autonomy`. |
| `input`, `conversation` | Com `workflow`: as entradas que recebem o texto e o [fim da conversa](workflows.md#comando-da-conversa). |

O prazo é de **120 s**. `text` aparece na conversa sem formatação, com até 8.000 caracteres, e vai ao agent, como dado, com a mensagem seguinte do
usuário. `autonomy` é o acesso que a conversa tem: respeite-o. `project_id` é nulo fora de um projeto. Os três SDKs recebem o pedido no método genérico
`extension`. Um plugin preso a certos projetos só oferece os comandos neles, e o id `av` não pode ter comandos.

#### `resources/read`

Só com a capacidade `mcp_apps` aceita no [`initialize`](#initialize), quando o app abre uma interface `ui://` do plugin: a de um
bloco [`mcp_app`](extensoes.md#blocos-interativos) ou a de uma ferramenta com `_meta.ui.resourceUri`.

```json
{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"ui://exemplo/tela.html"}}
{"jsonrpc":"2.0","id":5,"result":{"contents":[{"uri":"ui://exemplo/tela.html","mimeType":"text/html;profile=mcp-app","file":"ui/tela.html"}]}}
```

O daemon usa o primeiro item de `contents`, com `mimeType` igual a `text/html;profile=mcp-app` ou `text/html`. O HTML vem em `text`
ou, quando não cabe na linha do protocolo, em `file`: um caminho relativo dentro da pasta do plugin, em UTF-8, com até 16 MiB. Um
caminho absoluto, com `..` ou que saia da pasta por um link é recusado. A URI tem até 512 caracteres, sem espaços nem `..`, e o
prazo é de **10 s**.

Numa ferramenta, `_meta.ui.resourceUri` diz qual interface a conversa abre quando o agent a chama. `_meta.ui.visibility` diz quem
alcança a ferramenta: `["app"]` é só da interface, e o agent não a vê; `["model"]` é só do agent; sem o campo, valem os dois. A
interface roda isolada e só chama ferramentas do próprio plugin ([Segurança](../conceitos/seguranca.md)). O que ela troca com o app
está em [Interfaces `ui://`](extensoes.md#interfaces-ui).

#### Os pedidos de um provedor

Só com `[provides]`: `pulls/*`, `repos/status`, `account/test` e os outros de [Provedores](provedores.md).

#### `work_items/list`, `work_items/get`, `work_items/comment`, `work_items/states` e `work_items/set_state`

Só com `contributes.work_items` ([Fonte de work items](#fonte-de-work-items)).

#### `config_changed`

Notificação, quando o usuário salva a configuração com o plugin rodando: `{"config": {...}}` (a efetiva).

#### `shutdown`

Pedido antes de encerrar o plugin (desligado, ocioso, manifesto alterado, daemon saindo). O plugin tem
**2 s** para responder e deve sair sozinho; depois o daemon encerra o sandbox: o `SIGTERM` vai ao
bubblewrap, que ao sair derruba tudo o que estiver dentro de uma vez (o plugin não recebe o `SIGTERM`, então
grave o que precisar no `shutdown`), com `SIGKILL` **3 s** depois se ainda houver processo.

### Do plugin para o daemon

#### `api`

Chama a API REST do daemon com a identidade do plugin ([Ponte para a API](#ponte-para-a-api)):

```json
{"jsonrpc":"2.0","id":"a1","method":"api","params":{"method":"POST","path":"/api/tasks","body":{"agent":"claude_code","prompt":"Revise o PR","cwd":"/home/u/projeto","autonomy":"read_only"}}}
{"jsonrpc":"2.0","id":"a1","result":{"status":201,"body":{"id":"0193…","status":"queued","meta":{"workflow.by":"plugin"}}}}
```

`params`: `method` (`GET`, `POST`, `PUT` ou `DELETE`), `path`, `query` (opcional: objeto de textos,
números ou booleanos, ou listas deles, que repetem a chave) e `body` (opcional, JSON). O resultado é
`{status, body}`: `body` é o JSON da resposta, texto quando ela não é JSON (CSV, Markdown) e `null` quando
vazia. Um `403` ou `404` da API **não** é erro de protocolo: vem em `status`.

#### `http/request`

Um pedido HTTPS com a credencial posta pelo daemon, que o plugin não recebe. Contrato em
[Provedores](provedores.md#chamadas-com-o-login-do-usuário).

#### `triggers/fire`

Avisa de um evento de `[[contributes.triggers]]`. Os bots em que o usuário [escolheu esse evento](../guias/app/bots.md#eventos) rodam, cada um com o
pedido, o projeto e a autonomia dele. O plugin não precisa de escopo para isso, e não escolhe o que roda.

```json
{"jsonrpc":"2.0","id":"f1","method":"triggers/fire","params":{"trigger":"alerta","key":"evt_42","title":"Login quebrou","url":"https://sentry.io/42","body":"TypeError em login.ts","project_id":null}}
{"jsonrpc":"2.0","id":"f1","result":{"fired":1}}
```

- `key` (até 200 caracteres) distingue um acontecimento do outro: o mesmo `key` não dispara de novo, nem depois de reiniciar.
- `title` é obrigatório. `title`, `url` e `body` chegam ao agent num bloco de dados não confiáveis, sem segredos, com `body` cortado em
  8.000 caracteres. `url` só vale com `https://`.
- `project_id` é o projeto de que o evento trata; o bot que não o alcança não roda. Sem ele, cada bot roda no projeto da casa. Um plugin
  [preso a certos projetos](extensoes.md#projetos) precisa dizer um deles.
- `fired` é quantas execuções abriram. Zero não é erro: ninguém escolheu o evento, ele já disparou ou o bot passou do teto por hora.
- Um evento fora do manifesto é recusado com `-32003`. Uma versão anterior do agent-vision responde `-32601`.

#### `log`

Notificação (ou pedido, que responde `null`) com uma linha para o log do plugin:

```json
{"jsonrpc":"2.0","method":"log","params":{"level":"info","message":"tarefa 0193… concluída"}}
```

`level`: `debug`, `info`, `warn` ou `error` (outro vira `info`). Cada linha até 2.000 caracteres.

## Ponte para a API

O pedido `api` vira um pedido HTTP entregue ao **mesmo roteador** que atende a rede, dentro do processo
do daemon, com a identidade do plugin (os escopos aprovados e o teto de autonomia). Não há token: a
identidade é o canal que o daemon abriu.

- Só caminhos `/api/...`, até 1.024 bytes, com `[A-Za-z0-9/_.:~@-]`, sem `?` (use `query`), `%`, `..`
  nem `//`. Nunca `/mcp/` (é das tarefas) e nada de WebSocket (`/api/ws` ou caminho terminado em `/ws`):
  para seguir as tarefas, use `changes` ou `GET /api/changes`.
- **Negar por padrão:** rota fora dos escopos aprovados responde `403` (`code: "forbidden"`), como para
  um token com escopo.
- Resposta acima de **4 MiB**: erro `-32003`.
- Prazo de **330 s** por pedido, maior que o `timeout_secs` máximo do `POST /api/tasks/wait` (300 s),
  que segura a resposta de propósito. Pedidos do mesmo plugin correm em paralelo (até 8).

### Tarefas criadas por um plugin

Nas rotas que criam ou continuam uma tarefa (`POST /api/tasks`, `/api/tasks/{id}/retry`,
`/api/tasks/{id}/messages`, `/api/tasks/{id}/start-now`, `/api/sessions/{agent}/{id}/continue`):

- **A autonomia não passa de `max_autonomy`**: pedir mais responde `403` (`code: "forbidden"`). Vale
  também para reenviar ou mandar mensagem a uma tarefa que já está acima do teto (criada pelo usuário,
  por exemplo).
- **A pasta (`cwd`) fica dentro de um projeto cadastrado**, com caminho absoluto; fora, `403`.
- O plugin escolhe se a tarefa roda isolada numa worktree (`isolated`).
- A tarefa criada ou reenviada ganha a chave de `meta` **`<id>.by = "plugin"`**, que diz a origem na
  tela e na API (`GET /api/tasks?meta.workflow.by=plugin`). Só o daemon grava essa chave: o plugin não a
  manda no envio nem a muda ou apaga por `PUT /api/tasks/{id}/meta` (`403`). As outras chaves de `meta`
  que o plugin grava ficam no namespace dele (`<id>.*`).
- **Posse:** um plugin age sobre **qualquer tarefa** que os escopos dele alcançam, como um token com
  escopo (cancelar, apagar, anotar), não só sobre as que criou. O que o limita é o escopo aprovado e o
  teto acima nas rotas que fazem um agent rodar.

#### Mandar dados separados do texto

Em `POST /api/tasks` e `/api/tasks/{id}/messages`, mande em `parts` o que acompanha o pedido, em vez de colar no texto:

```json
{"text": "Investigue este erro", "parts": [{"type": "plugin", "title": "TypeError em login.ts",
  "text": "at entrar (login.ts:42)…", "url": "https://erros.exemplo.com/7", "fields": [{"label": "Vezes", "value": "31"}]}]}
```

A conversa mostra um cartão com o título, o endereço e os campos, e o agent recebe tudo como dado, não como instrução. O daemon grava o id e
o nome do seu manifesto, mesmo que você mande outros. Um plugin só manda partes `plugin`, até 5 por mensagem (`403` com outro tipo); os
limites estão em [Partes da mensagem](websocket.md#partes-da-mensagem).

## Ferramentas

No SDK TypeScript, o quarto argumento de `callTool` recebe o contexto da chamada; nos SDKs Rust e Python, implemente `call_tool_in` (o `call_tool` sem contexto continua valendo). Para tarefas, inclui `autonomy`, `task_id` e `project_id`. Nos três SDKs, o `project` dos pedidos `work_items/*` traz em `config` a configuração efetiva do projeto. Confira as permissões em cada chamada, mesmo se a ferramenta estiver no catálogo.

Com `contributes.tools`, tarefas com preset recebem a lista `plugin_tools` do preset. Para novas tarefas sem preset, o daemon copia os plugins com `tools_without_preset: true` autorizados para o projeto. O limite é de oito em cada modalidade. O envio sem preset continua proibido de preencher a lista. O hospedeiro confere a concessão ao listar e chamar as ferramentas.

- As ferramentas chegam pelo MCP do daemon (`/mcp/{id da tarefa}`), com o nome `<id do plugin>__<ferramenta>`.
- Valem as mesmas regras das outras fontes de fora ([Segurança](../conceitos/seguranca.md#conteúdo-não-confiável)):
  nome final `[A-Za-z0-9_-]{1,64}`, até 128 ferramentas, descrição até 4.000 caracteres, instruções até
  8.000, `inputSchema` até 32 KiB, resultado até 512 KiB; o `tools/call` só atende nome do catálogo
  daquela tarefa.
- Plugin desligado, sem aprovação, bloqueado ou caído fica fora do catálogo (os outros seguem).
- O Oh My Pi recebe as ferramentas de plugin por `av_tools` e `av_call`
  ([Conexões e skills](../guias/conexoes.md#oh-my-pi)).

## Fonte de work items

Um plugin com `contributes.work_items` é uma fonte de work items por padrão para todo projeto cadastrado, salvo [restrições por projeto](extensoes.md#projetos), enquanto
está ligado, aprovado e não bloqueado (uso em [Fonte por plugin](../guias/integracoes/fonte-por-plugin.md)).
O daemon faz os pedidos abaixo quando a janela Work items, o Delegar, o board ou a API consultam a fonte; o
plugin sobe sob demanda e cada pedido tem **30 s** (contando a subida). Todo pedido leva `project`, com
`id`, `path` e `name` do projeto: o plugin decide o que devolver para cada um.

| Método | `params` (além de `project`) | `result` |
| ------ | ---------------------------- | -------- |
| `work_items/list` | `query` (texto ou `null`): a busca do usuário (título ou id). | `{"items": [item, ...]}`, os abertos, mais recentes primeiro. |
| `work_items/get` | `id` | `{"item": item}` com descrição e comentários; `{"item": null}` quando não existe (404 na API). |
| `work_items/comment` | `id`, `body` (texto, não vazio) | `{}` |
| `work_items/states` | `id` | `{"states": [{"id", "label", "current"}]}`: os estados para os quais o item pode ir, com o atual em `current: true`. |
| `work_items/set_state` | `id`, `state` (um `id` de `states`) | `{}` |

```json
{"jsonrpc":"2.0","id":5,"method":"work_items/list","params":{"project":{"id":"0193…","path":"/home/u/app","name":"app"},"query":null}}
{"jsonrpc":"2.0","id":5,"result":{"items":[{"id":"PROJ-12","title":"Tela branca no login","kind":"Bug","state":"To Do","url":"https://empresa.atlassian.net/browse/PROJ-12","labels":["ui"],"assignees":["ana"],"updated_at":"2026-11-28T12:00:00Z"}]}}
```

Um item tem os campos de `WorkItem` da [API](api-rest.md#integrações):
`id` e `title` (obrigatórios), `kind`, `state`, `column` (agrupa a lista, como a coluna do board), `url`,
`labels`, `assignees`, `updated_at`, `body`, `parent`, `children` e `related` (`{id, title, kind, state, url}`),
`priority`, `blocked`, `blocked_reason`, `state_changed_at`, `due_at`, `comment_count`, `sprint`, `created_by`,
`created_at` e `comments` (`{author, created_at, body}`, do mais antigo ao mais novo). O resto é ignorado. Para responder
com erro (estado recusado, item que o serviço não aceita), use um erro JSON-RPC: a mensagem chega ao
usuário (502 na API).

**O que o daemon confere** (conteúdo não confiável; ver [Segurança](../conceitos/seguranca.md#conteúdo-não-confiável)):

- `id` no formato `[A-Za-z0-9._:#/-]{1,128}` e `title` não vazio; sem eles, o item é descartado e o log do
  plugin ganha um aviso (`work_items/list: item 3 descartado: ...`). Em `get`, um item fora do formato é
  erro 502.
- O provedor é sempre o id do plugin, não importa o que vier.
- Textos sem caracteres de controle e com tetos: `title` 300 caracteres, `body` 200.000 (corta com `…`),
  `kind`/`state`/`column`/rótulos/pessoas 100, até 20 `labels` e 20 `assignees`, até 50 `children` e 50 `related`, `blocked_reason` 200, os 10
  últimos `comments` com até 4.000 caracteres cada, até 50 `states`.
- `url` só `https://` (até 2.048 caracteres, sem espaço); outro esquema vira vazio.
- Datas em RFC 3339 (`updated_at`, `created_at`, `state_changed_at`, `due_at`); o que não for vira `null`.
- Cada página aceita até 50 itens. Consulte [paginação, criação e atualização](extensoes.md#itens).
- Resposta sem `items`/`states` em lista, ou `result` fora do formato: erro 502 e aviso no log.

A lista fica guardada por 1 min (o botão de atualizar pula a cópia), e mudar o estado descarta as listas
guardadas da fonte. A contribuição é só do daemon para o plugin: para ler ou mudar itens de outras fontes,
o plugin usa a [ponte](#ponte-para-a-api) com os escopos `work_items:*`, como qualquer rota.

## Limites

| O quê | Valor |
| ----- | ----- |
| Linha do plugin (stdout) | 1 MiB |
| Linha do stderr | 16 KiB |
| Linhas inválidas seguidas até encerrar | 20 |
| Pedidos do plugin ao mesmo tempo | 8 |
| Prazo do `initialize` | 10 s |
| Prazo do `shutdown`, depois o encerramento do sandbox (`SIGTERM` ao bubblewrap → `SIGKILL`) | 2 s, 3 s |
| Mudanças por pedido `changes` / prazo / espera para repetir | 100 / 30 s / 5 s |
| Prazo de `tools/list` / `tools/call` | 10 s / 120 s |
| Prazo de `resources/read` / HTML da interface em `file` | 10 s / 16 MiB |
| Resposta de uma ferramenta chamada pela interface | 4 MiB |
| Prazo de cada pedido `work_items/*` | 30 s |
| Itens por `work_items/list` | 50 |
| Resposta da ponte / prazo da ponte | 4 MiB / 330 s |
| Ocioso até parar (só ferramentas ou fonte de work items) | 10 min |
| Reinício depois de uma queda | 1 s, dobrando até 30 s |
| Quedas até `crashed` | 3 em 60 s |
| Log na memória / arquivo antes de girar | 500 linhas / 1 MiB |
