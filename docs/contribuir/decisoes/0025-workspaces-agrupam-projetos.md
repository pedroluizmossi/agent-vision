# 0025. Workspaces agrupam projetos, e a tarefa pertence à pasta de origem

- **Estado:** aceita
- **Data:** 2026-12-01

## Contexto

### Configuração repetida

O projeto é uma pasta só (`Project.path`), e tudo o que o usuário configura vale por projeto: instruções,
padrões do Delegar (`ProjectDefaults`), conexões e skills ([0013](0013-conexoes-e-skills-no-daemon.md)),
teto de gasto diário, pausa e `local_summaries` ([0014](0014-diario-falas-gravadas-e-resumos-sob-demanda.md)).
Quem trabalha num produto dividido em vários repositórios (front, back, infra, docs) repete a mesma
configuração em cada projeto e não tem como pausar ou limitar o gasto do conjunto. A lateral lista todos
os projetos juntos.

O VS Code resolve isso com o workspace: um conjunto de pastas com configuração própria, que fica entre a
do usuário e a de cada pasta. O workspace do VS Code também é multi-root, uma janela que trabalha em várias
pastas ao mesmo tempo. Aqui isso seria uma tarefa em vários repositórios, com uma worktree por repositório,
flags por CLI (`--add-dir`) e pastas extras no sandbox, no terminal e no editor. Esse custo fica fora desta
decisão: a tarefa continua com um `cwd`.

### Tarefas na worktree de outra perdem o projeto

O projeto de uma tarefa é achado pela pasta: o projeto mais específico que contém `spec.cwd`. Três tipos
de tarefa nascem com `spec.cwd` dentro da worktree de outra tarefa, que fica na pasta de worktrees do daemon,
fora de qualquer projeto:

- a subtarefa delegada (`cwd: parent.run_dir()`, `manager/delegation.rs`);
- a revisão de uma tarefa isolada (`bind_review` e a revisão automática, `manager/tasks.rs`);
- a sessão de terminal aberta na worktree de uma tarefa (`terminal_tools(dir)`).

Para essas tarefas, `project_for(&spec.cwd)` devolve `None`. Hoje isso significa que elas:

- não recebem as instruções, as conexões e as skills do projeto (`prepare_spec`, `resolve_layers`);
- ficam fora do gasto do projeto (`cost_since_in`), do uso por projeto (`project_at` no histórico durável,
  [0015](0015-historico-duravel-de-uso.md)) e da saúde (`stats.rs`);
- não aparecem na lista de tarefas do projeto (`StoreFilter`) e, no app, caem num grupo à parte com o nome
  da worktree (`projectOf(task.cwd)` na lateral);
- não casam com as regras de etiqueta (`LabelRule.project`) nem com o filtro de projetos do webhook;
- perdem o vínculo com o work item e a integração (`manager/work.rs`, `daemon/src/integrations.rs`);
- chamam o ai-memory na worktree, contra a regra do próprio módulo (`ai_memory.rs`: "nunca a da worktree");
- não podem ser continuadas por um plugin (`plugin_task_limits` exige pasta dentro de um projeto).

O workspace herdaria a mesma falha, porque é achado pelo projeto.

### A mesma regra em muitos lugares

"O projeto mais específico que contém a pasta" está escrito à mão em vários lugares:

- no core: `project_of` (`manager/projects.rs`), `project_for_dir` (`manager/connections.rs`), `paused_for`,
  `slot_for` (`manager/tasks.rs`), as regras de etiqueta (`manager/settings.rs`), a saúde (`manager/stats.rs`)
  e `project_at` em SQL (`store/usage.rs`);
- no daemon: `inside_project` (`routes/tasks.rs`) e o webhook;
- na CLI: `SourceState` (`main.rs`);
- no app: `lib/projects.ts` (`projectOf`, com 25 chamadas) e duas cópias locais, em `SearchView.tsx` e em
  `projectOfDir` (`SessionView.tsx`).

## Decisão

1. **A tarefa guarda a pasta de origem (`origin_dir`), e é ela que diz a que projeto a tarefa pertence.**
   `spec.cwd` e `run_dir()` continuam dizendo onde a tarefa roda.
