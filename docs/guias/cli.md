---
id: guia-cli
title: Usar a CLI
title_en: Using the CLI
category: advanced
order: 60
icon: SquareTerminal
keywords: [terminal, av]
---

# CLI `av`

A CLI `av` fala com o daemon pela API e cobre o ciclo inteiro de uma tarefa: enviar, acompanhar,
revisar, continuar e limpar. Esta página organiza os comandos por fluxo de uso; a lista completa de
comandos e flags está na [referência da CLI](../referencia/cli.md).

Instalação em [Instalação](../comecar/instalacao.md#cli-av). `av --help` e `av <comando> --help`
mostram a ajuda de cada comando.

## Convenções

- **IDs aceitam prefixo.** `av logs 1f81` procura por esse começo de ID em todas as tarefas da lista
  padrão. Se houver mais de uma correspondência, use um prefixo mais longo. Chats do painel podem ser
  acessados pelo UUID completo.
- **Tempo** em `--timeout` e `--since`: `90s`, `30m`, `2h`, `1h30m`, ou só o número (minutos). Entre 1 segundo e
  24 horas; `--since` também aceita dias (`7d`, `1d12h`), até 365.
- **Endereço do daemon:** `--addr` ou `AV_ADDR`, padrão `127.0.0.1:7317`. Um daemon desta máquina é chamado
  direto, sem o proxy de `http_proxy`.
- **Daemon:** `av daemon` sobe o daemon em primeiro plano; `av daemon stop`, `status` e `restart` cuidam
  do que já roda, e `av daemon autostart enable` o deixa subindo com o computador. `av run` sobe o daemon sozinho se ele não responder; os outros
  comandos pedem para rodar `av daemon`. Detalhes em
  [Daemon e app](../comecar/daemon-e-app.md).
- **Cores** só quando a saída vai para um terminal: `av diff > x.patch` sai em texto puro. `NO_COLOR` com
  qualquer valor as desliga também no terminal.

## Saída em JSON

`--json` é global e vale em qualquer posição (`av --json ps` ou `av ps --json`). Ele muda a saída de:

`run`, `ps`, `show`, `wait`, `tree`, `diff`, `logs`, `kill`, `start`, `rm`, `send`, `answer`, `retry`, `merge`,
`discard`, `watch`, `usage`, `agents`, `doctor`, `presets`, `models`,
`projects`, `pause`, `resume`, `prune`, `search`, `pin`, `unpin`, `note`,
`label`, `comment`, `config import`, `favorites`, `workflow` e `plugin`.

- `av logs`, `av run`, `av send` e `av retry` com `-f --json` saem em JSONL: um evento
  por linha até a tarefa terminar.
- `av send` e `av retry` sem `-f` imprimem a tarefa.
- `av kill`, `av start` e `av rm` confirmam com o ID completo: `{"id", "cancel_requested": true}`,
  `{"id", "start_requested": true}` e `{"id", "deleted": true}`. O cancelamento é um pedido: para saber
  quando a tarefa parou, use `av wait`.
- `av watch --json` imprime uma tarefa em JSON por linha a cada atualização.
- `av ps` e `av usage` não combinam `--json` com `--csv`.

```sh
av ps -a --json
av logs 1f81 -f --json | jq .type
```

## Ver o que está disponível

```sh
av agents                # CLIs suportadas e se estão instaladas
av doctor                # o que não está bem (CLIs, logins, plugins, tarefas que falharam) e o que resolve
av models claude         # modelos aceitos em --model e níveis de --effort
av models codex -r       # consulta a CLI de novo em vez de usar o catálogo guardado pelo daemon
av presets               # presets de agent que dá para usar em `av run`
av projects              # projetos cadastrados: começo do id, nome, pasta e estado de pausa
```

`av doctor` confere tudo na hora e sai com 1 se há algum erro; só avisos, 0.

Em `av models`, o nível de esforço padrão do modelo aparece com `*`. Presets são criados no app: veja
[Presets](presets-e-modelos.md). Projetos também são cadastrados pelo
app; a CLI não adiciona projeto.

## Enviar uma tarefa

```sh
av run claude -C ~/projeto -r revisor "revise o último commit" -f
av run codex -a read-only -r analista "explique a arquitetura deste repo"
av run claude -m opus -e high "planeje a migração"   # modelo e esforço de raciocínio
av run omp -C ~/projeto -a read-only "explique a arquitetura deste repo" -f
av run claude "..." --timeout 30m                    # encerra a CLI se o turno passar de 30 min
```

| Opção | O que faz |
| ----- | --------- |
| `<agent>` | `claude`, `codex`, `omp` ou o nome de um preset |
| `-C`, `--cwd` | pasta de trabalho (padrão: a atual) |
| `-r`, `--role` | função atribuída ao agent (ex.: revisor, implementador) |
| `-m`, `--model` | modelo (veja `av models`); padrão: o do preset, ou o seu modelo padrão para a CLI |
| `--account` | conta do Claude Code (ex.: `claude-work`); padrão: a do projeto da pasta, ou a sua ([regra](app/contas.md#com-que-conta-uma-tarefa-roda)) |
| `-e`, `--effort` | esforço de raciocínio (`low`, `medium`, `high`...; veja `av models`) |
| `-a`, `--autonomy` | `read-only` ou `full`; padrão: a do preset, ou `full` ([Autonomia](../referencia/autonomia.md)) |
| `-w`, `--worktree` | roda numa worktree e branch próprias (`av/<id>`) |
| `--mode` | `direct`, `review` ou `coordinated` ([modos](#modos)) |
| `-f`, `--follow` | acompanha a saída até a tarefa terminar |
| `--timeout` | tempo máximo de cada turno; passado, a CLI do agent é encerrada |

O prompt pode vir em várias palavras sem aspas; elas são juntadas com espaço.

Com `-f`, o `av` sai com 0 se a tarefa foi concluída e com 1 se falhou ou foi cancelada. Sem `-f`, ele
imprime a tarefa criada e volta; com `--after` ou `--at`, diz quando ela vai começar.

Se a tarefa pode escrever direto na pasta e outra tarefa ativa já escreve nela sem worktree, o `av run`
avisa no stderr e envia do mesmo jeito.

### Modos

```sh
av run claude --mode direct "corrija o typo no README"
av run claude --mode review "valide o e-mail no cadastro"
av run claude --mode coordinated "divida o módulo de relatórios"
```

| Modo | O que faz | Não combina com |
| ---- | --------- | --------------- |
| `direct` | um agent, direto na pasta, sem revisão | `--worktree`, `--also` |
| `review` | um agent numa worktree; ao concluir, o preset padrão Revisor confere o diff | |
| `coordinated` | o preset padrão Tech lead divide o trabalho e delega; `--worktree` isola o próprio Tech lead | `--role`, `--also` |

- Em `direct` e `review`, o primeiro argumento é a CLI; um preset ali é erro.
- Em `coordinated`, é a CLI em que o Tech lead roda, ou o nome dele, que usa a CLI configurada no preset.
  Numa CLI diferente da do preset, o modelo e o esforço dele não vão junto.
- Os presets são achados pela marca de padrão, mesmo renomeados; se foi apagado, o comando falha.
- O modo não muda a autonomia: vale a de `--autonomy`, a do preset ou `full`.
- Sem `--mode`, nada muda.

### Usar um preset

```sh
av run revisor -C ~/projeto "revise o último commit" -f
```

Quando o primeiro argumento não é `claude`, `codex` nem `omp`, o `av` procura um preset com esse nome
(sem diferenciar maiúsculas). O preset define agent, modelo, esforço, autonomia e worktree; as opções
da linha de comando ganham do preset.

### Agendar e encadear

```sh
av run claude "rode os testes" --after 1f81            # começa quando 1f81 terminar bem
av run claude "revise o dia" --at 22:00 --daily       # agenda e repete todo dia
```

- `--after <id>`: a tarefa só começa quando a outra terminar com sucesso.
- `--at`: horário local. Aceita `22:00` ou `22:00:00` (hoje, ou amanhã se já passou),
  `2026-11-25 22:00`, `2026-11-25T22:00`, `25/11/2026 22:00` (com segundos opcionais) e RFC 3339. Com `+`, conta
  a partir de agora: `+30m`, `+1h30m`, `+2d`. Um horário com data que já passou é erro. A hora que o
  horário de verão pulou vale como a primeira depois dela.
- `--daily`: repete todo dia no mesmo horário; exige `--at`.

As regras da fila e da agenda estão em [Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md).

### O mesmo pedido em várias CLIs

```sh
av run claude "corrija o login" --also codex,omp
```

Manda o mesmo pedido também para as CLIs listadas, cada uma numa worktree (todas em worktree, inclusive
a principal), e imprime o link `#/compare?ids=...` para comparar no app (até quatro tarefas). Modelo e
esforço valem só para a CLI principal. Repetições e a própria CLI principal são ignoradas. `--also` não
combina com `-f`. Se uma das cópias falhar no envio, as outras seguem e o `av` sai com 1.

## Acompanhar

```sh
av ps                               # tarefas ativas (as que não terminaram)
av ps -a                            # todas, inclusive as encerradas
av ps -a -n 100                     # até 100 (padrão: 30)
av ps --project . --status failed   # as que falharam no projeto da pasta atual
av show 1f81                        # detalhes de uma tarefa
av logs 1f81                        # eventos da tarefa
av logs 1f81 -n 20                  # só os 20 últimos eventos
av logs 1f81 -f                     # segue ao vivo até a tarefa terminar
av watch                            # tabela ao vivo das tarefas ativas (Ctrl+C sai)
av tree 1f81                        # árvore de delegação com status, custo e custo total
```

`av logs -f` mostra o histórico e segue os eventos ao vivo; sai com 0 se a tarefa foi concluída e 1 se
não.

Quando a lista de `av ps` enche o limite, um aviso no stderr lembra do `-n`. O daemon devolve até 1000 tarefas.

### Filtrar as tarefas de `av ps`

Os filtros se somam: a tarefa precisa passar em todos.

- `-p`, `--project`: nome, pasta, prefixo do ID ou `.` (o projeto da pasta atual). As tarefas de um projeto
  cadastrado dentro dele ficam de fora.
- `--agent`: `claude`, `codex`, `omp` ou `agy`.
- `-s`, `--status`: `queued`, `running`, `waiting`, `blocked`, `review`, `completed`, `failed` ou `cancelled`.
  Mostra também as encerradas, sem precisar de `-a`.
- `-l`, `--label`: uma etiqueta.

### Filtrar os eventos de `av logs`

```sh
av logs 1f81 --since 10m --only tool,error   # só ferramentas e erros dos últimos 10 min
```

- `--since <tempo>`: só os eventos desse intervalo para cá.
- `--only <tipos>`: só estes tipos, separados por vírgula:

| Tipo | Eventos |
| ---- | ------- |
| `user` | mensagens do usuário |
| `message` | mensagens do agent |
| `thinking` | raciocínio |
| `tool` | chamadas de ferramenta e resultados |
| `error` | erros e stderr da CLI |
| `result` | resultado do turno |

- `-n <N>`, `--tail <N>`: só os últimos N eventos, de 1 a 1000.

| Combinação | Resultado |
| ---------- | --------- |
| `-n` com `--since`, `--only` ou os dois | os últimos N dos eventos que passam nos filtros |
| `-n` com `-f` | os últimos N e depois os novos |
| `--since` ou `--only` com `-f` | recusada, com ou sem `-n` |

### `av watch`

```sh
av watch                 # tabela ao vivo: status, tempo, custo, ferramenta atual
av watch -a -n 10        # inclui as encerradas (as 10 mais recentes; padrão: 20)
av watch >> tarefas.log  # sem terminal: uma linha por mudança de status
av watch --json          # JSONL: a tarefa a cada atualização
```

Num terminal, redesenha uma tabela em tela cheia. Com a saída redirecionada, imprime uma linha por
mudança de status. Sai com `Ctrl+C`.

Se o daemon cair ou reiniciar, o `av watch` tenta de novo até ele voltar, com uma espera que cresce até 10
segundos, e recarrega as tarefas. Enquanto isso, a tabela dá lugar a um aviso. Com a saída redirecionada ou com
`--json`, o aviso vai para o stderr e, na volta, saem só as tarefas que mudaram. Se o daemon já estiver parado
quando você abre o `av watch`, ele termina com erro.

### Esperar terminar

```sh
av wait 1f81 9c2e --timeout 30m
```

Espera as tarefas terminarem e imprime o status de cada uma. Código de saída:

| Código | Quando |
| ------ | ------ |
| 0 | todas terminaram bem (`review` ou `completed`) |
| 1 | alguma falhou ou foi cancelada, ou o comando deu erro (a conexão com o daemon caiu, por exemplo) |
| 2 | o tempo acabou com alguma sem terminar (na fila, rodando, aguardando subtarefas ou com entrega retida) |

Serve para scripts: `av wait 1f81 && av merge 1f81`.

## Workflows

```sh
av workflow ls                               # a biblioteca, com as entradas de cada um (* nas obrigatórias)
av workflow run revisar alvo=main -C loja -w # roda no projeto e acompanha até o fim
av workflow runs --open                      # as execuções que ainda não acabaram
av workflow show 3c9e                        # os passos, em que máquina, o que falhou e o que cada um espera
av workflow resume 3c9e                      # tenta de novo, reaproveitando os passos prontos
```

Sem `-C`, vale o projeto da pasta atual. Criar e editar um workflow é no app, e é lá que você responde a uma confirmação
([Workflows](app/workflows.md)).

## Mexer numa tarefa

```sh
av kill 1f81                             # cancela uma tarefa em execução
av start 1f81                            # tarefa na fila começa já
av send 1f81 "agora rode os testes" -f   # continua a conversa (retoma a sessão)
av answer 1f81                           # mostra as perguntas que o agent deixou
av answer 1f81 b                         # responde com a opção B (ou escreva a resposta)
av retry 1f81 -f                         # reenvia como tarefa nova, com a mesma especificação
av rm 1f81                               # apaga uma tarefa parada e o histórico dela
```

`av start` pula tudo o que segura a tarefa na fila: horário, tarefa anterior, pausa do projeto e vaga.

## Worktree: revisar, mesclar ou descartar

```sh
av run claude -C ~/projeto -w "refatore o módulo X"   # isolada numa worktree (branch av/<id>)
av diff 1f81                             # diff colorido contra o commit de partida
av diff 1f81 --stat                      # só o resumo por arquivo
av diff 1f81 --patch > x.patch           # diff inteiro para git apply
av merge 1f81                            # mescla na branch de partida (ou na atual do projeto) e remove a worktree
av discard 1f81                          # joga fora a worktree e a branch av/<id>
```

- A pasta precisa ser um repositório git.
- `--patch` é o mesmo arquivo do botão **Baixar .patch** na revisão do app; não combina com `--stat`.

Como as worktrees funcionam: [Worktrees](../conceitos/worktrees.md).

## Pausar e retomar projetos

```sh
av projects              # projetos, com estado de pausa
av pause .               # pausa o projeto da pasta atual
av resume meu-app        # retoma
```

Com o projeto pausado, tarefas novas esperam na fila até retomar. O projeto é achado por `.` (o
projeto cadastrado mais específico que contém a pasta atual), pela pasta (também relativa), pelo nome (sem
diferenciar maiúsculas) ou por prefixo do id. Se dois projetos têm o mesmo nome, o comando recusa e pede o id,
que `av projects` mostra, ou a pasta.

## Organizar: fixar, anotar, etiquetar

```sh
av pin 1f81                              # fixa: aparece primeiro na lateral do app
av unpin 1f81                            # desafixa
av note 1f81 "falta revisar a migração"  # troca a anotação
av note 1f81                             # mostra a anotação
av note 1f81 --clear                     # apaga a anotação
av label 1f81 +bug -refactor sprint-12   # adiciona bug e sprint-12, tira refactor
av label 1f81 bug sprint-12              # sem sinal: a lista passa a ser esta
av label 1f81                            # mostra as etiquetas
av label 1f81 --clear                    # tira todas
av ps -a --label bug                     # só as tarefas com a etiqueta
```

- Em `av label`, se algum argumento tem `+` ou `-`, os sem sinal também são adicionados. Os nomes são
  normalizados como no daemon, então `-Bug` remove `bug`.
- Na coluna do prompt, `av ps` mostra 📌 nas fixadas, `↳` nas subtarefas e as `#etiquetas` no fim.

## Comentar na origem

```sh
av comment 1f81                          # resultado, branch e custo da tarefa
av comment 1f81 "corrigido no PR #42"    # texto próprio
```

Comenta na issue do GitHub ou no work item do Azure DevOps de onde a tarefa saiu. Sem texto, manda o
mesmo resumo que o app sugere. Tarefa sem origem dá erro. Veja [GitHub](integracoes/github.md) e
[Azure DevOps](integracoes/azure-devops.md).

## Buscar e exportar

```sh
av search login quebrado                 # busca em prompts, resultados e conversas (-n: até 20)
av export 1f81 -o conversa.md            # conversa em Markdown
av export 1f81 --no-tools                # sem as chamadas de ferramenta e as saídas
av export 1f81 --thinking                # inclui o raciocínio que a CLI expõe
av ps -a --csv --sep ';' > tarefas.csv   # lista de tarefas em CSV para planilha
```

Sem `-o`, `av export` imprime na saída padrão. Em `--csv`, `--sep` aceita `,` (padrão) ou `;` (com
vírgula decimal, para o Excel em português).

## Custo e uso

```sh
av usage                                 # custo, tarefas, falhas e tempo dos últimos 30 dias, por projeto
av usage -d 7 --by model                 # agrupa por agent ou modelo
av usage --json                          # para scripts
av usage --csv --sep ';' > uso.csv       # linhas detalhadas em CSV
```

- `-d`/`--days`: de 1 a 366, contando hoje.
- `--by`: `project` (padrão), `agent` ou `model`. Projetos diferentes de mesmo nome saem em linhas separadas, com
  a pasta.
- `--csv`: linhas detalhadas (dia, agent, modelo, projeto, pasta), no fuso local. `--sep ';'` usa vírgula
  decimal. Não combina com `--by` nem com `--json`.

Como o custo é calculado: [Custos e limites](../conceitos/custos-e-limites.md).

## Limpar

```sh
av prune -d 30 -n                        # conta as tarefas encerradas há mais de 30 dias
av prune -d 30                           # apaga
av prune --include-review                # inclui as que aguardam revisão (descarta a worktree)
```

`av prune` apaga as tarefas encerradas há mais de N dias (padrão: 30, contados do fim da tarefa), com
subtarefas, eventos e worktrees. `-n`/`--dry-run` só conta. A que não dá para apagar agora (um revisor rodando, uma
worktree com arquivo de outro usuário) é pulada, e o comando diz quantas foram.

## Levar a configuração para outra máquina

```sh
av config export > av-config.json        # presets, projetos, bots e outras configurações em JSON
av config export -o av-config.json       # o mesmo, gravando no arquivo
av config import av-config.json          # importa e mostra o relatório e os avisos
av config import - < av-config.json      # lê da entrada padrão
```

Na importação, presets, bots e agendamentos com o mesmo nome são atualizados. Um arquivo que não veio de
`av config export` dá erro antes de chegar ao daemon. O que o arquivo leva está em
[Presets](presets-e-modelos.md#exportar-e-importar).

## Atualizar o av

`av update` troca o `av` pela versão mais recente, depois de conferir a assinatura; `--check` só diz se há uma, e `--restart`
reinicia o daemon no fim. O passo a passo, com o app, está em [Atualizar](app/atualizar.md#pela-cli).

## Conexões, skills e o terminal

```sh
av connections                           # conexões cadastradas, onde valem e a credencial
av connections import                    # servidores MCP das CLIs que podem virar conexões
av connections import jira sentry        # importa esses (ou --all)
av connections test jira                 # fala com a conexão e lista as ferramentas
av skills                                # a biblioteca de skills
av skills import --all                   # copia as skills das pastas das CLIs
av mcp install                           # liga o Claude Code, o Codex e o Oh My Pi ao agent-vision
av mcp status                            # o que uma sessão nesta pasta recebe
```

Depois do `av mcp install`, as sessões que você abre no terminal recebem as conexões e skills marcadas
para o terminal e as do projeto da pasta. Ver [Conexões e skills](conexoes.md).

## Plugins

```sh
av plugin ls                             # plugins da pasta do daemon, estado e estado de execução
av plugin enable fluxo                   # mostra o que ele pede e pergunta antes de ligar
av plugin disable fluxo                  # desliga e encerra o processo
av plugin restart fluxo                  # reinicia o processo (também tira do "caiu")
av plugin logs fluxo -f                  # segue o log
av plugin config get fluxo               # valores e o que cada campo aceita
av plugin config set fluxo limit=5       # muda (conferido contra o esquema)
av plugin validate ./meu-plugin          # confere uma pasta, sem daemon e sem executar nada
av plugin check --run ./meu-plugin       # abre no sandbox: initialize, tools/list e shutdown
av plugin dev ./meu-plugin               # copia, reinicia e segue o log a cada mudança
av plugin new meu-plugin --contributes events,tools   # gera a pasta de um plugin novo
av plugin install meu-plugin.tar.gz      # instala (de uma pasta ou .tar.gz), sem ligar
av plugin rm meu-plugin                  # desliga e apaga a pasta (pergunta antes)
```

O `enable` sempre mostra as permissões antes; `--yes` pula só a pergunta. Ver [Plugins](plugins.md#pela-cli) e
[Escrever um plugin](escrever-um-plugin.md).

## Prompts favoritos

```sh
av favorites                             # prompts favoritos numerados
av favorites add "rode os testes"        # acrescenta um favorito
av favorites rm 2                        # tira o favorito número 2 da listagem
```

São os mesmos favoritos do app.

## Preferências para os agents

```sh
av preferences                           # o que vai em toda tarefa nova, numerado
av preferences add "PR com imagens"      # acrescenta uma preferência
av preferences rm 2                      # apaga a número 2 da listagem
```

Valem para qualquer agent e projeto (ver [Delegar](app/delegar.md#preferências-para-os-agents)).
