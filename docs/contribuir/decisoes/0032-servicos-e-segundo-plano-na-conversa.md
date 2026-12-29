# 0032. Os serviços do projeto entram na conversa e nas ferramentas do agent

- **Estado:** aceita e implementada (`crates/daemon/src/service_tools.rs`, `service.rs`, `manager/runner.rs`,
  `adapters/claude/session.rs`; no app, `ChatServers` e `ChatBackground`)
- **Data:** 2026-12-05

## Contexto

Quem vem do Claude Desktop vê, no painel da conversa, duas listas: os **servidores** que o app subiu (declarados num
arquivo do projeto, de pé entre as conversas, que o agent reusa pelo nome) e as **tarefas em segundo plano**, os
comandos que o agent deixou rodando com `run_in_background`, que morrem com o processo da CLI.

No agent-vision as duas peças existem, mas nenhuma chega a quem conversa:

- **Serviços** (`crates/core/src/manager/services.rs`, `crates/daemon/src/service.rs`) são o equivalente do arquivo de
  servidores, e mais completo: comando cadastrado pelo usuário por projeto, preparação, porta lida do log, saúde e
  log ao vivo num PTY do daemon. Mas só a janela Serviços os mostra, e **o agent não sabe que existem**: não há
  ferramenta para listar, subir ou ler o log de um serviço.
- **O segundo plano do Claude Code** já é lido pela sessão viva ([0028](0028-sessao-viva-do-claude-code.md)):
  `background_tasks_changed` vira `Frame::BackgroundTasks` no `live::Actor`. A lista fica só na memória; o app só
  fica sabendo quando o daemon encerra os comandos, por um `Notice` no log.
- **O turno segura o segundo plano.** Depois do `result`, a tarefa espera os comandos em segundo plano até
  `AV_LIVE_BACKGROUND_SECS` e então os encerra (`stop_task`); fechar a sessão viva também os encerra. Um servidor de
  desenvolvimento que o agent sobe com `run_in_background` deixa a conversa rodando e morre depois. É o caso em que
  o certo é o serviço, que fica de pé sem segurar turno nenhum.

## Decisão

### 1. Servidores no painel de detalhes da conversa

O painel de detalhes do chat ([0031](0031-chat-como-porta-de-entrada.md)) ganha a seção **Servidores**, com os
serviços do projeto da conversa: nome, estado (o mesmo ponto da janela Serviços), porta, o endereço quando há porta
ou `health_url` (aberto por `open_url`, que já aceita `http://` em host local), e **Iniciar**, **Parar** e
**Reiniciar**. Clicar no nome abre o serviço na janela Serviços. Sem serviços, a seção oferece cadastrar um, com as
sugestões dos perfis. É só app: usa as rotas e o cache que a janela Serviços já usa.

### 2. O agent usa os serviços por ferramentas MCP

Uma fonte nova de ferramentas no daemon (`ServicesSource`, em `service_tools.rs`, posta em `mcp::sources`), porque
o estado de execução é do daemon. A definição (nome, descrição e parâmetros) fica em `orchestration::SERVICE_TOOLS`,
fonte da referência do MCP:

| Ferramenta | O que faz | Autonomia mínima |
| --- | --- | --- |
| `services` | Lista os serviços do projeto da tarefa: nome, estado, porta, endereço, código de saída e quem iniciou | `read_only` |
| `service_logs` | O fim do log da execução atual (ou da última), sem ANSI, com `n` linhas (padrão 200, teto 1000) | `read_only` |
| `service_start` | Sobe o serviço; se já está de pé, devolve o estado sem reiniciar | `edit` |
| `service_restart` | Para e sobe de novo (com a preparação, pelas regras de sempre) | `edit` |
| `service_stop` | Para o serviço | `edit` |
| `service_propose` | Confere um rascunho de serviço (novo, ou mudança num existente pelo nome) e o devolve normalizado; nada é salvo nem executado | `read_only` |

Regras:

