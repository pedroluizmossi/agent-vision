# Extensões de plugins

Com o token mestre, leia a política em `/api/plugins/{id}/extensions` e envie o objeto completo por PUT. Campos ausentes voltam ao padrão. Mudanças reiniciam o processo. Para revogar tudo, envie `{}`.

## Credenciais

Para uma chave só do plugin, prefira os [segredos do manifesto](plugins.md#segredos), que o usuário preenche na tela. Use estas referências para uma chave que já está em outro lugar ou para restringir por projeto.

Exemplo de política para um plugin de confiança que precisa autenticar no GitHub.

```json
{"credentials":{"github":{"from":"env","var":"GITHUB_TOKEN"}}}
```

Também aceita `{"from":"command","command":["pass","show","github"]}`. O comando roda como o usuário do daemon, fora do sandbox. Só cadastre comandos confiáveis. Até oito referências. O daemon entrega cada valor em `initialize.credentials` pelo stdin, pois o bubblewrap expõe os argumentos de ambiente. O plugin recebe o segredo em claro e pode copiá-lo ou transmiti-lo. Confira o código inclusive ao atualizar. Não devolva segredos em resultados ou logs.

## Chamadas com credencial

`http` libera domínios para o [`http/request`](provedores.md#chamadas-com-o-login-do-usuário), cada um com a credencial que o daemon põe no pedido. Ao
contrário de `credentials`, o plugin não recebe o valor.

```json
{"http":[
  {"host":"empresa.atlassian.net","auth":{"source":{"from":"vault","name":"jira"},"scheme":"basic"}},
  {"host":"api.exemplo.com","auth":{"source":{"from":"env","var":"EXEMPLO_KEY"},"scheme":{"header":"X-Api-Key"}}}
]}
```

`source` é uma variável, um comando ou um segredo do [cofre](../guias/conexoes.md#cofre). `scheme` é `bearer` (o padrão), `basic` (o valor é `usuário:senha`) ou
`{"header": "<nome>"}`. Sem `auth`, o pedido sai sem credencial. Até 16 domínios, com o nome exato, só de endereço público, ou uma origem desta máquina, como
`http://localhost:49374` (sem porta, a 80). `localhost` e `127.0.0.1` são origens diferentes. Liberar um domínio vale
para qualquer método (`GET`, `POST`...). Com restrição de projeto, `http` não aceita `auth`.

## Ferramentas

`tools_without_preset: true` oferece o plugin a novas tarefas sem preset nos projetos permitidos. Só o usuário concede esse acesso. No máximo oito plugins ativos podem receber a opção. Ela vem desligada. Na revogação, as tarefas que já tinham o plugin sem preset perdem o acesso nas próximas chamadas.

O daemon inclui em `tools/call.context` os campos `task_id`, `agent`, `project_id` e `preset_id`. Os dois últimos podem ser nulos. Argumentos do modelo ficam separados em `arguments`.

## Eventos ao vivo

Com `live_events: true` e contribuição `events`, a mensagem `event` traz `event.kind`. Com `tasks:read`, chegam `turn_result` (custo, duração, erro), `permission_request` e `permission_decision` com `task_id` e `seq`. Com `work_items:read`, chega `work_items_changed` com a contagem. Com `workflows:read`, chega `workflow_run` com `run`, `workflow` e `status` quando uma execução espera uma resposta (`waiting_human`) ou acaba. `services_changed` sinaliza mudança sem detalhes. Com `projects:read`, o daemon envia também uma transição de serviço com o identificador do projeto e do serviço. Os estados são `started`, `ready`, `unhealthy`, `stopped` e `exited`. A saída inesperada informa o código, inclusive quando o processo retornou zero. Nunca são enviados o comando, as variáveis ou o log.

```json
{"delivery_id":"a2ea4bba-dcfa-414d-ae99-27cff2e8b09b","event":{"kind":"service_status","service_id":"19a243ac-9a36-46d3-a453-435d3980d27e","project_id":"11111111-1111-4111-8111-111111111111","status":"exited","exit_code":1}}
```

### Entrega e recuperação

Com [protocolo 1.1](plugins.md#initialize), `event_ack` e `schedule_ack` transformam as respectivas notificações em pedidos JSON-RPC. O daemon grava a entrega no SQLite antes do envio. Responda com sucesso depois de concluir o trabalho. Queda, erro ou falta de resposta em 30 s deixam a entrega pendente. Após cinco segundos e com o processo disponível, o daemon tenta novamente. A fila persiste ao reiniciar o daemon. Use `delivery_id` para deduplicar efeitos, pois o mesmo pedido pode voltar se a confirmação se perder. Sem a capacidade correspondente, a entrega termina ao enfileirar a notificação no canal, sem confirmação de execução.

A fila é compartilhada por eventos e agenda. Cada categoria preserva a ordem de chegada. Durante a espera por nova tentativa, a outra categoria pode avançar. A fila aceita 512 pendências por plugin. Excesso de eventos e atrasos no barramento contam em `dropped`. A garantia começa após a gravação. Eventos ainda no barramento não são recuperados após a queda do daemon. Uma nova aprovação ou troca de política inicia uma fila e histórico novos para impedir que permissões antigas sejam reutilizadas. O feed durável `changes` mantém seu próprio cursor.

## Projetos

`projects` associa o UUID de cada projeto a `{"enabled":true,"config":{}}`. Use `only_listed_projects:true` para excluir projetos sem regra e tarefas sem projeto. A regra vale no catálogo e chamada das ferramentas, nas fontes de work items e nos pedidos sobre repositórios (pull requests, CI e links), que só chegam para o repositório de um projeto permitido. As chaves locais sobrepõem as globais em `context.config` das ferramentas e `config` de work items. Com uma regra de projeto ou lista fechada, o daemon filtra o feed, os eventos, as ações de tarefa e os ganchos por projeto. Sem projeto identificável, omite os eventos, inclusive exclusões sem tarefa disponível. Notificações globais de serviços ficam de fora. A ponte REST restrita aceita somente GET de tarefa pelo UUID e GET de `health`, `git` ou `commits` do projeto, ainda sujeitos aos escopos do manifesto.

Com restrição de projeto, coloque as referências de credenciais dentro do projeto e use um único projeto habilitado em lista fechada. Cada instalação usa um processo e uma pasta de dados. Para separar segredos de equipes diferentes, use instalações com IDs distintos. Não compartilhe a mesma pasta de dados entre equipes.

```json
{
  "only_listed_projects": true,
  "projects": {
    "11111111-1111-4111-8111-111111111111": {
      "enabled": true,
      "credentials": {"github":{"from":"env","var":"GITHUB_TOKEN"}},
      "read_files": ["README.md"]
    }
  }
}
```

## Ações

Registre até 24 entradas em `actions`, por exemplo `[{"id":"revisar","label":"Revisar","location":"task"}]`. Use `palette` para a paleta e `task` para o menu Mais e os menus contextuais de tarefas. O plugin recebe `ui/action` com `id` e `task_id` opcional e responde com `{"text":"Concluído"}`. A mensagem de um erro do plugin (código positivo) aparece para o usuário; a de qualquer outra falha fica só no log do plugin.

Para oferecer uma opção no menu de contexto, registre a ação com a `location` correspondente.
Por exemplo, `{"id":"historico","label":"Ver histórico","location":"file"}`. O clique chama
`ui/action` com `surface` igual à localização, além do `id` da ação.

| Localização | Onde aparece | Método e contexto |
| --- | --- | --- |
| `project` | menu de contexto do projeto | `ui/action` com `project_id` |
| `file` | menu de contexto do arquivo | `ui/action` com `resource: {"kind":"file","path":"src/main.rs"}` e `task_id` ou `project_id` |
| `session` | menu de contexto da sessão | `ui/action` com `project_id` e `resource: {"kind":"session","agent":"codex","id":"abc"}` |
| `dashboard` | cartão na tela Início | `ui/render` com `surface: "dashboard"` |
| `chat` | botão no cabeçalho da conversa (abre painel lateral) | `ui/render` com `surface: "chat"` e `task_id` ou `project_id` |
| `message` | menu e botão de captura em cada mensagem | `ui/action` com `surface: "message"`, `task_id` e `interaction` |
| `task_details` | seção dobrável na barra lateral direita (**Detalhes**) | `ui/render` com `surface: "task_details"` e `task_id` (aceita `icon` e `badge`) |
| `composer_toolbar` | botão na barra do campo de envio (abre painel lateral) | `ui/render` com `surface: "composer_toolbar"` e `task_id` ou `project_id` (aceita `icon` e `badge`) |
| `composer_chip` | pílula de contexto acima do campo de envio (some se vazia) | `ui/render` com `surface: "composer_chip"` e `task_id` ou `project_id` (aceita `icon` e `badge`) |
| `chat_header` | botão/badge no cabeçalho da conversa (abre painel lateral) | `ui/render` com `surface: "chat_header"` e `task_id` (aceita `icon` e `badge`) |
| `chat_banner` | faixa discreta no topo da conversa (some se vazia) | `ui/render` com `surface: "chat_banner"` e `task_id` (aceita `icon`) |
| `turn_footer` | botão no rodapé de cada turno concluído | `ui/action` com `surface: "turn_footer"`, `task_id` e `interaction: {id, values: {text}}`, com o id da ação e o texto da resposta, cortado em 4096 bytes (aceita `icon`) |
| `settings_section` | página dedicada em **Configurações → Extensões** | `ui/render` com `surface: "settings_section"` (aceita `icon`) |

O app envia um único vínculo por arquivo, `task_id` ou `project_id`. Com tarefa, o daemon
resolve o projeto a partir da pasta dela. O daemon confere o cadastro, a localização aprovada e
as restrições por projeto a cada chamada, inclusive nas interações seguintes do painel.
O caminho é relativo, com separador `/` e sem `..`. A identificação não concede acesso ao disco
nem inclui o conteúdo do arquivo ou o histórico da sessão. Trate os identificadores como dados
não confiáveis.


O resultado da ação abre um painel com texto simples e blocos opcionais. O objeto opcional `fields` aceita até 32 pares de rótulo e texto. HTML e scripts nunca são interpretados.

## Telas

A localização `screen` registra uma tela na paleta e na rota `/plugins/$pluginId/$screenId`. O app pede `screen:true` e o daemon chama `ui/render`, que devolve o mesmo formato do painel. A leitura pode se repetir, portanto o plugin deve renderizar sem efeitos colaterais.

`Ctrl` + rodinha e `Ctrl+=`, `Ctrl+-` e `Ctrl+0` não tratados pelo plugin mudam o tamanho da tela dele; o plugin que chama `preventDefault()` nesses eventos continua com o próprio zoom, como o Excalidraw.

O autor pode sugerir ações no manifesto. Ao ligar, o diálogo de aprovação (e o `av plugin enable`) já libera as que o usuário deixar marcadas; depois, ele pode copiá-las para o rascunho e revisar antes de conceder. Só as ações da política aprovada aparecem no app. Um exemplo de declaração é

```toml
[[contributes.actions]]
id = "resumo"
label = "Resumo"
location = "screen"
navigation = true
icon = "list_checks"
window = true
badge = true
```

Em telas, `navigation` cria uma entrada no menu do topo (o usuário [pode mudar isso](../guias/plugins.md#integrar-uma-tela-ao-app)), e `window` ganha um botão próprio na faixa de ferramentas. `sidebar` criava um link acima dos projetos: ainda é aceito, mas nenhum plugin aparece mais ali, e a tela que só tem ele vai para o menu do topo. A posição de encaixe é compartilhada pelas telas do mesmo lado: `side`, só com `window`, escolhe a faixa inicial, `right` (padrão) ou `left`, e o usuário pode mover cada tela para outra posição, inclusive embaixo. Uma aparece por vez, e o usuário [pode empilhar duas](../guias/plugins.md#integrar-uma-tela-ao-app). `native_browser` troca a tela pelo navegador da janela no app desktop, e só vale num plugin que vem com o app. Os ícones aceitos são `list_checks`, `notebook`, `timer`, `calendar`, `globe`, `pencil_ruler`, `files`, `git_branch`, `search` e `puzzle` (padrão). `badge` mostra um contador no botão da faixa e no do topo. Todos vêm desligados. Com contador ativo e o botão à vista, o app consulta `ui/render` a cada 30 segundos em primeiro plano e após interações. Para exibir a contagem, inclua `badge` inteiro de 0 a 999999 na resposta. Omita para esconder. Renderizar sem interação deve ser uma leitura sem efeitos colaterais. As contribuições `palette` e `screen` registram ações configuráveis com id `plugin.<id>/<ação>`, sem teclas padrão.

### Blocos interativos

Com a capacidade `ui_blocks`, uma resposta de `ui/action` ou `ui/render` pode incluir até 24 blocos, totalizando 64 KiB. Blocos desconhecidos ou inválidos são descartados, e o log do plugin diz quais.

```json
{
  "text": "Execuções da equipe",
  "blocks": [
    {"type":"markdown","text":"**Últimas 24 horas**"},
    {"type":"table","columns":["Projeto","Estado"],"rows":[["Site","Pronto"]]},
    {"type":"chart","label":"Tarefas","points":[{"label":"Prontas","value":8},{"label":"Em curso","value":2}]},
    {"type":"form","id":"filtrar","label":"Filtrar","inputs":[{"id":"autor","label":"Autor","required":true}]},
    {"type":"button","id":"limpar","label":"Limpar filtro"}
  ]
}
```

Markdown só admite formatação local, sem HTML, links ou mídia externa. Tabelas aceitam 12 colunas e 100 linhas. O gráfico de barras aceita até 50 valores não negativos. Formulários têm até 16 entradas de texto. Não solicite senhas ou tokens por formulários. Use referências de credenciais.

O app envia a interação explicitamente para a mesma ação, preservando a tarefa e a tela. Exemplo de campo adicional em `params` para o formulário acima.

```json
{"interaction":{"id":"filtrar","values":{"autor":"Maria"}}}
```

No SDK TypeScript, implemente `panel(ctx, request, screen)` e devolva `PluginPanelData`. O método recebe `PanelRequest` com `id`, `task_id` opcional e `interaction` opcional. O método genérico `extension` continua tendo precedência. Todos os SDKs aceitam estes blocos por JSON.

| Bloco | Campos e interação |
|---|---|
| `tabs` | `id`, `label`, `value` e de 1 a 12 `options` com `id`, `label`, `count` e `tone` opcionais para contagem e cor. A aba ativa precisa existir. Envia `values.value`. |
| `search` | `id`, `label` e `value` inicial opcional. Após uma pausa na digitação envia `values.query`. Mantenha o mesmo id para preservar o foco. |
| `progress` | `label`, `value` e `max` inteiros sem sinal, máximo positivo e valor até o máximo. |
| `delegate` | `id`, `prompt` de até 8192 bytes e UUID `project` opcional. Abre o formulário nativo só após clique. O usuário decide o envio. A interação devolve o ID da tarefa principal em `values.task`. |
| `mcp_app` | `uri` (`ui://...`), `title`, `height` (120 a 2400) e `full_bleed` opcionais. Renderiza um recurso HTML isolado (`resources/read`, capacidade `mcp_apps`) no iframe `/api/mcp-app-frame` sem acesso à rede nem ao token mestre, com ponte `tools/call` restrita ao próprio plugin. |

### Interfaces `ui://`

A interface de um bloco `mcp_app`, ou de uma ferramenta com `_meta.ui.resourceUri` ([`resources/read`](plugins.md#resourcesread)), é um
HTML que conversa com o app por JSON-RPC em `postMessage`, como no MCP Apps (`2025-11-21`). Um app feito com o SDK
`@modelcontextprotocol/ext-apps` conecta sem mudança. O HTML precisa ser um arquivo só, com script e estilo dentro: a página não tem
rede (`connect-src 'none'`), cookies nem `localStorage` de verdade, só um em memória.

| Mensagem | Sentido | O que faz |
| --- | --- | --- |
| `ui/initialize` | app → host | Devolve `hostContext`: `theme`, `locale`, `displayMode` (`inline` no cartão da conversa, `fullscreen` no painel e na tela cheia), `availableDisplayModes` e `styles.variables` com os nomes do padrão (`--color-background-primary`...). Fora do padrão vão `projectId`, `agent-vision/panel`, que diz se é o painel do plugin, e, no painel, `agent-vision/screen-project`: o id do projeto da tela ao lado, senão o do espaço de trabalho com um projeto só, ou `null`, e `agent-vision/workspace`: o espaço de trabalho escolhido no topo (`{id, name, projects}`, com os ids dos projetos), ou `null`. Com uma escolha feita em algum painel de arquivos, vem também `agent-vision/folder`: o id do projeto, `ws:<id>` de um espaço de trabalho ou `null` para seguir o app. `agent-vision/projects-revision` é um número que muda quando um projeto ou um espaço de trabalho é criado, editado ou removido: releia os seus. Os tokens `--ui-*`, a fonte e o tamanho da letra do app já estão no documento: meça o texto em `rem` (`.875rem` é o normal da interface) para acompanhar **Tamanho da fonte**. |
| `ui/notifications/tool-input`, `ui/notifications/tool-result` | host → app | Os argumentos e o resultado da chamada que abriu a interface, e de cada chamada seguinte da mesma fonte sobre o mesmo item. Chega só o texto do resultado (`content`), sem `structuredContent`. De um resultado maior que o que a conversa guarda (16.000 caracteres por padrão) chega só `{"meta": {"id", "title"}}`: releia o item por uma ferramenta. |
| `ui/notifications/host-context-changed` | host → app | O tema, o idioma, o projeto ou o modo mudou. |
| `tools/call` | app → host | Chama uma ferramenta da própria fonte, menos as que ela reservou ao modelo (`_meta.ui.visibility` sem `"app"`). Resposta de até 4 MiB. |
| `ui/message` | app → host | Propõe um texto de até 4.000 caracteres para a conversa. O usuário decide se o insere no rascunho. |
| `ui/open-link` | app → host | Propõe abrir um link `https://` de até 2.048 caracteres. Só abre com o clique do usuário. |
| `ui/request-display-mode` | app → host | Sair da tela cheia é livre. Entrar espera o clique do usuário. |
| `ui/notifications/size-changed` | app → host | A altura que a interface quer na conversa, de 48 a 1.200 px. |
| `ui/notifications/agent-vision/item` | app → host | `{id}`: o item que o painel mostra agora, o mesmo `meta.id` dos resultados. Com ele, a [linha da conversa](../guias/app/tarefa.md#interfaces-de-ferramentas) sabe se o item já está à vista. Sem ele, ela sempre oferece **Ver**. |
| `ui/notifications/agent-vision/open-file` | app → host | `{projectId, path, mode, line?}`: abre um arquivo do projeto no editor central (`mode` `view` ou `diff`) ou no editor do usuário (`external`). `path` é relativo ao projeto. Só vale no painel e com o foco nele, para uma interface não trocar a tela sozinha. |
| `ui/notifications/agent-vision/folder` | app → host | `{folder}`: muda a escolha em comum dos painéis de arquivos, no formato de `agent-vision/folder`. O app guarda e avisa os outros painéis. Só vale no painel. |
| `ui/agent-vision/add-project` | app → host | Abre o **Adicionar projeto** e responde `{projectId}` com o que o usuário adicionou, ou `null` se ele desistir. Quem escolhe a pasta é sempre o usuário. Só vale no painel e com o foco nele. |
| `ui/agent-vision/edit-workspace` | app → host | Abre o editor do espaço de trabalho de `workspaceId`, ou de um novo sem ele, e responde `{workspaceId}` com o que o usuário salvou, ou `null` se ele desistir ou excluir. Só vale no painel e com o foco nele. |
| `ui/resource-teardown` | host → app | A interface vai sair da tela. Grave o que falta e responda: o host espera até 1 segundo. |

#### Kit de interface

Com `<meta name="agent-vision-ui" content="1">` no HTML, o app põe na página, antes dos scripts dela, os componentes do ui-sdk como
tags, o estilo padrão deles e o objeto `av`. O kit faz a apresentação (`ui/initialize`) e responde à despedida: uma interface que já
fala o protocolo por conta própria não deve pedi-lo. O número é a versão do contrato. O app mostra um aviso se não tem a pedida.

| Em `av` | O que faz |
| --- | --- |
| `call(nome, args)` | Chama uma ferramenta da própria fonte. Devolve `structuredContent`, ou o texto lido como JSON, ou o texto. Um `isError` rejeita a promessa com a mensagem. |
| `on(nome, função)` | Escuta `context` (tema, idioma, modo, `projectId` e `panel`; chama já com o de agora), `result` e `input` (a chamada de um agent, já lida; a última que chegou antes não se perde) ou `close` (o app espera a promessa por até 1 segundo). Devolve a função que para de escutar. |
| `context`, `ready` | O contexto de agora, e a promessa que resolve quando ele chega. |
| `toast(texto, { error, description })` | Um aviso que some sozinho. |
| `confirm({ title, text, action, cancel, danger })` | Pergunta antes de agir. Resolve `true` só se o usuário confirmar. |
| `message(texto)`, `openLink(url)`, `fullscreen(ligar)` | `ui/message`, `ui/open-link` e `ui/request-display-mode`. |
| `height(px)`, `showing(id)` | `ui/notifications/size-changed` e `ui/notifications/agent-vision/item`. |

Componentes da versão 1: `alert-dialog`, `button`, `checkbox`, `collapsible`, `combobox`, `command`, `dialog`, `field`, `input`, `label`,
`listbox`, `menu`, `number-input`, `popover`, `progress`, `radio`, `resizable`, `scroll-area`, `segmented-control`, `select`, `separator`,
`slider`, `switch`, `tabs`, `textarea`, `toast`, `toggle`, `toolbar`, `tooltip` e `tree`. As partes e os eventos de cada um estão na
[documentação do ui-sdk para web components](https://ui-sdk.dev/web.md). O estilo do kit fica numa camada CSS (`@layer ui-sdk`): qualquer
regra da página vence.

#### Itens na conversa

Ponha em `meta.id` e `meta.title` do resultado (um JSON em texto) o item de que ele fala: a conversa mostra uma interface por item, na
chamada mais recente, e as interfaces abertas do mesmo item se atualizam ao vivo. Sem `meta.id`, cada chamada ganha a sua.

Em `form`, `inline: true` permite um único campo de texto com botão ao lado. Os campos aceitam também `kind` igual a `textarea` (multilinha), `time` (HH:MM), `project` e `task`. Os seletores locais enviam só o UUID escolhido ou texto vazio. Em `list`, `group` dá nome ao grupo recolhível e `tone` escolhe o indicador (`info`, `accent`, `danger`, `warning`, `success`, `muted`, como nas abas). Uma linha pode referenciar UUIDs em `project` e `task` para mostrar o projeto e um link com o estado atual da tarefa. Nenhum desses controles concede acesso à API.

O formulário também aceita data e seleção de opções. Use `kind: "date"` com valor inicial no formato `AAAA-MM-DD` ou `kind: "select"` com até 32 opções `{id,label}`. A seleção envia o id, permitindo modelar prioridades e categorias sem regras específicas no app. Sem `kind`, o campo é de texto.

```json
{"type":"form","id":"filtro","label":"Aplicar","inputs":[
  {"id":"dia","label":"Data","kind":"date"},
  {"id":"nivel","label":"Prioridade","kind":"select","value":"normal","options":[{"id":"normal","label":"Normal"},{"id":"alta","label":"Alta"}]}
]}
```

Uma lista aceita até 100 linhas com ids distintos e até 12 itens de menu comuns. Para cada linha, informe `checked` para habilitar um checkbox e `detail` para o texto secundário. O menu abre pelo botão ou pelo clique direito.

```json
{"type":"list","id":"registros","items":[{"id":"ab","label":"Relatório","detail":"Equipe","checked":false}],"menu":[{"id":"abrir","label":"Abrir"}]}
```

A interação tem o id do bloco e envia `values` como `{"item":"ab","checked":"true"}` ou `{"item":"ab","action":"abrir"}`. A resposta do plugin determina o novo estado. Valide o id do item, a operação e as permissões antes de alterar dados.

Um botão envia `values` vazio. Valide os dados no plugin e devolva o painel atualizado. O daemon confere novamente a autorização da ação. A interação não escolhe método RPC, URL nem outro plugin.

## Interceptação

`hooks:["before_submit","before_merge"]` consulta o plugin antes de gravar novas tarefas no daemon, inclusive nas delegações, reenvios e envios internos, e antes de mesclar uma worktree. O pedido `hook` contém `kind` e `input` com agent, preset, autonomia efetiva, `project_id`, `parent_id` na delegação e `task_id` no merge. Não há veto de novas mensagens numa tarefa existente. Responda `{"allow":true}` ou `{"allow":false,"reason":"..."}`. Falha, resposta sem aprovação ou prazo vencido interrompem a operação. O prazo é de 5 s por resposta e 15 s no total. A ponte `api` do plugin fica bloqueada durante o gancho para evitar recursão.

## Arquivos

Em cada projeto habilitado, `read_files:["README.md","src/main.rs"]` concede leitura de até 64 arquivos específicos. O plugin chama `project/read` com `project_id` e `path` e recebe `text` em UTF-8 (64 KiB). Sem links, pastas ocultas, caminhos absolutos ou escrita. Escolha apenas arquivos que o plugin pode receber integralmente.

## Agenda

Escolha `interval_secs` de 60 a 604800 ou `cron` em UTC com cinco campos (minuto, hora, dia do mês, mês, dia da semana). O dia da semana aceita nomes (`MON`...) ou os números do cron do Unix (0 ou 7 = domingo, 1 = segunda...). Com dia do mês e dia da semana restritos ao mesmo tempo, a ocorrência precisa bater nos dois (no cron do Unix, basta um). Exemplo para dias úteis às 9h UTC:

```json
{"cron":"0 9 * * MON-FRI"}
```

A agenda mantém o processo ativo. O primeiro disparo é futuro. A mensagem `schedule` inclui o horário original `at` em UTC e `delivery_id`. O daemon persiste a próxima ocorrência junto com a fila. Se várias datas passaram durante uma parada, recupera uma ocorrência atrasada e preserva o alinhamento dos horários futuros.

## Diagnóstico

`GET /api/plugins/{id}/diagnostics` exige o token mestre. Traz a negociação da sessão em `protocol`, o próximo horário em `next`, os contadores `pending` e `dropped` e as 50 últimas tentativas de agenda em `history`. Cada uma tem `at`, `finished`, `delivery_id` e `status` (`ok` confirmado, `retry` pendente, `sent` enviado sem confirmação).

`methods` agrupa os pedidos do daemon por método, `http` os pedidos do plugin para fora por domínio (vazio: não liberado; `server` e `cli`: o serviço local de um oficial) e `versions` os pedidos por versão do plugin. Cobrem os [dias guardados](../guias/plugins.md#saber-se-o-plugin-está-funcionando). Cada grupo traz `count`, `errors`, `canceled`, `total_us` e `max_us`. Em `methods`, `solo` é quantos pedidos o plugin atendeu sem outro ao mesmo tempo, e `solo_us`, `http_calls` e `http_us` são o tempo deles, os HTTP que causaram e a espera por eles. `life` conta `start`, `crash` e `start_failed`.

No Linux, `usage` estima RSS em bytes e CPU acumulada em milissegundos lendo o processo do sandbox e até 255 descendentes vivos em `/proc`. Memória compartilhada pode contar mais de uma vez. Com o processo parado, versão e consumo são nulos. Dados de pedidos e credenciais ficam fora do diagnóstico.

## Itens

`work_items/list` pode devolver `next_cursor`. A próxima página recebe `cursor` (até 512 bytes). Até cinco páginas de 50 itens em 30 segundos. `work_items/create` e `work_items/update` recebem `project`, `title`, `body` e `id` na atualização. Devolvem `{item}` como em `work_items/get`.

## Limites e HTTPS

A política `{"limits":{"cpu_secs":120,"address_space_mib":1024,"file_mib":32,"https_hosts":["api.github.com"]}}` limita no Linux o tempo de CPU acumulado por processo, o espaço de endereçamento virtual por processo e o tamanho de cada arquivo. São limites opcionais. Eles não representam cotas agregadas da árvore nem do volume.

Uma lista de domínios não vazia desliga a rede direta no sandbox mesmo quando aprovada e autoriza `https/get` com `url` nos nomes exatos da lista. Só HTTPS público na porta padrão, sem redirecionamento, credenciais ou proxy. Resposta `{status,text}` até 64 KiB em 10 s. Lista vazia mantém a permissão de rede original do manifesto.

### Início, Chat e mensagens

Cada ponto de entrada é uma ação independente, sujeita à aprovação em **Acessos e extensões**. Exemplo de sugestões no manifesto:

```toml
[[contributes.actions]]
id = "today"
label = "Meu dia"
location = "dashboard"
icon = "list_checks"

[[contributes.actions]]
id = "conversation"
label = "Pendências"
location = "chat"
badge = true
icon = "list_checks"

[[contributes.actions]]
id = "frommessage"
label = "Guardar mensagem"
location = "message"
icon = "list_checks"
```

- `dashboard` usa `ui/render` com `surface: "dashboard"`. O cartão entra na coluna lateral e pode ser movido ou ocultado. **Ver todos** abre a primeira tela aprovada do plugin.
- `chat` usa `ui/render` com `surface: "chat"`, `task_id` e `project_id` opcionais. Na conversa existente, o daemon resolve o projeto da tarefa. Na nova, valida o projeto escolhido. A consulta do contador pode ocorrer com o painel fechado.
- `message` usa `ui/action` com `surface: "message"`, o contexto da tarefa e `interaction: {id: "capture", values: {title, description}}`. O usuário revisa o título e um trecho de até 1024 caracteres antes de enviar. Não há leitura automática do histórico.
- O bloco `{"type":"compose","id":"sent","prompt":"Revisar testes","delegate":true}` só oferece controles no painel do Chat. O usuário pode editar o texto e acrescentá-lo ao rascunho. Com `delegate` em uma conversa aberta, pode também enviar ao agent atual. Só após o envio aceito o app retorna uma interação com o id do bloco e valores vazios. O plugin não escolhe o destinatário.
