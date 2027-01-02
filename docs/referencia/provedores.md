# Provedores: o contrato das capacidades

Um **provedor** é um plugin que atende uma ou mais capacidades do agent-vision: itens de trabalho, pull requests, CI. GitHub e
Azure DevOps são provedores que já vêm com o app; um GitLab ou um Jira entra pelo mesmo contrato, sem mudar o core. O protocolo de
base (JSON-RPC por linha, prazos, limites) está em [Plugins: manifesto e protocolo](plugins.md). A decisão é a
[0071](../contribuir/decisoes/0071-provedores-por-capacidade.md).

## O manifesto

```toml
[provides]
label = "GitLab"
capabilities = ["work_items", "pulls", "links"]

[provides.work_items]
source = true
numeric_ids = true
filters = ["mine"]

[[provides.remotes]]
host = "gitlab.com"
path = "{owner}/{repo}"

[[provides.links]]
kind = "pull"
host = "gitlab.com"
path = "{owner}/{repo}/-/merge_requests/{number}"
```

| Campo | Regra |
| --- | --- |
| `label` | Nome na tela, até 40 caracteres. |
| `capabilities` | Pelo menos uma das [capacidades](#capacidades). |
| `extra_hosts` | A chave da configuração em que o usuário escreve os hosts dele, separados por vírgula. Cada um repete as regras do primeiro `remotes`. |
| `work_items` | O que a fonte de itens tem [além do básico](#itens-de-trabalho). |
| `separate_numbers` | `true` se PRs e issues têm numerações separadas, como o `!5` e o `#5` do GitLab. |
| `remotes`, `links`, `places`, `creators` | As [regras de endereço](#regras-de-endereço). |

O id do provedor é o id do plugin. `contributes.work_items = { label = "Jira" }` continua valendo: é a forma curta de um provedor só
com `work_items`, que vale para todo projeto. Um manifesto usa uma das duas. Passar a oferecer outra capacidade pede nova aprovação.

## Capacidades

| Capacidade | Métodos | Onde aparece |
| --- | --- | --- |
| `work_items` | `work_items/*` | Work items, Entrada, Delegar, planejamento, Assistente, vigia e gatilho de item dos bots |
| `pulls` | `pulls/view`, `find`, `list`, `publish`, `text`, `edit` | Pull request da tarefa, com os checks, e gatilhos de PR dos bots |
| `repo_status` | `repos/status` | Resumo dos repositórios |
| `links` | `pulls/view`, `issues/view` | PRs e issues da conversa |
| `account` | `account/test` | **Testar conexão** |
| `code_insights` | `code/overview` | [A visão do código](#código) no projeto |
| `models` | `models/list` | [Benchmarks e preços de modelos](#modelos), no seletor de modelos e no custo |
| `speech` | `speech/finish` e, com prévia, `speech/start`, `audio`, `cancel` | [O modelo do ditado](#fala) |
| `review_checks` | `review/check` | [As conferências](#conferência-das-mudanças) ao revisar uma tarefa |
| `context_items` | `context/list`, `context/get` | [Itens para o `@`](#itens-para-o-) da conversa |
| `git_auth` | nenhum | Login do git ao clonar. Só nos plugins que vêm com o app: é um comando fora do sandbox. |

Um método que o plugin não implementa responde `-32601`, e o app diz que o serviço não oferece aquilo.

## Regras de endereço

Servem para o core reconhecer um endereço sem perguntar ao plugin. Um `{nome}` no host é um rótulo entre pontos; no caminho, um
segmento inteiro. `{number}` e `{id}` só casam com dígitos. O host precisa de pelo menos dois rótulos fixos (`{time}.atlassian.net`).
Se dois provedores declaram o mesmo endereço, vale o que vem com o app.

| Regra | Campos |
| --- | --- |
| `remotes`: o remote do git | `host` e `path`. Opcionais: `owner`, `repo`, `label`, `web` (a página) e `canonical` (o host que vale, quando o do endereço é só o do SSH). |
| `links`: um pull request ou uma issue | `kind` (`pull` ou `issue`), `host` e `path` com `{number}`. Opcional: `web`, o endereço a partir de `{host}`, `{owner}`, `{repo}` e `{number}`. |
| `places`: onde moram os itens | `host`, `path` (o começo do caminho), `homes` (os começos de endereço equivalentes, com `/` no fim) e `items` (os endereços de um item, como `{owner}/{repo}/issues/{id}` ou `?workitem={id}`). O mesmo número em outro lugar é outro item. |
| `creators`: o comando que cria | `kind` e `command` (`glab mr create`). O que o agent criar com ele entra nos [vínculos da conversa](../guias/app/tarefa.md#prs-e-issues-da-conversa). |

## Os pedidos

Os pedidos `work_items/*` levam `project` (`{id, path, name, remote}`), com `remote` nulo ou `{provider, host, owner, repo}`, e
`filters`. Os outros levam `repo` (`{host, owner, repo}`). `config` vem quando o projeto tem uma configuração própria ou quando o
usuário testa uma que ainda não salvou; sem ela, vale a do `initialize`. O prazo é de 30 s, 60 s em `repos/status`, 2 min em
`speech/finish` e 10 min em `pulls/publish`.

Para um erro do serviço, use um destes códigos. A mensagem chega ao usuário:

| Código | Quando | Na API |
| --- | --- | --- |
| `400` | O pedido não serve: um estado que o item não aceita, uma configuração incompleta | 400 |
| `404` | O item, o repositório ou o pull request não existe | 404 |
| `409` | O destino mudou desde que a operação começou | 409 |
| `412` | Falta o servidor, o programa ou o login nesta máquina | 400 |
| `410` | As issues do repositório estão desligadas: a fonte sai do projeto por 6 h | 409, `issues_disabled` |
| outro | Qualquer outra falha | 502 |

O que volta é conteúdo não confiável. O core confere número, SHA, branch, datas e endereços (só `https://`), corta os textos e
recusa a resposta fora do formato, com o motivo no log do plugin.

### Itens de trabalho

`list`, `get`, `comment`, `states` e `set_state` estão em [Fonte de work items](plugins.md#fonte-de-work-items). Um provedor
declara o que tem a mais em `[provides.work_items]`:

| Campo | O que muda |
| --- | --- |
| `source` | O plugin diz, por projeto, se há fonte. Sem ele, ela vale para todo projeto cadastrado. |
| `numeric_ids` | O id é só dígitos, com `#` opcional. |
| `filters` | `mine` e `sprint`: os botões aparecem, e `filters` chega em `list` (`{"mine": true}`). Sem a chave, vale a configuração. |
| `columns`, `mentions`, `images` | Atende `work_items/columns`, `mentions` e `image`. |
| `markdown_comments` | O comentário publicado é mostrado como Markdown. |
| `closed_states` | Os ids de estado que fecham o item e pedem confirmação. Vazio: o app decide pelo nome. |
| `appearance` | O ícone, a cor e os textos da fonte. [Abaixo](#aparência). |

#### Aparência

`[provides.work_items.appearance]` é opcional, e cada campo também. O que faltar usa o genérico do app.

```toml
[provides.work_items.appearance]
icon = "board"
color = "cyan"

[provides.work_items.appearance.labels.en]
item = "Jira ticket"
comment = "Comment on the ticket"
board = "Jira board"

[provides.work_items.appearance.labels.pt]
item = "Ticket do Jira"
comment = "Comentar no ticket"
board = "Quadro do Jira"
```

| Campo | Valores |
| --- | --- |
| `icon` | `list` (padrão), `issue` ou `board`. |
| `color` | `neutral` (padrão), `purple`, `blue`, `cyan`, `orange`, `red` ou `pink`. O tom muda com o tema, para manter o contraste; um valor como `#ff0000` é recusado. |
| `labels.en`, `labels.pt` | `item` (o item de origem de uma tarefa), `comment` (a ação de comentar nele) e `board` (o título do painel da sprint), até 40 caracteres cada. Sem o texto em português, vale o inglês. |

Os métodos que esses campos liberam:

| Método | Resposta |
| --- | --- |
| `work_items/source` | `{"source": null}` se o projeto não tem fonte, ou `{"source": {key, label, url, filters}}`. `key` identifica o recorte: projetos com a mesma dividem as listas e a vigia. Um filtro da configuração que muda a lista entra nela. Não consulte o serviço aqui. |
| `work_items/columns` | `{"columns": ["Novo", "Feito"]}`, na ordem do board (até 50). |
| `work_items/mentions` | `{"items": [...]}`: os itens que citaram o usuário há pouco. |
| `work_items/image` (`id`, `url`) | `{"file": "<id>"}` com o [conteúdo guardado](#arquivos-por-referência), ou `{"file": null}` se o endereço não é do serviço (o daemon tenta sem login). |

Além dos campos de sempre, `get` pode trazer `attachments` (`[{name, size, url}]`) e `pulls` (`[{number, url}]`).

### Pull requests

Um pull request é `{number, title, state, branch, commit, same_repo, created_at}`, com `state` `open`, `merged` ou `closed` e
`commit` com o SHA inteiro. `same_repo: false` é o de um fork.

| Método | Pedido | Resposta |
| --- | --- | --- |
| `pulls/view` | `number` | `{"pull": {..., checks, standing, size, closes}}`. `checks` é `{passed, pending, failed, failing: [{name, url}]}` do último commit; Sem permissão para ler os checks, mande `checks` nulo e o motivo em `checks_error`. `standing`, opcional, é o que falta para mesclar: `{draft, merge, review}`, com `merge` `ready` ou `conflict` e `review` `approved`, `changes_requested`, `required` (o repositório exige e falta) ou `not_reviewed`; mande nulo no que o serviço ainda não calculou. `size`, opcional, é o tamanho da mudança: `{additions, deletions, files}`. `closes`, as issues que ele fecha (`[{owner, repo, number}]`). |
| `pulls/find` | `branch`, `state` (opcional: `open`, o padrão, ou `merged`) | `{"pulls": [...]}`: os abertos, ou os mesclados, que saem dela. No mesclado, `commit` é o último que entrou, mesmo que a branch tenha andado. O core confere o `state` de cada um. |
| `pulls/list` | `state` (`open` ou `merged`), `limit` | `{"pulls": [...]}`, os mexidos por último primeiro. |
| `pulls/publish` | [abaixo](#publicar) | `{number, commit, url}` |
| `pulls/text` | `number` | `{title, body}`, o texto como está no serviço, com `body` vazio sem descrição. |
| `pulls/edit` | `number`, `title`, `body`, `expected` | `{title, body}`, como ficou. [Abaixo](#trocar-o-texto). |
| `issues/view` | `number` | `{title, state}` |

#### Publicar

O pedido traz `branch`, `title`, `message` (do commit), `body`, `files` (`[{path, executable, file, blob}]`, com `file` nulo no arquivo
apagado e `blob` com o SHA que o git dá ao conteúdo, para saber se ele já está lá), `start`, `base`, `parent`, `expected`, `rebuild` e `number` (nulo: abra um pull request; senão, só atualize a branch dele). O texto
já vem sem segredos e com as menções desarmadas, e quem pede é o usuário. Num provedor que vem com o app, o assistente também pode
publicar sem o clique ([Pull requests](../guias/app/assistente.md#pull-requests)); num plugin de fora, nunca.

1. O commit novo tem a árvore de `start` com os `files` por cima e `parent` como pai. Se `start` não está no serviço, responda `409`.
2. Se a branch existe e não está em `expected`, responda `409`: alguém empurrou ali.
3. Um pull request novo vai contra `base`, a branch de onde a tarefa partiu, ou contra a padrão se ela vem nula. Se `base` não está
   no serviço, responda `409` antes de publicar.
4. Só mova a branch para um commit que não descende do atual com `rebuild: true`. Nunca mova a branch padrão.

Com `number`, `title` e `body` não valem: a publicação nunca troca o texto de um pull request que já existe.

#### Trocar o texto

`pulls/text` e `pulls/edit` são opcionais. Um provedor declara o que tem a mais em `[provides.pulls]`:

| Campo | O que muda |
| --- | --- |
| `edit_text` | Atende `pulls/text` e `pulls/edit`: **Editar título e descrição** aparece. Sem ele, o texto só vale ao abrir, e trocar é recusado antes de publicar qualquer coisa. |
| `templates` | Onde o serviço procura o modelo de descrição (`[".github/pull_request_template.md"]`), na ordem: até 10 caminhos relativos. O nome do arquivo vale em qualquer caixa. |

Em `pulls/edit`, `title` ou `body` nulo fica como está. `expected` (`{title, body}`) é o que o usuário viu, igual ao que
`pulls/text` devolveu. Leia de novo e, se o texto já é outro, responda `409` sem gravar.

### Estado do repositório

`repos/status` recebe `repos` (`[{id, host, owner, repo}]`) e devolve `{"repos": [{id, repo, url, default_branch, ci, ci_url,
open_prs, my_prs, my_prs_failing, review_requested, open_issues, pushed_at, links, error}]}`. `ci` é `success`, `failure`, `pending` ou
`none`. `links` traz a página de cada contagem, com o nome dela. Um repositório com `error` não impede os outros, e pode vir com parte dos dados.

### Conta

`account/test` devolve `{account, items, note}`: a conta logada, se o serviço diz, quantos itens a configuração encontrou e uma linha
sobre a conexão, como o servidor em uso.

### Código

`code/overview` recebe `project` e devolve `{"overview": null}` se o repositório não está no índice, ou `{"overview": {...}}`. Só
`repo.name` é obrigatório. Responda `410` se a visão não vale neste projeto.

| Campo | Conteúdo |
| --- | --- |
| `server` | O endereço do índice. |
| `repo` | `{name, display_name, status, language, layer, owners, summary, tags, card_stale, commit, indexed_at, default_branch, files}`. O app compara `commit` com o HEAD local. |
| `entrypoints`, `central_files` | Por onde começar. Um arquivo é `{path, callers, files, symbol, line}`. |
| `docs`, `docs_total`, `api_pages` | A documentação ligada, `[{title, url}]`, e as contagens. |
| `used_by`, `used_by_total`, `uses` | Quem usa: `[{name, display_name, owner, repo, libs}]`. `owner` e `repo` ligam o item a um projeto cadastrado. |
| `outdated` | Bibliotecas atrás da última versão: `{repo, lib, version, latest, behind, path, line}`. `libs` tem o mesmo formato, sem `repo`. |
| `vulnerabilities` | `{critical, high, medium, low, stale, fetched_at, project_url, libs}`, com `libs` `[{lib, version, worst, ids}]`. |
| `partial` | As seções que falharam: `card`, `central_files`, `docs` ou `vulnerabilities`. |

### Modelos

`models/list` devolve uma página de benchmarks e preços: `{"models": [...], "next_cursor": "2"}`. O pedido traz `cursor`, nulo na primeira e o
`next_cursor` anterior nas outras, até 10 páginas. O daemon só pede quando o usuário atualiza, guarda o resultado e usa uma fonte por vez. O prazo
é de 60 s por página.

De cada modelo, só `slug` e `name` são obrigatórios. `id` é o identificador estável; sem ele, vale o par `slug` e `name`.

| Campo | Conteúdo |
| --- | --- |
| `creator`, `release_date` | Quem fez, e `AAAA-MM-DD`. |
| `intelligence_index`, `engineering_index`, `finance_index`, `legal_index`, `healthcare_index`, `strategy_index`, `economics_index` | Os índices, iguais ou maiores que zero. |
| `index_cost_usd`, `index_cost_per_task_usd` | Quanto custa rodar o índice de inteligência, inteiro e por tarefa. |
| `tokens_per_second`, `ttft_seconds`, `ttfa_seconds` | Velocidade, e o tempo até o primeiro token e até a resposta. |
| `price` | `{input, output, cached, cache_write}`, em dólares por milhão de tokens. Sem `input` e `output`, o preço é ignorado. |

`[provides.models]` aceita `site`, a página do serviço, que aparece no crédito dos dados, e `keys`, onde se consegue uma chave. Os dois em `https://`.

### Fala

O provedor transforma a fala do [ditado](../guias/app/tarefa.md#escolher-o-modelo) em texto. Cada modelo declarado aparece em **Modelo do ditado**.
Há um [exemplo completo](../guias/escrever-um-plugin.md#reconhecer-a-fala-do-ditado) em Python.

```toml
[provides]
label = "Exemplo"
capabilities = ["speech"]

[provides.speech]
streaming = true
models = [{ id = "grande", label = "Grande" }, { id = "rapido", label = "Rápido" }]
```

| Campo | Regra |
| --- | --- |
| `models` | Até 30, com `id` e `label`. Sem nenhum, o provedor aparece uma vez, e `model` chega nulo. |
| `streaming` | `true`: o provedor acompanha a fala e atende também `start`, `audio` e `cancel`. Sem ele, só `finish`. |

O áudio é sempre PCM de 16 bits, mono, 16 kHz. Cada ditado tem um id em `session`.

| Método | Pedido | Resposta |
| --- | --- | --- |
| `speech/finish` | `session`, `model`, `language`, `project`, `branch`, `words`, `sample_rate`, `seconds` e `file` | `{"text": "..."}`, o ditado inteiro. Sem fala, mande o texto vazio. |
| `speech/start` | os mesmos, sem `seconds` e `file` | `{}`. O áudio só começa depois dela. |
| `speech/audio` | `session`, `project` e `audio` (o pedaço em base64, de até 10 s) | `{"text": "..."}` com tudo o que já foi reconhecido, e não só o pedaço, ou `{}` se nada mudou. |
| `speech/cancel` | `session` e `project` | `{}`. O usuário desistiu, ou a sessão falhou: solte o que guardou dela. |

- `language` é `pt`, `en`, `es`, `it` ou nulo, quando o usuário deixa no automático. `project` é nulo fora de um projeto cadastrado.
- `words` traz até 200 termos prováveis: o nome do projeto, o vocabulário do usuário e os nomes técnicos comuns.
- `file` é a gravação inteira num WAV, [por referência](#arquivos-por-referência). Mande-a ao serviço com [`form`](#formulário-com-arquivo). Quem acompanhou a fala pode ignorá-la. O plugin não lê o arquivo: para reconhecer a fala no próprio processo, use `streaming`.
- Um pedaço só chega depois da resposta do anterior: se o provedor demora, o seguinte vem maior.
- Um ditado vai até 10 minutos. No limite, o app fecha a gravação e pede o texto.

O texto que volta é cortado em 50 mil caracteres e perde os caracteres de controle. O áudio fica só na memória do daemon e some com o ditado.

### Conferência das mudanças

`review/check` recebe o que uma tarefa mudou e devolve os problemas que o plugin achou. Eles aparecem em **Revisar mudanças** e vão ao agent que
revisa a tarefa, que os confirma antes de aceitar. Eles não impedem o merge: para isso há o [gancho](extensoes.md#interceptação) `before_merge`.

```json
{"project": {"id": "0193…", "name": "app", "path": "/home/u/app", "remote": null}, "task_id": "0193…", "commit": "9f2c…", "target_branch": "master",
 "files": [{"path": "src/a.rs", "old_path": null, "change": "modified", "additions": 1, "deletions": 0, "binary": false, "truncated": false, "patch": "@@ …"}], "omitted": 0}
```

```json
{"summary": "12 regras", "findings": [{"severity": "high", "problem": "Chave de API no código", "file": "src/a.rs", "line": 3, "fix": "Leia de uma variável"}]}
```

- `commit` é onde a worktree está. O diff também traz o que ainda não foi para um commit.
- O diff vai como está, sem tirar segredos. O pedido leva até 700 KiB dele: o arquivo que não cabe vem com `truncated` e sem `patch`. `omitted`
  conta os que ficaram de fora da lista.
- `findings` é obrigatório, e vazio quer dizer que está tudo certo. Em cada um, `severity` (`high`, `medium` ou `low`) e `problem` são
  obrigatórios. O que vier fora do formato é descartado, com o motivo no log do plugin. Valem os 50 primeiros.
- O mesmo diff não é mandado de novo por 10 minutos, a menos que o usuário clique em **Conferir de novo**.

### Itens para o `@`

Com `context_items`, o plugin acrescenta itens ao [`@` da conversa](../guias/app/chat.md#contexto-na-mensagem): uma página, um documento, um alerta.

`context/list` recebe o que o usuário digitou, e `query` vazia ao abrir o menu:

```json
{"project": {"id": "0193…", "name": "app", "path": "/home/u/app", "remote": null}, "query": "login", "limit": 20}
```

```json
{"items": [{"id": "pagina/42", "title": "Decisão do login", "detail": "Espaço do time"}]}
```

`context/get` recebe `{"project": …, "id": "pagina/42"}` na prévia e no envio, e devolve o texto:

```json
{"title": "Decisão do login", "text": "Senha vazia é recusada…", "url": "https://docs.exemplo.com/42",
 "fields": [{"label": "Autor", "value": "Ana"}, {"label": "Estado", "value": "Aprovada"}]}
```

- `id` volta como você o mandou, com até 300 caracteres e sem controle. `title` é obrigatório, e `detail` é uma linha curta. O item fora do formato
  ou com `id` repetido sai da lista, com o motivo no log do plugin. Valem os 20 primeiros.
- `text` é obrigatório. Ele entra na mensagem como dado, sem segredos, com até 8.000 caracteres: ponha o mais importante antes.
- `url` (só `https`) e `fields` são opcionais e servem à tela: o endereço abre a partir da conversa, e os campos aparecem nos detalhes da
  referência. Valem 8 campos, com valor de até 500 caracteres. O agent não os lê: repita em `text` o que ele precisa saber. Um campo ou
  endereço fora do formato some sem derrubar o item.
- O menu guarda a resposta por um minuto. Um erro em `context/list` só tira o seu grupo do menu. Em `context/get`, ele impede o envio.

### Conferir a configuração

`config/check` recebe `config` quando o usuário salva a configuração de um plugin que vem com o app. Responda `400` com o motivo se um campo depende de
outro que falta. É opcional.

`remotes/parse`, do plugin para o daemon, recebe `{"urls": [...]}` (até 1.000 endereços do git) e devolve em `remotes`, na mesma ordem, o
`{provider, host, owner, repo}` de cada um, ou `null`. Serve para achar o projeto numa lista de repositórios.

## Chamadas com o login do usuário

`http/request` faz um pedido HTTPS pelo plugin. O daemon põe a credencial, e o plugin não a recebe.

```json
{"jsonrpc":"2.0","id":3,"method":"http/request","params":{"method":"POST","url":"https://empresa.atlassian.net/rest/api/3/search/jql","headers":{"accept":"application/json"},"json":{"jql":"assignee = currentUser()"}}}
{"jsonrpc":"2.0","id":3,"result":{"status":200,"text":"{\"issues\":[]}"}}
```

- **Domínios e origens locais:** só os do [`http` do manifesto](plugins.md#segredos), aprovados ao ligar, e os que o usuário liberou nas [extensões](extensoes.md#chamadas-com-credencial), que vencem os do manifesto. As extensões aceitam domínios HTTPS na porta padrão (ex.: `empresa.atlassian.net`) ou origens HTTP em loopback, na porta exata (ex.: `http://127.0.0.1:49374`, `http://localhost:49374`, `http://[::1]:49374`). Sem porta, `http://localhost` libera só a 80. Funciona com
  `permissions.network = false`.
- **Cabeçalhos:** `accept`, `accept-language`, `content-type`, `if-match`, `if-none-match`, `mcp-session-id`, `mcp-protocol-version` e `x-*`. O de autenticação é do daemon. Quando o servidor devolve `Mcp-Session-Id`, ele volta em `result.headers["mcp-session-id"]`.
- **Redirecionamento:** só para o mesmo esquema, host e porta. Um `GET` segue qualquer um; os outros métodos, só o `307` e o `308`, que repetem o pedido como ele é.
- **Corpo:** `json` ou [`form`](#formulário-com-arquivo), não os dois.
- **Limites:** 60 s e 8 MB de resposta. Um `404` não é erro de protocolo: vem em `status`.
- **401:** o daemon resolve a credencial de novo e repete o pedido uma vez.

### Arquivos por referência

Uma mensagem do protocolo tem 1 MiB, então os conteúdos grandes ficam no daemon e o plugin só vê o id. No corpo, `{"$file": "<id>"}`
vira o conteúdo em base64: `{"content": {"$file": "f1"}, "encoding": "base64"}`. Com `save: true`, a resposta (até 12 MB) fica guardada
e volta como `file`. Cada id é só do plugin a que foi entregue e some no fim da operação, ou em 10 min.

### Formulário com arquivo

Com `form`, o corpo sai em `multipart/form-data`, o formato em que os serviços recebem arquivo. O daemon monta o corpo e o `content-type`:

```json
{"method":"POST","url":"https://api.exemplo.com/v1/audio","form":{"model":"grande","words[]":["Cargo.toml","clippy"],"file":{"$file":"<id>","name":"ditado.wav","type":"audio/wav"}}}
```

Cada campo é um texto, um número, um booleano, um arquivo ou uma lista deles, que repete o campo. No arquivo, `name` e `type` são opcionais, e o conteúdo
vai inteiro, sem base64.

## Os que vêm com o app

Ficam em `crates/official-plugins`, cada um com o manifesto e o esquema na pasta do seu id. Rodam numa thread do daemon, por um canal em
memória, com este mesmo contrato. Já vêm ligados e não têm pasta nem aprovação. O id deles é reservado.

O ai-memory, o Code Index e o webhook falam com um endereço do próprio usuário, e os dois primeiros também com a CLI dele. Para isso há pedidos que só um oficial faz; a um
plugin de fora, o daemon responde `-32003`:

| Pedido | O que faz |
| --- | --- |
| `server/info` | `{config}` → `{url}`: o endereço do servidor, sem o login. |
| `server/request` | `{config, path}` → `{status, text}`: um `GET` no servidor. |
| `server/post` | `{config, content_type, body}` → `{status, retry_after}`: um `POST` no endereço do usuário, como ele o escreveu. |
| `server/tools`, `server/call` | As ferramentas do MCP do servidor (`/mcp`) e a chamada de uma: `{config, name, arguments}`. |
| `cli/run` | `{args, folder, timeout_ms}` → `{ok, stdout, stderr}`: a CLI do plugin, sem shell, na pasta que o daemon mandou no contexto. |
| `process/start` | `{program, args}` → `{pid}`: um programa que fica aberto, um por plugin, encerrado com a sessão dele. Só o Navegador. |
| `process/status`, `process/stop` | `{running}`, e encerra o programa com tudo o que ele abriu. |
