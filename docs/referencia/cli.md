---
id: cli
title: Comandos da CLI
title_en: CLI commands
category: reference
order: 10
icon: Terminal
keywords: [av, comandos, argumentos, options]
---

# Referência da CLI `av`

<!-- Arquivo gerado: não edite à mão. -->

> **Página gerada** a partir da definição da CLI (clap, `crates/cli/src/main.rs`) pelo teste `docs::referencia_da_cli_em_dia` do crate `av`. Para mudar um texto, mude o `about` ou o `help` no código e regenere com `UPDATE_REFERENCE_DOCS=1 cargo test -p av referencia_da_cli_em_dia`; o CI falha se o arquivo commitado ficar diferente.

Todos os comandos, argumentos e opções da `av`. Para os fluxos de uso, veja o [guia da CLI](../guias/cli.md). Todo comando aceita `-h`/`--help`, e `av --version` mostra a versão. Onde o comando pede o id de uma tarefa, vale também o começo dele (prefixo).

`av`: Orquestrador de agents de IA (Claude Code, Codex, Oh My Pi, Antigravity).

## Opções globais

Valem em qualquer posição da linha de comando.

| Opção | Padrão | Descrição |
|---|---|---|
| `--addr <ADDR>` | `127.0.0.1:7317` | Endereço do daemon. Variável de ambiente: `AV_ADDR`. |
| `--json` | - | Saída em JSON para scripts (run, ps, show, wait, tree, diff, logs, kill, start, rm, send, answer, retry, merge, discard, watch, usage, doctor, agents, presets, models, projects, clone, fetch, pause, resume, prune, search, pin, unpin, note, label, comment, source-state, config import, favorites, bot, schedule, workflow, machine, remote, plugin). |

## Comandos

