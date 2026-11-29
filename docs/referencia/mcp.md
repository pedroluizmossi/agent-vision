# Ferramentas MCP de orquestração

<!-- Arquivo gerado: não edite à mão. -->

> **Página gerada** a partir da tabela `TOOLS` de `crates/core/src/orchestration.rs` pelo teste `orchestration::tests::referencia_mcp_em_dia` do crate `av-core`. Para mudar um texto, mude a tabela e regenere com `cargo test -p av-core referencia_mcp`; o CI falha se o arquivo commitado ficar diferente.

Ferramentas que o daemon entrega a cada tarefa para delegar a outros agents. Uma tarefa as vê quando pode delegar (`Manager::can_delegate`): a autonomia não é `read-only`, o preset não fechou a lista de para quem delegar e a tarefa não está no último nível de subtarefas (`AV_MAX_DEPTH`, ver [variáveis de ambiente](ambiente.md)). Como usar e os limites: [orquestração](../guias/orquestracao.md).

- Claude Code e Codex recebem as ferramentas pelo servidor MCP do daemon em `/mcp/{id da tarefa}`.
- O Oh My Pi recebe as mesmas ferramentas por uma extensão, com o prefixo `av_` (`av_delegate`, `av_wait`...), que repassa cada chamada ao mesmo endpoint (variável `AV_MCP_URL`).
- Cada turno recebe um token só daquela tarefa, na variável `AV_MCP_TOKEN` (nunca no argv), que a CLI manda em `Authorization: Bearer`. O servidor recusa com `401` outro token, inclusive o mestre, e o de um turno que já acabou; ver [Segurança](../conceitos/seguranca.md).
- O mesmo servidor MCP também pode expor as ferramentas do code-index, quando o preset liga o acesso e a integração está configurada. Elas vêm do servidor do code-index e não são listadas aqui; veja [code-index](../guias/integracoes/code-index.md).
- E as das conexões e skills da tarefa (decisão 0013), com o nome `<conexão>__<ferramenta>` e `skill_get`/`skill_file`; veja [Conexões e skills](../guias/conexoes.md).
- O Oh My Pi alcança essas outras ferramentas pela extensão, com `av_tools` (lista) e `av_call` (chama), menos na tarefa só leitura, que roda sem extensões.

Orientação que o servidor entrega à CLI junto com as ferramentas:

> Ferramentas do agent-vision para dividir o trabalho com outros agents. Use `list_agents` para ver os presets (agents já configurados para um papel), `delegate` para criar uma subtarefa (ela roda em paralelo e devolve um id), `wait` para esperar, `result` para ler a resposta e o diff, `delegate` com `notify` para encerrar o seu turno e ser acordado com o resultado em vez de esperar, `send` para pedir ajustes e `merge` para trazer o trabalho de uma subtarefa isolada para a sua pasta. Delegue só o que ganha com outro agent ou com paralelismo; cada subtarefa começa sem o seu contexto, então escreva um prompt completo.

## Ferramentas

