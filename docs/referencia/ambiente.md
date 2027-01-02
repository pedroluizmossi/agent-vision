---
id: ambiente
title: Variáveis de ambiente
title_en: Environment variables
category: reference
order: 50
icon: Variable
keywords: [AV_, configuração]
---

# Ambiente e configuração

As variáveis de ambiente que o daemon, a CLI e o app leem, com o padrão de cada uma, e onde ficam as
preferências do app. O daemon lê as variáveis só ao subir: mudou uma, reinicie o daemon.
[O que o app abre](../comecar/daemon-e-app.md#o-daemon-do-app) usa as do app.

## Preferências do app

As preferências do app (idioma, tema, padrões de delegação) não são variáveis de ambiente: ficam em
**Configurações**, são gravadas pelo daemon
([Armazenamento](../conceitos/armazenamento.md#preferências-da-interface)) e estão em
[Configurações do app](configuracoes-do-app.md). A aba **Sistema** dessa janela mostra, só para leitura,
os valores que o daemon está usando ([Sistema](configuracoes-do-app.md#sistema)); a tabela abaixo diz
quais variáveis aparecem lá.

## Variáveis do daemon

Lidas por `Config::from_env` (`crates/daemon/src/lib.rs`), `Limits::from_env` e `Manager::open`
(`crates/core/src/manager/mod.rs`) e pelos módulos citados. Valor vazio ou inválido vale como
ausente, salvo quando a tabela diz outra coisa.

### Endereço, armazenamento e segurança

| Variável | Padrão | Descrição | Na aba Sistema |
| -------- | ------ | --------- | -------------- |
| `AV_ADDR` | `127.0.0.1:7317` | Endereço do daemon. A CLI `av` também lê (`--addr`). Na porta 0, o sistema escolhe a porta. Fora de loopback, a checagem de `Host` é desligada (ver [Segurança](../conceitos/seguranca.md)). | sim (endereço) |
| `AV_MACHINES_ADDR` | vazio (desligado) | IP e porta em que [outras máquinas](../guias/outras-maquinas.md) ligam para este daemon, como `0.0.0.0:7318`. É uma porta à parte, com TLS, que não atende a API. Vazia, nada escuta e nenhum certificado é criado. Um valor inválido impede o daemon de subir; com a porta ocupada, ele sobe, diz o motivo em `av machine status` e tenta de novo a cada 5 minutos (`machines_addr` de `GET /api/system`). | sim |
| `AV_REMOTE_CACHE_MB` | `0` (sem limite) | No central, quanto a cópia das conversas de [outras máquinas](../guias/outras-maquinas.md#com-a-máquina-fora-do-ar) pode ocupar, em MB. Passou disso, sai o começo das conversas mais antigas de tarefas acabadas; o estado e a resposta final ficam (`remote_cache_mb` de `GET /api/system`). | sim, quando este computador recebe máquinas |
| `AV_REMOTE_CODE_MB` | `200` | O maior pacote de commits trocado com [outra máquina](../guias/outras-maquinas.md#trocar-commits), em MB, para os passos de workflow. Vale nos dois lados, para o que entra e o que sai: defina no central e na máquina. Descomprimido, um arquivo não passa dele, nem o pacote de quatro vezes ele. `0` é sem limite (`remote_code_mb` de `GET /api/system`). | sim |
| `AV_DB` | `~/.local/share/agent-vision/agent-vision.db` (`dirs::data_dir()/agent-vision/agent-vision.db`) | Caminho do banco SQLite. | sim |
| `AV_DB_BACKUP` | ligado | [Cópia do banco](../conceitos/armazenamento.md#cópia-antes-de-trocar-de-versão) antes de abri-lo em outra versão do agent-vision. Sem a cópia o daemon não sobe; `0` desliga e abre assim mesmo. | sim |
| `AV_LOG` | `info` | O que vai para o [log](../comecar/daemon-e-app.md#logs) do daemon e do app: `off`, `error`, `warn`, `info`, `debug` ou `trace` (os dois últimos detalham só o agent-vision, e não as bibliotecas), ou um filtro por módulo como `info,av_core=debug`. Sem ela vale a `RUST_LOG`. Um valor que não é nem uma coisa nem outra é recusado, com um aviso no log. | sim |
| `AV_LOG_MB` | `5` | Tamanho em MB em que o arquivo de log é trocado (1 a 50). Ficam três: o atual e os dois anteriores. | sim |
| `AV_UPDATE_URL` | `latest.json` do [canal escolhido](../guias/app/atualizar.md#canal-de-atualização) no GitHub | De onde o daemon, o app e o `av update` leem a [versão mais recente](../guias/app/atualizar.md): outro endereço `https://` (ou `http://` nesta máquina) ou `0`, que desliga a procura e a leitura das notas. As notas vêm sempre da página do projeto no GitHub. Definida, ela ganha do canal escolhido no app. O pacote só é instalado com a assinatura do projeto. | não (aparece em **Atualizações**) |
| `AV_STORE_URL` | `index.json` do [agent-vision-store](https://github.com/pedroluizmossi/agent-vision-store) | De onde o daemon lê o catálogo da [loja](../guias/app/loja.md): outro endereço `https://` (ou `http://` nesta máquina), com a assinatura ao lado em `.minisig`, ou `0`, que desliga a loja. O que já está instalado continua valendo. | não (aparece na **Loja**) |
| `AV_STORE_KEY` | vazio | Chave pública do minisign (a linha que começa por `U0` ou por `RW`) de um catálogo seu, aceita junto com as do app. | não |
| `AV_TOKEN` | vazio (lê o arquivo `token` ao lado do banco) | Token mestre que a CLI `av` manda ao daemon. Sem a variável, a CLI lê o arquivo `token` da pasta de `AV_DB` (ou da padrão), que o daemon cria na primeira subida com modo `0600`. O daemon não lê a variável: o token dele é sempre o do arquivo (ver [Segurança](../conceitos/seguranca.md#token-da-api)). | não (o token nunca aparece) |
| `AV_ALLOWED_ORIGINS` | vazio | Origens extras aceitas no cabeçalho `Origin`, separadas por vírgula. Somam-se às padrão (Vite dev em `http://localhost:1420` e `http://127.0.0.1:1420`, e as do Tauri). | não |
| `AV_PROJECTS` | pasta `projects` ao lado do banco | Onde nascem os [projetos clonados](../guias/app/projeto.md#clonar-do-git) (`projects_dir` de `GET /api/system`). | sim |
| `AV_CLONE_HOSTS` | vazio | Servidores de onde tokens com escopo e plugins podem clonar, separados por vírgula (ex.: `github.com,git.empresa.com`). O nome tem de ser igual, sem a porta. Vazio: só o app e a `av` clonam (`clone_hosts` de `GET /api/system`). | sim |
| `AV_WORKTREES` | pasta `worktrees` ao lado do banco | Onde ficam as worktrees das tarefas isoladas. | sim |
| `AV_PLUGINS_DIR` | `plugins` ao lado do banco | Pasta dos plugins, uma subpasta por plugin (ver [Plugins](../guias/plugins.md)). | sim |
| `AV_SKILLS_DIR` | `skills` ao lado do banco | Biblioteca de [skills](../guias/conexoes.md#skills), uma subpasta por skill com o `SKILL.md` (`skills_dir` de `GET /api/system`). | sim |
| `AV_LIMITS_DIR` | `limits` ao lado do banco | Onde o statusline do Claude Code deixa os limites de cada conta, em `claude_code/<conta>.json` (ver [Statusline](../guias/statusline.md)). | sim |

### Orquestração, fila e custos

| Variável | Padrão | Descrição | Na aba Sistema |
| -------- | ------ | --------- | -------------- |
| `AV_MAX_DEPTH` | `2` | Níveis de subtarefas abaixo da tarefa do usuário. Com `0`, nenhuma tarefa delega. | sim, [editável](#limites-de-subtarefas) |
| `AV_MAX_SUBTASKS` | `10` | Subtarefas **rodando** ao mesmo tempo, por árvore (nas tarefas dos terminais, por projeto). As outras esperam na fila. Mínimo 1. | sim, [editável](#limites-de-subtarefas) |
| `AV_MAX_TREE_TASKS` | `50` | Subtarefas criadas por árvore (nas tarefas dos terminais, por sessão) dentro da janela de `AV_TREE_TASKS_WINDOW_HOURS`. Acima, o `delegate` é recusado até as mais antigas saírem da janela. Com `0`, sempre. | sim, [editável](#limites-de-subtarefas) |
| `AV_TREE_TASKS_WINDOW_HOURS` | `24` | Horas para trás em que uma subtarefa criada conta em `AV_MAX_TREE_TASKS`, pela data de criação. `0` conta todas, desde o começo da árvore ou da sessão. | sim |
| `AV_MAX_WATCHES` | `5` | [Esperas](../guias/orquestracao.md#esperar-algo-que-não-foi-delegado) abertas por conversa. Com `0`, os agents não recebem as ferramentas. | sim, [editável](#limites-de-subtarefas) |
| `AV_MAX_FINDING_WAKES` | `3` | Turnos que os [achados graves](../guias/orquestracao.md#avisos-e-achados-no-meio-do-trabalho) de uma subtarefa abrem em quem a delegou, se ele está parado. Com `0`, o achado espera o próximo turno. | sim, [editável](#limites-de-subtarefas) |
| `AV_WORK_RETRIES` | `1` | Repetições automáticas por item do plano e coordenadora. Zero desativa. A espera usa `AV_RETRY_DELAY`. | sim |
| `AV_WORK_CORRECTIONS` | `2` | Rodadas de correção por item e coordenadora. Zero desativa. | sim |
| `AV_WORK_TIMEOUT_SECS` | vazio | Prazo de execução de cada turno de uma subtarefa planejada em segundos (1 a 86400). | sim |
| `AV_WORK_FALLBACK_PRESET` | vazio | UUID do preset alternativo para uma [redistribuição](../guias/app/backlog.md#supervisão-de-execuções). Precisa estar liberado para a coordenadora. | sim |
| `AV_MAX_RUNNING` | vazio (sem limite) | Tarefas do usuário rodando ao mesmo tempo por projeto; as demais esperam na fila em ordem de envio. `0` vale como sem limite. | sim |
| `AV_RETRY_DELAY` | `10` | Segundos de espera antes de uma tentativa automática; a espera é esse valor × o número da tentativa (1×, 2× e 3×) (ver [Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md#tentativa-automática)). | sim |
| `AV_PRUNE_DAYS` | vazio (desligado) | Apaga sozinho, ao subir e depois uma vez por dia, as tarefas do usuário encerradas há mais desses dias, com subtarefas e worktrees; as que aguardam revisão ficam. Para só diminuir o histórico, sem apagar tarefas, veja [Manutenção](../guias/app/manutencao.md#encurtar-o-detalhe-das-tarefas-antigas). | sim |
| `AV_RESUME_INTERRUPTED` | vazio (desligado) | `1`, `true`, `yes` ou `on` continua sozinho, ao subir, as tarefas do usuário que um reinício do daemon interrompeu, pela sessão da CLI. | sim |

#### Limites de subtarefas

`AV_MAX_DEPTH`, `AV_MAX_SUBTASKS`, `AV_MAX_TREE_TASKS`, `AV_MAX_WATCHES` e `AV_MAX_FINDING_WAKES` também mudam em
[Configurações → Sistema](configuracoes-do-app.md#limites-de-subtarefas), sem reiniciar o daemon. Vale, nesta ordem:

1. a variável de ambiente, se tiver um valor válido;
2. o valor salvo no app;
3. o padrão da tabela.

Com a variável definida, o campo fica travado no app e a API recusa mudá-lo. O valor salvo continua no banco e volta a
valer quando o daemon sobe sem a variável.

Os limites da orquestração estão explicados em [Orquestração](../guias/orquestracao.md) e os de
custo em [Custos e limites](../conceitos/custos-e-limites.md).

### Sessão viva

O processo da CLI que fica aberto entre os turnos de uma tarefa (ver
[Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md#sessão-viva) e o
[ADR 0028](../contribuir/decisoes/0028-sessao-viva-do-claude-code.md)).

| Variável | Padrão | Descrição | Na aba Sistema |
| -------- | ------ | --------- | -------------- |
| `AV_LIVE_SESSIONS` | `10` | Processos vivos das CLIs (as quatro) abertos ao mesmo tempo. O padrão é o mesmo das subtarefas simultâneas (`AV_MAX_SUBTASKS`). Um processo do Claude Code usa perto de 250 MB, e o ocioso fecha por `AV_LIVE_IDLE_SECS`: numa máquina com pouca memória, diminua. Cheio, o processo ocioso mais antigo fecha; com todos ocupados, o turno novo abre um processo só para ele, como no modo por turno. `0` desliga a sessão viva: cada turno abre um processo. | sim |
| `AV_LIVE_IDLE_SECS` | `600` | Segundos sem turno até o processo vivo de uma tarefa fechar; o próximo turno abre outro com `--resume`. Mínimo 1. | sim |
| `AV_LIVE_BACKGROUND_SECS` | `9000` | Segundos que uma tarefa espera, depois do fim do turno da CLI, os comandos que ela deixou em segundo plano. Passado o prazo, o daemon os encerra (`stop_task`), grava isso no log e o turno assenta. Fica acima do limite do próprio Claude Code (2 h por comando): é só a rede de segurança. O mesmo prazo vai ao Claude Code em `CLAUDE_CODE_PRINT_BG_WAIT_CEILING_MS`, que sem ele encerraria em 10 min o que roda em segundo plano num turno sem sessão viva; se a variável já estiver no ambiente do daemon, vale a sua. Mínimo 1. | sim |
| `AV_PERMISSION_TIMEOUT_SECS` | `1800` | Segundos que uma [pergunta do agent](../guias/app/tarefa.md#perguntas-do-agent) espera você responder. Passado o prazo, ela é negada com "sem resposta do usuário" e o modelo segue o turno. O tempo máximo da tarefa não corre enquanto ela espera. Mínimo 1. | sim |
| `AV_BOT_RUNS_PER_HOUR` | `10` | Execuções que um [bot](../guias/app/bots.md#eventos) abre por hora a partir de eventos (PR, tarefa que falhou, work item novo), contadas por bot. Acima disso o disparo não abre nada e fica no histórico do bot (o PR é tentado de novo na volta seguinte). Pedido direto e agendamento não contam. `0` desliga o teto. | sim |
| `AV_ASSISTANT_ACTIONS_PER_HOUR` | `30` | Mudanças que o [assistente](../guias/app/assistente.md#níveis) executa por hora sem a aprovação do usuário, contadas por conversa. Acima disso a ferramenta recusa com o motivo; o que o usuário aprova não conta. `0`: sem teto. |

### Sessões locais e contas

| Variável | Padrão | Descrição | Na aba Sistema |
| -------- | ------ | --------- | -------------- |
| `AV_CLAUDE_HOMES` | vazio | Pastas das contas do Claude Code, separadas por `:` (`;` no Windows), além da principal (`CLAUDE_CONFIG_DIR` ou `~/.claude`, a que as tarefas usam). Sem a variável, o daemon acha `~/.claude` e `~/.claude-*` que têm a pasta `projects`. | sim |
| `AV_SESSION_SCAN_SECS` | `60` | Intervalo da indexação das sessões locais, em segundos; `0` desliga. | sim |
| `AV_WORK_WATCH_SECS` | `300` | Intervalo da [vigia dos work items](../guias/integracoes/azure-devops.md#vigia-do-board), em segundos: relê o board de cada fonte ligada e avisa o que mudou (o item novo dispara os gatilhos `work_item_added` dos [bots](../guias/app/bots.md#eventos)). Mínimo `60`; `0` desliga. | sim |
| `AV_SESSION_WATCH_SECS` | `3` | Intervalo do laço que relê só as sessões locais mexidas nos últimos 10 min, para a tela da sessão, a lista e o mural acompanharem ao vivo; `0` desliga. | sim |

### Conexões

| Variável | Padrão | Descrição | Na aba Sistema |
| -------- | ------ | --------- | -------------- |
| `AV_CREDENTIAL_TTL_SECS` | `300` | Por quantos segundos o daemon guarda em memória o valor de uma credencial vinda de comando ou do cofre ([Conexões](../guias/conexoes.md#credencial)); um 401/403 do servidor descarta antes. `0` consulta a origem a cada uso (`credential_ttl_secs` de `GET /api/system`). | sim |
| `AV_STDIO_IDLE_SECS` | `600` | Segundos sem uso até o daemon encerrar o processo de uma conexão stdio; o próximo uso abre outro. `0` vale o padrão (`stdio_idle_secs` de `GET /api/system`). | sim |
| `AV_CLAUDE_PLAN_TOOLS` | `1` | Com `0`, o Claude Code fica sem a ferramenta de plano (a `update_plan` do agent-vision ou, sem o MCP da tarefa, o `TaskCreate` e o `TaskUpdate` da CLI), de onde sai o [plano à vista](../guias/app/tarefa.md#plano-do-agent). |
| `AV_AGENT_PLAN` | `1` | Com `0`, os agents deixam de ser orientados a manter o [plano à vista](../guias/app/tarefa.md#plano-do-agent) em trabalho com várias etapas, e o Codex fica sem a ferramenta `update_plan`, que ele não oferece por padrão. | sim |
| `AV_CODEX_REASONING_SUMMARY` | `1` | O agent-vision pede ao Codex o [resumo do raciocínio](../guias/app/tarefa.md#raciocínio-do-codex) quando o `config.toml` dele não tem `model_reasoning_summary`. Com `0`, vale o padrão da CLI. Desligue se o seu provedor recusar o pedido. | sim |
| `AV_CLAUDE_THINKING_SUMMARY` | `1` | O agent-vision pede ao Claude Code o [resumo do raciocínio](../guias/app/tarefa.md#raciocínio-do-claude-code), que a CLI manda vazio por padrão. Com `0`, vale o padrão da CLI. Desligue se a sua versão da CLI recusar `--thinking-display`. | sim |
| `AV_PANEL_FIXES` | `2` | Quantas vezes seguidas o agent-vision pede ao agent que corrija um [painel](paineis.md) com erro, de 0 a 5. Cada pedido é um turno a mais. Com `0`, só o app avisa. | sim |
| `AV_SIBLING_NOTES` | `1` | Com `0`, as subtarefas deixam de receber as ferramentas para [avisar as outras da mesma tarefa](../guias/orquestracao.md#entre-subtarefas). | sim |
| `AV_AGENT_QUESTIONS` | `1` | Com `0`, as tarefas suas deixam de receber a orientação de [deixar uma pergunta](../guias/app/tarefa.md#perguntas-do-agent) quando uma escolha é sua, e as ferramentas `question_*`. As subtarefas continuam perguntando a quem as delegou. | sim |
| `AV_TOOL_OUTPUT_CHARS` | `16000` | Caracteres guardados de cada saída de ferramenta; o que passa é cortado e a conversa mostra o tamanho original. Valores maiores aumentam o banco. |

### Serviços

| Variável | Padrão | Descrição | Na aba Sistema |
| -------- | ------ | --------- | -------------- |
| `AV_SHELL` | no Linux, `$SHELL` ou `/bin/sh`; no Windows, `pwsh` no PATH, senão `powershell`, senão `%COMSPEC%` | Shell dos terminais soltos e dos comandos dos [serviços](../guias/servicos.md#o-shell-que-roda-o-comando). A sintaxe sai do nome: no Linux sempre POSIX (`-l`, `-lc`); no Windows, `pwsh`/`powershell` são PowerShell, `cmd` é o cmd e qualquer outro (o `bash` do Git) é POSIX. No Windows, um nome sem pasta é procurado no PATH (`shell` e `shell_kind` de `GET /api/system`). | sim |
| `AV_SERVICE_STOP_SECS` | `10` | Segundos entre o `SIGTERM` e o `SIGKILL` ao parar um serviço (`service_stop_secs` de `GET /api/system`). O daemon do app tem esse tempo mais 8 s para terminar. | sim |
| `AV_SERVICE_HEALTH_SECS` | `5` | Segundos entre consultas à `health_url` de um serviço rodando; mínimo 1 (`0` vale o padrão) (`service_health_secs` de `GET /api/system`). | sim |
| `AV_TASK_SERVICES_MAX` | `8` | Quantos serviços de tarefas (os que rodam na [worktree de uma tarefa](../guias/servicos.md#na-worktree-de-uma-tarefa)) ficam de pé ao mesmo tempo; os do projeto não contam (`task_services_max` de `GET /api/system`). | sim |
| `AV_JDK_DIRS` | vazio | Pastas extras, separadas por `:` (`;` no Windows), onde as sugestões de serviço procuram JDKs; cada uma pode ser um JDK ou uma pasta de JDKs. Somam-se a `/usr/lib/jvm`, `~/.sdkman/candidates/java`, `~/.jdks`, `~/.local/share/*` e afins; no Windows, também às pastas dos instaladores em `%ProgramFiles%` (`Java`, `Eclipse Adoptium`, `Microsoft`, `Zulu`, `Amazon Corretto`, `BellSoft`, `Semeru`) (`jdk_dirs` de `GET /api/system`). | sim |

### Programas externos

| Variável | Padrão | Descrição | Na aba Sistema |
| -------- | ------ | --------- | -------------- |
| `AV_CLAUDE_BIN` | `claude` no PATH | CLI do Claude Code. | sim (CLIs de agents) |
| `AV_CODEX_BIN` | `codex` no PATH | CLI do Codex. | sim (CLIs de agents) |
| `AV_OMP_BIN` | `omp` no PATH | CLI do Oh My Pi. | sim (CLIs de agents) |
| `AV_AGY_BIN` | `agy` no PATH | CLI do Google Antigravity. | sim (CLIs de agents) |
| `AV_GH_BIN` | `gh` no PATH | De onde sai o login do [GitHub](../guias/integracoes/github.md). | sim (Ferramentas das integrações) |
| `AV_AZ_BIN` | `az` no PATH | De onde sai o login do [Azure DevOps](../guias/integracoes/azure-devops.md). | sim (Ferramentas das integrações) |
| `AZURE_DEVOPS_EXT_PAT` | sem valor | Token pessoal do [Azure DevOps](../guias/integracoes/azure-devops.md). Vale antes do `az login`; recusado, o daemon passa ao login do `az`. | não |
| `AV_REPO_STATUS_SECS` | `180` | Validade do cache do estado remoto dos repositórios, em segundos (`limits.repo_status_secs` de `GET /api/system`). Com `0`, o daemon não guarda o resultado remoto entre consultas; requisições simultâneas ainda podem compartilhar uma consulta em andamento. O nome antigo, `AV_GITHUB_STATUS_SECS`, não é mais lido desde a 0.34.0. | sim (**Cache do estado dos repositórios**) |
| `AV_BOT_PR_WATCH_SECS` | `300` | Intervalo da vigia dos [bots](../guias/app/bots.md#eventos), em segundos: lista os PRs dos projetos de origem, lê os checks deles e dispara os gatilhos de PR e de CI. Mínimo `60`; `0` desliga (`bot_pr_watch_secs` de `GET /api/system`). | sim |
| `AV_TASK_PR_WATCH_SECS` | `120` | Intervalo, em segundos, da vigia dos [pull requests das tarefas](../conceitos/worktrees.md#abrir-um-pull-request): consulta o estado e os checks de cada tarefa com PR aberto, ou mesclado com o CI ainda rodando, e dos PRs da conversa. As issues dela vão a cada cinco voltas. `0` desliga; o mínimo é 30 (`task_pr_watch_secs` de `GET /api/system`). | sim |
| `AV_IDLE_WATCH_FACTOR` | `5` | Quantas vezes menos o daemon lê o que só alimenta a tela sem ninguém olhando o app: os boards, os PRs com o CI parado e as issues das conversas. Conta como olhada a janela visível e usada nos últimos 10 minutos. Os gatilhos dos bots, as [esperas](../guias/orquestracao.md#esperar-algo-que-não-foi-delegado) e os PRs com um check rodando, ou recém-enviados, não desaceleram, e quem volta vê o estado de agora. De `1` (o mesmo ritmo sempre) a `60` (`idle_watch_factor` de `GET /api/system`). | sim |
| `AV_CONVERSATION_LINKS` | `1` | `0` desliga a detecção e a consulta periódica dos [PRs e issues da conversa](../guias/app/tarefa.md#prs-e-issues-da-conversa) (`conversation_links` de `GET /api/system`). Vincular e tirar pelo app continua valendo. O nome antigo, `AV_GITHUB_LINKS`, não é mais lido desde a 0.34.0. | sim |
| `AV_SCHEDULES` | ligado | Relógio dos [agendamentos](../guias/app/agendamentos.md): a cada 15 s o daemon abre as execuções com a hora marcada vencida, e na subida roda uma vez as que passaram da hora com ele desligado (só as com **Recuperar**). `0` (ou `false`, `off`, `no`) desliga: os agendamentos continuam cadastrados e o **Rodar agora** continua valendo (`schedules_enabled` de `GET /api/system`). | sim |
| `AV_AI_MEMORY_BIN` | `ai-memory` no PATH | CLI do [ai-memory](../guias/integracoes/ai-memory.md), usada pelo plugin dele (`integrations` de `GET /api/system/tools`). | sim |
| `AV_BENCHMARKS_TTL_HOURS` | `24` | Validade em horas do cache local de benchmarks de modelos antes de ser marcado como desatualizado (`benchmarks.ttl_hours` de `GET /api/system`). O daemon nunca atualiza sozinho em segundo plano; `0` marca sempre como desatualizado. | sim |
| `AV_EDITOR` | `code` | Programa e argumentos do **Abrir no editor** (ex.: `zed`, `code -n`, `idea`). Caminho com espaço: o valor inteiro, se for o arquivo do programa, ou entre aspas (`"C:\Program Files\Microsoft VS Code\bin\code.cmd" -n`). | sim |
| `AV_BWRAP_BIN` | `bwrap` no PATH | Só no Linux: o bubblewrap do [sandbox dos plugins](../conceitos/seguranca.md#sandbox-dos-plugins). Sem ele, ou se o teste real do sandbox falhar, os plugins ficam bloqueados. O daemon testa uma vez, ao subir; instalar depois pede reiniciar (`bwrap_bin` e `plugin_sandbox` de `GET /api/system`). | sim (e o estado do sandbox também na seção **Plugins**) |

### Passada pelo daemon aos agents

| Variável | Descrição |
| -------- | --------- |
| `AV_MCP_URL` | Não é lida pelo daemon: ele a define no ambiente do Oh My Pi com o endpoint MCP da tarefa, e a extensão de orquestração (`omp_extension.ts`) repassa as chamadas para lá. Ver [MCP](mcp.md). |
| `AV_MCP_READ_ONLY` | Não é lida pelo daemon: com `1` no ambiente do Oh My Pi, a extensão declara `av_tools` e `av_call` como leitura, para a CLI não pedir uma aprovação que ninguém responde. Só na tarefa `read-only`; o que ela pode chamar continua limitado pelo daemon. |
| `AV_MCP_DELEGATE` | Não é lida pelo daemon: com `1` no ambiente do Oh My Pi, a extensão registra as ferramentas de orquestração (a tarefa pode delegar); sem ela, só `av_tools` e `av_call` ([Autonomia](autonomia.md)). |

### Passada pelo daemon aos plugins

O processo de um plugin não recebe nenhuma variável do daemon: só `PATH`, `HOME` (a pasta `data` dele),
`TMPDIR` e estas (ver [Plugins: manifesto e protocolo](plugins.md#o-processo)).

| Variável | Descrição |
| -------- | --------- |
| `AV_PLUGIN_ID` | O `id` do plugin. |
| `AV_PLUGIN_API` | A versão do protocolo entre daemon e plugin (`1`). |
| `AV_PLUGIN_<name>` | O valor de um [segredo](plugins.md#segredos) que o plugin declara. |

### Só de teste

| Variável | Descrição |
| -------- | --------- |
| `AV_REAL_PROJECT` | Usada só num teste do core (`service_profiles/java.rs`) que confere a detecção de serviços num projeto real, só lendo: `AV_REAL_PROJECT=/caminho cargo test -p av-core ...`. Sem ela, o teste não faz nada. |
| `AV_REQUIRE_SANDBOX` | Lida só nos testes do sandbox e do hospedeiro de plugins (`cargo test -p av-daemon sandbox`, `cargo test -p av-daemon plugins`, ver [Desenvolvimento](../contribuir/desenvolvimento.md)). Com `1`, um sandbox indisponível (ou o plugin de exemplo não compilado) faz os testes falharem em vez de pular; o CI usa. |

## Outras variáveis

| Variável | Padrão | Descrição |
| -------- | ------ | --------- |
| `HOME` (Unix), `USERPROFILE` (Windows) | do sistema | A pasta do usuário (o `~` desta página), de onde saem `~/.claude`, `~/.codex`, `~/.omp/agent`, `~/.gemini` (Antigravity) e `~/.config/gh` (no Windows, o `gh` usa `%APPDATA%\GitHub CLI`). Vazia vale como ausente. No Windows o daemon não lê `HOME` (costuma vir do Git Bash, como `/c/Users/...`): sem `USERPROFILE`, usa a pasta do perfil que o sistema informa, a mesma das CLIs. Regra única em `crates/core/src/paths.rs`. |
| `CLAUDE_CONFIG_DIR` | `~/.claude` | Conta principal do Claude Code, a que as tarefas usam. |
| `CODEX_HOME` | `~/.codex` | Pasta do Codex, de onde o daemon lê as sessões e os limites (só leitura). |
| `VITE_AV_ADDR` (UI) | `127.0.0.1:7317` | Endereço do daemon que a UI usa, lido pelo Vite no `pnpm dev` e no build do frontend. Só para a UI no navegador: a CSP do app desktop libera apenas `127.0.0.1:7317`. |
| `AV_EMBEDDED_DAEMON` (app desktop) | desligado | Com `1` (ou `true`, `yes`, `on`), o app roda o daemon [dentro dele](../comecar/daemon-e-app.md#daemon-embutido-no-app), e não num processo próprio. O `pnpm tauri` define `1`. |
| `AV_LOG_USAGE_SECS` (app desktop) | `60` | De quantos em quantos segundos a memória e a CPU dos processos do app vão para o [log](../comecar/daemon-e-app.md#logs). `0` desliga. |
| `AV_CEF_RENDERER` (app desktop, Linux) | `auto` | Modo de renderização do CEF embutido no Linux (`auto`, `vulkan`, `max` ou `default`). Sobrescreve a escolha de [Configurações → Geral](configuracoes-do-app.md#geral) (`<dados>/cef-renderer`): `auto` desliga o VSync da GPU em sessão Wayland (XWayland), com Vulkan ou, no driver da NVIDIA, OpenGL, e mantém o padrão do CEF no X11 puro; `vulkan` força Vulkan em qualquer sessão Linux; `max` desliga o VSync em qualquer sessão, com a mesma escolha entre Vulkan e OpenGL, e, no XWayland, desenha na taxa do [monitor mais rápido](configuracoes-do-app.md#geral); `default` mantém o padrão puro do CEF. |

## O que aparece na aba Sistema

Toda variável `AV_*` do daemon aparece na aba **Sistema**, menos `AV_ALLOWED_ORIGINS` (e
`AV_MCP_URL`, `AV_MCP_DELEGATE`, `AV_PLUGIN_ID`, `AV_PLUGIN_API`, `AV_REAL_PROJECT` e `AV_REQUIRE_SANDBOX`, que não configuram o daemon). As de uma CLI só
aparecem na [página dela](configuracoes-do-app.md#página-da-cli), em **CLIs**. As CLIs de agents mostram o
caminho pedido (o valor de `AV_*_BIN` ou o nome padrão), a origem e o caminho achado (`requested`,
`source`, `env_var` e `path` de `GET /api/agents`); as CLIs dos plugins oficiais (`gh`, `az`, `ai-memory`, `code-index`) e o editor pelo
`GET /api/system/tools`, com os mesmos campos; e o resto pelos campos de `GET /api/system`. Cada linha diz
se o valor é o padrão ou veio do ambiente pelo `env_set` de `GET /api/system`: só os **nomes** das
variáveis da aba que estão definidas (lista fechada em `PANEL_ENV`, `crates/daemon/src/routes/system.rs`,
sem `AV_TOKEN` nem a chave dos benchmarks), nunca os valores. Uma variável nova do daemon ganha um campo
ali, em `SystemInfo` (`app/src/api.ts`, que o teste `system_info_e_health_batem_com_os_tipos_do_app`
compara com a resposta), uma linha em `SYSTEM_FIELDS` (`app/src/lib/system-fields.ts`, de onde saem o
grupo, a ajuda e a busca), o nome em `PANEL_ENV` e o valor no `SystemPanel` (ver
[Desenvolvimento](../contribuir/desenvolvimento.md#configurações-junto-com-a-funcionalidade)).