- **O agent só opera o que o usuário cadastrou e nunca cria, edita ou apaga um serviço.** O serviço roda como o
  usuário, fora de sandbox, com o comando do cadastro; deixar a tarefa escrever esse comando seria dar a ela um
  processo de vida longa fora do controle da autonomia. **Para cadastrar, o agent propõe um rascunho**
  (`service_propose`): o daemon só o confere pelas regras do cadastro (`Manager::normalize_service_input`) e devolve o
  serviço normalizado em JSON, e a conversa mostra um cartão com **Revisar e salvar**, que abre o diálogo de serviço
  preenchido. Quem salva é o usuário, pelo diálogo, com o token mestre. No nome de um serviço existente, a proposta é
  uma mudança nele, e o que o agent não mandou fica como está. Como não mexe em nada, vale também na tarefa só
  leitura e na worktree. *Revista pela [0082](0082-servicos-de-qualquer-lugar.md): a conversa cadastra um serviço novo com `service_add`; editar e
  apagar continuam do usuário.*
- **O serviço é achado pelo nome**, sem diferenciar maiúsculas, dentro do projeto da tarefa. Nome que não existe
  responde com a lista dos que existem. *Revista pela 0082: vale também nos outros projetos.*
- **Tarefa isolada em worktree recebe só `services`, `service_logs` e `service_propose`.** O serviço roda na pasta do projeto, não na
  worktree: reiniciar não mostraria o trabalho da tarefa e mexeria no que o usuário tem de pé. O motivo fica no
  `GET /api/tasks/{id}/tools`, como as outras ferramentas de fora. *Revista pela
  [0037](0037-servicos-na-worktree-da-tarefa.md): com a worktree aberta, a tarefa opera a execução dela, na
  worktree.*
- **Com `ask`, subir, reiniciar e parar pedem aprovação** pelo cartão de sempre; listar e ler o log, não. Com `edit`
  e `full`, não pedem. A CLI libera o servidor MCP inteiro no `--allowedTools`, e uma regra `ask` no `--settings`
  vence a liberação (conferido com a CLI real). A regra vai em toda sessão viva que manda os pedidos ao host, não só
  na `ask`: o modo muda por controle sem reabrir o processo, e fora do `ask` o `live::Actor` aprova esses pedidos na
  hora, sem nada no log.
- **O log passa pelo filtro de segredos** (`av_core::redaction::redact`) antes de ir para a CLI: ele entra no contexto
  do modelo e no log da tarefa.
- **As mesmas ferramentas entram no MCP do terminal** (`/api/hub/mcp`, pelo `av mcp`), para o projeto da pasta da
  sessão, sem filtro: como nas outras ferramentas do terminal ([0020](0020-delegacao-pelas-sessoes-do-terminal.md)),
  quem aprova cada chamada é a CLI do usuário.
- O Oh My Pi as alcança pela extensão, com `av_call`, como as conexões.
- A skill embutida (`agent_vision_skill.md`) passa a dizer: para servidor de desenvolvimento, use o serviço do
  projeto, não `run_in_background`; se não houver serviço, peça ao usuário para cadastrar.

### 3. O segundo plano do agent fica visível e pode ser parado

- O `Runner` grava `EventKind::BackgroundTasks { tasks }` (`task_id`, `kind`, `description`) a cada mudança da
  lista, e uma lista vazia quando a sessão viva fecha. Como evento da tarefa, ele chega ao app pelo cache, como o
  resto da conversa, e a lista atual é a do último evento, que só vale enquanto a tarefa está `running`: o segundo
  plano segura o turno, e uma tarefa assentada (também a que o daemon assentou ao subir depois de cair) não tem
  nada rodando.
- O painel de detalhes ganha a seção **Em segundo plano**, só quando a lista não está vazia: descrição, tipo
  (`local_bash`, `local_agent`...) e há quanto tempo roda, com **Parar**.