2. **Um workspace é um grupo de projetos com configuração própria. Cada projeto está em no máximo um
   workspace, e o workspace entra como camada entre as preferências do usuário e o projeto.**

### Pasta de origem

- **O que é:** a pasta equivalente a `spec.cwd` no repositório de origem. Fora de uma worktree, é o próprio
  `spec.cwd`. Dentro da worktree de uma tarefa, troca a raiz da worktree (`TaskWorktree.path`) pela raiz do
  repositório (`TaskWorktree.repo`) e repete enquanto o resultado ainda estiver na pasta de worktrees, com
  um limite de profundidade. Isso cobre a subtarefa isolada de um pai isolado.
- **Quem calcula:** o daemon, no envio (`prepare_spec`), a partir do banco: a tarefa dona da worktree é
  achada pelo nome da pasta (`av-<id curto>`) e conferida pelo `TaskWorktree.path` gravado. Não depende da
  worktree ainda existir no disco. Um `cwd` dentro da pasta de worktrees que não pertence a nenhuma tarefa
  conhecida fica com origem igual a ele mesmo.
- **Onde fica:** um campo da `Task`, gravado na criação e nunca mudado. Não fica na `TaskSpec`, porque a
  `TaskSpec` vem do cliente e um cliente poderia escolher a origem. O reenvio recalcula a origem, e usa a da
  tarefa anterior quando a tarefa dona da worktree já foi apagada.
- **A regra para o código:** perguntar "a que projeto isto pertence?" usa `origin_dir`. Abrir arquivo, rodar
  processo, abrir terminal ou editor e montar caminho relativo continuam usando `run_dir()`. Em
  `TaskFiles.tsx`, por exemplo, o caminho relativo continua sendo calculado sobre a pasta onde a tarefa roda.
- **O mesmo cálculo serve para uma pasta solta**, como a sessão de terminal aberta numa worktree:
  `terminal_tools` e o `av mcp` passam a dar a essa sessão as conexões e skills do projeto de origem.

### Workspaces

- **Um projeto, no máximo um workspace** (`Project.workspace_id: Option<Uuid>`). O VS Code deixa uma pasta
  em vários workspaces porque o workspace dele é a janela aberta. Aqui a tarefa não tem janela, e com vários
  workspaces a herança dependeria do que estava aberto no app na hora do envio. Com um só, a tarefa herda o
  mesmo vindo de qualquer cliente (app, `av`, MCP, plugin, modelo agendado).
- **O vínculo fica no projeto.** Assim um projeto não aparece em dois workspaces por construção. Projeto
  aninhado (dentro da pasta de outro) tem vínculo próprio.
- `Workspace { id, name, created_at, instructions, defaults, connections, skills, paused, local_summaries }`
  fica na tabela `workspaces` (id e `data`, [0002](0002-sqlite-com-json-na-coluna-data.md)). `defaults` reusa
  `ProjectDefaults`, com as mesmas validações. O nome é único sem diferenciar maiúsculas.
- **Apagar um workspace** solta os projetos dele na mesma transação e não apaga projeto nem tarefa. A leitura
  trata um `workspace_id` que não existe mais como sem workspace.

### Como cada configuração combina

| Configuração | Regra |
| ------------ | ----- |
| Instruções | Vão as duas, copiadas no envio: primeiro o bloco do workspace, depois o do projeto. |
| Conexões e skills | Mais uma camada da união: toda tarefa, workspace, projeto, preset. Vale também para o terminal. |
| Agent, preset, autonomia, worktree | Campo a campo, o primeiro definido: projeto, workspace, preferências do app. |
| Teto de gasto diário | Os dois valem: o do projeto sobre o gasto do projeto, o do workspace sobre a soma dos projetos dele. Passou qualquer um, a tarefa nova do usuário é recusada. |
| Pausa | Pausado se o projeto ou o workspace estiver pausado. Subtarefas não param, como hoje. |
| `local_summaries` | Vale a mais restritiva: ligado no workspace, nenhum projeto dele manda resumo para provedor externo. |
| Teto de delegação do terminal ([0020](0020-delegacao-pelas-sessoes-do-terminal.md)) | Continua só por projeto. É permissão, e permissão não é herdada sem o usuário ver. |
| Serviços, work items, code-index, saúde | Continuam por projeto. |

