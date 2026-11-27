# agent-vision

Orquestrador de agents de IA. Delega tarefas para CLIs de agents que você já usa
(**Claude Code**, **Codex** e **Oh My Pi**) e acompanha tudo ao vivo pela CLI `av`, pela API ou pelo app desktop.

```
            ┌──────────── av (CLI) ────────────┐
            │                                   │
 app Tauri ─┼──► daemon (axum: REST + WebSocket) ┼──► claude -p --output-format stream-json
 (React)    │        │                          │──► codex exec --json
            │        │                          │──► omp --print --mode json
            │        └─ SQLite (tarefas + eventos)
```

- **`crates/core`** (`av-core`): modelo de domínio, adapters de cada CLI (montam a invocação e
  normalizam o JSONL em eventos), persistência SQLite e o `Manager`, dono do ciclo de vida.
- **`crates/daemon`** (`av-daemon`): expõe o `Manager` por HTTP/WebSocket. **É o dono dos
  processos**: fechar a UI ou a CLI não interrompe os agents.
- **`crates/cli`** (`av`): CLI; `av daemon` sobe o daemon.
- **`app/`**: frontend React + Vite e o shell Tauri (`app/src-tauri`).
  - **UI:** [ui-sdk](https://ui-sdk.dev) (componentes sem estilo + `web.css`) com Tailwind v4
    para layout. Antes de mexer, leia o `AGENTS.md` e a skill `.claude/skills/ui-sdk`.
  - **Dados:** TanStack Query. O WebSocket do daemon só atualiza o cache.
  - **Rotas:** TanStack Router com hash history (`#/` visão geral, `#/board` quadro,
    `#/tasks/<id>`, filtro em `?filter=`).
  - **Conversa:** TanStack AI (`useChat`). Cada tarefa é um chat: o transcript é derivado
    dos eventos e entregue como `MESSAGES_SNAPSHOT`, e enviar uma mensagem continua a sessão
    do agent (`POST /tasks/{id}/messages`).
  - **Markdown:** Streamdown, com destaque de código pelo Shiki.

## Requisitos

- Rust (stable) e Node + pnpm
- `claude`, `codex` e/ou `omp` no PATH (ou `AV_CLAUDE_BIN`, `AV_CODEX_BIN`, `AV_OMP_BIN`)
- Para o app desktop no Linux: `webkit2gtk-4.1` (Arch/Manjaro: `sudo pacman -S webkit2gtk-4.1`)
- Opcional, para as integrações: `gh` logado (GitHub) e `az` com a extensão `azure-devops` logado
  (Azure DevOps)

## Uso

### CLI

```sh
cargo install --path crates/cli     # instala o binário `av`

av daemon                           # sobe o daemon (o `av run` também sobe sozinho se precisar)
av agents                           # CLIs detectadas
av models claude                    # modelos aceitos em --model e níveis de --effort (-r consulta a CLI de novo)
av run claude -C ~/projeto -r revisor "revise o último commit" -f
av run codex -a read-only -r analista "explique a arquitetura deste repo"
av run claude -m opus -e high "planeje a migração"   # modelo e esforço de raciocínio
av run omp -C ~/projeto -a read-only "explique a arquitetura deste repo" -f
av ps                               # tarefas ativas (-a para todas)
av logs 1f81 -f                     # IDs aceitam prefixo
av logs 1f81 --since 10m --only tool,error   # só ferramentas e erros dos últimos 10 min
av show 1f81
av kill 1f81
av run claude "..." --timeout 30m      # encerra a CLI se o turno passar de 30 min
av wait 1f81 9c2e --timeout 30m      # espera terminar: sai 0 se concluíram, 1 se alguma falhou, 2 no tempo
av projects                              # projetos, com pausa e teto diário
av pause .                               # pausa o projeto da pasta atual (ou nome, pasta, prefixo do id)
av resume meu-app                        # retoma
av start 1f81                         # tarefa na fila começa já (pula horário, anterior, pausa e vaga)
av send 1f81 "agora rode os testes" -f   # continua a conversa (retoma a sessão)
av retry 1f81 -f                         # reenvia como tarefa nova
av rm 1f81                               # apaga uma tarefa parada e o histórico dela
av run claude -C ~/projeto -w "refatore o módulo X"   # isolada numa worktree (branch av/<id>)
av diff 1f81                             # diff colorido da worktree contra o commit de partida
av diff 1f81 --stat                      # só o resumo por arquivo
av diff 1f81 --patch > x.patch          # diff inteiro para git apply (também "Baixar .patch" na revisão)
av merge 1f81                            # mescla na branch atual do projeto e remove a worktree
av discard 1f81                          # joga fora a worktree e a branch av/<id>
av export 1f81 -o conversa.md            # conversa em Markdown (--no-tools, --thinking)
av ps -a --csv --sep ';' > tarefas.csv  # lista de tarefas em CSV para planilha
av prune -d 30 -n                        # conta tarefas encerradas há mais de 30 dias (sem -n, apaga)
av search login quebrado                 # busca em prompts, resultados e conversas
av tree 1f81                             # árvore de delegação com status, custo e custo total
av ps -a --json                          # --json em ps, show, tree, diff, logs, watch, usage e templates (logs -f sai em JSONL)
av logs 1f81 -f --json | jq .kind
av presets                               # presets de agent disponíveis
av run revisor -C ~/projeto "revise o último commit" -f   # usa um preset pelo nome
av watch                                 # tabela ao vivo das tarefas ativas: status, tempo, custo, ferramenta atual (Ctrl+C sai)
av watch -a -n 10                        # inclui as encerradas (as 10 mais recentes)
av watch >> tarefas.log                  # sem terminal: uma linha por mudança de status (--json: JSONL)
av usage                                 # custo, tarefas, falhas e tempo dos últimos 30 dias, por projeto
av usage -d 7 --by model                 # agrupa por agent ou modelo (--json para scripts)
av usage --csv --sep ';' > uso.csv       # linhas detalhadas em CSV (dia, agent, modelo, projeto, pasta); `;` usa vírgula decimal
av templates                             # modelos de tarefa salvos no app
av templates run revisão -C ~/projeto -f # roda um modelo (nome ou prefixo do id); --project <nome> escolhe o projeto
av run claude "rode os testes" --after 1f81            # começa quando 1f81 terminar bem
av run claude "revise o dia" --at 22:00 --daily       # agenda (hora local; "2026-11-25 22:00" também vale) e repete todo dia
av run claude "corrija o login" --also codex,omp      # o mesmo pedido em várias CLIs, cada uma numa worktree; imprime o link #/compare
av pin 1f81                              # fixa (av unpin desfaz)
av note 1f81 "falta revisar a migração"  # anotação da tarefa; sem texto mostra, --clear apaga
av label 1f81 +bug -refactor sprint-12   # +/- adiciona e remove; sem sinal substitui; sem nada mostra
av ps -a --label bug                     # só as tarefas com a etiqueta (o ps mostra 📌 e #etiquetas)
av comment 1f81                          # comenta na issue/work item de origem (sem texto: resultado, branch e custo)
av config export > av-config.json        # presets e modelos de tarefa em JSON
av config import av-config.json          # importa em outra máquina e mostra o relatório e os avisos
av favorites                             # prompts favoritos numerados
av favorites add "rode os testes"        # acrescenta um favorito
av favorites rm 2                        # tira o favorito número 2 da listagem
```

`--json` também vale em `run`, `pin`, `unpin`, `note`, `label`, `comment` e `config import`.

### App desktop

```sh
cd app
pnpm install
pnpm tauri dev
```

O app usa um daemon que já esteja rodando ou sobe um embutido. O daemon embutido termina
quando o app fecha. Para que os agents sobrevivam ao app, rode `av daemon` separadamente.

Em **Configurações → Tarefas → Modelo padrão por agent**, você escolhe o modelo que o Delegar já
deixa preenchido para cada CLI (vazio usa o padrão da própria CLI).

Em **Delegar tarefa**, as sugestões de modelo vêm da CLI selecionada e o campo mostra o nome
amigável do modelo (o ID aparece logo abaixo). No Oh My Pi, elas incluem o provedor
(`provedor/modelo`). Você também pode digitar um ID manualmente ou deixar o campo vazio para
usar o padrão da CLI. O **Esforço** lista os níveis de raciocínio que o modelo aceita, segundo a
própria CLI; ele vai para `--effort` no Claude Code, `-c model_reasoning_effort=…` no Codex e
`--thinking=…` no Oh My Pi. Perto do botão **Delegar**, uma linha mostra quanto tarefas parecidas
costumam custar e levar (mediana e percentil 90, das concluídas ou com falha nos últimos 90 dias, pelo
preset, pelo agent e modelo ou só pelo agent, nessa ordem) e quantas foram concluídas; com menos de
três tarefas parecidas, ela não aparece. Se o prompt repete uma tarefa do mesmo projeto que está na
fila, rodando ou foi concluída nas últimas 24 h, um aviso com link para ela aparece acima do botão, sem
impedir o envio (desligue em Configurações → Tarefas → **Avisar de pedido repetido no Delegar**).

O app abre na **Visão geral** (`Início`): o que está rodando, as falhas que ainda não foram
reenviadas, o que terminou há pouco, o custo do dia, os projetos e quais CLIs estão instaladas.
O bloco **Delegar rápido** envia um pedido direto da visão geral (`Ctrl+Enter`), com o agent e a
autonomia padrão das Configurações, no último projeto usado; **Mais opções** abre o diálogo
completo. **Desempenho dos agents** mostra, nos últimos 30 dias, a taxa de sucesso, o custo médio e
o tempo médio por tarefa de cada agent e dos cinco modelos mais usados. **Limites do plano** mostra
o uso das janelas de 5 horas e semanal dos planos por assinatura e quando cada uma renova
(`GET /api/limits`). O Claude Code informa os limites no próprio stream; do Codex, o daemon lê o
último registro da sessão da tarefa em `~/.codex` (só leitura). Os valores são atualizados quando
uma tarefa desses agents roda e ficam guardados no banco. Com mais de uma conta do Claude Code
(uma pasta de configuração por conta, como `CLAUDE_CONFIG_DIR=~/.claude-work claude`), cada conta
tem o próprio cartão, com o nome da pasta ou o apelido; o daemon lê as sessões de todas. As pastas
ficam em **Configurações → Contas**: por padrão o daemon acha sozinho `~/.claude` e as `~/.claude-*`
que têm conversas; desligando a busca automática, dá para escolher outras pastas, tirar contas e dar
apelidos (`GET`/`PUT /api/accounts/claude`, guardado no banco). Ao tirar uma conta, as conversas e os
limites dela deixam de contar.
Continuar uma sessão (ou abrir no terminal) usa a conta dela, e a API aceita `account` no envio
de uma tarefa do Claude Code; com mais de uma conta, o Delegar mostra o seletor **Conta do Claude Code**
(`GET /api/agents` traz as contas em `accounts`). Fora das tarefas, a sessão só registra o limite quando bloqueia: o Claude Code entrega a
porcentagem do plano só ao statusline. Em **Configurações → Contas**, **Mostrar o uso desta conta**
põe no `settings.json` da conta um script do av (`<AV_LIMITS_DIR>/statusline.sh`) que grava os
limites para o daemon e repassa a entrada ao statusline que já existia, que continua aparecendo;
**Parar de repassar** volta o `statusLine` ao que era (`POST`/`DELETE
/api/accounts/claude/{conta}/statusline`). É a única escrita do app nas pastas do Claude, e só com o
botão. Quem preferir fazer à mão, no próprio script do statusline:

```bash
# no script do statusLine, com a entrada do Claude Code em $input
av_dir="${XDG_DATA_HOME:-$HOME/.local/share}/agent-vision/limits/claude_code"
av_acct=$(basename "${CLAUDE_CONFIG_DIR:-$HOME/.claude}"); av_acct=${av_acct#.}
mkdir -p "$av_dir" && printf '%s' "$input" | jq -c '{rate_limits}' > "$av_dir/.$av_acct.tmp" \
  && mv -f "$av_dir/.$av_acct.tmp" "$av_dir/$av_acct.json"
```

O Delegar avisa quando o agent escolhido
passou da porcentagem de **Avisar dos limites do plano** (Configurações → Tarefas) ou já está
bloqueado. **Mensagens pendentes entre agents** lista as mensagens entre sessões que falharam,
não chegaram ou chegaram sem ser lidas (`GET /api/comms/pending`), dos últimos dias escolhidos em
**Configurações → Tarefas → Mensagens pendentes entre agents** (padrão 7); cada linha abre a sessão
de quem enviou. **Personalizar** move ou esconde qualquer bloco.

Na **Visão geral**, o bloco **Repositórios** mostra o estado do CI da branch padrão, pull requests
e issues dos projetos cadastrados com remote GitHub. Cada um desses projetos também tem um resumo
na própria tela. Por padrão, o bloco mostra só repositórios que precisam de atenção, com os erros
de consulta sempre visíveis, e o app verifica atualizações a cada 5 minutos. Em **Configurações →
Integrações**, dá para desligar o filtro do bloco e escolher um intervalo de 1, 5, 10, 15 ou 30
minutos para a visão geral e a tela do projeto. Se a consulta falhar por falta de autenticação,
o app sugere `gh auth login`.
O av reconhece remotes `*.ghe.com`. Para reconhecer um host Enterprise próprio, configure-o no
`gh` com `gh auth login --hostname <host>` ou indique-o em `GH_HOST`.

O **Quadro** mostra as tarefas em colunas por estado. As tarefas isoladas que terminaram e ainda
não foram mescladas ficam em **Em revisão**, com o resumo do diff. Arrastar um cartão para
**Cancelada** interrompe a tarefa, para **Na fila** a reenvia como tarefa nova, e de **Em revisão**
para **Concluída** mescla a worktree na branch do projeto. As mesmas ações, e a revisão do diff,
estão no menu `…` de cada cartão. Os cartões mostram modelo e esforço, a branch da worktree, custo,
quantas mensagens a tarefa recebeu, o resultado ou motivo da falha e, enquanto rodam, a ferramenta
ou mensagem mais recente do agent. As subtarefas delegadas pelos agents não viram cartões nem entram
nas contagens das colunas: o cartão da tarefa mãe mostra um chip por subtarefa (agent e estado) e
quantas já foram concluídas, e um clique abre a lista com o link de cada uma. **Subtarefas como
cartões no quadro** (Configurações → Geral) volta a mostrar cada subtarefa como um cartão próprio. O
cartão de quem delegou também mostra o custo da árvore inteira, com uma barra de progresso; passar o
mouse mostra quantas estão rodando, concluídas, com falha e canceladas. A árvore é buscada logo
quando o quadro sabe que a tarefa tem subtarefas (pelas subtarefas recentes) e, senão, só ao passar o
mouse ou focar o cartão. **Mostrar custo da árvore nos cartões** (Configurações → Geral) desliga o
custo e a barra. No modo de seleção, **Mensagem** manda o mesmo texto (ex.: "rode os testes") para todas as tarefas paradas selecionadas que têm sessão, continuando a conversa de cada uma.

Para agir em várias tarefas de uma vez, **Selecionar** liga o modo de seleção: cada cartão ganha uma
caixa de marcar, Shift+clique marca um intervalo dentro da coluna e o botão no topo de cada coluna
marca todas as carregadas nela. A barra de ações em massa cancela as que rodam ou estão na fila,
reenvia ou apaga as paradas e mescla as que estão em revisão, mostrando a quantas cada ação se
aplica. As tarefas são processadas aos poucos e um único aviso resume o resultado ("3 reenviadas, 1
falhou"); as que falharam continuam marcadas. Esc ou **Concluir** sai do modo.

Cada coluna é paginada e filtrada pelo daemon: por projeto, agent, texto do prompt ou função e
período (hoje, 7 dias ou tudo; o período não esconde o que está ativo nem o que aguarda revisão).
Colunas podem ser recolhidas, e o campo **Agrupar** divide o quadro em faixas: por projeto (em
**Todos os projetos**) ou por etiqueta. Por etiqueta, uma tarefa com várias etiquetas aparece em cada
faixa e as sem etiqueta ficam em **Sem etiqueta**; as faixas repartem as tarefas já carregadas, e
**Carregar mais tarefas** busca a próxima página de todas as colunas. Essas preferências ficam no
navegador (`av.board`).

O botão **Work items** do cabeçalho abre, ao lado do quadro (em cima, em telas estreitas), o board do
Azure DevOps do projeto, ou as issues do GitHub, com as colunas do board na ordem do fluxo (novo, em
andamento, revisão, feito). Uma linha liga cada cartão do Azure às tarefas que saíram dele: tracejada
na fila, andando enquanto o agent trabalha e tracejada quando o cartão está rolado para fora da
coluna. **Linhas até as tarefas** escolhe entre só as ativas, todas ou nenhuma, e passar o mouse num
item ou numa tarefa destaca as linhas dele. Os filtros **Atribuídos a mim** e **Sprint atual** são os
mesmos da janela Work items; clicar num cartão abre o item nela, e o botão de enviar abre o Delegar
com o item escolhido. Em **Todos os projetos**, o board mostra o projeto escolhido nele. No
cabeçalho do board, **Mover para baixo das tarefas** (ou **para o lado**) troca a posição, e
**Expandir** faz o board ocupar a área inteira do quadro (apertar de novo traz as tarefas de volta).
O painel aberto, a posição, o expandido, o modo das linhas e os tamanhos ficam em `av.board` e
`av.layout.board-items*`.

O quadro funciona pelo teclado, fora de campos de texto e diálogos: `J`/`K` (ou ↓/↑) passam de um
cartão a outro na coluna, `H`/`L` (ou ←/→) trocam de coluna, `Enter` abre a tarefa em foco, `X` marca
ou desmarca (ligando o modo de seleção) e `Esc` limpa o foco e a seleção. Essas teclas aparecem na
ajuda de atalhos (`?`) e mudam, como as outras, em **Configurações → Atalhos**.
Cartões de tarefas paradas mostram quanto a tarefa rodou (ícone de cronômetro); as que rodam mostram o tempo correndo.

Em **Configurações → Aparência → Tema**, **Anime** combina rosa e índigo com retícula de mangá no
cabeçalho e sombras marcadas nos painéis. O tema acompanha o modo claro, escuro ou do sistema e
pode ser experimentado na prévia antes de salvar.

O layout é ajustável e fica salvo no navegador (`av.layout.*`):

- **Janelas de ferramentas**, como numa IDE: **Projetos** (a lateral), **Chats e terminais** (o painel
  de baixo), **Serviços** (ver [Serviços](#serviços)), **Work items** (ver [Integrações](#integrações)) e **Ajuda** ficam numa posição (esquerda, direita ou embaixo), com um botão nas faixas das
  bordas da tela. Clicar no botão abre e fecha; arrastar o botão para outra faixa, ou **Mover para** no
  menu ⋮ da janela, muda a posição. Uma janela por posição aparece de cada vez, e a largura (ou altura)
  de cada uma fica salva. O menu também tem **Ocupar a tela** (a janela toma o lugar da tela atual, que
  continua aberta por baixo), **Flutuar**/**Encaixar** (a Ajuda) e **Ocultar**. Abrir ou fechar uma janela
  nunca recarrega a tela atual. Atalhos: `Alt+1` Projetos, `Alt+2` (ou `Ctrl+J`) Chats e terminais,
  `Alt+3` Ajuda, `Alt+4` Serviços, `Alt+5` Work items, `Shift+Esc` esconde a janela em foco, `Esc` devolve o foco à tela atual (e fecha a
  Ajuda flutuante) e `Ctrl+Shift+F12` esconde todas e, de novo, restaura. **Restaurar o layout padrão
  das janelas** fica na paleta. As faixas somem em **Configurações → Aparência → Barras das janelas de
  ferramentas** (os botões do cabeçalho e os atalhos continuam valendo). O estado fica em
  `av.layout.windows`; os tamanhos, em `av.layout.workbench*`.
- A **lateral** de projetos também abre e fecha pelo botão no canto do cabeçalho.
- Na tela da tarefa, os detalhes (diretório, issue, modelo, custo, tokens, subtarefas, etiquetas,
  critérios e notas) ficam num painel à direita; **Ocultar detalhes** (ou o X do painel) fecha o
  painel para dar espaço à conversa. Em telas estreitas o painel abre por cima da conversa.
- O **Resultado** (ou o **Motivo** da falha) aparece em destaque no fim da conversa: quando é a
  última resposta do agent, essa própria mensagem vira o cartão, sem repetir o texto. **Ver
  resultado**, no cabeçalho, rola até ele.
- As ações menos usadas de uma tarefa parada ficam no menu **Mais**: Editar e reenviar, Comparar,
  Comentar na issue, Abrir no editor, Exportar e Excluir.
- Ainda na tela da tarefa, **Conversa | Linha do tempo | Comunicação** alterna entre o chat, a linha
  do tempo e a comunicação com outros agents (a escolha fica em `av.taskView`). A linha do tempo mostra cada passo (mensagens, chamadas de
  ferramenta, pensamentos, resultado e erros) com o horário relativo ao início, a duração e uma
  barra proporcional, mais o resumo: duração total, chamadas e tempo por ferramenta e a ferramenta
  mais lenta. **Só ferramentas** filtra os passos, e numa tarefa em execução o passo atual aparece
  como em andamento.
- Em **Personalizar**, na visão geral, os blocos (resumo, em andamento, precisa de atenção,
  concluídas, projetos e agents) podem ser escondidos e arrastados entre o topo, a coluna principal
  e a lateral, com o mouse ou pelo teclado (Espaço pega, setas movem, Espaço solta).
  **Restaurar padrão** volta ao original.

**Pergunta rápida sobre o projeto**, na visão do projeto, manda a pergunta como tarefa só leitura
para o agent padrão (o do projeto, se houver) e mostra a resposta ali mesmo quando ela fica pronta.

**Exportar tarefas (CSV)**, na visão do projeto, baixa as tarefas dele numa planilha (id, data, estado,
agent, modelo, função, prompt, custo, duração, branch, etiquetas); em português com `;` e vírgula decimal.

**Pausar**, na visão do projeto, segura as tarefas novas daquele projeto na fila (o cartão diz "o
projeto está pausado") até você **Retomar**; as que já rodam seguem até o fim. Subtarefas delegadas
por agents não param.

Na visão do projeto, **Padrões ao delegar** guarda o preset, o agent, a autonomia e se isola em
worktree para aquele projeto: o **Delegar tarefa** preenche isso ao escolher o projeto (por cima das
preferências do app), e ainda dá para mudar antes de enviar.

O mesmo formulário tem o **Teto de gasto diário (US$)** do projeto: quando as tarefas dentro da pasta dele
gastarem isso nas últimas 24 h, os envios novos do usuário para o projeto são recusados (vale junto com o
teto global `AV_MAX_DAILY_COST`; subtarefas seguem o teto da árvore). Vai junto na exportação de configuração.

Na visão do projeto, **Instruções do projeto** guarda um contexto fixo (como um `AGENTS.md` do
app: ferramentas, comandos de teste, convenções) que o daemon acrescenta às instruções de sistema de
toda tarefa nova daquele projeto, junto com as do preset. Como as do preset, elas são copiadas no
envio: editar não muda as tarefas que já existem.

**Parar tudo**, na visão do projeto, cancela de uma vez as tarefas rodando ou na fila daquele
projeto (com as subtarefas); na paleta de comandos, **Parar todas as tarefas** faz o mesmo para todos os
projetos. Os dois pedem confirmação, e as worktrees ficam para revisar.

**Resumo**, na visão geral, monta em Markdown o que os agents fizeram hoje, ontem ou nos últimos 7
dias: totais (tarefas, concluídas, falhas, custo) e, por projeto, uma lista de tarefas com o agent e a
primeira linha do resultado, pronta para copiar num status ou na daily. A aba **Notas de versão** lista só as tarefas mescladas no período, por projeto, com o commit de cada uma.

A **visão do projeto** (`#/projects/<id>`, pelo menu `…` do projeto na lateral ou pela paleta de
comandos) junta num lugar o estado do git, quantas tarefas rodam, aguardam revisão e falharam, o
custo dos últimos 30 dias, as tarefas ativas e as terminadas há pouco, as sessões locais e os modelos
de tarefa ligados ao projeto, com atalhos para o quadro e para delegar ali. **Commits recentes** mostra o histórico da branch atual e marca os commits que vieram de tarefas mescladas, com link para cada tarefa.

O bloco **Saúde do projeto** responde como os agents estão indo ali, em 7, 30 ou 90 dias (a escolha
fica em `av.projectHealth.period`): tarefas, taxa de sucesso (concluídas ÷ terminadas), custo total,
custo médio por tarefa concluída e duração mediana, cada um com uma seta que compara com o período
anterior de mesmo tamanho (verde quando melhorou, vermelha quando piorou). Abaixo vêm o custo por dia
num minigráfico, uma tabela por agent e modelo (tarefas, sucesso, custo e duração mediana, ordenável
por coluna) e as **Falhas recentes**, até cinco, com a causa provável quando o daemon a reconheceu.
Tarefas e custo vêm de `GET /api/stats/usage` e cobrem o período inteiro; sucesso, duração e falhas
usam as tarefas já carregadas no app. **Copiar em Markdown** leva os números e a tabela por agent e modelo para colar num status ou numa issue.

**Todas as tarefas** (`#/tasks`, pela paleta de comandos) é uma tabela com data, estado, agent, tempo e
custo, ordenável por coluna (a ordem fica em `av.taskTable`), com as subtarefas opcionais e
"carregar mais" para as antigas. A barra de filtros recorta por estado e agent (vários de cada),
modelo, projeto (ou fora de projetos), etiqueta, período (hoje, 7 dias, 30 dias, tudo) e texto do
prompt, função ou id, mostrando "N de M tarefas". Os filtros ficam na URL
(`#/tasks?status=failed,running&agent=codex&period=week&q=login`, também `model`, `project` e
`label`), então o link pode ser compartilhado e o histórico volta ao recorte anterior; **Limpar
filtros** zera tudo. O filtro vale para as tarefas já carregadas. **Exportar CSV** baixa só as
linhas filtradas, na ordem da tabela, com as colunas visíveis (tempo em segundos, custo em dólar),
no formato RFC 4180 com BOM: `;` e vírgula decimal em português, `,` e ponto em inglês.

O **Mural ao vivo** (`#/live`, **Ao vivo** no cabeçalho) mostra, lado a lado, um cartão por
tarefa rodando ou na fila com as últimas mensagens, ferramentas e erros do agent, atualizados pelo
WebSocket, mais tempo e custo. Na mesma grade entram as sessões locais das CLIs mexidas há pouco
(**Janela de sessão ativa no Ao vivo**, Configurações → Tarefas; padrão 5 min), com as últimas linhas,
o projeto, o modelo e há quanto tempo estão abertas; a sessão de uma tarefa do av fica de fora, porque
a tarefa já está no mural. Sem nada rodando, o mural oferece **Delegar tarefa** e lista as últimas tarefas
concluídas ou com falha.

Os **ajudantes** de um cartão ficam numa faixa dentro dele, e não como cartões soltos: os subagents de
uma sessão local (as sessões filhas mexidas na mesma janela, de qualquer nível, no máximo 12) e as
subtarefas de uma tarefa (as ativas e as que terminaram nos últimos 5 min). A faixa começa aberta, com
uma linha para cada ajudante: a última coisa que fez, o modelo ou agent, o tempo e o link para a tela
dele. Recolhida, mostra só a contagem e um ponto por ajudante (cheio enquanto trabalha). No modo foco, a faixa vira
uma coluna ao lado, com as últimas linhas de cada ajudante. Um subagent ativo mantém a sessão mãe no
mural mesmo com o arquivo dela parado. **Subtarefas como cartões** (a escolha fica em
`av.live.subtaskCards`, desligada por padrão) dá também um cartão próprio a cada subtarefa; uma
subtarefa cuja mãe já terminou sempre aparece como cartão. Os subagents internos da CLI de uma tarefa
(a ferramenta Agent, por exemplo) continuam só como linha de ferramenta no cartão da tarefa.

Os **serviços com processo** (preparando, iniciando, rodando, pronto ou parando) ficam numa faixa
própria no topo do mural, um cartão cada: nome, estado, porta (com link), tempo no ar, memória e CPU do
grupo de processos (ver [Consumo de memória e CPU](#consumo-de-memória-e-cpu)), PID, projeto e
os botões de abrir o log na janela Serviços, reiniciar e parar. O corpo mostra o fim do log ao vivo em
forma compacta, uma entrada por linha (nível, logger sem o pacote e mensagem; contexto e thread ficam
só na janela Serviços), com o stack trace recolhido na entrada do erro (a exceção e quantas linhas
vieram depois). Com poucos cartões, eles crescem para ocupar a tela. O botão de **foco** de qualquer
cartão (serviço, tarefa ou sessão) o mostra na área inteira; o mesmo botão ou `Esc` volta ao mural.
O título de cada faixa (serviços; tarefas e sessões) recolhe ou mostra os cartões dela, e a escolha fica em
`av.live.collapsed`. Na janela Serviços, o botão do cabeçalho recolhe a lista para o log ocupar a janela
(`av.services.list`), e o botão **Ir para o fim do log** volta a acompanhar a saída depois de rolar para cima.

A tela **Uso** (`#/usage`, no cabeçalho) mostra custo, número de tarefas, taxa de falha (só com
tarefas), tokens e tempo de execução dos últimos 7, 30 ou 90 dias, cada um com a variação contra o
período anterior de mesmo tamanho. O custo calculado pelo preço do modelo aparece com `~` e a parte
estimada embaixo. O teto diário e os limites do plano ficam lado a lado. O gráfico por dia, com
**Agrupar por** e **Métrica** (custo, tarefas, tokens, horas ou equivalente em API) no próprio
cartão, empilha por projeto, agent ou modelo (os cinco maiores; o resto vira "Outros"), com a linha
da média, a do teto diário quando cabe na escala e uma dica com a divisão de cada dia; clicar na
legenda esconde ou mostra uma série, e passar o mouse destaca a série no gráfico e na tabela. A
tabela ordena por qualquer coluna (tarefas, falhas, custo, média, tokens, horas, equivalente em API
e a fatia da métrica) e cada grupo leva à tela de tarefas filtrada (as falhas, às que falharam).
Embaixo ficam o calendário do último ano, o mapa de **Atividade por hora** (dia da semana × hora
local), as **Tarefas mais caras** do período e as ferramentas mais usadas. **Baixar
CSV** gera `agent-vision-uso-AAAA-MM-DD.csv` do período escolhido: **Por dia** (dia × grupo atual,
com tarefas, falhas, custo em dólares e horas) ou **Detalhado** (as linhas do daemon, com o projeto
ao lado da pasta). O separador segue o idioma (`;` e vírgula decimal em português, `,` e ponto em
inglês) e pode ser trocado no próprio menu. Período, agrupamento, métrica e separador ficam no
navegador (`av.usage`). Embaixo, **Ferramentas mais usadas** mostra, por agent, as ferramentas que ele mais chamou no período e em quantas tarefas ou sessões, conforme a origem escolhida (os nomes do Codex nas sessões são trocados pelos das tarefas: `exec` vira `shell` e `apply_patch` vira `file_change`). No agrupamento por modelo, uma tarefa enviada sem modelo conta pelo modelo que a CLI disse ter usado (`model_used` da tarefa; nas antigas, o do início da sessão), como as sessões locais. As três CLIs informam os tokens; os de entrada (incluindo cache) e de saída são somados por tarefa e aparecem na tela da tarefa e no total do Uso. O Codex não informa custo: no fim de cada turno o daemon estima pelos tokens (separando a entrada lida do cache) e pelo preço do modelo, que vem do catálogo do Oh My Pi ou, sem ele, de uma tabela embutida com os preços Standard da OpenAI. Num plano por assinatura (a sessão do Codex informa o plano), a estimativa aparece como **Equivalente em API** e não conta como gasto nem para os tetos; com chave de API, ela entra no custo marcada como estimada (`~US$`). Modelos sem preço conhecido ficam sem estimativa. A regra de custo é uma só para tarefas e sessões
locais (`crates/core/src/cost.rs`): o custo que a CLI informa vale quando existe; o do Oh My Pi e o
do Claude Code num plano por assinatura são preço de lista e viram equivalente em API. Nas tarefas o
custo é calculado no fim de cada turno e **fica gravado**, junto com os tokens por modelo
(`usage_by_model`): mudar o preço de um modelo depois não muda o custo de tarefas antigas, e os tetos,
o Uso e as tarefas mais caras somam o valor gravado. As sessões locais não guardam custo e são
calculadas na consulta, com o preço atual. Os subagentes do Claude Code (`<sessão>/subagents/agent-*.jsonl`)
e do Codex (rollouts com `thread_source: "subagent"`) e os do Oh My Pi (ferramenta `task` e workers do
`vibe_spawn`, em `<sessão>/<nome>.jsonl`) também são indexados e o uso deles soma na sessão que os criou,
sem contar como outra sessão nem aparecer na lista de sessões; os de tarefas do av ficam de fora, como a
tarefa. A tela de Uso também mostra os **Limites do plano**. O **calendário de atividade** cobre sempre o último ano, com uma coluna por semana (segunda a domingo), meses e dias da semana, e a cor de cada dia pela métrica escolhida.

A **Busca** (`#/search?q=`, ou digitar na paleta de comandos e escolher **Buscar "…" em tarefas
e conversas**) procura nos prompts, funções, resultados e no que você e os agents escreveram,
inclusive nomes e argumentos de ferramentas, sem diferenciar acentos. Cada resultado mostra até três
trechos com o termo destacado e abre a tarefa. Na CLI: `av search <texto>` (ou `--json`). O índice
(tabela `search`, FTS5) é mantido por triggers e preenchido sozinho na primeira abertura de um banco
antigo.

Abaixo das tarefas, a seção **Sessões locais** procura também nas conversas que você teve com o
Claude Code, o Codex e o Oh My Pi fora do app, nos projetos cadastrados: títulos, o que você e o
agent escreveram e os nomes das ferramentas, sem diferenciar maiúsculas nem acentos (todas as
palavras precisam aparecer). Cada sessão mostra a CLI, o projeto, a data e até três trechos, e abre a
conversa. Para não travar em históricos grandes, a busca lê só as 400 sessões mais recentes, os
primeiros 16 MiB de cada arquivo e para depois de 4 s. O histórico das CLIs continua só lido.

A **paleta de comandos** (`Ctrl+K`, `⌘K` no macOS, ou o botão de busca no cabeçalho) navega
para a visão geral, o quadro, as sessões, o quadro de um projeto ou uma tarefa recente (busca pelo
prompt, id, agent ou função) e roda as ações do app (delegar, presets, configurações, janelas...),
cada uma com o atalho em vigor ao lado. Fora de campos de texto também valem atalhos de uma tecla:
`N` delega, `?` mostra a lista de atalhos, `G` e depois `H`/`B`/`S` vai para início, quadro ou
sessões, e `[` recolhe a lateral. **Configurações → Atalhos** lista todas as ações: **Mudar** grava a
tecla pressionada (um acorde com modificador, como `Ctrl+Shift+B`, ou duas teclas soltas em
sequência, como `G B`), **Tirar** deixa a ação sem atalho, **Padrão** volta ao original, e a mesma
tecla em duas ações do mesmo lugar é avisada. Teclas do quadro só valem nele e podem repetir as do
resto do app. A mesma aba desliga todos os atalhos (o `Ctrl+K` continua valendo); o `?` também
leva até ela por **Personalizar**.
Digitar um id ou prefixo de id (8+ dígitos hexadecimais, com ou sem hífens) oferece **Abrir tarefa
…**, que procura nas tarefas carregadas e, com o id completo, no daemon.

O app trabalha por **projetos**: adicione as pastas em **Adicionar**, na lateral (no desktop há
um seletor de pasta nativo). Só os projetos cadastrados têm as sessões locais do Claude Code, do
Codex e do Oh My Pi lidas (pelo daemon, então aparecem no desktop e no navegador), e delegar uma tarefa exige escolher um projeto. Tarefas criadas pela CLI em outros
diretórios aparecem à parte, com um botão para adicionar o diretório como projeto. Remover um
projeto só para a leitura das sessões; tarefas e arquivos continuam onde estão.

A lista carrega 50 tarefas por vez (**Carregar tarefas mais antigas**). Uma tarefa parada pode
ser excluída com a conversa dela. Selecione uma sessão local para ler a conversa e
expandir as chamadas de ferramenta. O botão **Arquivos** da sessão abre a pasta do projeto: a aba
**Alterados** mostra o que mudou desde o último commit (com arquivos novos) e **Todos** navega pela
pasta. Os arquivos abrem no mesmo editor da tarefa, dividindo a tela com a conversa da sessão.

A aba **Comunicação** (na sessão local, ao lado de **Conversa**, e na tarefa) mostra quem criou
aquele agent, os subagentes, teammates (agent teams do Claude Code) e subtarefas que ele criou (com o tipo, o rótulo e o tipo de agent), a
árvore inteira com o agent de cada nó e quantas mensagens ele trocou, e o fio de mensagens como um
chat em grupo, em ordem de horário: cada participante com avatar e cor própria (por enquanto, um tom
fixo tirado do nome), as mensagens do agent aberto à direita e as dos outros à esquerda, mensagens
seguidas do mesmo remetente juntas, de quem para quem (com link quando o outro lado é uma sessão ou
tarefa conhecida) e ícones de enviada, entregue e lida, com o horário de cada etapa ao passar o
mouse. **Inferida** marca uma ligação feita por texto e horário parecidos, sem a chave da CLI
(**Configurações → Tarefas → Mostrar mensagens inferidas** esconde essas mensagens); **Relatório
final** é a resposta de um subagente a quem o criou; **Conteúdo cifrado pelo Codex** não é erro: o
Codex grava cifrado o que o pai manda ao filho, então o texto não pode ser lido. Acima das
mensagens, **Só deste agent | Árvore inteira** escolhe entre as mensagens do agent aberto e as de
toda a árvore, inclusive as trocadas entre outros agents (marcadas **Entre outros**), como a conversa
entre dois teammates vista da sessão do líder; a escolha fica lembrada.

Na aba **Conversa** de uma sessão, o que outros agents mandaram aparece como mensagem do agent, com o
avatar e a cor dele, e não como texto do usuário com as tags da CLI: agent teams, `SendMessage` entre
sessões e a mensagem do agent pai no Claude Code, `agent_message` no Codex (o relatório final do
subagente, e o pedido do pai, que o Codex grava cifrado) e o IRC e os relatórios dos subagentes e
workers no Oh My Pi. O aviso de que um teammate ficou ocioso vira uma linha discreta com o resumo. Os
envios (`SendMessage`, `send_message`, `vibe_send`, `write` em `agent://`) aparecem como "Para epsilon"
com o texto, e a criação de agents (`Agent`, `spawn_agent`, `task`, `vibe_spawn`) como "Criou o
teammate delta" ou "Abriu o worker", com o pedido e o resultado ao abrir. Os nomes levam à sessão do
agent quando ela é conhecida, e as sessões filhas, que a lista de sessões não mostra, abrem pelo
índice do daemon.

O alfinete ao lado do estado **fixa** a tarefa no topo da lista do projeto, na lateral. Em
**Anotações**, na tela da tarefa, você guarda decisões e o que falta; elas ficam no daemon, valem com
a tarefa rodando e não vão para o agent.

**Etiquetas** livres (`bug`, `sprint-12`, `refactor`) organizam o trabalho por tema ou sprint: na
tela da tarefa, digite e tecle Enter (as que já existem aparecem como sugestão). Elas viram
minúsculas, sem repetir, até 10 por tarefa e 32 caracteres cada, só com letras, números, `-`, `_` e
`.`. Aparecem nos cartões do quadro e na lateral; clicar numa etiqueta do cartão filtra o quadro por
ela, e o filtro **Etiqueta** volta a mostrar tudo. Reenviar uma tarefa leva as etiquetas junto.

**Etiquetas automáticas** (**Configurações → Tarefas**) etiquetam as tarefas já no envio: cada regra
tem uma etiqueta e uma ou mais condições (o prompt contém um texto, a pasta é de um projeto, o agent
é tal CLI), e todas as preenchidas precisam casar. O texto é comparado sem maiúsculas nem acentos.
Valem só para as tarefas enviadas pelo usuário (inclusive reenvios), não para subtarefas; ficam no
daemon (`GET`/`PUT /api/label-rules`), até 50 regras.

Em **Configurações → Lateral → Sessões locais na lateral**, dá para esconder as sessões sem uso há
mais de 7, 30 ou 90 dias (a sessão aberta continua visível e a busca ainda encontra as escondidas).
As sessões das próprias tarefas do av (e as sessões filhas delas) não aparecem em **Sessões**, porque
a tarefa já está na lista; **Sessões das tarefas do av** (Configurações → Lateral) as mostra, com um
selo **Tarefa** que abre a tarefa dona.

Na lateral, as subtarefas ficam dentro da tarefa mãe, recolhidas: abaixo dela, uma linha **↳ N** com
a cor do estado do grupo (rodando, senão falhou, senão concluída) abre e fecha a lista, e a escolha
fica em `av.sidebar`. Uma subtarefa cuja mãe não está carregada aparece solta, e **Tarefas · N**
conta só as tarefas principais. Além do filtro de estado, **Só fixadas** e o **Filtro de etiquetas**
restringem as tarefas de cada projeto (a escolha também fica em `av.sidebar`).

As contagens do cabeçalho (rodando, concluídas, com falha), dos filtros da lateral e do título da
janela contam só as tarefas principais, não as subtarefas que os agents delegaram (um pedido que
delegou a outros dois agents conta uma vez); **Contar subtarefas** (Configurações → Geral) soma as
subtarefas também. O título da janela mostra quantas tarefas rodam e
quantas falharam desde a última vez que você olhou, ex. `(2 ▶ · 1 ✕) agent-vision` (desligue em
**Configurações → Geral**). **Exportar → Copiar link** (em **Mais**, numa tarefa parada) copia o endereço da tarefa.
O cabeçalho soma o custo das tarefas carregadas criadas hoje, ex. `US$ 1,23 hoje` (desligue em
**Configurações → Geral → Gasto de hoje no cabeçalho**).

Uma tarefa que rodava quando o daemon parou fica como falha **interrompida** (`Task.interrupted`); se a
CLI já tinha aberto a sessão, a tela da tarefa oferece **Continuar de onde parou**, que retoma a mesma
sessão com uma mensagem pedindo para seguir.

**Editar e reenviar**, numa tarefa parada, abre o **Delegar tarefa** preenchido com o prompt,
agent, preset ou função, modelo, esforço, autonomia, projeto e issue da tarefa, para ajustar antes
de enviar como tarefa nova (o **Reenviar** continua mandando igual, sem abrir o diálogo).

**O que o agent vai receber**, no fim do Delegar, pede ao daemon a prévia do envio sem criar nada: as
instruções de sistema finais (preset, critérios de aceite e instruções do projeto), as etiquetas automáticas e o comando da CLI
com os argumentos.

**Critérios de aceite** (um por linha, opcional) vão para as instruções do agent, que deve terminar
dizendo como atendeu cada um, e para a revisão automática, que confere critério por critério. A tela
da tarefa mostra a lista.

Com **Isolar numa worktree** ligado, **Revisar ao concluir com** escolhe um preset que revisa o diff
quando a tarefa conclui: o daemon cria uma subtarefa só leitura na mesma worktree, com o pedido
original e o diff no prompt, e a resposta aparece na árvore de delegação da tarefa.

Para **comparar agents**, marque em **Delegar tarefa → Mandar também para** as outras CLIs
instaladas: o mesmo pedido vai para cada uma, todas isoladas em worktrees (exige um repositório git
com commit), e a comparação abre em seguida. Os outros agents usam o modelo padrão da própria CLI.

**Comparar** aparece na tela de uma tarefa que tem um reenvio ou outra tarefa com o mesmo prompt
e abre a comparação, `#/compare?ids=<id>,<id>,…` (até quatro tarefas; links antigos `?a=&b=`
continuam valendo). Depois de mandar o mesmo pedido para várias CLIs, a comparação abre com todas.
Cada tarefa vira uma coluna com agent, modelo, estado, tempo, custo, mensagens e resultado; dá para
trocar a tarefa de uma coluna, remover colunas e **Adicionar tarefa**. Se rodaram em worktrees, a
tabela de arquivos mostra o +/− de cada uma, e os destaques dizem qual custou menos, qual levou
menos tempo e qual mudou menos linhas. **Mesclar esta** (numa tarefa concluída com worktree aberta)
pede confirmação e mescla a escolhida; em seguida, **Descartar as outras** apaga as worktrees das
tentativas que sobraram.

**Abrir no editor**, na tela da tarefa e na visão do projeto, pede ao daemon que abra a pasta (a
worktree da tarefa, se ainda existir) no seu editor (`AV_EDITOR`, padrão `code`). Só pastas de tarefas e
projetos cadastrados podem ser abertas.

**Exportar**, na tela da tarefa, copia a conversa em Markdown (com as ferramentas ou só as
mensagens) ou baixa o arquivo `.md`, com agent, modelo, custo, branch e resultado no topo.
Os botões de copiar ao lado do id e no cartão **Resultado**/**Motivo** copiam o prompt e o resultado.

**Exportar**, numa sessão local, copia ou baixa a conversa dela em Markdown, no mesmo formato das
tarefas.

**Continuar sessão**, numa sessão local de um projeto cadastrado, retoma aquela sessão (`--resume`)
com uma nova instrução, na pasta da sessão e sem worktree, como **chat do painel** (abre embaixo, sem
sair da tela) ou como **tarefa** do quadro. A escolha fica lembrada. Daí em diante é uma tarefa como
as outras: ao vivo, com custo, mensagens e notificações (o chat pode ser promovido a tarefa depois).

**Abrir no terminal** (numa tarefa encerrada ou numa sessão local) abre a TUI interativa do
agent no mesmo diretório, retomando a conversa (`claude --resume <id>` / `codex resume <id>`).
O PTY é do daemon: sair da tela não encerra o processo, e voltar reconecta com o scrollback.
Clicar de novo na mesma sessão reaproveita o terminal aberto. **Fechar terminal** encerra o
processo. O terminal é renderizado com [xterm.js](https://xtermjs.org) e o addon WebGL.
Em Configurações → Aparência → **Efeitos do terminal** dá para pôr shaders por cima dele: CRT,
Brilho, Fósforo, Chuva, Estado e um shader seu, no formato do Shadertoy (o mesmo dos shaders do
Ghostty: `mainImage(out vec4 fragColor, in vec2 fragCoord)`, com a imagem em `iChannel0`). Vários ao
mesmo tempo formam uma cadeia, na ordem da lista (cada um recebe a imagem do anterior). **Estado**
acende a borda: azul pulsando enquanto chega saída, âmbar quando ela para (a vez de quem usa), verde ou
vermelha quando o processo termina; o eco do que se digita e o scrollback reenviado ao reconectar não
contam. Precisa de WebGL2; efeitos com `iTime` ficam parados quando as animações estão reduzidas.
O terminal fica numa caixa com os cantos do tema; **Terminal ocupa a área inteira** tira a margem e os
cantos.

**Painel inferior** (botão no cabeçalho, `Ctrl+J` ou a paleta) guarda chats e terminais soltos, em
abas, abaixo de qualquer tela. O botão **Chats e terminais**, também no cabeçalho, abre o mesmo
painel no lugar da tela atual, ao lado da lateral de projetos (a tela volta ao sair da tela
cheia); clicar de novo fecha.
Na barra do painel, **Ocupar a janela** e **Voltar para o painel embaixo** alternam entre os dois
modos. O **+** abre:

- **Novo chat**: uma conversa com o agent escolhido, numa pasta de projeto, começando só
  leitura. Por baixo é uma tarefa com `chat: true`: tem custo, busca e continuação como as
  outras, mas fica **fora do quadro, das listas e das contagens** (`GET /api/tasks` só traz os
  chats com `?chat=true`, ou tudo com `?chat=all`). **Virar tarefa** (`POST /api/tasks/{id}/promote`)
  a põe no quadro; **Chats recentes** reabre uma conversa.
- **Terminal**: o seu `$SHELL` (shell de login) num PTY do daemon, na pasta da tarefa aberta ou
  de um projeto. Por segurança, o daemon só abre o shell em pastas de projetos cadastrados ou de
  worktrees de tarefas.
- **Terminal do Claude Code / Oh My Pi / Codex**: a TUI do agent numa conversa nova.

Fechar a aba de um terminal encerra o processo; a de um chat só sai da tela. Esconder o painel não
encerra nada. As abas abertas ficam salvas (`av.layout.panel`); posição, tamanho e tela cheia são da
janela de ferramentas **Chats e terminais** (ver acima).

**Isolar numa worktree** (ao delegar, ou `av run -w`) faz o agent trabalhar numa branch própria
(`av/<id>`), numa `git worktree` fora da pasta do projeto, para que vários agents não se
atropelem. Exige um repositório git com pelo menos um commit; mudanças sem commit do projeto e
arquivos ignorados (como `node_modules`) não vão junto. Em **Revisar mudanças**, na tarefa, você
vê o diff e escolhe:

- **Mesclar:** o que estiver solto na worktree vira um commit, que entra na branch atual do
  projeto por fast-forward ou commit de merge, e a pasta do projeto é atualizada. Se houver
  conflito, ou se o projeto tiver mudanças locais nos mesmos arquivos, nada é alterado.
- **Descartar:** apaga a worktree e a branch. Excluir a tarefa faz o mesmo.

Ainda em **Revisar mudanças**, passe o mouse (ou o foco) numa linha do diff e use o botão de
comentário para anotar o que o agent deve mudar ali. Os comentários ficam embaixo das linhas e
**Enviar N comentários ao agent** manda tudo numa mensagem só (arquivo, linha, o código citado e o
comentário), continuando a conversa da tarefa na mesma worktree.

Depois de mesclar ou descartar, a worktree deixa de existir e a conversa não pode ser retomada;
reenvie como tarefa nova.

Em **Configurações → Sistema**, cada CLI encontrada mostra a versão que ela informa em
`--version` (ou o erro, quando ela não responde), com um botão para verificar de novo: ajuda a
entender por que um agent falha logo ao começar.

No campo **Instruções** do **Delegar tarefa**, com o campo vazio, `↑` e `↓` percorrem os prompts
das tarefas recentes (sem repetir e sem subtarefas), e **Prompts recentes** lista os mesmos para
escolher. O que você digitou e não enviou fica como rascunho, mesmo fechando o diálogo ou o app
(`av.delegateDraft` no navegador), até ser enviado.

A estrela ao lado do prompt guarda o texto nos **Favoritos** (ficam no daemon, tabela `settings`, até 50,
`GET`/`PUT /api/prompts/favorites`); o menu Favoritos do Delegar devolve o prompt ao campo.

Para citar arquivos no prompt, digite `@` (no começo ou depois de um espaço) ou use **Arquivo**
acima das **Instruções**: o seletor busca nos arquivos do projeto (no git, os rastreados e os novos
que o `.gitignore` não esconde; fora dele, uma varredura que pula pastas ocultas e de
dependências) e insere `@caminho/do/arquivo`, que as CLIs entendem como referência.

**Se falhar, tentar de novo** (1×, 2× ou 3×), no Delegar, reenvia sozinha a tarefa que falhar (não a
cancelada), como tarefa nova ligada à anterior, depois de uma espera que cresce a cada tentativa
(`AV_RETRY_DELAY`). Serve para falhas passageiras, como rede ou limite de uso; a tela da tarefa
mostra quantas tentativas ainda restam.

Em **Delegar tarefa → Quando**, **Agendar** guarda a tarefa na fila até a data e hora escolhidas
(nos próximos 31 dias), com a opção **Repetir todo dia**: ao começar, a tarefa já agenda a próxima
para o mesmo horário do dia seguinte. A tela da tarefa mostra para quando ela está agendada, e
cancelar antes do horário não roda nada. O daemon precisa estar no ar; se ele reiniciar, as
agendadas que não começaram voltam a esperar (as outras na fila são marcadas como interrompidas).

Em **Delegar tarefa**, **Começar depois de** encadeia a nova tarefa numa tarefa ativa do mesmo
projeto: ela fica **Na fila** até a anterior concluir e só então roda; se a anterior falhar ou for
cancelada, a nova é cancelada sem rodar. A tela da tarefa mostra de quem ela depende. Reenviar uma
tarefa encadeada não espera de novo.

Em **Configurações → Notificações → Resumo do dia como notificação**, escolha um horário (9h, 12h,
17h, 18h ou 20h): uma vez por dia, com o app aberto, chega um aviso com as tarefas de hoje, quantas
concluíram, quantas falharam e o custo.

Na primeira abertura, o guia **Primeiros passos** (visão geral) mostra as CLIs encontradas e leva a
cadastrar um projeto e a delegar a primeira tarefa; some quando tudo foi feito ou ao fechá-lo.

O sino do cabeçalho é o **Não perturbe**: cala os avisos de fim de tarefa e de custo por 1 hora ou até
amanhã às 8h, sem mudar as configurações (fica só neste app, em `av.dnd`).

Em **Configurações → Notificações → Webhook**, o daemon faz um POST numa URL quando uma tarefa
termina (escolha: concluída, falhou, cancelada, pronta para revisar, e se vale para subtarefas),
mesmo com o app fechado. O formato JSON traz `text`/`content` (Slack, Discord) e os dados da
tarefa; o texto simples serve ao ntfy. **Enviar teste** manda um aviso de exemplo com o que está na
tela, antes de salvar. A configuração fica no banco do daemon; é a única saída de rede dele.

Dá para restringir o webhook a alguns projetos (só tarefas dentro das pastas marcadas) e a etiquetas
(só tarefas com alguma delas, por exemplo `urgente`).

Uma tarefa **Na fila** diz por que ainda não começou, no cartão do quadro, na tela da tarefa e no
mural: agendada para um horário, esperando a tarefa anterior terminar ou esperando vaga no projeto
(`Task.waiting`, que some quando ela começa).

Com `AV_MAX_RUNNING=N`, cada projeto (ou pasta fora de projetos) roda no máximo N tarefas do
usuário ao mesmo tempo; as outras ficam em **Na fila** até uma vaga abrir, na ordem de envio, e
podem ser canceladas enquanto esperam. Subtarefas delegadas por agents não entram na fila (elas
seguem os limites de orquestração). O valor em uso aparece em **Configurações → Sistema**.

**Tarefa parada**: uma tarefa rodando que não manda evento há mais que o limite (Configurações → Tarefas →
Avisar de tarefa parada; padrão 10 min) ganha o aviso "sem atividade há N min" no quadro, no mural Ao vivo e na tela dela.
O daemon guarda em memória a hora do último evento de cada CLI aberta (`GET /api/tasks/activity`).

**Tempo máximo** (Delegar, `av run --timeout 30m`, `timeout_secs` na API): passado esse tempo num turno,
a CLI é encerrada e a tarefa falha com o motivo. O padrão do Delegar fica em Configurações → Tarefas.

**Começar agora**, na tela de uma tarefa que espera (horário, tarefa anterior, projeto pausado ou vaga
na fila), abre a CLI já, fora da fila; o mesmo vale para `av start <id>`.

Quando uma tarefa falha, o daemon lê os erros da CLI e marca a causa provável (`Task.failure`: limite de
uso, login, rede ou contexto). A tela da tarefa explica e oferece a ação: **Reenviar**, o comando de
login da CLI para copiar ou **Nova tarefa com resumo** quando o contexto acabou. A causa também aparece no cartão do quadro, na lateral, na tela Tarefas, na comparação, em "Precisa de atenção", na notificação, no webhook e na CLI (`av ps`, `av show`, `av wait`); na falha por tempo máximo, o botão é **Editar e reenviar**.

**Continuar em tarefa nova**, numa tarefa parada, abre o Delegar com um prompt que leva o pedido anterior,
o resultado, a branch da worktree (se ainda aberta) e a lista de arquivos alterados, pronto para escrever
o próximo passo.

Em **Configurações → Manutenção**, escolha a idade (7, 30, 90 ou 180 dias desde o fim) e
**Contar tarefas antigas**; o botão **Apagar** aparece com o total e remove as tarefas do usuário,
as subtarefas, o histórico e as worktrees. Tarefas rodando nunca são tocadas, e as que aguardam
revisão só entram se você marcar. Na CLI: `av prune -d 30` (`-n` só conta).

Ainda em **Manutenção**, **Presets e modelos de tarefa** exporta os presets e os modelos num JSON
(`agent-vision-config.json`, com referências por nome e caminho, não por id) e importa um arquivo
desses em outra máquina: itens com o mesmo nome são atualizados e o que não existir lá (projeto,
preset) vira aviso. O arquivo também leva as instruções e os padrões de delegação de cada projeto, pela pasta: ao importar, valem para os projetos com a mesma pasta já cadastrados. Vão junto as regras de etiqueta automática e os prompts favoritos: ao importar, juntam-se aos que já existem sem repetir, e a regra de um projeto que não está cadastrado vira aviso.

Na mesma aba, **Worktrees abertas** lista as worktrees que ainda existem (tarefa, branch, idade e
espaço em disco) com um botão para descartar cada uma (pede confirmação), e mostra as pastas da pasta
de worktrees que não pertencem mais a nenhuma tarefa, para você apagar à mão.

O app avisa quando uma tarefa termina ou falha: notificação do sistema se a janela estiver fora
de foco, ou um aviso dentro do app se você estiver em outra tela. Em **Configurações →
Notificações** você liga ou desliga tudo e escolhe quais eventos avisam (concluída, falhou,
cancelada, worktree pronta para revisar), se subtarefas delegadas por outros agents também
avisam (por padrão não), onde avisar (sistema + app, só no app ou só do sistema) e se toca um
bipe curto. O botão **Testar notificação** mostra um aviso de exemplo com as escolhas atuais. Em **Avisar quando uma tarefa passar de (US$)**, o app avisa uma vez, enquanto a tarefa roda, quando o custo dela passa do valor escolhido (vazio desliga).

> **Wayland/NVIDIA:** o WebKitGTK pode derrubar a janela com
> `Error 71 (Protocol error) dispatching to Wayland display`. A causa é o renderizador DMA-BUF
> com a sincronização explícita do driver NVIDIA. Com o driver NVIDIA (`/proc/driver/nvidia`), o app
> define `__NV_DISABLE_EXPLICIT_SYNC=1` e mantém o DMA-BUF, o caminho rápido de renderização;
> com outros drivers, define `WEBKIT_DISABLE_DMABUF_RENDERER=1`. Valores que você já
> tenha no ambiente têm a vez: `WEBKIT_DISABLE_DMABUF_RENDERER=1` resolve o erro em qualquer driver,
> mas em monitores de alta frequência a janela fica visivelmente mais lenta.

### Só a UI no navegador

```sh
av daemon &
cd app && pnpm dev        # http://localhost:1420
```

## Autonomia

| `--autonomy` | Claude Code                      | Codex                                        | Oh My Pi                                          |
| ------------ | -------------------------------- | -------------------------------------------- | ------------------------------------------------- |
| `read-only`  | `--permission-mode plan`         | `-s read-only`                               | Ferramentas de leitura, extensões desativadas      |
| `edit` (padrão) | `--permission-mode acceptEdits` | `-s workspace-write`                       | `--approval-mode=write`: escrita **sem sandbox**  |
| `full`       | `--dangerously-skip-permissions` | `--dangerously-bypass-approvals-and-sandbox` | `--approval-mode=yolo`                            |

A função (`--role`) vira `--append-system-prompt` no Claude Code e no Oh My Pi;
no Codex, vira um preâmbulo no prompt.

Exceção no Claude Code: uma tarefa `read-only` que consulta o code-index (preset com **Consulta o
code-index**) roda com `--permission-mode dontAsk --tools Read,Grep,Glob --strict-mcp-config`, porque o
modo `plan` bloqueia as ferramentas MCP. Ela só tem as ferramentas de leitura e o MCP do daemon.

`av send` retoma a sessão da CLI pelo ID. No Oh My Pi, o adapter passa `--resume <id>`
e envia o novo prompt pelo stdin. Cada turno é um processo novo; o custo exibido é a soma dos turnos.

## Integrações

O agent-vision lê issues do **GitHub** e work items do **Azure DevOps** para delegar tarefas a
partir deles. Tudo se configura em **Configurações → Integrações**:

- **GitHub:** liga/desliga e "só atribuídas a mim". Vale para os projetos cujo remote do git está no
  GitHub.
- **Azure DevOps:** cole a URL do board (por exemplo
  `https://dev.azure.com/org/Projeto/_boards/board/t/Time/Stories`) e organização, projeto, time e
  nível do backlog são preenchidos. Também há "só atribuídos a mim" e "só a sprint atual". Com um
  board configurado, ele vale para **todos os projetos**, mesmo os que têm o código no GitHub. Sem
  board, os projetos com remote no Azure DevOps usam esse remote (o projeto inteiro, itens alterados
  nos últimos 180 dias).
- **Testar conexão** confere a CLI e o login com o que está na tela, antes de salvar.

A lista do board segue o board do time: as áreas do time (`az boards area team list`), o nível do
backlog (Stories = categoria de requisitos: User Story, PBI, Requirement ou Issue) e os itens não
encerrados, com a coluna do board de cada um.

O daemon usa as CLIs oficiais, `gh` e `az` (com a extensão `azure-devops`), com o login que você
já tem nelas (`gh auth login`, `az login` ou `az devops login`); ele não guarda token nenhum. A
configuração fica no SQLite do daemon.

Em **Delegar tarefa**, escolha um item aberto (busca pelo título, ou pelo número). Quando o projeto
tem as duas fontes, escolha antes entre GitHub e Azure DevOps. As instruções são preenchidas com o
título, a descrição, os comentários mais recentes e o link do item (no Azure DevOps, também os passos
para reproduzir, os critérios de aceite, o item pai e os filhos), e a tarefa guarda a origem, que
aparece no cartão do quadro e na tela da tarefa. O conteúdo do item foi escrito por outras pessoas e
vai para o prompt: cada comentário é cortado em 4000 caracteres. A tarefa se vincula a um item só:
escolher outro item troca o texto do anterior no mesmo lugar (se ele não foi editado), desvincular
tira o texto do item, e o vínculo volta ao reabrir o Delegar com o texto ainda no rascunho. Se as
instruções citarem um item que não é o vinculado (texto editado ou projeto trocado), o Delegar avisa.

A janela de ferramentas **Work items** (à direita, fechada no começo; `Alt+5` ou o botão na faixa)
mostra os itens do projeto escolhido (o da tela de projeto aberta, se houver) agrupados pela coluna do
board, ou pelo estado nas issues. Os botões **Atribuídos a mim** e **Sprint atual** (só com time
configurado) trocam os filtros da configuração só na janela, e a escolha fica em `av.workItems`. Cada
item mostra um selo com quantas tarefas saíram dele e o estado (rodando, se alguma está ativa; senão
o da mais recente), atualizado ao vivo. Clicar abre o detalhe: descrição, pai e filhos (clicáveis),
comentários recentes e as tarefas do item; **Delegar** abre o Delegar com o projeto e o item já
escolhidos (o botão também aparece ao passar o mouse na lista). O botão de atualizar consulta a CLI de
novo, sem a cópia de um minuto do daemon.

Numa tarefa parada que saiu de uma issue ou work item, **Comentar na issue** (ou **no work item**)
abre o resultado da tarefa (mensagem final, branch e custo) num campo editável e publica como
comentário pelo `gh issue comment` ou `az boards work-item update --discussion`, com o seu login.

As integrações ficam em `crates/core/src/integrations.rs`, atrás da trait `Integration` (listar,
ler e comentar). Abrir PRs fica para depois.

### code-index

O code-index (projeto `database-index`) é um índice de código e documentação que roda num servidor
próprio. Com ele configurado, o agent-vision mostra na visão de cada projeto o que o índice sabe do
repositório e dá às tarefas as ferramentas de busca dele.

- **Login:** o mesmo do `code-index login`. O daemon lê `CODE_INDEX_URL`/`CODE_INDEX_TOKEN` ou
  `~/.config/code-index/credentials.toml` (`CODE_INDEX_CREDENTIALS` muda o caminho), com a regra da
  CLI do code-index: o token do arquivo só vale para o servidor gravado com ele. O daemon não guarda
  token; em **Configurações → Integrações → code-index** ficam só o liga/desliga e uma URL opcional,
  com **Testar conexão** (dono do token e scopes). O token só vai no header `Authorization` das
  chamadas do daemon e nunca chega ao app nem às CLIs.
- **Visão do projeto:** o projeto é ligado ao repo do índice pelo remote do git. A seção mostra o
  resumo do repo (cartão), dono no DDD, camada e linguagem, o commit indexado comparado ao seu HEAD,
  **Por onde começar** (os arquivos mais chamados; clicar abre o Delegar com a referência),
  documentação ligada, **Quem usa** (repos dependentes, com a versão que usam; os que também são
  projetos seus viram link), **Bibliotecas internas desatualizadas** e vulnerabilidades do
  Dependency-Track. Cada bloco tem uma ação: **Delegar correção** (vulnerabilidades), **Delegar
  atualização** (libs internas atrás da última versão) e **Delegar nos dependentes** (uma tarefa por
  projeto local que usa este repo, numa worktree própria, com as libs dele no prompt). O daemon guarda
  a consulta por 5 minutos; **Atualizar** pede de novo.
- **Ferramentas nas tarefas:** um preset com **Consulta o code-index** faz as tarefas dele receberem,
  pelo MCP do daemon (`/mcp/{tarefa}`), as ferramentas do MCP do code-index (`search_code`,
  `find_symbol`, `find_callers`, `impact`, `read_file_lines`...). O daemon repassa cada chamada com o
  token. Vale para Claude Code e Codex; o Oh My Pi ainda não recebe (a extensão dele só tem as
  ferramentas de orquestração). Uma tarefa que só lê recebe as ferramentas de leitura, mas nunca as de
  delegação, nem chamando pelo nome.
- **Ajuda:** a janela de ferramentas **Ajuda** (botão **Perguntar ao assistente** na faixa da direita,
  `Alt+3` ou a paleta)
  abre um chat com o preset **Assistente code-index**: Claude Code (`sonnet`), só leitura, sem
  delegação e com teto de US$ 1 por conversa. Ele responde perguntas sobre o código e a documentação
  citando `repo/caminho:linha`. O preset vem pronto num banco novo e, num banco existente, é criado na
  primeira pergunta; dá para editá-lo como qualquer preset (o botão procura pelo nome). O projeto é
  opcional: **Sem projeto (só o code-index)** roda a conversa numa pasta vazia do assistente (`help`, ao
  lado do banco), e escolher um projeto deixa ele ler também os arquivos desse projeto. Sem escolha
  salva, o painel sugere o projeto da tela atual. A conversa é uma tarefa `chat` como as do painel
  inferior e continua aberta ao reabrir a janela. Ela começa flutuando no canto inferior direito, onde
  redimensiona pela alça do canto superior esquerdo (setas também; duplo clique volta ao tamanho
  padrão) e guarda o tamanho; **Encaixar**, no menu ⋮, a põe na posição dela como as outras janelas.
  **Configurações → Geral → Janela de ajuda** esconde a janela.

Sem o code-index configurado, a seção da visão do projeto não aparece, e o assistente só responde com
um projeto escolhido, lendo os arquivos dele.

## Presets de agent

Um preset é um agent já configurado para um papel: nome, descrição de quando usar, CLI, modelo,
esforço, autonomia, se roda em worktree própria, instruções, para quais presets pode delegar e
um teto de custo. Ficam no banco do daemon e são editados no app, no botão **Presets de agent**
do cabeçalho. Um banco novo já vem com cinco exemplos editáveis: Tech lead, Implementador,
Revisor, Investigador e Assistente code-index. No diálogo, **Duplicar** cria uma cópia editável do preset aberto e **Usar agora** abre o Delegar com ele escolhido.

Onde usar:

- **No app**: o campo **Preset ou função** do diálogo de delegar. Escolher um preset preenche
  agent, modelo, esforço, autonomia e worktree, que ainda podem ser ajustados antes de enviar.
  Digitar outro texto vale como função livre, sem preset.
- **Na CLI**: `av run <preset> "..."`. As opções da linha de comando (`-m`, `-e`, `-a`, `-w`)
  ganham do preset.
- **Por outro agent**: `list_agents` mostra os presets com a descrição, e `delegate` aceita
  `{preset, prompt}`.

Como funciona:

- A tarefa copia do preset o nome (como função), as instruções, a lista de para quem pode delegar
  e o teto de custo. Editar ou apagar o preset depois não muda as tarefas já criadas.
- As instruções vão como texto de sistema no Claude Code e no Oh My Pi. O Codex não tem opção
  para isso, então elas abrem o primeiro prompt.
- **Pode delegar para**: com a lista vazia, as tarefas do preset não recebem as ferramentas de
  delegação. Com presets marcados, só delegam para eles. Uma tarefa sem preset continua livre
  para delegar a qualquer preset ou agent.
- **Consulta o code-index**: as tarefas do preset recebem as ferramentas de busca do code-index pelo
  MCP do daemon (ver [code-index](#code-index)). Um banco novo também traz o **Assistente code-index**,
  usado pelo botão de ajuda.
- **Teto de custo**: vale por tarefa, somando os turnos. O Claude Code (`--max-budget-usd`) e o
  Oh My Pi (`--max-cost`) recebem o que ainda resta; o Codex não tem opção equivalente. Atingido
  o teto, a tarefa não aceita novas mensagens.
- O nome é único, sem diferenciar maiúsculas, e não pode ser o de um agent (`claude`, `codex`,
  `omp`).

## Modelos de tarefa

Um modelo guarda um envio que se repete (rodar os testes, revisar o último commit): prompt, agent
ou preset, modelo, esforço, autonomia, worktree e projeto. Em **Delegar tarefa**, **Salvar como
modelo** grava o formulário com um nome (o mesmo nome substitui o modelo), e **Usar modelo**
preenche o formulário a partir de um modelo para ajustar antes de enviar. Na paleta de comandos
(`Ctrl+K`), **Rodar "…"** envia o modelo com um clique, no projeto dele ou, se ele não fixar um,
no último projeto usado; **Modelos de tarefa** lista, roda e exclui. Os modelos ficam no banco do
daemon (tabela `templates`). Um preset apagado depois de salvar o modelo deixa de ser usado. O prompt de um modelo pode ter variáveis `{{nome}}` (ex.: `Revise {{arquivo}}`): ao rodar, o app pede os valores antes de enviar.

## Serviços

Como a janela Services/Run do IntelliJ: por projeto, você cadastra configurações de execução (um
comando qualquer, como `mvn spring-boot:run` ou `pnpm dev`) e o daemon roda cada uma como dono do
processo, guarda o log e deixa os clientes acompanharem ao vivo.

- A configuração `{name, command, cwd, env, env_file?, health_url?, prepare?}` fica no banco (tabela
  `services`); o nome é único no projeto, sem diferenciar maiúsculas. `cwd` e `env_file` são
  relativos à pasta do projeto (vazio é a raiz) e não podem sair dela, nem por link. `health_url`, se houver,
  precisa ser `http(s)://` em host local (`localhost`, `127.0.0.1` ou `[::1]`, sem usuário nem senha).
  Remover o projeto apaga os serviços dele (e para os que rodam).
- O comando roda num PTY (o log mantém as cores) por `$SHELL -lc "<comando>"`, para carregar o PATH,
  sdkman etc. O ambiente é o do daemon mais o `env_file` (`NOME=valor` por linha, `export` opcional,
  linhas em branco e `#` ignoradas, aspas em volta do valor removidas), com o `env` da configuração
  por cima. O perfil do shell de login ainda pode sobrescrever uma variável.
- **Preparação** (`prepare: {command, cwd, every_start}`, como o "Before launch" do IntelliJ), por
  exemplo `mvn -q generate-sources`: roda antes do comando, no mesmo PTY (a saída fica no mesmo log),
  com o mesmo ambiente e na própria pasta (relativa ao projeto, com as regras do `cwd`). Se falhar, o
  serviço fica `exited` com o código dela e o comando não roda. `every_start` (padrão `true`) roda a
  cada start; desligado, só roda enquanto não houver uma preparação bem-sucedida do mesmo comando e
  pasta desde que o daemon subiu. Parar durante a preparação para tudo (é o mesmo grupo de
  processos). Por dentro, o processo é `/bin/sh -c` com um roteiro fixo que recebe o shell, a pasta e
  os dois comandos como argumentos (nada do usuário é colado no roteiro): roda `$SHELL -lc
  "<preparação>"` na pasta dela e, se deu certo, troca a si mesmo por `$SHELL -lc "<comando>"`.
  `POST /services/{id}/prepare` roda só a preparação.
- No máximo um processo por configuração. Estados: `stopped`, `preparing` (rodando a preparação),
  `starting`, `running`, `ready`, `stopping` e `exited` (saiu sozinho, com `exit_code`). `starting`
  vira `running` quando o processo segue vivo 1 s depois do fim da preparação (ou do start).
- **Saúde:** com `health_url`, o daemon consulta o endereço a cada `AV_SERVICE_HEALTH_SECS` enquanto
  há processo. Resposta 2xx deixa o serviço `ready`; outra resposta, erro ou demora acima de 2 s o
  devolve a `running`. A URL é conferida de novo antes de cada consulta, o daemon não segue
  redirecionamento nem usa proxy, `localhost` vai sempre para `127.0.0.1` e o corpo é ignorado: ele
  nunca consulta endereços fora da máquina. Sem `health_url`, nada disso acontece.
- **Porta:** o daemon lê a saída do serviço (sem as cores, juntando linhas partidas) e procura as
  marcas dos perfis de linguagem, como `Tomcat started on port 8080` ou `Netty started on port(s):
  8080`. A porta achada aparece em `port` enquanto há processo.
- **Perfis de linguagem:** o que depende da linguagem fica num perfil (hoje **Java/Spring Boot** e
  **Java/Maven**): sugestões de serviço, marcas de porta, formato de stack trace (com os pacotes das
  bibliotecas conhecidas), formatos das linhas de log e URL de saúde sugerida.
- **Sugestões:** `GET /projects/{id}/services/suggestions` lê os arquivos de build do projeto e
  sugere serviços, sem salvar nem rodar nada. Spring Boot: `pom.xml` com `spring-boot-maven-plugin`
  (fora do `<pluginManagement>`) sugere `./mvnw spring-boot:run` (com o wrapper mais perto, como
  `../mvnw`) ou `mvn spring-boot:run`, um por módulo, com a pasta do módulo; `build.gradle(.kts)` com o
  plugin `org.springframework.boot` sugere `./gradlew bootRun` ou `gradle bootRun`; `.run/*.run.xml` do
  IntelliJ (Spring Boot, Application e Maven) vira sugestão quando dá para traduzir com segurança
  (perfis, classe principal e metas conhecidas; variáveis de ambiente e argumentos de VM ficam de
  fora). Com o Actuator, a URL de saúde sugerida é `http://localhost:<server.port>/actuator/health`
  (porta de `application.properties`/`.yml`, ou 8080). O comando é sempre montado pelo daemon,
  nunca copiado de um arquivo; a busca vai até 4 pastas abaixo da raiz, ignora pastas ocultas e de
  build (`target`, `build`, `node_modules`...) e lê no máximo 200 arquivos de até 256 KiB. Serviços
  já cadastrados (mesmo comando e pasta) não voltam como sugestão.
- **Java/Maven sem Spring Boot:** um módulo `jar` (ou sem `packaging`) sem o `spring-boot-maven-plugin`
  e com uma classe `public static void main(String` em `src/main/java` (até 8 pastas de pacote; lê
  primeiro as classes terminadas em `Application`, `Server`, `Main` ou `App`, e até 25 arquivos por
  módulo). Com `maven-assembly-plugin` `jar-with-dependencies` e classe principal no manifesto, sugere
  `mvn -q package -DskipTests && java -jar "$(ls -t <saída>/*-jar-with-dependencies.jar | head -n 1)"`,
  com a saída (`outputDirectory`) resolvida pelas propriedades do `pom.xml` e dos pais (ou procurada
  em `target/` na hora). Sem assembly, sugere `mvn -q compile dependency:build-classpath … && java -cp
  "target/classes:$(cat target/av-classpath.txt)" <classe>` (uma JVM própria, sem depender da
  configuração do `exec-maven-plugin`); com mais de uma classe empatada, uma sugestão por classe (até
  3), preferindo a que chama `SpringApplication.run` ou tem nome preferido. O wrapper (`./mvnw`,
  `../../mvnw`) vale como no Spring Boot.
  - **JDK:** a versão vem de `maven.compiler.release`/`source`/`target` ou `java.version`, no módulo
    ou nos pais dentro do projeto. Se o JDK do ambiente do daemon (`JAVA_HOME` ou o `java` do `PATH`)
    não for dessa versão e houver um instalado que seja, a sugestão traz `JAVA_HOME` nas variáveis e o
    comando usa `"$JAVA_HOME/bin/java"`; sem nenhum, vem com um aviso (`warning: {kind:
    "jdk_missing", required, found}`). A versão de cada JDK vem do arquivo `release` dele, sem rodar
    nada, em `/usr/lib/jvm`, `/usr/lib64/jvm`, `/Library/Java/JavaVirtualMachines`,
    `~/.sdkman/candidates/java`, `~/.jdks`, `~/.asdf/installs/java`, nas pastas de `~/.local/share` e
    nas de `AV_JDK_DIRS`.
  - **Preparação sugerida:** `mvn -q generate-sources` na pasta do `pom.xml` mais perto, acima do
    módulo, que tenha execução de plugin na fase `generate-sources` e não seja pai dele (uma raiz que
    só gera artefatos, por exemplo); um módulo com pasta `src-gen` sem esse `pom.xml` usa o mais alto
    acima dele.
- Parar manda `SIGTERM` ao grupo de processos inteiro (a JVM filha do Maven também) e `SIGKILL` se
  ainda houver processo depois de `AV_SERVICE_STOP_SECS`. Desligar o daemon para todos.
- O estado de execução fica só na memória: depois de reiniciar o daemon todo serviço volta parado,
  e nada sobe sozinho. Cada start começa um log novo (o scrollback é zerado).

No app, a janela de ferramentas **Serviços** (embaixo, fechada no começo; `Alt+4` ou o botão na faixa)
lista os serviços agrupados por projeto, com o estado (ponto colorido e texto; **Pronto** quando a
saúde responde), o tempo no ar, a memória e a CPU do grupo de processos, o PID e o código de saída da
última execução. Quando o serviço
anuncia a porta no log, a linha mostra `:8080`, que abre `http://localhost:8080` no navegador do
sistema. Cada linha tem **Rodar**/**Parar** e **Reiniciar** (desligados
nos estados intermediários, `starting` e `stopping`) e, no menu ⋮, **Editar** e **Apagar** (que pede
confirmação e avisa quando o serviço está rodando). À direita, o log ao vivo do serviço escolhido, no
mesmo terminal dos outros: dá para digitar nele, e `Ctrl+C` vai para o processo. Um serviço que ainda
não rodou desde que o daemon subiu mostra um aviso no lugar do log; depois de um start ou restart, o
log se reconecta à execução nova. **Preparando** tem cor própria e conta como processo vivo (parar e
reiniciar valem); o menu ⋮ tem **Rodar só a preparação** para quem tem preparação. O **+** do cabeçalho
cria um serviço no projeto do serviço escolhido (ou no da tela de projeto aberta; senão no primeiro), e
o **+** de cada grupo, no projeto do grupo. O diálogo tem projeto, nome, comando, pasta, variáveis de
ambiente e, em **Mais opções** (que abre sozinha quando há valor), arquivo `.env`, URL de saúde e a
preparação. As sugestões do projeto aparecem no topo (nome, comando, preparação, arquivo de origem e
aviso, se houver), e a primeira já vem aplicada, com a indicação de onde veio; escolher outra repreenche
só o que você não editou, e trocar de projeto recarrega as sugestões. Sem sugestão, o nome do projeto
vem como nome. Nada é salvo nem executado sem o **Salvar**; o aviso de campo obrigatório só aparece
depois de tentar salvar e diz qual falta. Nas variáveis, os valores ficam mascarados (o olho de cada
linha mostra) e **Colar lista** aceita pares `NOME=valor` separados por `;` (o formato do IntelliJ) ou
um por linha, com `export` opcional: mostra quantas foram reconhecidas e quais nomes ficaram de fora
antes de aplicar, e nome repetido substitui. Numa linha só, o `;` só separa antes de um nome em
MAIÚSCULAS seguido de `=` (uma URL JDBC como `jdbc:sqlserver://h:1433;databaseName=x` fica inteira);
com quebras de linha, só elas separam. Colar uma lista no nome de uma variável faz o mesmo. As
variáveis ficam em texto puro no banco do daemon: para segredos, use o arquivo `.env`. Sem serviços, a
janela mostra as sugestões de um projeto: escolher uma abre o diálogo preenchido. No log, linhas de stack
trace como `at com.loja.Pedido.salvar(Pedido.java:42)` viram link: clicar abre o arquivo do projeto
(preferindo `src/main/java`) no editor da visão do projeto, na linha; classe de biblioteca não abre
nada. O app colore o log que chega sem cor (o daemon guarda e repassa os bytes originais): nível
(`ERROR`/`FATAL` em vermelho e negrito, `WARN` em amarelo e negrito, `INFO` em verde, `DEBUG`/`TRACE`
apagados), data, contexto, thread e PID apagados, logger em ciano e a mensagem na cor normal (em
vermelho nas linhas de `ERROR`). As linhas seguintes herdam o nível: a exceção e o `Caused by:` em
destaque, os frames do projeto na cor normal e os de biblioteca (JDK, Spring, Apache... ou sem arquivo)
e o `... N more` apagados. Os formatos vêm dos perfis (no Java: `NÍVEL (contexto) [thread] Logger -
mensagem`, `tempo [thread] NÍVEL logger - mensagem` e o padrão do Spring Boot), com um reconhecimento
genérico do nível no começo da linha para as outras linguagens. Só entram cores ANSI básicas, que seguem
a paleta do tema do terminal; linha que já vem colorida, ou com `\r` e outros controles, fica como está.
O botão **Log compacto** acima do log (ou a ação de mesmo nome, sem tecla padrão) esconde a thread e o
contexto vazio e encurta os UUIDs do contexto para 8 caracteres, sem cortar mensagem nem stack trace;
ligar ou desligar refaz o log a partir do que o daemon guarda. As duas opções ficam em **Configurações →
Aparência** (cores ligadas e compacto desligado por padrão). `Ctrl+F` com o foco na janela (ou a lupa
acima do log) abre a busca no log: `Enter` e
`Shift+Enter` vão para a próxima e a anterior, a contagem aparece ao lado e `Esc` fecha. Recusas do daemon (pasta ou `.env`
inválidos, serviço já rodando) aparecem acima do log com a mensagem dele. Com o foco na janela,
`Shift+F10` roda, `Ctrl+F2` para e `Ctrl+F5` reinicia o serviço escolhido (mudam em **Configurações →
Atalhos**, onde também dá para pôr uma tecla em **Rodar só a preparação**, que vem sem). O app com o daemon embutido para os serviços ao fechar: o aviso de fechamento conta os
serviços com processo, e o app espera até `AV_SERVICE_STOP_SECS` (mais 5 s de folga) para eles saírem.

## Orquestração entre agents

Uma tarefa pode delegar subtarefas a outros agents. Toda tarefa com autonomia `edit` ou `full`
recebe as ferramentas abaixo; quem roda em `read-only` não recebe.

| Ferramenta    | O que faz                                                                  |
| ------------- | -------------------------------------------------------------------------- |
| `list_agents` | presets liberados para a tarefa e agents instalados, com modelos e esforços já conhecidos |
| `delegate`    | cria uma subtarefa `{preset?, agent?, prompt, role?, model?, effort?, autonomy?, isolated?}` e devolve o id; precisa de `preset` ou `agent` |
| `wait`        | espera subtarefas terminarem `{ids?, timeout_seconds?}` (padrão 120 s, máximo 300 s) |
| `result`      | resposta final da subtarefa e, se isolada, o diff da worktree              |
| `send`        | manda uma nova instrução para uma subtarefa parada                         |
| `cancel`      | cancela uma subtarefa em execução                                          |
| `merge`       | leva o trabalho de uma subtarefa isolada para a pasta de quem delegou       |
| `discard`     | apaga a worktree e a branch de uma subtarefa isolada                       |

Regras:

- A subtarefa roda na pasta de quem delegou e nunca com autonomia maior.
- Subtarefas que podem escrever rodam numa worktree própria quando a pasta é um repositório git;
  fora de um repositório, rodam na própria pasta.
- Um agent só enxerga e controla as subtarefas que ele mesmo delegou.
- Cancelar uma tarefa cancela as subtarefas dela. Apagar uma tarefa apaga as subtarefas junto,
  e é recusado enquanto alguma ainda roda.
- Limites por árvore (a tarefa do usuário e tudo o que saiu dela): 2 níveis de subtarefas,
  4 rodando ao mesmo tempo e, opcionalmente, um teto de custo. Veja [Ambiente](#ambiente).

O agent recebe as ferramentas de formas diferentes em cada CLI:

| CLI         | Como recebe                                                                          |
| ----------- | ------------------------------------------------------------------------------------ |
| Claude Code | servidor MCP `agent_vision` por `--mcp-config`, liberado com `--allowedTools`          |
| Codex       | servidor MCP `agent_vision` por `-c mcp_servers.agent_vision.*`, com aprovação automática |
| Oh My Pi    | extensão gerada pelo daemon (`--extension`), com as ferramentas prefixadas por `av_`    |

O servidor MCP fica no próprio daemon, em `http://127.0.0.1:7317/mcp/{id da tarefa}`
(Streamable HTTP, sem sessão). No app, a tela da tarefa lista as subtarefas e o custo somado;
em `av ps`, as subtarefas aparecem com `↳`.

### Arquivos da tarefa

Na tela da tarefa, o painel **Arquivos** já vem aberto (em Configurações → Tarefas dá para
fazê-lo começar fechado) e o botão ao lado dos detalhes abre e fecha. O painel fica ao lado da
conversa quando há largura e abaixo dela quando não há; arraste a divisória para mudar o tamanho,
que fica guardado. **Nesta tarefa** mostra o diff entre a
worktree e o commit de partida, com atualização enquanto o painel está aberto. Em **Todos**,
expanda a árvore para abrir um arquivo. Tarefas sem worktree abrem na pasta compartilhada e não
atribuem as mudanças dessa pasta ao agent.

Escolher um arquivo abre uma aba no editor, que divide a área central com a conversa, com
divisória ajustável. Por padrão os dois ficam lado a lado (a conversa à esquerda, o editor junto do
painel de arquivos) e voltam a empilhar quando a janela fica estreita; em Configurações → Tarefas →
**Editor e conversa** dá para escolher **Empilhados** (editor em cima, conversa embaixo).

O editor é o Monaco, o mesmo do VS Code, com realce
de sintaxe, busca, minimapa e as cores do tema do app; ele só é carregado quando o primeiro
arquivo abre. Um arquivo alterado abre no diff lado a lado (original à esquerda, atual à direita,
editável); arquivos novos abrem direto para editar. **Editar** e **Ver diff** alternam entre os
dois, e cada aba guarda o rascunho e o histórico de desfazer até ser fechada. **Pedir ao agent**
(na barra da aba, no menu de contexto do editor ou com `Ctrl+Shift+A`, `⌘⇧A` no macOS) abre o
**Delegar tarefa** no projeto do arquivo, com o prompt já começado: o caminho e as linhas
(`` Em `src/app.ts:L10-L20`: ``, relativo à pasta do projeto mesmo numa worktree), o trecho
selecionado num bloco de código e uma linha vazia para o pedido. Sem seleção vai a linha do
cursor; trechos acima de 200 linhas são cortados, com aviso no próprio prompt.

No Linux e macOS, o editor abre arquivos de texto UTF-8 de até 256 KiB. Use **Salvar arquivo**
ou `Ctrl+S` (`⌘S` no macOS). Se o arquivo tiver mudado no disco, o editor mostra a versão atual
para comparar com sua edição antes de uma nova tentativa. **Referenciar no chat** insere o
caminho e, quando houver uma seleção no editor, o intervalo de linhas na próxima mensagem.

As abas abertas, os rascunhos não salvos e a mensagem ainda não enviada de cada tarefa (e de cada
projeto, nas sessões locais) ficam guardados no navegador (`av.workspace`) e voltam ao reabrir o app.
Se o arquivo mudou no disco enquanto isso (um agent editou), o editor mostra a versão do disco antes de
deixar salvar, como no conflito ao salvar. Rascunho nunca sai por idade: acima de 40 tarefas, saem
primeiro as que não têm rascunho, e um rascunho grande demais (mais de 1 milhão de caracteres, ou além
de 3 milhões no total) fica só na memória, marcado com ○ na aba em vez de ●. Fechar a aba de um arquivo
com alterações por salvar pergunta antes (Salvar, Descartar ou Cancelar). No app desktop, fechar a
janela pergunta antes só quando há algo a perder: rascunhos que ficaram só na memória ou tarefas
rodando no daemon embutido (o que sobe com o app e termina com ele); com o daemon de fora (`av daemon`),
as tarefas continuam e o app fecha direto.

## API

Base: `http://127.0.0.1:7317/api`

| Método | Rota                       | Descrição                                   |
| ------ | -------------------------- | ------------------------------------------- |
| GET    | `/health`                  | status do daemon; `formats` e `unknown_lines` contam as linhas de log das CLIs que nenhum parser reconheceu; `terminals` e `services` contam terminais abertos e serviços com processo |
| GET    | `/system`                  | como o daemon está rodando: versão, endereço, PID, executável, início, banco, pasta de worktrees, endpoint MCP, limites de orquestração, validade do cache do GitHub em `limits.github_status_secs` e `formats` (linhas de log lidas e desconhecidas por agent e origem) |
| GET    | `/usage`                   | memória (RSS) e CPU do daemon e de cada serviço com processo (soma do grupo de processos), medidas no pedido; ver [Consumo de memória e CPU](#consumo-de-memória-e-cpu) |
| GET    | `/agents`                  | CLIs suportadas e se estão instaladas       |
| GET    | `/agents/{kind}/models?refresh=&cached=` | modelos da CLI: `{id, name, description, provider, default, efforts, default_effort}`. Guardados por 10 min; `refresh=true` consulta de novo, `cached=true` não abre a CLI |
| GET    | `/agents/{kind}/version?refresh=` | primeira linha de `<cli> --version` (guardada por 10 min), ou erro explicando por que a CLI não respondeu |
| GET    | `/tasks?limit=&before=`    | tarefas (mais recentes primeiro); `before` é o id da última da página anterior. Filtros abaixo |
| GET    | `/tasks/export.csv?sep=`   | as tarefas do filtro (os mesmos de `/tasks`, até 5000) em CSV com BOM; `sep` é `,` ou `;` (com vírgula decimal) |
| GET    | `/tasks/counts`            | quantidade por status, mais `review` (concluídas aguardando merge, já contadas em `completed`). Aceita os filtros, exceto `status` e `review` |
| GET/POST | `/webhook`               | webhook de fim de tarefa `{enabled, url, format: json\|text, completed, failed, cancelled, review, subtasks, projects, labels}` (`projects`: pastas; `labels`: etiquetas; vazios valem tudo) |
| POST   | `/webhook/test`            | manda um aviso de exemplo com a configuração enviada, sem salvar |
| GET/POST | `/code-index`            | integração com o code-index: `{settings: {enabled, url}, connection: {url, url_origin, token_origin, credentials_file, insecure, problem}}` (nunca o token); o POST salva `settings` |
| POST   | `/code-index/test`         | confere a conexão com a configuração enviada, sem salvar → `{url, subject, scopes, can_read}` |
| POST   | `/code-index/assistant`    | `{preset, cwd}`: o preset **Assistente code-index** (o existente, pelo nome, ou um novo) e a pasta das conversas sem projeto (`help` ao lado do banco, criada aqui) |
| GET    | `/projects/{id}/code-index?refresh=` | o que o code-index sabe do repo do projeto: `status` `disabled`, `not_configured`, `no_remote`, `not_indexed` ou `indexed` (com `repo`, `local`, `central_files`, `docs`, `used_by`, `outdated`, `vulnerabilities`, `partial`...). Guardado por 5 min; `refresh=true` consulta de novo |
| GET    | `/config/export`           | presets, modelos e configurações dos projetos num JSON portátil `{version, presets, templates, projects}` |
| POST   | `/config/import`           | importa um JSON desses (cria ou atualiza pelo nome) → `{presets_created, presets_updated, templates_created, templates_updated, warnings}` |
| GET    | `/worktrees`               | worktrees abertas `{open: [{task, size_bytes, size_partial}], orphans: [pasta]}` |
| GET    | `/tasks/activity`          | `[{id, last_event_at}]` das tarefas com a CLI aberta agora |
| POST   | `/tasks/wait`              | `{ids, timeout_secs}` (até 300 s): segura a resposta até as tarefas pararem e devolve o estado delas |
| GET/PUT | `/prompts/favorites`      | prompts favoritos do Delegar (lista de textos; o PUT troca a lista inteira, sem repetidos, até 50) |
| GET/PUT | `/label-rules`            | regras de etiqueta automática `[{label, prompt_contains?, project?, agent?}]` (o PUT troca a lista inteira, até 50, cada uma com pelo menos uma condição) |
| POST   | `/tasks/preview`           | mesmo corpo de `POST /tasks`, sem criar nada: `{instructions, role, cwd, program, args, stdin, labels}` |
| POST   | `/tasks/cancel-all`        | cancela as tarefas ativas do usuário `{project?}` (com subtarefas) → `{cancelled}` |
| POST   | `/tasks/prune`             | apaga tarefas do usuário encerradas há mais de `days` dias, com subtarefas, eventos e worktrees `{days, include_review?, dry_run?}` → `{tasks, subtasks, skipped, dry_run}` |
| GET/POST | `/templates`             | modelos de tarefa; cria `{name, agent, prompt, project_id?, preset_id?, role?, model?, effort?, autonomy?, isolated?}` |
| PUT/DELETE | `/templates/{id}`      | substitui ou apaga um modelo                |
| POST   | `/templates/{id}/run`      | envia uma tarefa a partir do modelo `{project_id?, vars?}` (`vars` preenche os `{{nome}}` do prompt) (sem projeto, usa o do modelo) |
| POST   | `/templates/{id}/duplicate` | cria uma cópia do modelo com nome livre ("<nome> (cópia)", "(cópia 2)"...) e a devolve |
| GET    | `/search?q=&limit=&project=` | busca de texto (FTS5, sem diferenciar acentos, prefixo por palavra) nos prompts, funções, resultados e na conversa: `[{task, hits: [{seq, kind, snippet}]}]`, com o que casou entre `\u0002` e `\u0003` |
| GET    | `/stats/presets?days=30`   | `[{preset_id, tasks, failed, cost_usd}]` das tarefas enviadas com cada preset (aparece na lista de presets) |
| GET    | `/stats/tools?days=&source=` | ferramentas mais chamadas por agent no período `[{agent, tool, calls, tasks}]`; `source` como em `/stats/usage` (nas sessões, `tasks` conta sessões) |
| GET    | `/stats/hours?days=&tz_offset=&source=` | atividade por dia da semana (0 = domingo) e hora local `[{weekday, hour, count}]`: tarefas criadas naquela hora e/ou sessões locais com uso nela (`source` como em `/stats/usage`) |
| GET    | `/stats/top-tasks?days=&tz_offset=&limit=` | as tarefas que mais custaram no período (gasto + equivalente em API), da mais cara; `limit` padrão 5, máximo 50 |
| GET    | `/stats/estimate?agent=&model=&preset_id=&project=` | custo e duração típicos das tarefas parecidas já terminadas (últimos 90 dias, até 200): `{basis, samples, cost_p50, cost_p90, duration_p50_s, duration_p90_s, success_rate}`. Relaxa o critério (`basis`) de `preset` para `model` (agent + modelo) e `agent` enquanto houver menos de 3 tarefas. Exige `agent` ou `preset_id` |
| GET    | `/stats/usage?days=&tz_offset=&source=` | uso agregado por dia (no fuso do cliente, minutos em relação ao UTC), agent, modelo e pasta: `{day, agent, model, cwd, tasks, failed, cost_usd, duration_s, tokens_in, tokens_out, api_equivalent_usd, estimated_usd, source}` (`estimated_usd`: parte de `cost_usd` calculada pelo preço do modelo). `days` padrão 30, máximo 366. `source`: `tasks` (padrão), `sessions` (sessões locais; `tasks` conta sessões) ou `all` |
| POST   | `/tasks`                   | delega `{agent, prompt, cwd, role?, model?, effort?, autonomy?, isolated?, source?, preset_id?, after?, start_at?, repeat_daily?, auto_retry?, review_with?, criteria?}`; com `preset_id`, a função, as instruções e os limites vêm do preset; com `after`, só começa quando aquela tarefa concluir (e é cancelada se ela falhar); com `start_at` (RFC 3339, até 31 dias), espera o horário, e `repeat_daily` agenda a próxima para o dia seguinte |
| GET    | `/tasks/{id}`              | detalhes                                    |
| POST   | `/tasks/{id}/source/comment` | comenta `{body}` na issue/work item de onde a tarefa saiu (`gh`/`az`) |
| POST   | `/tasks/{id}/open-editor`, `/projects/{id}/open-editor` | abre a pasta (ou a worktree) no editor `AV_EDITOR` |
| POST   | `/tasks/{id}/annotate`     | fixa/desafixa, anota e etiqueta a tarefa `{pinned?, notes?, labels?}` (as anotações não vão para o agent; `labels` substitui a lista, normalizada) |
| GET    | `/labels`                  | etiquetas em uso, das mais usadas às menos: `[{label, count}]` |
| DELETE | `/tasks/{id}`              | apaga a tarefa, as subtarefas e os eventos (409 se alguma roda) |
| GET    | `/tasks/{id}/export?tools=&thinking=` | a conversa em Markdown (`text/markdown`, anexo `tarefa-<id>.md`): metadados, mensagens, ferramentas (padrão sim) e raciocínio (padrão não) |
| POST   | `/sessions/{agent}/{id}/continue` | continua uma sessão local (de um projeto cadastrado) como tarefa do daemon `{prompt, autonomy?, model?, effort?, role?, chat?}` (`chat: true` vira chat do painel), retomando a sessão no primeiro turno |
| GET    | `/tasks/{id}/tree`         | a tarefa do usuário e todas as subtarefas delegadas a partir dela (`parent_id`, `root_id`) |
| GET    | `/tasks/{id}/events?after=`| eventos normalizados; `?tail=N` traz só os últimos N |
| POST   | `/tasks/{id}/cancel`       | cancela a tarefa e as subtarefas (SIGTERM no grupo, SIGKILL após 5s) |
| POST   | `/tasks/{id}/start-now`    | tarefa na fila começa já, sem esperar horário, tarefa anterior, pausa ou vaga (204) |
| POST   | `/tasks/{id}/retry`        | reenvia como nova tarefa                    |
| POST   | `/tasks/{id}/messages`     | continua a conversa `{text}` (409 se rodando) |
| GET    | `/tasks/{id}/review`       | diff da worktree da tarefa: arquivos, patch e branch de destino |
| GET    | `/tasks/{id}/patch`        | o diff inteiro da worktree (ou do merge) em formato unificado, como anexo `.patch` |
| GET    | `/tasks/{id}/files?path=`  | lista uma pasta da tarefa como `{entries: [{name, directory}], truncated}`; caminho vazio lista a raiz |
| GET    | `/tasks/{id}/file?path=`   | lê um arquivo existente como `{text, revision}` |
| PUT    | `/tasks/{id}/file?path=`   | salva `{text, revision}`, retorna a nova versão (409 se o arquivo mudou) |
| GET    | `/tasks/{id}/base?path=`   | texto do arquivo no commit de partida da worktree (`null` se não existia), para o diff do editor |
| POST   | `/tasks/{id}/worktree/merge` | mescla na branch atual do projeto e remove a worktree (409 em conflito) |
| POST   | `/tasks/{id}/worktree/discard` | apaga a worktree e a branch da tarefa |
| GET    | `/presets`                 | presets de agent                            |
| POST   | `/presets`                 | cria `{name, agent, description?, model?, effort?, autonomy?, isolated?, instructions?, delegates_to?, max_cost_usd?}` (409 se o nome já existe) |
| PUT    | `/presets/{id}`            | substitui o preset, com o mesmo corpo       |
| DELETE | `/presets/{id}`            | apaga o preset e o tira de quem delegava para ele |
| POST   | `/presets/{id}/duplicate`  | cria uma cópia do preset com nome livre ("<nome> (cópia)", "(cópia 2)"...) e a devolve |
| GET    | `/projects`                | projetos cadastrados                        |
| POST   | `/projects`                | cadastra `{path, name?}` (409 se já existe) |
| PUT    | `/projects/{id}`           | muda `{name?, instructions?, defaults?}` (`defaults`: `{agent?, preset_id?, autonomy?, isolated?}`); as instruções vão para toda tarefa nova do projeto |
| DELETE | `/projects/{id}`           | remove o projeto da lista                   |
| GET    | `/projects/{id}/git`       | branch, último commit, mudanças locais e distância do upstream (`null` fora de um repositório) |
| GET    | `/github/status?refresh=true` | `[{project, git, github}]` apenas dos projetos cadastrados com remote GitHub. `git` traz o estado local e `github` traz o estado remoto. `refresh=true` força só a consulta remota. O estado local segue o cache do git |
| GET    | `/projects/{id}/base?path=` | texto do arquivo no HEAD do projeto (`null` se não existia) |
| GET    | `/sessions`                | sessões locais das CLIs dentro dos projetos cadastrados: `{sessions, unreadable}`; `task_id` é a tarefa do av dona da sessão (a sessão da tarefa ou uma descendente dela), ou `null` |
| GET    | `/sessions/search?q=&limit=` | busca de texto nas sessões locais dos projetos cadastrados (títulos, mensagens e nomes de ferramentas; sem diferenciar maiúsculas e acentos, todas as palavras): `[{session, snippets}]`, mais recentes primeiro, com até 3 trechos e o que casou entre `\u0002` e `\u0003`. `limit` padrão 30, máximo 200 |
| GET    | `/sessions/{agent}/{id}`   | conversa de uma sessão local (mensagens, raciocínio e ferramentas) |
| GET    | `/sessions/stats`          | estatísticas das sessões locais já indexadas: modelos, tokens, custo (informado ou estimado), equivalente em API, plano, mensagens, ferramentas e erros |
| GET    | `/sessions/{agent}/{id}/stats` | as mesmas estatísticas de uma sessão; 404 se ainda não foi indexada |
| GET    | `/sessions/active?minutes=` | sessões cujo arquivo mudou nos últimos N minutos (padrão 5), com o último modelo (`model`), o começo (`started_at`) e até 5 linhas recentes (`recent`: `kind` `user`/`agent`/`tool`/`error`, `text` curto, `at`) lidas do fim do arquivo, `task_id` como em `/sessions` e `children`: as sessões filhas (subagents) mexidas na mesma janela, até 12, cada uma com `id`, `title`, `last_event_at`, `model`, `started_at` e `recent`; uma filha mexida mantém a mãe na lista, e o `last_event_at` da mãe é o mais recente entre ela e as filhas |
| POST   | `/sessions/scan`           | indexa as sessões locais agora: `{files, updated}` |
| GET    | `/sessions/{agent}/{id}/info` | dados de uma sessão indexada no formato da lista, com `parent`: abre as sessões filhas (subagentes, teammates, workers), que `/sessions` não mostra; 404 se ainda não foi indexada |
| GET    | `/sessions/{agent}/{id}/comms` | comunicação da sessão: `{node, parents, children, messages}`. `parents`/`children` são ligações `{parent, child, kind, confidence, label, agent_type, prompt, created_at}`; `messages` traz `{id, from, from_name, to, to_name, body, content, status, confidence, handback, sent_at, delivered_at, read_at}`, com `status` `failed`/`sent`/`delivered`/`read` e `confidence` `exact`/`inferred`/`unresolved` |
| GET    | `/tasks/{id}/comms`        | a mesma visão para uma tarefa do av (pai e subtarefas da árvore de delegação) |
| GET    | `/comms/tree?agent=&id=` ou `?task=` | árvore inteira do nó (sobe até a raiz e desce pelos filhos): `{root, nodes: [{node, parent, label, depth}], messages, truncated}`, até 500 nós |
| GET    | `/comms/pending?days=`     | mensagens entre agents dos últimos N dias (padrão 7) que falharam, não chegaram ou chegaram e não foram lidas, da mais nova à mais velha (`status` `failed`, `sent` ou `delivered`) |
| GET    | `/projects/{id}/changes`   | diff da pasta do projeto contra o HEAD (com arquivos novos), no formato de `/tasks/{id}/review` (`null` fora de um repositório) |
| POST   | `/projects/{id}/pause`     | `{paused}`: pausado, as tarefas novas do usuário no projeto esperam na fila |
| GET    | `/projects/{id}/commits?limit=` | commits recentes da branch atual, cada um com a tarefa que o mesclou (`task`), ou `null` fora do git |
| GET    | `/projects/{id}/file-index` | caminhos dos arquivos do projeto para o `@arquivo` do prompt `{files, truncated}` (até 50 000) |
| GET    | `/projects/{id}/files?path=` | lista uma pasta do projeto, como `/tasks/{id}/files` |
| GET/PUT | `/projects/{id}/file?path=` | lê e salva um arquivo do projeto, como `/tasks/{id}/file` |
| GET    | `/projects/{id}/integrations` | fontes de itens do projeto: `[{provider, label, url, binary, available}]` |
| GET    | `/projects/{id}/work-items?provider=&q=&refresh=&mine=&sprint=` | issues/work items abertos (até 50) de `github` ou `azure_devops`; `q` busca no título ou pelo número; `mine` e `sprint` trocam, só nesta consulta, o "só atribuídos a mim" e o "só a sprint atual" da configuração (`sprint=true` sem time responde 400). Guardados por 1 min. 502 se a CLI falhar |
| GET    | `/projects/{id}/work-items/{item}?provider=` | um item com a descrição em texto, os 10 últimos comentários e, no Azure DevOps, o pai e os filhos |
| GET    | `/integrations`            | configuração das integrações e onde estão `gh` e `az` |
| POST   | `/integrations`            | salva a configuração (400 se inválida)      |
| POST   | `/integrations/test`       | testa `{provider, settings}` sem salvar: conta do `gh` ou quantos itens o board devolve |
| GET    | `/services`                | serviços de todos os projetos, como `/projects/{id}/services` |
| GET    | `/projects/{id}/services`  | serviços do projeto, por nome: configuração e estado de execução (formato abaixo) |
| POST   | `/projects/{id}/services`  | cria `{name, command, cwd?, env?, env_file?, health_url?, prepare?: {command, cwd?, every_start?}}` (201; 400 se inválido, 409 se o nome já existe no projeto) |
| GET    | `/services/{id}`           | um serviço                                  |
| PUT    | `/services/{id}`           | substitui a configuração, com o mesmo corpo; não reinicia (vale no próximo start) |
| DELETE | `/services/{id}`           | para o processo, se roda, e apaga o serviço (204) |
| POST   | `/services/{id}/start`     | roda o comando (409 se já roda; 400 se a pasta ou o `env_file` não existem ou saem do projeto) |
| POST   | `/services/{id}/stop`      | para pelo grupo de processos e espera sair; sem processo, só devolve o estado |
| POST   | `/services/{id}/restart`   | para (se roda) e roda de novo, com log novo |
| POST   | `/services/{id}/prepare`   | roda só a preparação e termina em `exited` com o código dela (409 se já roda; 400 se o serviço não tem preparação) |
| GET    | `/services/{id}/ws`        | WebSocket do log, no protocolo dos terminais (abaixo); 409 se o serviço ainda não rodou desde que o daemon subiu |
| GET    | `/projects/{id}/services/suggestions` | sugestões dos perfis de linguagem: `[{name, command, cwd, env, health_url?, prepare?, profile, source, warning?}]` (formato de criação mais o perfil, o arquivo de origem e um aviso, como `{"kind":"jdk_missing","required":17,"found":21}`); só sugere, nada é salvo |
| GET    | `/projects/{id}/resolve-source?profile=&symbol=&file=` | arquivo do projeto de uma linha de stack trace (`profile=java-spring&symbol=com.x.Pedido&file=Pedido.java`): `{"path": "api/src/main/java/com/x/Pedido.java"}`, ou 404 (não achado, como uma classe de biblioteca) |
| GET    | `/service-profiles`        | perfis de linguagem: `[{id, label, stack_frame: {pattern, library} \| null, log_lines}]`; `pattern` é uma expressão regular (sintaxe do JavaScript) com os grupos `symbol`, `file` e `line`, e `library` os prefixos de símbolo das bibliotecas conhecidas; `log_lines` são expressões regulares das linhas de log, com os grupos `level`, `context`, `thread`, `logger`, `message`, `time` e `pid` (nenhum obrigatório) |
| GET    | `/ws`                      | WebSocket com `task_updated`, `task_event`, `task_deleted`, `projects_changed`, `presets_changed`, `templates_changed`, `limits_updated`, `sessions_changed` e `services_changed` |

Em `GET /api/github/status`, `github` traz o ID do projeto (`project_id`), o nome do repositório
(`repo`, no formato `owner/name`), `url`, `default_branch`, o estado do CI (`ci`, com valores
`success`, `failure`, `pending` ou `none`), `ci_url` e `pushed_at` (último push). As contagens são
`open_prs`, `my_prs`, `my_prs_failing`, `review_requested` e `open_issues`. Falhas da consulta
remota aparecem em `github.error` no item correspondente. Sem `refresh=true`, a rota reaproveita
o estado remoto enquanto o cache estiver válido. Em caso de falha geral, o próximo `GET` pode
tentar a consulta de novo.

Um serviço nas respostas de `/services*` é a configuração mais o estado de execução:

```json
{
  "id": "…", "project_id": "…", "name": "API", "command": "mvn spring-boot:run", "cwd": "api",
  "env": { "SPRING_PROFILES_ACTIVE": "dev" }, "env_file": ".env", "health_url": "http://localhost:8080/actuator/health",
  "created_at": "2026-11-27T10:00:00Z", "updated_at": "2026-11-27T10:00:00Z",
  "status": "ready", "exit_code": null, "pid": 4242, "port": 8080, "started_at": "2026-11-27T10:05:00Z"
}
```

`env_file`, `health_url` e `prepare` somem quando vazios. `status` é `stopped`, `preparing`, `starting`, `running`, `ready`
(saúde respondendo 2xx), `stopping` ou `exited`; `exit_code` vem da última execução (`exited`, ou `stopped` depois de um stop; morte por
sinal aparece como `1`); `pid` (também o do grupo de processos) e `port` (anunciada no log) só existem
enquanto há processo;
`started_at` é o início da última execução neste daemon. Toda mudança de configuração ou de estado
manda `{"kind":"services_changed"}` no `/ws`, sem dados: o cliente relê a lista.

O WebSocket de um serviço e o de um terminal (`/terminals/{id}/ws`) falam o mesmo protocolo: ao
conectar, o daemon manda o log guardado (até 2 MiB) numa mensagem binária e depois a saída ao vivo;
binário do cliente vai para o PTY (Ctrl+C é `\x03`); texto é controle: o cliente manda
`{"type":"resize","cols":N,"rows":N}` e o daemon avisa `{"type":"exit","code":N}` quando a execução
acaba e fecha. Depois de um restart, o socket antigo recebe `exit`; conecte de novo para seguir a
execução nova. Se o cliente ficar para trás, o socket fecha e ele reconecta pelo log guardado.

Filtros de `/tasks` e `/tasks/counts`, todos opcionais:

- `project`: id de um projeto (sem as tarefas de projetos cadastrados dentro dele) ou `none` para
  as tarefas fora de todos os projetos.
- `agent`: `claude_code`, `codex` ou `omp`.
- `status`: `queued`, `running`, `completed`, `failed` ou `cancelled`.
- `review`: `true` só as concluídas com worktree aberta; `false` sem elas.
- `q`: trecho do prompt ou da função, sem diferenciar maiúsculas.
- `since`: data RFC 3339; esconde as tarefas paradas que terminaram antes (as ativas e as que
  aguardam revisão sempre aparecem).
- `label`: só as tarefas com esta etiqueta (normalizada como no `annotate`).
- `roots`: `true` só as tarefas principais (sem pai); `false` só as subtarefas.
- `source` + `source_ids`: só as tarefas que saíram destes itens (`github` ou `azure_devops`, ids
  separados por vírgula, até 200). Vão juntos.

### Consumo de memória e CPU

`GET /api/usage` mede na hora o daemon e os serviços com processo:

```json
{
  "daemon": { "rss_bytes": 131072000, "cpu_percent": 0.4 },
  "services": {
    "5b0c…": { "rss_bytes": 912261120, "cpu_percent": 37.2, "processes": 3 }
  },
  "sampled_at": "2026-11-27T12:00:00.123Z"
}
```

- `rss_bytes` é a memória residente; num serviço, a soma de **todos os processos do grupo** (o PID do
  serviço é também o grupo, então a JVM filha do Maven entra), e `processes` conta quantos são.
  `services` só traz os serviços com processo, pelo id.
- `cpu_percent` é a porcentagem de **um núcleo** (100 = um núcleo inteiro; passa de 100 com vários),
  pela diferença de tempo de CPU entre esta medição e a anterior dividida pelo tempo de relógio entre
  elas. Vem `null` na primeira medição, num serviço que acabou de subir ou reiniciar e em medições
  coladas demais (menos de 100 ms). A diferença é contada por processo: um filho que saiu entre duas
  medições não entra (a CPU nunca fica negativa) e um que nasceu entra com todo o tempo dele.
- Não há amostragem em segundo plano: o daemon só mede quando alguém pede, e o resultado vale por 2 s
  para os pedidos seguintes (refeito antes disso se um serviço subiu ou parou). Ninguém pedindo, nada é
  gasto.
- Linux lê `/proc/<pid>/stat`; macOS roda `/bin/ps -axo pid=,pgid=,rss=,time=`. Em outra plataforma
  os campos vêm `null`.
- Fica fora de `/services` e do aviso `services_changed`: o estado muda pouco e o consumo, o tempo todo.

O app pede a rota a cada 5 s só enquanto mostra o consumo (janela Serviços aberta ou mural ao vivo
com serviços rodando, e a aba **Sistema** das Configurações) e para com a aba do navegador em segundo
plano. **Configurações → Aparência → Mostrar o consumo dos serviços** (ligado por padrão) desliga a
memória e a CPU na janela Serviços e no mural, e o app deixa de pedir por elas; a aba Sistema
continua mostrando a do daemon.

### Segurança

O daemon dispara processos com acesso ao seu disco. Por isso:

- ouve só em `127.0.0.1` por padrão;
- rejeita `Host` que não seja local (proteção contra DNS rebinding);
- rejeita requisições de navegador com `Origin` fora da lista permitida (Vite dev e Tauri).
  Para adicionar origens, use `AV_ALLOWED_ORIGINS`.

## Configuração

No app, abra **Configurações** (engrenagem no cabeçalho) para escolher o idioma, o tema e os
padrões de agent, diretório de trabalho e autonomia para novas delegações. O idioma padrão
é inglês; também é possível escolher português brasileiro ou seguir o idioma do sistema
(idiomas não suportados usam inglês). As preferências só são aplicadas ao salvar e ficam no
armazenamento local do app ou navegador. Alterações feitas ao delegar uma tarefa não mudam
esses padrões. Autonomia total só pode ser escolhida por tarefa.

A aba **Sistema** é somente leitura. Ela mostra o estado do daemon (endereço, versão, processo,
banco e pasta de worktrees), o servidor MCP e os limites da orquestração, e o caminho de cada
CLI de agent que o daemon encontrou. Esses valores vêm das variáveis de ambiente abaixo.
**Cache do estado do GitHub (AV_GITHUB_STATUS_SECS)** mostra a validade em segundos informada
em `limits.github_status_secs` de `GET /api/system`.

A aba também mostra a saúde do daemon (`GET /api/health`): tarefas rodando e na fila, memória e CPU
do processo do daemon (`GET /api/usage`), tamanho do banco, clientes conectados e quantas atualizações clientes lentos perderam. Em **Ferramentas das
integrações** (`GET /api/system/tools`), o daemon roda de verdade o `gh` e o `az` e mostra se
estão instalados, a versão e a conta logada (no `az`, também a extensão `azure-devops`), e se
acha o editor do **Abrir no editor**. **Verificar de novo** repete a checagem.

**Formato dos logs** conta, por agent, as linhas JSON que o daemon leu desde que subiu, na saída das
tarefas e nos logs das sessões locais, e quantas nenhum parser reconheceu, com os tipos mais
frequentes. Os tipos que não trazem uso (títulos, anexos, estado da interface) ficam numa lista de
ignorados com o motivo de cada um (`session_stats.rs` e `adapters.rs`) e não entram na conta. Um
tipo novo aqui costuma ser mudança de formato da CLI, e o uso dela pode estar subcontado.

Quando um cliente fica para trás no WebSocket, o daemon manda `{"kind":"resync"}` com o último
evento gravado de cada tarefa ativa (`data.seqs`); o app relê listas e contagens e busca só os
eventos que faltam (`events?after=`), sem baixar as conversas de novo.

### Ambiente

| Variável              | Padrão                                       |
| --------------------- | -------------------------------------------- |
| `AV_ADDR`             | `127.0.0.1:7317`                             |
| `AV_DB`               | `~/.local/share/agent-vision/agent-vision.db` |
| `AV_ALLOWED_ORIGINS`  | (vazio; soma-se às origens padrão)           |
| `AV_WORKTREES`        | pasta `worktrees` ao lado do banco           |
| `AV_MAX_DEPTH`        | `2` níveis de subtarefas abaixo da tarefa do usuário |
| `AV_MAX_SUBTASKS`     | `4` subtarefas rodando ao mesmo tempo, por árvore |
| `AV_MAX_TREE_COST`    | (vazio; teto em dólares do custo somado da árvore para continuar delegando) |
| `AV_MAX_RUNNING`      | (vazio = sem limite; tarefas do usuário rodando ao mesmo tempo por projeto, as demais esperam na fila em ordem de envio) |
| `AV_MAX_DAILY_COST`   | (vazio = sem teto; em dólares: recusa novos envios do usuário quando as tarefas criadas nas últimas 24 h já custaram isso. Aparece em **Sistema** e numa barra na tela **Uso**) |
| `AV_RETRY_DELAY`      | `10` (segundos de espera antes de uma tentativa automática, vezes o número da tentativa) |
| `AV_EDITOR`           | `code` (programa e argumentos do **Abrir no editor**, ex. `zed`, `code -n`, `idea`) |
| `AV_CLAUDE_HOMES` | pastas das contas do Claude Code, separadas por `:`, além da principal (`CLAUDE_CONFIG_DIR` ou `~/.claude`, a que as tarefas usam). Sem a variável, o daemon acha `~/.claude` e `~/.claude-*` que têm a pasta `projects` |
| `AV_LIMITS_DIR` | `limits` ao lado do banco (onde o statusline do Claude Code deixa os limites de cada conta, em `claude_code/<conta>.json`) |
| `AV_SESSION_SCAN_SECS` | `60` (intervalo da indexação das sessões locais, em segundos; `0` desliga) |
| `AV_SESSION_WATCH_SECS` | `3` (intervalo do laço que relê só as sessões locais mexidas nos últimos 10 min, para a tela da sessão, a lista e o mural acompanharem ao vivo; `0` desliga) |
| `AV_SERVICE_STOP_SECS` | `10` (segundos entre o `SIGTERM` e o `SIGKILL` ao parar um serviço; aparece em `service_stop_secs` de `GET /api/system`) |
| `AV_SERVICE_HEALTH_SECS` | `5` (segundos entre consultas à `health_url` de um serviço rodando; mínimo 1; aparece em `service_health_secs` de `GET /api/system`) |
| `AV_JDK_DIRS` | vazio (pastas extras, separadas por `:`, onde as sugestões de serviço procuram JDKs; cada uma pode ser um JDK ou uma pasta de JDKs; somam-se a `/usr/lib/jvm`, `~/.sdkman/candidates/java`, `~/.jdks`, `~/.local/share/*` e afins; aparece em `jdk_dirs` de `GET /api/system`) |
| `AV_PRUNE_DAYS`       | (vazio = desligado; apaga sozinho, ao subir e depois uma vez por dia, as tarefas do usuário encerradas há mais desses dias, com subtarefas e worktrees; as que aguardam revisão ficam) |
| `AV_RESUME_INTERRUPTED` | (vazio = desligado; `1`/`true` continua sozinho, ao subir, as tarefas do usuário que um reinício do daemon interrompeu, pela sessão da CLI) |
| `AV_CLAUDE_BIN`       | `claude` no PATH                             |
| `AV_CODEX_BIN`        | `codex` no PATH                              |
| `AV_OMP_BIN`          | `omp` no PATH                                |
| `AV_GH_BIN`           | `gh` no PATH (integração com o GitHub)       |
| `AV_GITHUB_STATUS_SECS` | `180` (validade do cache remoto do GitHub, em segundos). Com `0`, o daemon não guarda o resultado remoto entre consultas. Requisições simultâneas ainda podem compartilhar uma consulta em andamento |
| `AV_AZ_BIN`           | `az` no PATH (integração com o Azure DevOps) |
| `CODE_INDEX_URL`, `CODE_INDEX_TOKEN` | (vazio; servidor e token do code-index, que vencem o arquivo do `code-index login`) |
| `CODE_INDEX_CREDENTIALS` | `$XDG_CONFIG_HOME/code-index/credentials.toml` (o arquivo do `code-index login`) |
| `VITE_AV_ADDR` (UI)   | `127.0.0.1:7317`                             |

## Desenvolvimento

```sh
cargo test                 # core (adapters + manager com CLI falsa) e daemon
cargo clippy --all-targets
cd app && pnpm test        # transcript, conexão do chat e teste de agent da UI
cd app && pnpm build       # typecheck + build do frontend
```

`cargo build` na raiz ignora o crate Tauri (`default-members`); use
`cargo build -p agent-vision-app` ou `pnpm tauri build` para o app.

Os tipos do TypeScript em `app/src/bindings/` saem dos tipos Rust do core (ts-rs) e são regravados pelo
`cargo test`. Depois de mudar um tipo que a API devolve, rode `cargo test -p av-core export_bindings` e
commite o arquivo gerado; o CI falha se ele ficar diferente.
