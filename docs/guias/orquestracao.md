# Orquestração entre agents

Uma tarefa pode delegar subtarefas a outros agents pelas ferramentas que o daemon publica por MCP. Esta
página explica quem recebe as ferramentas, como elas chegam a cada CLI e quais são as regras e os limites.
A referência completa das ferramentas, com os parâmetros, está em [MCP](../referencia/mcp.md).

## Itens de trabalho do projeto

O MCP de um turno pode consultar o backlog do seu projeto com `list_work_items` (páginas de até 25)
e `get_work_item` (`id`). A execução atribuída a uma tarefa planejada também pode usar
`update_work_item` (`note`, `waiting?`) para informar progresso ou pedir informação e
`finish_work_item` (`evidence`, uma entrada por critério) para declarar a entrega pronta. A declaração
só produz uma transição se o turno acabar com sucesso e a atribuição continuar válida. Ela não concede
permissão para administrar outros itens ou alterar o provedor remoto. A execução que coordena uma feature ou
um épico delega as tarefas dele com `delegate` e `work_item`, e cada subtarefa passa a responder pela sua
tarefa (ver [Executar uma feature](app/backlog.md#executar-uma-feature)). A tarefa aberta no terminal recebe
as mesmas ferramentas ([Terminal de uma tarefa](app/terminais.md#terminal-de-uma-tarefa)). No Oh My Pi, consulte `av_tools`
e invoque essas ferramentas por `av_call`. Ver [planejamento](../contribuir/decisoes/0016-planejamento-e-execucao-de-tarefas.md).
A sequência inteira, com links para o código, está no
[diagrama de delegação](../diagramas/delegacao-entre-agents.html) (abra no navegador a partir de um clone).

## Quem recebe as ferramentas

Toda tarefa com autonomia `edit` ou `full` recebe as ferramentas de delegação, com três exceções:

- quem roda em `read-only` não recebe (a subtarefa também só leria);
- uma tarefa de preset com **Pode delegar para** vazio não recebe (ver
  [Presets](presets-e-modelos.md#como-funciona));
- uma subtarefa que já está no último nível permitido (`AV_MAX_DEPTH`) não recebe.

Uma tarefa que só tem o code-index liberado (preset com **Consulta o code-index**) recebe o mesmo endpoint
MCP, mas só com as ferramentas do code-index; o daemon confere de novo no `tools/call`, então chamar uma
ferramenta de delegação pelo nome também é recusado. O mesmo vale para as
[conexões e skills](conexoes.md) da tarefa: as ferramentas das conexões (`<conexão>__<ferramenta>`) e as
das skills (`skill_get`, `skill_file`) chegam pelo mesmo endpoint, e o `tools/call` só atende nome que está
no catálogo daquela tarefa.

## Ferramentas

Resumo; os parâmetros e os padrões de cada uma estão em [MCP](../referencia/mcp.md).

| Ferramenta    | O que faz                                                                  |
| ------------- | -------------------------------------------------------------------------- |
| `list_agents` | lista os presets liberados para a tarefa e os agents instalados             |
| `delegate`    | cria uma subtarefa e devolve o id na hora; com `review`, ela roda só leitura na worktree de outra subtarefa parada e recebe `changes`, que devolve o diff |
| `wait`        | espera subtarefas terminarem e devolve o estado de cada uma                 |
| `result`      | devolve a resposta final da subtarefa e, se isolada, o diff da worktree     |
| `send`        | manda uma nova instrução para uma subtarefa parada                          |
| `cancel`      | cancela uma subtarefa em execução (e as que ela delegou)                    |
| `merge`       | leva o trabalho de uma subtarefa isolada para a pasta de quem delegou       |
| `discard`     | apaga a worktree e a branch de uma subtarefa isolada                        |

As ferramentas aceitam o id da subtarefa ou o começo dele. Se o tempo do `wait` acabar antes, ele devolve
o estado do momento; o agent chama de novo para continuar esperando.

## Aviso em vez de espera

O `wait` segura o turno do pai (e a CLI dele aberta) enquanto as subtarefas trabalham, e volta a cada 5
minutos no máximo. Para trabalho longo, o pai pode pedir o aviso e encerrar o turno:

1. chama `delegate` (ou `send`, para uma subtarefa que já existe) com `notify: true`;
2. termina o turno normalmente, sem `wait`;
3. quando **todas** as subtarefas de que ele pediu aviso tiverem terminado (concluídas, com falha ou
   canceladas), o daemon abre um turno novo no pai, pela mesma sessão, com uma mensagem que lista cada
   uma: id, função, estado, branch da worktree e o começo da resposta. A mensagem começa com
   "[Aviso do agent-vision, não é uma mensagem do usuário]" e aparece na conversa do pai como a instrução
   desse turno.

Regras:

- O aviso vem uma vez só, com todas juntas; para reagir a cada uma separadamente, use `wait`.
- Se o pai ler o fim de uma subtarefa antes (o `wait` devolveu ela parada, ou ele chamou `result`), o
  aviso dela não é mais necessário e não vem.
- Só um pai parado depois de um turno **concluído** é acordado. Cancelado ou com falha, ele fica como
  está; os pedidos continuam guardados e saem no fim do próximo turno que ele concluir (por exemplo
  depois de você mandar uma mensagem).
- O turno aberto pelo aviso é um turno comum: conta no custo e respeita o teto de custo da tarefa. Se o
  teto já foi atingido ou a worktree do pai foi encerrada, o aviso é descartado (fica no log do daemon).
- Os pedidos ficam no banco (tabela `task_notices`) e sobrevivem a um reinício do daemon, mas a subida
  não entrega avisos atrasados: eles saem no fim do próximo turno do pai.

## Como cada CLI recebe

O servidor MCP fica no próprio daemon, em `http://127.0.0.1:7317/mcp/{id da tarefa}` (Streamable HTTP,
sem sessão, só JSON-RPC por POST). O id no caminho identifica quem chama.

| CLI         | Como recebe                                                                                     |
| ----------- | ----------------------------------------------------------------------------------------------- |
| Claude Code | servidor MCP `agent_vision` por `--mcp-config`, liberado com `--allowedTools mcp__agent_vision`  |
| Codex       | servidor MCP `agent_vision` por `-c mcp_servers.agent_vision.*`, com aprovação automática (`default_tools_approval_mode="approve"`) e `tool_timeout_sec=600`, para o `wait` não cair no limite padrão de 60 s |
| Oh My Pi    | extensão gerada pelo daemon (`--extension`, arquivo `agent-vision-omp.ts`), com as ferramentas prefixadas por `av_` (só quando a tarefa pode delegar, `AV_MCP_DELEGATE=1`), mais `av_tools` e `av_call` para o resto do catálogo, e o endpoint em `AV_MCP_URL`; o Oh My Pi não aceita servidor MCP por execução |

As tarefas rodam sem terminal, então ninguém aprovaria uma chamada: por isso as ferramentas já saem
liberadas em cada CLI.

```mermaid
sequenceDiagram
    participant P as Tarefa pai (CLI)
    participant D as Daemon (MCP /mcp/{pai})
    participant S as Subtarefa (CLI)
    P->>D: tools/call delegate {preset, prompt}
    D->>D: confere limites, autonomia e presets liberados
    D->>S: inicia a CLI na pasta do pai (ou numa worktree)
    D-->>P: id da subtarefa
    P->>D: tools/call wait {ids}
    S-->>D: eventos e resultado
    D-->>P: estado de cada subtarefa
    P->>D: tools/call result {id}
    D-->>P: resposta final e diff
    P->>D: tools/call merge {id}
    D-->>P: trabalho trazido para a pasta do pai
```

## Regras

- **Só uma tarefa em execução delega.**
- **A subtarefa roda na pasta de quem delegou** (a worktree do pai, se ele estiver numa) e **nunca com
  autonomia maior** que a dele. Sem `autonomy`, vale a do preset ou a do pai, sempre limitada pela do pai.
- **Worktree:** subtarefas que podem escrever rodam numa worktree própria quando a pasta é um repositório
  git; fora de um repositório, rodam na própria pasta. Uma subtarefa `read-only` ou de um preset que não
  pede worktree roda na pasta do pai. `isolated` força uma escolha. Ver
  [Worktrees](../conceitos/worktrees.md#subtarefas).
- **Um agent só enxerga e controla as subtarefas que ele mesmo delegou.**
- **Presets:** uma tarefa com **Pode delegar para** só delega para esses presets; sem preset, ela delega a
  qualquer preset ou agent.
- A subtarefa herda a origem do pai (issue ou work item). Uma subtarefa do Claude Code de um pai do Claude
  Code usa a mesma conta.
- **Cancelar uma tarefa cancela as subtarefas dela.** Apagar uma tarefa apaga as subtarefas junto, e é
  recusado enquanto alguma ainda roda.
- `result` devolve até 30.000 caracteres de diff.

## Limites por árvore

Os limites valem por árvore (a tarefa do usuário e tudo o que saiu dela). Quando um deles é atingido, o
`delegate` é recusado com uma mensagem para o agent (fazer o trabalho ele mesmo, esperar uma subtarefa
terminar ou parar de delegar).

| Limite                         | Padrão   | Variável           |
| ------------------------------ | -------- | ------------------ |
| níveis de subtarefas           | 2        | `AV_MAX_DEPTH`     |
| subtarefas na fila ou rodando ao mesmo tempo | 4 | `AV_MAX_SUBTASKS` |
| custo somado da árvore (US$)   | sem teto | `AV_MAX_TREE_COST` |

Ver [Ambiente](../referencia/ambiente.md) e [Custos e limites](../conceitos/custos-e-limites.md).

## Onde acompanhar

No app, a tela da tarefa lista as subtarefas e o custo somado. Em `av ps`, as subtarefas aparecem com `↳`.