Teto e pausa somam em vez de substituir porque são limites: o workspace serve para conter o conjunto, e um
projeto não escapa do limite do grupo por ter um valor próprio.

### Quem pode mudar o quê

O vínculo muda o que as tarefas de um projeto recebem. Hoje um token com `projects:write` muda instruções e
padrões de um projeto, mas não as conexões, as skills e `local_summaries` (`tools_need_master`). Se esse token
pudesse pôr o projeto num workspace com conexões, ou tirá-lo de um workspace com `local_summaries`, ele
contornaria essa regra. Por isso:

- **mudar o vínculo de um projeto e apagar um workspace são só do token mestre;**
- criar um workspace e mudar nome, instruções, padrões, pausa e teto ficam em `projects:write`;
- conexões, skills e `local_summaries` do workspace exigem o token mestre, como no projeto.

## Consequências

### Pasta de origem

- **Uma função só para "a que projeto pertence esta pasta"** no core, usada por todas as cópias listadas no
  contexto. Ela vem num commit antes do resto, sem mudar comportamento. No app, `lib/projects.ts` ganha uma
  função para o projeto de uma tarefa (`origin_dir`, ou `cwd` nas tarefas antigas), e as duas cópias locais
  passam a usar a de `lib/projects.ts`.
- **Banco:** o filtro por pasta (`StoreFilter::push_where`), o gasto (`cost_since_in`) e o uso diário (o
  `GROUP BY cwd`) passam a usar `COALESCE(json_extract(data, '$.origin_dir'), json_extract(data, '$.cwd'))`,
  com um índice novo sobre essa mesma expressão. O índice só vale se a consulta usar a expressão idêntica.
- **Tarefas antigas:** na abertura, uma passada única preenche `origin_dir` das tarefas que rodaram numa
  worktree (subtarefas e revisões), a partir da `TaskWorktree` da tarefa dona, gravando por `upsert_task`
  para o feed `task_changes` ficar certo. Uma chave em `settings` marca que a passada já rodou. As outras
  tarefas ficam sem o campo e caem no `cwd` pelo `COALESCE`. O banco continua abrindo se a passada falhar,
  e ela é tentada de novo na próxima abertura.
- **Histórico durável de uso:** as linhas novas usam a origem em `project_at`. As linhas já gravadas não são
  reescritas. O recálculo que existe hoje (`recalculate_usage`) refaz só os preços, não o projeto: reatribuir
  as linhas antigas exigiria uma operação nova, que fica fora desta decisão.
- **Plugins:** continuar uma tarefa confere a origem dela. Criar uma tarefa nova com `cwd` numa worktree
  continua recusado para plugins, porque o plugin passaria a mexer na worktree de outra tarefa.
- **Mudança visível:** subtarefas e revisões passam a receber as instruções, conexões e skills do projeto,
  contam no teto de gasto e no uso dele, aparecem na lista e na saúde do projeto e casam com as regras de
  etiqueta e o webhook. Isso vai em `docs/conceitos/ciclo-da-tarefa.md` e em `docs/conceitos/worktrees.md`.

### Workspaces no core

- `prepare_spec` copia as instruções do workspace junto com as do projeto, então editar um workspace nunca
  muda tarefas existentes ([0006](0006-tarefa-copia-preset-no-envio.md)), e a prévia mostra o texto final.
- `connections::resolve` ganha a camada do workspace, em `resolve_layers` e em `terminal_tools`.
- O teto do workspace é conferido em `submit_inner_with`, ao lado do do projeto, só para tarefas do usuário.
  Na soma, um projeto membro dentro da pasta de outro membro não é contado duas vezes.
- **Pausa:** o `Runner` espera em `projects_changed`, que só reage a `ProjectsChanged`. A espera passa a
  reagir também a `WorkspacesChanged`. Retomar ou apagar um workspace pausado chama `resume_deliveries`.
- **Renomear ou apagar uma conexão ou skill** atualiza também as listas dos workspaces
  (`rename_references`), e `Skill.projects` ganha os workspaces.