- [`av daemon`](#av-daemon): Sobe o daemon em primeiro plano. Com `stop`, `status` ou `restart`, cuida do daemon que já roda; com `logs`, mostra o log dele.
- [`av update`](#av-update): Atualiza o `av` para a versão mais recente, conferindo a assinatura. O app desktop se atualiza por ele mesmo.
- [`av agents`](#av-agents): Lista as CLIs de agents suportadas e se estão instaladas.
- [`av run`](#av-run): Delega uma tarefa a um agent.
- [`av presets`](#av-presets): Lista os presets (agents pré-configurados) que dá para usar em `av run`.
- [`av projects`](#av-projects): Lista os projetos cadastrados, com estado de pausa.
- [`av clone`](#av-clone): Clona um repositório e cadastra a pasta como projeto. Usa o login do git ou o do provedor do endereço, nesta máquina.
- [`av fetch`](#av-fetch): Busca do remoto as novidades de um projeto clonado pelo agent-vision. Nunca mexe em trabalho local.
- [`av deliveries`](#av-deliveries): Mostra o desfecho das entregas planejadas de um projeto, por agent e modelo: entregues, aceitas, de primeira, devolvidas, suíte na primeira rodada, revisões aprovadas e custo por aceita.
- [`av doctor`](#av-doctor): Confere o que não está bem e o que resolve: CLIs e logins, serviços, plugins e tarefas que falharam. Sai com 1 se há algum erro; aviso não muda o código de saída.
- [`av diagnostics`](#av-diagnostics): Diagnóstico de plugins e ferramentas para mandar junto de um relato de problema, sem nomes de projeto, conexão ou endereço da empresa.
- [`av pause`](#av-pause): Pausa um projeto: tarefas novas esperam na fila até retomar. Aceita nome, pasta, prefixo do id ou `.` (o projeto da pasta atual).
- [`av resume`](#av-resume): Retoma um projeto pausado.
- [`av ps`](#av-ps): Lista tarefas.
- [`av watch`](#av-watch): Acompanha ao vivo as tarefas ativas (ou as recentes com -a). Sai com Ctrl+C.
- [`av usage`](#av-usage): Custo, tarefas, falhas e tempo dos últimos dias, agrupados por projeto, agent ou modelo.
- [`av bot`](#av-bot): Bots (agents com missão, cadastrados no app): lista, pede e mostra as execuções.
- [`av schedule`](#av-schedule): Agendamentos do app (de bots e de tarefas): lista, roda agora, liga e desliga.
- [`av workflow`](#av-workflow): Workflows da biblioteca: lista, roda, mostra as execuções, cancela e retoma.
- [`av machine`](#av-machine): Outras máquinas: convida um computador para este daemon, mostra como cada um está e remove; no outro, entra e sai.
- [`av remote`](#av-remote): Manda tarefas a outras máquinas ligadas a este daemon e as acompanha daqui.
- [`av models`](#av-models): Lista os modelos que a CLI de um agent aceita em `--model`.
- [`av show`](#av-show): Mostra detalhes de uma tarefa.
- [`av wait`](#av-wait): Espera tarefas terminarem; sai com 0 se todas concluíram, 1 se alguma falhou ou foi cancelada e 2 se o tempo acabou.
- [`av logs`](#av-logs): Mostra os eventos de uma tarefa.
- [`av export`](#av-export): Exporta a conversa de uma tarefa em Markdown.
- [`av prune`](#av-prune): Apaga as tarefas encerradas há mais de N dias, com subtarefas, eventos e worktrees.
- [`av search`](#av-search): Busca texto nos prompts, resultados e conversas das tarefas.
- [`av tree`](#av-tree): Mostra a árvore de delegação de uma tarefa (quem delegou o quê), com o custo total.
- [`av diff`](#av-diff): Mostra o diff da worktree de uma tarefa isolada contra o commit de onde ela partiu.
- [`av merge`](#av-merge): Mescla o trabalho da worktree da tarefa na branch de partida (ou na atual do projeto) e remove a worktree.
- [`av discard`](#av-discard): Joga fora a worktree e a branch de uma tarefa isolada.
- [`av kill`](#av-kill): Cancela uma tarefa em execução.
- [`av start`](#av-start): Faz uma tarefa na fila começar já (ignora horário, tarefa anterior, pausa e vaga).
- [`av rm`](#av-rm): Apaga uma tarefa parada e todo o histórico dela.
- [`av send`](#av-send): Continua a conversa de uma tarefa parada (retoma a sessão do agent).
- [`av answer`](#av-answer): Responde a uma pergunta que o agent deixou. Sem resposta, mostra as que estão abertas.
- [`av retry`](#av-retry): Reenvia uma tarefa com a mesma especificação.
- [`av pin`](#av-pin): Fixa a tarefa: ela aparece primeiro na lateral do app.
- [`av unpin`](#av-unpin): Desafixa a tarefa.
- [`av note`](#av-note): Mostra a anotação da tarefa; com texto, troca; com --clear, apaga.
- [`av label`](#av-label): Mostra as etiquetas; `+bug -refactor` adiciona e remove; nomes sem sinal substituem a lista.
- [`av comment`](#av-comment): Comenta na issue ou work item de onde a tarefa saiu. Sem texto, manda o resultado, a branch e o custo da tarefa.
- [`av source-state`](#av-source-state): Mostra os estados da issue ou work item de onde a tarefa saiu (o atual com `*`); com um estado, muda o item para ele na origem.
- [`av config`](#av-config): Exporta ou importa presets, projetos, bots e outras configurações (para levar a outra máquina).
- [`av favorites`](#av-favorites): Lista os prompts favoritos; `add` acrescenta e `rm <número>` tira.
- [`av preferences`](#av-preferences): Lista as suas preferências, que vão em toda tarefa nova de qualquer agent; `add` acrescenta e `rm <número>` apaga.
- [`av token`](#av-token): Token mestre da API do daemon (arquivo `token` ao lado do banco, modo 0600) e tokens com escopo, para sistemas externos.
- [`av mcp`](#av-mcp): Servidor MCP das sessões do terminal: o Claude Code, o Codex, o Oh My Pi e o Antigravity abrem `av mcp` e recebem as conexões e skills marcadas para o terminal e as do projeto da pasta. `install` liga as CLIs.
- [`av connections`](#av-connections): Lista as conexões (servidores MCP que o daemon entrega às tarefas e ao terminal); `import` traz as configuradas no Claude Code, no Codex e no Oh My Pi.
- [`av skills`](#av-skills): Lista as skills da biblioteca do daemon; `import` copia as das pastas de skills das CLIs.
- [`av plugin`](#av-plugin): Plugins do daemon (listar, ligar com aprovação, desligar, logs e configuração) e, para quem escreve um plugin, conferir uma pasta.

### `av daemon`

Sobe o daemon em primeiro plano. Com `stop`, `status` ou `restart`, cuida do daemon que já roda; com `logs`, mostra o log dele.

```sh
av daemon [opções] [subcomando]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `--exit-on-eof` | - | Para o daemon quando a entrada padrão fecha: quem o sobe como processo filho e segura a entrada faz ele terminar junto; um daemon assim recusa `av daemon stop`. |

Subcomandos: `av daemon stop`, `av daemon status`, `av daemon restart`, `av daemon autostart`, `av daemon logs`.

### `av daemon stop`

Para o daemon e espera ele sair. Antes, ele para os serviços, os plugins e as CLIs das tarefas em andamento, como no `SIGTERM`. O que roda dentro do app recusa: ele termina quando o app fecha.

```sh
av daemon stop
```

### `av daemon status`

Mostra se o daemon está no ar, a versão dele (e se bate com a da CLI), há quanto tempo roda e o que está em andamento. Sai com código 1 se o daemon estiver parado.

```sh
av daemon status
```

### `av daemon restart`

Para o daemon, se estiver no ar, e sobe outro em segundo plano, com log em `logs/daemon.log`. Use depois de atualizar o `av`, para o daemon ficar na mesma versão da CLI.

```sh
av daemon restart
```

### `av daemon autostart`

Faz o daemon subir sozinho com o computador: no Linux, pelo systemd do usuário; no Windows, por uma tarefa agendada ao entrar.

```sh
av daemon autostart <subcomando>
```

Subcomandos: `av daemon autostart enable`, `av daemon autostart disable`, `av daemon autostart status`.

### `av daemon autostart enable`

Liga, e já abre o daemon se não houver um no ar. Ele sobe com este executável e com os valores de agora de `AV_ADDR` (ou `--addr`), `AV_DB` e `AV_MACHINES_ADDR`. Rode de novo para trocar.

```sh
av daemon autostart enable
```

### `av daemon autostart disable`

Desliga. O daemon que está no ar continua.

```sh
av daemon autostart disable
```

### `av daemon autostart status`

Diz se está ligado e com qual executável. Sai com código 1 se estiver desligado.

```sh
av daemon autostart status
```

### `av daemon logs`

Mostra o fim do log do agent-vision, com as falhas do daemon e do app. Lê o arquivo direto, então serve com o daemon parado. O andamento de uma tarefa está em `av logs`.

```sh
av daemon logs [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `--file <FILE>` | - | De quem é o log: `app` (o app desktop), `daemon` (o de `av daemon`, da CLI ou do app) ou `cef` (o Chromium do app). Sem a opção, o do app e o do daemon juntos, pela hora. Valores: `app`, `daemon`, `cef`. |
| `--level <LEVEL>` | `info` | Deste nível para cima: `error`, `warn`, `info`, `debug` ou `trace`. |
| `--search <SEARCH>` | - | Só os registros com este texto, sem diferenciar maiúsculas. |
| `-n, --lines <LINES>` | `50` | Quantos registros mostrar. |
| `-f, --follow` | - | Continua mostrando os que chegarem, até o `Ctrl+C`. |

### `av update`

Atualiza o `av` para a versão mais recente, conferindo a assinatura. O app desktop se atualiza por ele mesmo.

```sh
av update [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `--check` | - | Só diz se há versão nova, sem baixar nada. |
| `--restart` | - | Reinicia o daemon depois, para ele também ficar na versão nova. Encerra as tarefas em andamento. |
| `--channel <CHANNEL>` | - | Passa a seguir este canal antes de procurar. A escolha fica guardada e vale também para o app e o daemon. Valores: `stable`, `beta`. |

### `av agents`

Lista as CLIs de agents suportadas e se estão instaladas.

```sh
av agents
```

### `av run`

Delega uma tarefa a um agent.

```sh
av run [opções] <AGENT> <PROMPT>...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<AGENT>` | sim | claude, codex, omp, agy ou o nome de um preset (veja `av presets`). Com --mode, a CLI (no coordinated, também o nome do preset Tech lead). |
| `<PROMPT>...` | sim | Instruções para o agent. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-C, --cwd <CWD>` | `.` | Diretório de trabalho. |
| `-r, --role <ROLE>` | - | Função atribuída ao agent (ex.: revisor, implementador). |
| `-m, --model <MODEL>` | - | Modelo da CLI (veja `av models`). Padrão: o do preset, ou o seu modelo padrão para a CLI. |
| `--account <CONTA>` | - | Conta do Claude Code (ex.: claude-work). Padrão: a do projeto da pasta, ou a sua conta padrão. |
| `-e, --effort <EFFORT>` | - | Esforço de raciocínio (low, medium, high...; veja `av models`). |
| `-a, --autonomy <AUTONOMY>` | - | full (edita e roda comandos) ou read-only (só lê, sem rodar comandos). Padrão: a do preset, ou full. |
| `-w, --worktree` | - | Roda numa worktree e branch próprias (`av/<id>`), sem tocar na pasta do projeto. |
| `--mode <MODO>` | - | Como trabalhar: direct (na pasta), review (worktree e revisão ao concluir) ou coordinated (o Tech lead divide e delega). Sem ele, valem só as outras opções. Valores: `direct`, `review`, `coordinated`. |
| `-f, --follow` | - | Acompanha a saída até a tarefa terminar. |
| `--after <ID>` | - | Só começa quando esta tarefa (id ou prefixo) terminar com sucesso. |
| `--at <HORÁRIO>` | - | Agenda no horário local: "2026-11-25 22:00", ou só "22:00" (hoje, ou amanhã se já passou). |
| `--daily` | - | Repete todo dia no mesmo horário (exige --at). |
| `--timeout <TEMPO>` | - | Tempo máximo de cada turno: "90s", "30m" ou "2h"; passado, a CLI é encerrada. |
| `--also <AGENTS>` | - | Manda o mesmo pedido também para estas CLIs (ex.: codex,omp); todas rodam em worktree. |

### `av presets`

Lista os presets (agents pré-configurados) que dá para usar em `av run`.

```sh
av presets
```

### `av projects`

Lista os projetos cadastrados, com estado de pausa.

```sh
av projects
```

### `av clone`

Clona um repositório e cadastra a pasta como projeto. Usa o login do git ou o do provedor do endereço, nesta máquina.

```sh
av clone [opções] <URL>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<URL>` | sim | Endereço https ou ssh (ex.: https://github.com/dono/repo.git, git@github.com:dono/repo.git). |

| Opção | Padrão | Descrição |
|---|---|---|
| `--name <NAME>` | - | Nome da pasta e do projeto. Padrão: o do repositório. |
| `-b, --branch <BRANCH>` | - | Branch em que a pasta começa. Padrão: a do repositório. |
| `--recent` | - | Baixa só os commits recentes (repositório grande). |
| `--into <PASTA>` | - | Pasta onde criar a do projeto. Padrão: a de `AV_PROJECTS`. |

### `av fetch`

Busca do remoto as novidades de um projeto clonado pelo agent-vision. Nunca mexe em trabalho local.

```sh
av fetch [PROJECT]
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `[PROJECT]` | não | Projeto (nome, id ou pasta). Padrão: o da pasta atual. |

### `av deliveries`

Mostra o desfecho das entregas planejadas de um projeto, por agent e modelo: entregues, aceitas, de primeira, devolvidas, suíte na primeira rodada, revisões aprovadas e custo por aceita.

```sh
av deliveries [opções] [PROJECT]
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `[PROJECT]` | não | Nome, pasta, prefixo do id ou `.` (o projeto da pasta atual). |

| Opção | Padrão | Descrição |
|---|---|---|
| `--days <DAYS>` | `30` | Tamanho do período, em dias. |

### `av doctor`

Confere o que não está bem e o que resolve: CLIs e logins, serviços, plugins e tarefas que falharam. Sai com 1 se há algum erro; aviso não muda o código de saída.

```sh
av doctor
```

### `av diagnostics`

Diagnóstico de plugins e ferramentas para mandar junto de um relato de problema, sem nomes de projeto, conexão ou endereço da empresa.

```sh
av diagnostics <subcomando>
```

Subcomandos: `av diagnostics export`.

### `av diagnostics export`

Mostra o diagnóstico em JSON. Com `--output`, grava num arquivo novo.

```sh
av diagnostics export [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `-o, --output <OUTPUT>` | - | Arquivo a criar. |

### `av pause`

Pausa um projeto: tarefas novas esperam na fila até retomar. Aceita nome, pasta, prefixo do id ou `.` (o projeto da pasta atual).

```sh
av pause <PROJECT>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<PROJECT>` | sim | Nome, pasta, prefixo do id ou `.` (o projeto da pasta atual). |

### `av resume`

Retoma um projeto pausado.

```sh
av resume <PROJECT>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<PROJECT>` | sim | Nome, pasta, prefixo do id ou `.` (o projeto da pasta atual). |

### `av ps`

Lista tarefas.

```sh
av ps [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `-a, --all` | - | Inclui tarefas finalizadas. |
| `-n, --limit <LIMIT>` | `30` | Quantas tarefas mostrar. |
| `-l, --label <LABEL>` | - | Só as tarefas com esta etiqueta. |
| `-p, --project <PROJECT>` | - | Só as tarefas deste projeto (nome, pasta, prefixo do id ou `.`, o da pasta atual). |
| `--agent <AGENT>` | - | Só as tarefas deste agent: claude, codex, omp ou agy. |
| `-s, --status <STATUS>` | - | Só as tarefas neste status, inclusive as encerradas (dispensa --all): queued, running, waiting, blocked, review, completed, failed ou cancelled. |
| `--csv` | - | Imprime em CSV (para planilhas) em vez da tabela. |
| `--sep <SEP>` | `,` | Separador do CSV: `,` (padrão) ou `;` (com vírgula decimal, para o Excel em português). Valores: `,`, `;`. |

### `av watch`

Acompanha ao vivo as tarefas ativas (ou as recentes com -a). Sai com Ctrl+C.

Num terminal, redesenha uma tabela; com a saída redirecionada, imprime uma linha por mudança de status; com --json, uma tarefa em JSON por linha a cada atualização. Se o daemon cair, espera ele voltar e recarrega as tarefas.

```sh
av watch [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `-a, --all` | - | Inclui as tarefas finalizadas (as mais recentes). |
| `-n, --limit <LIMIT>` | `20` | Quantas tarefas mostrar. |

### `av usage`

Custo, tarefas, falhas e tempo dos últimos dias, agrupados por projeto, agent ou modelo.

```sh
av usage [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `-d, --days <DAYS>` | `30` | Quantos dias, contando hoje. |
| `--by <BY>` | `project` | Como agrupar as linhas. Valores: `project`, `agent`, `model`. |
| `--csv` | - | Exporta observações e tentativas do histórico em CSV, para planilhas. |
| `--sep <SEP>` | `,` | Separador do CSV: `,` (decimal com ponto) ou `;` (decimal com vírgula, Excel em pt-BR). |
| `--source <SOURCE>` | `tasks` | Origem do uso. Valores: `tasks`, `sessions`, `all`. |

### `av bot`

Bots (agents com missão, cadastrados no app): lista, pede e mostra as execuções.

```sh
av bot <subcomando>
```

Subcomandos: `av bot ls`, `av bot run`, `av bot runs`.

### `av bot ls`

Lista os bots: estado, execuções rodando, a última execução e o próximo agendamento.

```sh
av bot ls
```

### `av bot run`

Pede ao bot: abre uma execução (uma tarefa comum, com a missão e os vínculos do bot) e mostra o id. Vale mesmo com o bot pausado.

```sh
av bot run [opções] <BOT> [PROMPT]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<BOT>` | sim | Nome do bot ou prefixo do id. |
| `[PROMPT]...` | não | O pedido. Vazio: o bot cumpre a missão dele. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-p, --project <PROJECT>` | - | Roda neste projeto (nome, pasta, prefixo do id ou `.`). Padrão: o projeto da casa do bot. |
| `-w, --wait` | - | Acompanha a saída até a execução terminar, como `av run --follow`. |

### `av bot runs`

Lista as execuções do bot, das mais recentes para as mais antigas, com a origem (pedido, agenda ou PR).

```sh
av bot runs [opções] <BOT>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<BOT>` | sim | Nome do bot ou prefixo do id. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-n, --limit <LIMIT>` | `20` | Quantas execuções mostrar (até 200). |

### `av schedule`

Agendamentos do app (de bots e de tarefas): lista, roda agora, liga e desliga.

```sh
av schedule <subcomando>
```

Subcomandos: `av schedule ls`, `av schedule run`, `av schedule on`, `av schedule off`.

### `av schedule ls`

Lista os agendamentos: estado, recorrência, a próxima execução, o alvo e a última vez.

```sh
av schedule ls
```

### `av schedule run`

Roda o agendamento agora ("Rodar agora" do app), sem mudar a próxima execução marcada.

```sh
av schedule run [opções] <SCHEDULE>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<SCHEDULE>` | sim | Nome do agendamento ou prefixo do id. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-w, --wait` | - | Acompanha a saída até a execução terminar. |

### `av schedule on`

Liga o agendamento.

```sh
av schedule on <SCHEDULE>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<SCHEDULE>` | sim | Nome do agendamento ou prefixo do id. |

### `av schedule off`

Desliga o agendamento: ele para de rodar até ser ligado de novo.

```sh
av schedule off <SCHEDULE>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<SCHEDULE>` | sim | Nome do agendamento ou prefixo do id. |

### `av workflow`

Workflows da biblioteca: lista, roda, mostra as execuções, cancela e retoma.

```sh
av workflow <subcomando>
```

Subcomandos: `av workflow ls`, `av workflow run`, `av workflow runs`, `av workflow show`, `av workflow cancel`, `av workflow resume`.

### `av workflow ls`

Lista os workflows da biblioteca, com as entradas de cada um (`*` nas obrigatórias).

```sh
av workflow ls
```

### `av workflow run`

Roda um workflow num projeto.

```sh
av workflow run [opções] <WORKFLOW> [INPUTS]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<WORKFLOW>` | sim | Nome ou título do workflow. |
| `[INPUTS]...` | não | As entradas, como `id=valor`. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-C, --project <PROJECT>` | `.` | Projeto onde roda: nome, pasta ou prefixo do id. Padrão: o da pasta atual. |
| `-w, --wait` | - | Acompanha até a execução terminar. |

### `av workflow runs`

Lista as execuções, das mais recentes para as mais antigas.

```sh
av workflow runs [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `-C, --project <PROJECT>` | - | Só as deste projeto: nome, pasta, prefixo do id ou `.`. |
| `--open` | - | Só as que ainda não acabaram. |
| `-n, --limit <LIMIT>` | `20` | Quantas mostrar (até 200). |

### `av workflow show`

Mostra uma execução: os passos, o que falhou e o que espera você.

```sh
av workflow show <RUN>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<RUN>` | sim | Id da execução (ou o começo dele). |

### `av workflow cancel`

Cancela uma execução.

```sh
av workflow cancel <RUN>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<RUN>` | sim | Id da execução (ou o começo dele). |

### `av workflow resume`

Retoma uma execução que não terminou bem: uma nova, que reaproveita os passos prontos.

```sh
av workflow resume [opções] <RUN>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<RUN>` | sim | Id da execução (ou o começo dele). |

| Opção | Padrão | Descrição |
|---|---|---|
| `-w, --wait` | - | Acompanha até a execução terminar. |

### `av machine`

Outras máquinas: convida um computador para este daemon, mostra como cada um está e remove; no outro, entra e sai.

```sh
av machine <subcomando>
```

Subcomandos: `av machine invite`, `av machine join`, `av machine list`, `av machine status`, `av machine remove`, `av machine leave`, `av machine share`, `av machine unshare`, `av machine shares`.

### `av machine invite`

No central: cria um convite de uso único, que vale 10 minutos, e mostra o comando para rodar na outra máquina. Exige `AV_MACHINES_ADDR`.

```sh
av machine invite [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `--host <HOST:PORTA>` | - | Endereço deste computador como a outra máquina o alcança (sem a porta, vale a de `AV_MACHINES_ADDR`). Não é o `--addr`, que diz com que daemon a `av` fala. |

### `av machine join`

Na outra máquina: entra no central do convite e fica ligada a ele, também depois de reiniciar.

```sh
av machine join <CONVITE>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<CONVITE>` | sim | O texto de `av machine invite`, ou `-` para ler da entrada padrão e não deixá-lo na linha de comando. |

### `av machine list`

No central: lista as máquinas que entraram e se estão em contato.

```sh
av machine list
```

### `av machine status`

Com uma máquina, pergunta a ela como está. Sem nenhuma, mostra a ligação deste computador.

```sh
av machine status [MACHINE]
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `[MACHINE]` | não | Nome da máquina, id ou o começo dele. |

### `av machine remove`

No central: remove uma máquina. O token dela para de valer e a ligação aberta cai na hora.

```sh
av machine remove <MACHINE>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<MACHINE>` | sim | Nome da máquina, id ou o começo dele. |

### `av machine leave`

Na outra máquina: desliga do central, apaga o token e tira o que estava liberado para ele.

```sh
av machine leave
```

### `av machine share`

Na outra máquina: deixa o central criar tarefas num projeto daqui, ler a conversa delas, cancelar e apagar. O resto vai em `--allow`. Repetir troca o que estava liberado do projeto.

```sh
av machine share [opções] <PROJETO>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<PROJETO>` | sim | Nome, id ou pasta do projeto (`.` é a pasta atual). A pasta que ainda não é projeto é cadastrada. |

| Opção | Padrão | Descrição |
|---|---|---|
| `--allow <PERMISSÕES>` | - | O que mais o central pode fazer: `talk` (mandar mensagem e responder perguntas), `review` (ver o diff), `worktree` (mesclar e descartar, e apagar tarefa com a worktree aberta), `publish` (abrir o pull request com o login deste computador) e `code` (trocar commits, com o histórico do projeto, para os passos de workflow). Valores: `talk`, `review`, `worktree`, `publish`, `code`. |
| `--full` | - | Aceita tarefas em acesso total: o agent roda com a conta que abriu o daemon, sem sandbox, e alcança o que ela alcança. Sem isto, só leitura. |

### `av machine unshare`

Na outra máquina: o central não cria, não lê nem muda mais nada no projeto. O turno em andamento termina, e nenhum novo começa.

```sh
av machine unshare <PROJETO>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<PROJETO>` | sim | Nome, id ou pasta do projeto (`.` é a pasta atual). |

### `av machine shares`

Na outra máquina: mostra os projetos liberados e o que cada um permite.

```sh
av machine shares
```

### `av remote`

Manda tarefas a outras máquinas ligadas a este daemon e as acompanha daqui.

```sh
av remote <subcomando>
```

Subcomandos: `av remote catalog`, `av remote run`, `av remote ls`, `av remote show`, `av remote logs`, `av remote send`, `av remote answer`, `av remote cancel`, `av remote diff`, `av remote merge`, `av remote discard`, `av remote publish`, `av remote resolve`, `av remote dismiss`, `av remote rm`.

### `av remote catalog`

Mostra o que uma máquina libera: projetos, permissões, CLIs, contas, modelos e presets. Com ela fora do ar, o último que ela disse.

```sh
av remote catalog <MACHINE>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<MACHINE>` | sim | Nome da máquina, id ou o começo dele. |

### `av remote run`

Manda uma tarefa a outra máquina. Com ela fora do ar, o pedido espera e sai sozinho quando ela voltar.

```sh
av remote run [opções] <MACHINE> <PROJECT> <PROMPT>...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<MACHINE>` | sim | Nome da máquina, id ou o começo dele. |
| `<PROJECT>` | sim | Projeto liberado nela (nome, id ou o começo dele; veja `av remote catalog`). |
| `<PROMPT>...` | sim | Instruções para o agent. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-a, --autonomy <AUTONOMY>` | - | read-only (só lê) ou full (edita e roda comandos com o acesso da conta do daemon de lá; o projeto precisa liberar). |
| `--agent <AGENT>` | - | claude, codex, omp ou agy. Padrão: o da máquina. |
| `--preset <PRESET>` | - | Preset da máquina (nome, id ou o começo dele). |
| `--account <CONTA>` | - | Conta da CLI na máquina. Padrão: a dela. |
| `-m, --model <MODEL>` | - | Modelo da CLI. Padrão: o da máquina. |
| `-e, --effort <EFFORT>` | - | Esforço de raciocínio (low, medium, high...). |
| `-w, --worktree` | - | Roda numa worktree e branch próprias, sem tocar na pasta do projeto de lá. |
| `--base <SHA>` | - | O commit de partida da worktree, com o SHA inteiro. Padrão: o atual da máquina. |
| `--title <TITLE>` | - | Nome da tarefa. |
| `-f, --follow` | - | Acompanha a saída até a tarefa terminar. |

### `av remote ls`

Lista as tarefas mandadas a outras máquinas, das mais novas para as mais antigas.

```sh
av remote ls [opções] [MACHINE]
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `[MACHINE]` | não | Só as desta máquina (o nome dela, ou o começo do id). |

| Opção | Padrão | Descrição |
|---|---|---|
| `-n, --limit <LIMIT>` | `20` | Quantas mostrar. |

### `av remote show`

Mostra uma tarefa: a entrega, o andamento, a resposta e o que espera a máquina.

```sh
av remote show <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av remote logs`

Mostra a conversa copiada, também com a máquina fora do ar.

```sh
av remote logs [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

| Opção | Padrão | Descrição |
|---|---|---|
| `-f, --follow` | - | Acompanha os eventos novos até a tarefa terminar, inclusive se a máquina cair e voltar. |
| `-n, --tail <N>` | - | Só os últimos N eventos (de 1 a 1000); com --follow, os últimos N e depois os novos. |

### `av remote send`

Manda uma mensagem à tarefa. Espera a máquina, se ela estiver fora do ar.

```sh
av remote send [opções] <ID> <MESSAGE>...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |
| `<MESSAGE>...` | sim | Texto da mensagem. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-f, --follow` | - | Acompanha a saída até a tarefa terminar. |

### `av remote answer`

Responde a uma pergunta que o agent deixou. Sem resposta, mostra as que estão abertas.

```sh
av remote answer [opções] <ID> [ANSWER]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |
| `[ANSWER]...` | não | A letra ou o texto de uma opção, ou uma resposta escrita. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-q, --question <QUESTION>` | - | O número da pergunta, se houver mais de uma aberta. |

### `av remote cancel`

Cancela a tarefa. A que ainda não saiu daqui nunca sai.

```sh
av remote cancel <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av remote diff`

Mostra o que a tarefa mudou na worktree. Pede a máquina ligada.

```sh
av remote diff [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

| Opção | Padrão | Descrição |
|---|---|---|
| `--stat` | - | Só a lista de arquivos, com as linhas de cada um. |

### `av remote merge`

Mescla a worktree da tarefa no projeto de lá. Pede a máquina ligada.

```sh
av remote merge <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av remote discard`

Descarta a worktree da tarefa. Pede a máquina ligada.

```sh
av remote discard <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av remote publish`

Publica o pull request da tarefa, com o login que está na máquina. Pede a máquina ligada.

```sh
av remote publish [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

| Opção | Padrão | Descrição |
|---|---|---|
| `--rebuild` | - | Refaz a branch do pull request com o que há agora. |

### `av remote resolve`

Decide um envio que ficou sem resposta de uma máquina que já não é a mesma (estado "sem resposta").

```sh
av remote resolve [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

| Opção | Padrão | Descrição |
|---|---|---|
| `--resend` | - | Manda de novo, como outra tarefa. Se a primeira chegou, são duas. |
| `--close` | - | Encerra sem mandar de novo. |

### `av remote dismiss`

Tira da fila uma ação que a máquina recusou, ou que ainda não saiu.

```sh
av remote dismiss <ID> <ACTION>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |
| `<ACTION>` | sim | Id da ação (ou o começo dele), como em `av remote show`. |

### `av remote rm`

Apaga a tarefa na máquina e a cópia daqui. Com a máquina fora do ar, espera por ela.

```sh
av remote rm [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

| Opção | Padrão | Descrição |
|---|---|---|
| `--force` | - | Apaga só a cópia, já, sem pedir nada à máquina. |

### `av models`

Lista os modelos que a CLI de um agent aceita em `--model`.

```sh
av models [opções] <AGENT>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<AGENT>` | sim | claude, codex, omp ou agy. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-r, --refresh` | - | Consulta a CLI de novo em vez de usar o catálogo guardado pelo daemon. |
| `--account <CONTA>` | - | Conta do Claude Code de quem é o catálogo (ex.: claude-work). Padrão: a principal. |

### `av show`

Mostra detalhes de uma tarefa.

```sh
av show <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av wait`

Espera tarefas terminarem; sai com 0 se todas concluíram, 1 se alguma falhou ou foi cancelada e 2 se o tempo acabou.

```sh
av wait [opções] <IDS>...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<IDS>...` | sim | Ids das tarefas (ou o começo deles). |

| Opção | Padrão | Descrição |
|---|---|---|
| `--timeout <TEMPO>` | - | Desiste depois desse tempo ("90s", "30m", "2h"). |

### `av logs`

Mostra os eventos de uma tarefa.

```sh
av logs [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

| Opção | Padrão | Descrição |
|---|---|---|
| `-f, --follow` | - | Acompanha os eventos novos até a tarefa terminar. |
| `--since <TEMPO>` | - | Só os eventos dos últimos "90s", "10m", "2h" ou "7d". |
| `--only <TIPOS>` | - | Só estes tipos: user, message, thinking, tool, error, result (separados por vírgula). |
| `-n, --tail <N>` | - | Só os últimos N eventos (de 1 a 1000). Com --since ou --only, os últimos N dos que passam no filtro; com --follow, os últimos N e depois os novos. |

### `av export`

Exporta a conversa de uma tarefa em Markdown.

```sh
av export [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

| Opção | Padrão | Descrição |
|---|---|---|
| `-o, --output <OUTPUT>` | - | Grava num arquivo em vez de imprimir. |
| `--no-tools` | - | Deixa de fora as chamadas de ferramenta e as saídas. |
| `--thinking` | - | Inclui o raciocínio que a CLI expõe. |

### `av prune`

Apaga as tarefas encerradas há mais de N dias, com subtarefas, eventos e worktrees.

```sh
av prune [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `-d, --days <DAYS>` | `30` | Idade mínima, em dias, contada do fim da tarefa. |
| `--include-review` | - | Inclui as tarefas que ainda aguardam revisão (a worktree é descartada). |
| `-n, --dry-run` | - | Só conta o que seria apagado. |

### `av search`

Busca texto nos prompts, resultados e conversas das tarefas.

```sh
av search [opções] <QUERY>...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<QUERY>...` | sim | Texto a buscar. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-n, --limit <LIMIT>` | `20` | Quantos resultados mostrar. |

### `av tree`

Mostra a árvore de delegação de uma tarefa (quem delegou o quê), com o custo total.

```sh
av tree <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av diff`

Mostra o diff da worktree de uma tarefa isolada contra o commit de onde ela partiu.

```sh
av diff [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

| Opção | Padrão | Descrição |
|---|---|---|
| `--stat` | - | Só o resumo por arquivo. |
| `--patch` | - | O diff inteiro em formato unificado, para `git apply` (ex.: `av diff 1f81 --patch > x.patch`). |

### `av merge`

Mescla o trabalho da worktree da tarefa na branch de partida (ou na atual do projeto) e remove a worktree.

```sh
av merge <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av discard`

Joga fora a worktree e a branch de uma tarefa isolada.

```sh
av discard <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av kill`

Cancela uma tarefa em execução.

```sh
av kill <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av start`

Faz uma tarefa na fila começar já (ignora horário, tarefa anterior, pausa e vaga).

```sh
av start <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av rm`

Apaga uma tarefa parada e todo o histórico dela.

```sh
av rm <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av send`

Continua a conversa de uma tarefa parada (retoma a sessão do agent).

```sh
av send [opções] <ID> <MESSAGE>...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |
| `<MESSAGE>...` | sim | A nova instrução. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-f, --follow` | - | Acompanha a saída até a tarefa terminar. |

### `av answer`

Responde a uma pergunta que o agent deixou. Sem resposta, mostra as que estão abertas.

```sh
av answer [opções] <ID> [ANSWER]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |
| `[ANSWER]...` | não | A letra ou o texto de uma opção, ou uma resposta escrita. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-q, --question <QUESTION>` | - | O número da pergunta, se houver mais de uma aberta. |

### `av retry`

Reenvia uma tarefa com a mesma especificação.

```sh
av retry [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

| Opção | Padrão | Descrição |
|---|---|---|
| `-f, --follow` | - | Acompanha a saída até a tarefa terminar. |

### `av pin`

Fixa a tarefa: ela aparece primeiro na lateral do app.

```sh
av pin <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av unpin`

Desafixa a tarefa.

```sh
av unpin <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |

### `av note`

Mostra a anotação da tarefa; com texto, troca; com --clear, apaga.

```sh
av note [opções] <ID> [TEXT]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |
| `[TEXT]...` | não | Novo texto da anotação. |

| Opção | Padrão | Descrição |
|---|---|---|
| `--clear` | - | Apaga a anotação. |

### `av label`

Mostra as etiquetas; `+bug -refactor` adiciona e remove; nomes sem sinal substituem a lista.

```sh
av label [opções] <ID> [LABELS]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |
| `[LABELS]...` | não | `+nome` adiciona, `-nome` tira; nomes sem sinal substituem a lista. |

| Opção | Padrão | Descrição |
|---|---|---|
| `--clear` | - | Tira todas as etiquetas. |

### `av comment`

Comenta na issue ou work item de onde a tarefa saiu. Sem texto, manda o resultado, a branch e o custo da tarefa.

```sh
av comment <ID> [TEXT]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |
| `[TEXT]...` | não | Texto do comentário. |

### `av source-state`

Mostra os estados da issue ou work item de onde a tarefa saiu (o atual com `*`); com um estado, muda o item para ele na origem.

```sh
av source-state <ID> [STATE]
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id da tarefa (ou o começo dele). |
| `[STATE]` | não | Estado novo: um dos que o comando lista sem este argumento. |

### `av config`

Exporta ou importa presets, projetos, bots e outras configurações (para levar a outra máquina).

```sh
av config <subcomando>
```

Subcomandos: `av config export`, `av config import`.

### `av config export`

Imprime presets, projetos, bots e outras configurações em JSON (`av config export > av.json`).

```sh
av config export [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `-o, --output <OUTPUT>` | - | Grava num arquivo em vez de imprimir. |

### `av config import`

Importa um arquivo gerado por `av config export` (`-` lê da entrada padrão). Presets, bots e agendamentos com o mesmo nome são atualizados.

```sh
av config import <FILE>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<FILE>` | sim | Arquivo JSON, ou `-` para a entrada padrão. |

### `av favorites`

Lista os prompts favoritos; `add` acrescenta e `rm <número>` tira.

```sh
av favorites [subcomando]
```

Subcomandos: `av favorites add`, `av favorites rm`.

### `av favorites add`

Acrescenta um prompt aos favoritos.

```sh
av favorites add <TEXT>...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<TEXT>...` | sim | Texto do prompt. |

### `av favorites rm`

Tira o favorito pelo número da listagem (`av favorites`).

```sh
av favorites rm <NUMBER>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<NUMBER>` | sim | Número na listagem, a partir de 1. |

### `av preferences`

Lista as suas preferências, que vão em toda tarefa nova de qualquer agent; `add` acrescenta e `rm <número>` apaga.

```sh
av preferences [subcomando]
```

Subcomandos: `av preferences add`, `av preferences rm`.

### `av preferences add`

Acrescenta uma preferência, em até 300 caracteres.

```sh
av preferences add <TEXT>...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<TEXT>...` | sim | O texto, como `PR sempre com imagens`. |

### `av preferences rm`

Apaga a preferência pelo número da listagem (`av preferences`).

```sh
av preferences rm <NUMBER>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<NUMBER>` | sim | Número na listagem, a partir de 1. |

### `av token`

Token mestre da API do daemon (arquivo `token` ao lado do banco, modo 0600) e tokens com escopo, para sistemas externos.

```sh
av token <subcomando>
```

Subcomandos: `av token show`, `av token rotate`, `av token create`, `av token list`, `av token revoke`.

### `av token show`

Imprime o token (cria o arquivo se ainda não existe), para scripts que chamam a API.

```sh
av token show
```

### `av token rotate`

Troca o token por um novo. O daemon só lê o arquivo ao subir: pare o daemon (e o app) antes; com o daemon no ar, o comando recusa.

```sh
av token rotate
```

### `av token create`

Cria um token com escopo para um sistema externo. O valor aparece uma única vez: o daemon guarda só o hash. Escopos: tasks:read, tasks:write, tasks:delete, worktrees:write, projects:read, projects:write, projects:clone, files:read, files:write, files:search, files:replace, presets:read, presets:write, events:read, work_items:read, work_items:write, workflows:read, workflows:run, changes:read, pulls:read, services:read, services:control, stats:read.

```sh
av token create [opções] <NAME>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<NAME>` | sim | Nome do token (de 1 a 64 caracteres), para reconhecer quem usa. |

| Opção | Padrão | Descrição |
|---|---|---|
| `--scope <ESCOPO>` | - | Escopo do token; repita para dar mais de um (`--scope tasks:read --scope events:read`). |

### `av token list`

Lista os tokens com escopo (sem o valor): id, nome, escopos, criação e último uso.

```sh
av token list
```

### `av token revoke`

Revoga um token com escopo pelo id (ou o começo dele); ele para de valer na hora.

```sh
av token revoke <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id do token, ou um prefixo único. |

### `av mcp`

Servidor MCP das sessões do terminal: o Claude Code, o Codex, o Oh My Pi e o Antigravity abrem `av mcp` e recebem as conexões e skills marcadas para o terminal e as do projeto da pasta. `install` liga as CLIs.

```sh
av mcp [subcomando]
```

Subcomandos: `av mcp status`, `av mcp install`, `av mcp uninstall`, `av mcp task`, `av mcp clis`, `av mcp skill`.

### `av mcp status`

Mostra o que uma sessão do terminal recebe nesta pasta (ou em `--cwd`), e o que ficou de fora.

```sh
av mcp status [opções]
```

| Opção | Padrão | Descrição |
|---|---|---|
| `--cwd <CWD>` | - | Pasta da sessão; padrão: a atual. |

### `av mcp install`

Liga as CLIs ao agent-vision: registra `av mcp` como o servidor `agent-vision` (Claude Code, Codex e Antigravity pelo `mcp add` delas; Oh My Pi no `mcp.json`, com backup) e instala a skill. Numa já ligada, só instala ou atualiza a skill. Sem agent: todas as que existirem.

```sh
av mcp install [AGENTS]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `[AGENTS]...` | não | claude_code, codex, omp ou agy. |

### `av mcp uninstall`

Tira o servidor `agent-vision` das CLIs. Sem agent: de todas.

```sh
av mcp uninstall [AGENTS]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `[AGENTS]...` | não | claude_code, codex, omp ou agy. |

### `av mcp task`

Ponte stdio para o MCP de uma tarefa: o Antigravity, que não aceita servidor MCP no argv, a abre pelo `mcp_config.json` que o daemon grava. Repassa cada mensagem a `AV_MCP_URL` (só endereço local) com o token de `AV_MCP_TOKEN`, os dois herdados do ambiente da tarefa.

```sh
av mcp task
```

### `av mcp clis`

Mostra se cada CLI está ligada ao agent-vision e se a skill dele está instalada.

```sh
av mcp clis
```

### `av mcp skill`

Imprime uma skill do agent-vision, para instalar em outra CLI (`av mcp skill > .../agent-vision/SKILL.md`).

```sh
av mcp skill [NAME]
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `[NAME]` | não | `agent-vision` (usar o MCP e a `av`) ou `agent-vision-plugin` (escrever um plugin). |

### `av connections`

Lista as conexões (servidores MCP que o daemon entrega às tarefas e ao terminal); `import` traz as configuradas no Claude Code, no Codex e no Oh My Pi.

```sh
av connections [subcomando]
```

Subcomandos: `av connections import`, `av connections test`.

### `av connections import`

Lista os servidores MCP configurados nas CLIs que podem virar conexões; com nomes (ou `--all`), importa. Segredo escrito na configuração não é copiado: a conexão vem sem credencial, com aviso.

```sh
av connections import [opções] [NAMES]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `[NAMES]...` | não | Nomes (como na CLI de origem) a importar. |

| Opção | Padrão | Descrição |
|---|---|---|
| `--all` | - | Importa todos os que ainda não existem. |

### `av connections test`

Fala com uma conexão salva e lista as ferramentas dela.

```sh
av connections test <NAME>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<NAME>` | sim | - |

### `av skills`

Lista as skills da biblioteca do daemon; `import` copia as das pastas de skills das CLIs.

```sh
av skills [subcomando]
```

Subcomandos: `av skills import`.

### `av skills import`

Lista as skills das pastas das CLIs; com nomes (ou `--all`), copia para a biblioteca.

```sh
av skills import [opções] [NAMES]...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `[NAMES]...` | não | - |

| Opção | Padrão | Descrição |
|---|---|---|
| `--all` | - | Importa todas as que ainda não existem e atualiza as que mudaram na CLI (sem edição na biblioteca). |

### `av plugin`

Plugins do daemon (listar, ligar com aprovação, desligar, logs e configuração) e, para quem escreve um plugin, conferir uma pasta.

```sh
av plugin <subcomando>
```

Subcomandos: `av plugin catalog`, `av plugin install-official`, `av plugin extensions`, `av plugin ls`, `av plugin enable`, `av plugin restart`, `av plugin disable`, `av plugin logs`, `av plugin config`, `av plugin validate`, `av plugin check`, `av plugin new`, `av plugin install`, `av plugin rm`, `av plugin dev`.

### `av plugin catalog`

Lista os plugins que a loja oferece, com a versão instalada aqui.

```sh
av plugin catalog
```

### `av plugin install-official`

Instala um plugin da loja, sem ligar. Se ele já está instalado, passa para a versão da loja, com os dados e a configuração.

```sh
av plugin install-official <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id do plugin ou do pacote dele (veja `av plugin catalog`). |

### `av plugin extensions`

Mostra a política JSON de um plugin ligado ou substitui as concessões após confirmação.

```sh
av plugin extensions [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | - |

| Opção | Padrão | Descrição |
|---|---|---|
| `--apply <APPLY>` | - | Arquivo JSON com a política completa. Use só referências a segredos. |
| `--revoke` | - | Remove todas as concessões adicionais. |
| `-y, --yes` | - | Confirma a alteração sem perguntar. |

### `av plugin ls`

Lista os plugins da pasta do daemon: estado, estado de execução, versão e o motivo quando estão inválidos, bloqueados ou caídos.

```sh
av plugin ls
```

### `av plugin enable`

Liga um plugin: mostra o que ele pede (rede, cada escopo, a autonomia máxima, o comando e o que oferece) e pede confirmação. Liga com exatamente as permissões mostradas; se o manifesto mudar no meio, o daemon recusa.

```sh
av plugin enable [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id do plugin (o nome da pasta; veja `av plugin ls`). |

| Opção | Padrão | Descrição |
|---|---|---|
| `-y, --yes` | - | Não pergunta (as permissões continuam sendo mostradas antes). |
| `--no-actions` | - | Liga sem liberar as ações de interface do manifesto (onde o plugin aparece no app); dá para liberar depois com `av plugin extensions`. |
| `--trust-windows` | - | No Windows, aceita executar esta versão sem sandbox, com acesso aos arquivos e à rede do usuário. |

### `av plugin restart`

Reinicia o processo de um plugin ligado (também tira do estado "caiu"). O que só sobe sob demanda volta na próxima chamada.

```sh
av plugin restart <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id do plugin (o nome da pasta; veja `av plugin ls`). |

### `av plugin disable`

Desliga um plugin e encerra o processo dele (a configuração e a pasta `data` ficam).

```sh
av plugin disable <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id do plugin (o nome da pasta; veja `av plugin ls`). |

### `av plugin logs`

Mostra o log do plugin (as últimas 500 linhas desde que o daemon subiu).

```sh
av plugin logs [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id do plugin (o nome da pasta; veja `av plugin ls`). |

| Opção | Padrão | Descrição |
|---|---|---|
| `-f, --follow` | - | Continua mostrando as linhas novas até Ctrl+C. |

### `av plugin config`

Lê ou muda a configuração de um plugin (o formulário gerado do esquema dele, no app).

```sh
av plugin config <subcomando>
```

Subcomandos: `av plugin config get`, `av plugin config set`.

### `av plugin config get`

Mostra os valores (com os padrões do esquema) e os campos que o plugin aceita.

```sh
av plugin config get <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id do plugin (o nome da pasta; veja `av plugin ls`). |

### `av plugin config set`

Muda valores: `chave=valor`, conferidos contra o esquema (número, `true`/`false`, uma das opções). `chave=` volta ao padrão.

```sh
av plugin config set <ID> <CHAVE=VALOR>...
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id do plugin (o nome da pasta; veja `av plugin ls`). |
| `<CHAVE=VALOR>...` | sim | `chave=valor`; repita para mudar mais de um. |

### `av plugin validate`

Confere uma pasta de plugin sem daemon e sem executar nada: o `plugin.toml`, o esquema das configurações e se o sandbox aceita o interpretador (com a saída, quando não aceita). Sai com código 1 se algo impede o plugin de rodar.

```sh
av plugin validate <DIR>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<DIR>` | sim | Pasta do plugin (a de origem pode ter outro nome que não o id). |

### `av plugin check`

Confere a pasta como o `validate` e, com `--run`, abre o plugin no sandbox de verdade (numa cópia temporária, sem daemon) e faz `initialize`, `tools/list` (se ele oferece ferramentas) e `shutdown`, relatando o que falhou. Sem sandbox disponível, diz isso e sai com erro.

```sh
av plugin check [opções] <DIR>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<DIR>` | sim | Pasta do plugin. |

| Opção | Padrão | Descrição |
|---|---|---|
| `--run` | - | Abre o plugin no sandbox (sem isto, só confere). |

### `av plugin new`

Gera a pasta de um plugin novo a partir de um modelo embutido: `plugin.toml`, o esquema das configurações, o código (sobre o SDK) e um README. O resultado passa no `av plugin validate`.

```sh
av plugin new [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id do plugin (`^[a-z][a-z0-9-]{1,31}$`), que também é o nome da pasta criada. |

| Opção | Padrão | Descrição |
|---|---|---|
| `--lang <LANG>` | `rust` | Linguagem do código gerado. Valores: `rust`, `ts`, `python`. |
| `--contributes <CONTRIBUTES>` | `tools` | O que o plugin oferece, separado por vírgula (events, tools, work-items, screen). Valores: `events`, `tools`, `work-items`, `screen`. |
| `--dir <DIR>` | - | Pasta onde criar `<id>/` (padrão: a atual). |

### `av plugin install`

Instala um plugin de uma pasta ou de um `.tar.gz`: copia sem seguir links (um arquivo com link, caminho absoluto ou `..` é recusado), valida e mostra o que ele pede. Nunca liga. Sobre um id já instalado, mostra o que mudou no manifesto, pergunta e preserva a `data` e a configuração.

```sh
av plugin install [opções] <PATH>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<PATH>` | sim | Pasta do plugin ou arquivo `.tar.gz`/`.tgz`. |

| Opção | Padrão | Descrição |
|---|---|---|
| `-y, --yes` | - | Não pergunta antes de substituir o instalado. |

### `av plugin rm`

Remove um plugin: desliga e apaga a pasta dele inteira, com a `data` (não dá para desfazer). A configuração guardada no banco fica e volta se o plugin voltar.

```sh
av plugin rm [opções] <ID>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<ID>` | sim | Id do plugin (o nome da pasta; veja `av plugin ls`). |

| Opção | Padrão | Descrição |
|---|---|---|
| `-y, --yes` | - | Não pergunta. |

### `av plugin dev`

Ciclo de desenvolvimento: valida a pasta, copia para a pasta dos plugins do daemon (sem seguir links; a `data` instalada fica), reinicia o plugin e segue o log; a cada mudança nos arquivos da pasta, repete. Não liga o plugin: desligado, avisa para ligar com `av plugin enable`. Ctrl+C para.

```sh
av plugin dev <DIR>
```

| Argumento | Obrigatório | Descrição |
|---|---|---|
| `<DIR>` | sim | Pasta de origem do plugin. |