- [`list_agents`](#list_agents)
- [`delegate`](#delegate)
- [`wait`](#wait)
- [`result`](#result)
- [`send`](#send)
- [`cancel`](#cancel)
- [`merge`](#merge)
- [`discard`](#discard)

### `list_agents`

Lista para quem dá para delegar: os presets (agents já configurados para um papel, com a descrição de quando usar) e os agents instalados, com modelos e níveis de esforço.

Sem parâmetros.

### `delegate`

Cria uma subtarefa para outro agent e devolve o id na hora; ela roda em paralelo. A subtarefa trabalha na mesma pasta que você, não recebe o seu contexto e nunca tem mais autonomia que a sua. As que podem escrever rodam numa worktree git própria (isolada) para não atrapalhar umas às outras: use `merge` para trazer o resultado.

| Parâmetro | Tipo | Obrigatório | Descrição |
|---|---|---|---|
| `preset` | string | não | Nome de um preset de `list_agents`. Prefira um preset quando houver um para o papel: ele já traz agent, modelo, autonomia e instruções. |
| `agent` | string | não | claude, codex ou omp. Obrigatório sem `preset`. |
| `prompt` | string | sim | Instruções completas para a subtarefa. |
| `role` | string | não | Função do agent, quando não há preset (revisor, implementador...). |
| `model` | string | não | Modelo. Vazio usa o padrão da CLI. |
| `effort` | string | não | Esforço de raciocínio (low, medium, high...). |
| `autonomy` | string | não | read-only, edit ou full. Padrão: a do preset ou a sua. |
| `isolated` | boolean | não | Rodar numa worktree própria. Padrão: sim quando a subtarefa pode escrever e a pasta é um repositório git. |
| `work_item` | string | não | Id de uma tarefa planejada da feature ou do épico que você coordena. A subtarefa passa a responder por ela e declara a entrega com `finish_work_item`; só tarefas com as dependências aceitas podem ser delegadas. |
| `review` | string | não | Id de uma subtarefa sua, parada e com worktree, para a nova revisar: ela roda só leitura dentro da worktree e acha o diff sozinha (ferramenta `changes`). Não cole o diff no prompt; diga o que foi pedido e o que conferir. |
| `notify` | boolean | não | Avisar você quando a subtarefa terminar, em vez de você esperar com `wait`: encerre o seu turno e o agent-vision abre um turno novo em você com o resultado. Com várias subtarefas com `notify`, o aviso vem uma vez só, quando todas terminarem. Se você ler o fim dela antes com `wait` ou `result`, o aviso não vem. |

### `wait`

Espera subtarefas terminarem e devolve o estado de cada uma. Se o tempo acabar antes, devolve o estado do momento: chame de novo para continuar esperando.

| Parâmetro | Tipo | Obrigatório | Descrição |
|---|---|---|---|
| `ids` | array de string | não | Subtarefas a esperar. Vazio: todas as suas. |
| `timeout_seconds` | number | não | Tempo máximo de espera (padrão 120, máximo 300). |

### `result`

Resposta final de uma subtarefa e, se ela rodou isolada, o diff do que mudou.

| Parâmetro | Tipo | Obrigatório | Descrição |
|---|---|---|---|
| `id` | string | sim | Id da subtarefa (ou o começo dele). |

### `send`

Manda uma nova instrução para uma subtarefa parada, que continua a mesma conversa. Numa subtarefa que responde por uma tarefa da feature que você coordena, devolve a tarefa: em revisão ou aceita sozinha, ela volta a andar (aceita pelo usuário, é recusada). Se a worktree já foi mesclada, abre uma nova tentativa do mesmo item, a partir do código atual, e devolve o id dela.

| Parâmetro | Tipo | Obrigatório | Descrição |
|---|---|---|---|
| `id` | string | sim | Id da subtarefa (ou o começo dele). |
| `message` | string | sim | A instrução. |
| `notify` | boolean | não | Avisar você quando a subtarefa terminar, em vez de você esperar com `wait`: encerre o seu turno e o agent-vision abre um turno novo em você com o resultado. Com várias subtarefas com `notify`, o aviso vem uma vez só, quando todas terminarem. Se você ler o fim dela antes com `wait` ou `result`, o aviso não vem. |

### `cancel`

Cancela uma subtarefa em execução (e as que ela delegou).

| Parâmetro | Tipo | Obrigatório | Descrição |
|---|---|---|---|
| `id` | string | sim | Id da subtarefa (ou o começo dele). |

### `merge`

Leva o trabalho de uma subtarefa isolada e parada para a sua pasta e encerra a worktree dela. Recusa se houver conflito com mudanças locais.

| Parâmetro | Tipo | Obrigatório | Descrição |
|---|---|---|---|
| `id` | string | sim | Id da subtarefa (ou o começo dele). |

### `discard`

Joga fora a worktree e a branch de uma subtarefa isolada e parada.

| Parâmetro | Tipo | Obrigatório | Descrição |
|---|---|---|---|
| `id` | string | sim | Id da subtarefa (ou o começo dele). |