- `local_summaries` efetivo sai de uma função só, usada pelo diário (`refuse_external`, `journal_project`) e
  pela tela do panorama. A recusa diz se a regra veio do projeto ou do workspace.
- Textos que dizem "o projeto está pausado" (`wait.paused`, o resumo do `Runner`, `av projects`) passam a dizer
  quem está pausado.

### Daemon, CLI e tipos

- Rotas `/api/workspaces` (listar, criar), `/api/workspaces/{id}` (mudar, apagar) e
  `/api/workspaces/{id}/pause`. O vínculo vai no `PUT /api/projects/{id}` (`workspace_id`). Na tabela de
  escopos, ler fica em `projects:read`, criar, mudar e pausar em `projects:write`, e apagar fica sem linha.
- `BusMessage::WorkspacesChanged` avisa o app e o `Runner`; mudar o vínculo continua em `ProjectsChanged`.
- `av workspaces` lista os workspaces, `av projects` mostra o workspace de cada projeto, e `av show` mostra a
  pasta de origem quando ela difere da pasta onde a tarefa roda.
- O bundle exporta e importa workspaces antes dos projetos, com o vínculo pelo caminho do projeto.
- As ferramentas do MCP (`orchestration.rs`) e a skill embutida não falam de projetos e não mudam.
- `Task`, `Project`, `Skill` e o tipo novo `Workspace` passam por `cargo bindings`; `app/src/test/fixtures.ts`
  ganha os campos novos.

### App: recorte inicial

O primeiro recorte mexe no mínimo de telas:

- **Lateral:** os projetos aparecem agrupados por workspace, e os sem workspace ficam no fim, como hoje. Não
  há filtro de workspace ativo, e as outras telas (quadro, mural, painel, tabela, busca, uso) não mudam.
- **Tela do workspace:** nome, projetos, instruções, padrões, conexões e skills, pausa e teto. Reusa
  `ProjectInstructions`, `ProjectDefaultsForm`, `ProjectTools` e `PauseProjectButton`, que passam a receber o
  dono (projeto ou workspace) em vez de um `Project`.
- **Tela do projeto:** um seletor do workspace e, nos blocos de configuração, o que vem herdado do workspace.
- **Padrões efetivos:** uma função pura em `src/lib/`, com teste, no lugar das leituras diretas de
  `project.defaults` em `delegate-form.ts`, `delegate-modes.ts`, `QuickAsk.tsx`, `BottomPanel.tsx`,
  `ServiceAssistant.tsx` e `PlannedWorkAssistant.tsx`.
- **Nomes:** "Workspace" em inglês e "Espaço de trabalho" em português. O rótulo em inglês de
  `toolWindow.workbench` (hoje "Workspace") passa a "Workbench". `lib/task-workspace.tsx` mantém a chave
  `av.workspace`, para não perder rascunhos, e o comentário dele avisa que não é este conceito.

### Documentação

`docs/conceitos/armazenamento.md` (tabela e índice novos), `docs/conceitos/ciclo-da-tarefa.md`,
`docs/conceitos/worktrees.md`, `docs/guias/conexoes.md` (camadas), `docs/referencia/api-rest.md`,
`docs/referencia/cli.md`, uma página de guia sobre workspaces e uma linha no `AGENTS.md` com a regra
`origin_dir` para pertencer e `run_dir()` para rodar.

### Fora desta decisão

- **Tarefa em vários repositórios (multi-root):** precisa de outra decisão.
- **Filtro de workspace ativo e visões somadas** (quadro, saúde e uso do workspace). O filtro precisaria de um
  `ProjectScope` por workspace no `TaskFilter` e de mudanças em cerca de 37 componentes que usam
  `useProjects`.
- **Importar `.code-workspace`:** é JSONC com pastas relativas ao arquivo. Ler um caminho do disco seria uma
  rota só do token mestre.
- **Workspace no Delegar** (seletor de projeto agrupado) e **ao cadastrar um projeto.**
- **Webhooks e regras de etiqueta por workspace:** continuam por pasta de projeto, agora usando a origem.