- **Parar** é `POST /api/tasks/{id}/background/{task_id}/stop`: o `Manager` manda `Control::StopTask` pela sessão
  viva (só o `Manager` escreve no stdin). O fim chega pelo `task_notification` (`stopped`) e pela lista nova. Depois
  de um comando parado a CLI não abre turno (conferido no stream real); por isso, quando a tarefa só esperava o
  segundo plano e o último comando foi parado, o `Runner` assenta o turno na lista vazia. Na tabela de escopos a rota
  fica com `tasks:write`, como cancelar a tarefa.
- O prazo `AV_LIVE_BACKGROUND_SECS` e o turno esperando o segundo plano não mudam: a seção só mostra o que segura o
  turno e deixa parar antes. Servidor de vida longa vai para o serviço (item 2).
- Só o Claude Code tem esse evento. No Codex e no Oh My Pi a seção não aparece.

### 4. O serviço lembra a conversa que o subiu

- O estado de execução (`ServiceState`, só memória) ganha `started_by: Option<Uuid>`: a tarefa que chamou
  `service_start` ou `service_restart`. Subir ou reiniciar pelo app ou pela janela Serviços zera o campo: o usuário
  assumiu o serviço.
- A seção Servidores marca **iniciado por esta conversa**; a janela Serviços mostra o título da conversa, com link.
- **Quando a conversa que subiu o serviço é encerrada ou apagada, o daemon para o serviço**, se `started_by` ainda é
  ela. Um aviso fica no log da tarefa. Serviço que o usuário assumiu fica de pé.

## Consequências

- Pela primeira vez uma tarefa mexe num processo do daemon que vive fora dela. O limite é o cadastro do usuário:
  nome e comando só mudam pelo diálogo, com o token mestre.
- Duas conversas podem disputar o mesmo serviço (uma reinicia enquanto a outra lê o log). Continua valendo um
  processo por cadastro; o log de `service_logs` é o da execução atual, e `services` diz quem iniciou.
- `docs/referencia/mcp.md` ganha as cinco ferramentas, e a página dos serviços e a do chat ganham as seções novas.
- O log de um serviço pode ser grande e repetitivo; o teto de 1000 linhas e o filtro de segredos valem também para
  a cópia que fica no log da tarefa.
- A saída de um comando em segundo plano continua com a CLI. O painel mostra a descrição e o estado, não o log; quem
  quer o log de um processo longo usa um serviço.

## Alternativas consideradas

- **O agent cria serviços.** Daria a experiência do arquivo de servidores do Claude Desktop, que o agent escreve,
  mas abriria um caminho para rodar comando fora de sandbox e fora do turno sem o usuário ver. O rascunho de
  `service_propose`, que o usuário revisa e salva no diálogo, dá o mesmo atalho sem esse caminho.
- **Ler `.claude/launch.json` como fonte de serviços.** Prenderia o cadastro a uma CLI, e o arquivo é conteúdo do
  projeto, que não é confiável. Pode virar uma sugestão dos perfis de serviço, revisada pelo usuário, como as outras.
- **Deixar o segundo plano solto do turno**, como no Claude Desktop. A CLI abre turno sozinha quando um comando de
  fundo termina; com a tarefa assentada, esse turno chegaria sem `start_turn` ([0022](0022-entrega-de-subtarefas.md))
  e sem dono na fila. Manter o turno aberto e oferecer o serviço resolve o caso sem mexer nessa regra.
- **Guardar a lista do segundo plano num campo da tarefa.** Seria estado que o `Runner` grava a cada mudança e que
  ficaria errado depois de o daemon cair. O evento acompanha a conversa, e a regra de só valer com a tarefa
  `running` cobre a queda sem gravação nenhuma.

## Atualização (2026-12-25): `services` e `service_start` sempre carregadas

Em duas semanas, 14 de 46 chats do Claude Code subiram um servidor pelo `Bash` e nenhum usou `service_start`, embora a
orientação do servidor MCP já pedisse isso. As ferramentas ficavam atrás do `ToolSearch`. Agora as duas vêm sempre carregadas
(`ALWAYS_LOADED`, em `tool_sources.rs`), como `delegate`, `list_agents`, `update_plan` e `question_create`. As outras continuam
sob demanda, porque o esquema de cada uma ocupa contexto em toda tarefa.
