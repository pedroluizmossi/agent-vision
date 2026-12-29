# 0030. Perguntas, plano, "enviar agora" e imagens na conversa

- **Estado:** aceita
- **Data:** 2026-12-05
- A mensagem passou a entrar no turno sozinha na [0073](0073-mensagem-entra-no-turno.md).
- No Antigravity, "enviar agora" e as perguntas mudaram na [0057](0057-hub-do-antigravity.md).
- O Codex também pergunta no meio do turno desde 2026-12-28, pelo mesmo cartão: o daemon liga o recurso
  `default_mode_request_user_input`, ainda em desenvolvimento na CLI, e responde o pedido `item/tool/requestUserInput`.

## Contexto

Com a sessão viva do Claude Code ([0028](0028-sessao-viva-do-claude-code.md)) o daemon fala com a CLI nos dois
sentidos, e o canal de pedidos (`can_use_tool`) já serve às aprovações do `ask`. O Claude Desktop, lido com o REA,
usa o mesmo protocolo para mais quatro coisas que a conversa do agent-vision não tinha: as perguntas de múltipla
escolha do agent, o plano à vista, mandar uma mensagem da fila no meio do turno e mandar a imagem do usuário dentro
da mensagem. A 0028 deixou essas quatro "fora desta decisão" até a conferência com a CLI real.

As sondas com o Claude Code 2.1.337 (Haiku) mostraram:

- O `AskUserQuestion` só existe com `--permission-prompt-tool stdio` (funciona em `acceptEdits` e `plan`). O pedido
  chega como `can_use_tool` com as perguntas em `input`; a resposta é `{behavior: "allow", updatedInput:
  {questions, answers: {"<pergunta>": "<resposta>"}}}`, e o resultado da ferramenta devolve as respostas ao modelo.
- A mensagem do usuário aceita blocos `image` em base64 como a API.
- Uma mensagem escrita no meio do turno fica `queued`; o `interrupt` com `send_now: true` e o `message_uuid` dela
  responde `{still_queued: [uuid], send_now: "delivering"}`, a põe no turno em andamento (com `command_lifecycle`
  próprio e sem novo `system/init`) e manda o comando em primeiro plano para o segundo plano. O `result` lista os
  dois `uuid`.
- O `TaskCreate`/`TaskUpdate` (o plano dos modelos novos) só aparece com `CLAUDE_CODE_ENABLE_TODO_TOOLS=1`.

## Decisão

### Perguntas do agent

- **Toda tarefa do usuário que alguém pode responder abre a sessão viva com `--permission-prompt-tool stdio`:**
  sem pai, sem revisão, sem agenda e sem repetição, e não em `dontAsk`. O `AskUserQuestion` sempre vai ao usuário;
  o pedido de outra ferramenta só vai com `ask`, e fora dele o `Actor` o nega na hora, como a CLI fazia sem o canal.
  O resto (subtarefas, revisões, agendadas, repetições, modo por turno) segue sem o canal, e a pergunta é negada
  pela CLI: a subtarefa pergunta pelo fim do turno ([0026](0026-subtarefa-pergunta-e-avisa-quem-delegou.md)).
- **A pergunta é um pedido de permissão:** o mesmo `permission_request`, a mesma espera (`WaitReason::Permission`,
  o prazo parado, `AV_PERMISSION_TIMEOUT_SECS`), o mesmo fim garantido. A resposta ganha `answers`, conferidas no
  `Actor`: toda pergunta respondida, nenhuma desconhecida, nenhuma vazia, até 2000 caracteres. Elas vão à CLI em
  `updatedInput.answers` e ficam no `permission_decision`. Negar é "pular": o modelo recebe que o usuário preferiu
  não responder, ou o texto que ele escreveu.
- **O app mostra um cartão no lugar do campo**, como as aprovações: opções de uma ou de várias escolhas, "Outra
  resposta", Enviar e Pular.

### Plano à vista

- O daemon liga o `TaskCreate`/`TaskUpdate` (`AV_CLAUDE_PLAN_TOOLS`, padrão ligado). O adapter do Codex traduz o
  `todo_list` para o evento novo `EventKind::Plan`, com a lista inteira.
- **O plano sai do log, no app** (`lib/plan.ts`): a última foto do `TodoWrite` ou do `plan`, ou a soma dos
  `TaskCreate` (casados pelo "Task #N" do resultado) e `TaskUpdate`. O adapter não guarda estado entre turnos para
  isso, e conversas antigas também mostram o plano.
- **Ligar a ferramenta não basta** (2026-12-25): em 76 conversas do Claude Code nenhuma teve plano, porque a CLI a deixa
  atrás do `ToolSearch`. O texto de sistema agora pede o plano em trabalho com várias etapas, nas quatro CLIs
  (`Adapter::plan_tool`, `AV_AGENT_PLAN`), e o Codex recebe `tools.update_plan.enabled=true`.
- **No Claude Code, o plano sai da `update_plan` do agent-vision** (2026-12-25), sempre carregada (`anthropic/alwaysLoad`),
  como o Claude Desktop faz: a lista inteira numa chamada e um `advance` por passo, junto de outra ferramenta. O daemon só
  confere o pedido, e o app monta a lista do log; o passo final fecha com o turno, e o plano de um subagent não conta. O
  `TaskCreate` fica para a tarefa sem o MCP do daemon. Numa tarefa de seis etapas (três rodadas, cache aquecido), o custo
  médio sem plano, com `TaskCreate` e com `update_plan` foi de US$ 0,23, 0,30 e 0,26 no Sonnet e 0,48, 0,60 e 0,49 no Opus.
- **O plano esquecido sai de cena sozinho** (2026-12-27): em 4 conversas do Claude Code, 6 de 11 planos ficaram abertos
  depois de um turno que acabou bem, porque o agent não marcou os passos. O app não sabe se foram feitos, então não os marca;
  ele muda a fase do plano (`planOf`). O primeiro turno que acaba bem o encerra (`ended`: faixa recolhida, sem passo em
  andamento), o segundo sem atualização o esconde (`stale`), e qualquer atualização o traz de volta. Falha, interrupção, pergunta
  aberta, subtarefa e segundo plano rodando não mudam a fase. Conta o que estava pendente **no fim de cada turno**, e não
  agora: senão a subtarefa de outro assunto traria de volta um plano velho. A orientação ao agent não mudou.
- **O plano dispensado fica na tarefa** (`Task.dismissed_plan`, campo do usuário gravado pelo `annotate`), e não no
  `localStorage`, para valer em qualquer janela. O valor é o id da mensagem em que a lista nasceu: o andamento o mantém, e uma
  lista com passo novo, ou aberta depois de um plano completo, ganha outro. Não vai na `meta`, que o reenvio copia: na
  tarefa nova o mesmo id poderia ser de outro plano.

### "Enviar agora" e a ordem da fila

- A fila continua do daemon. `move_queued` muda a posição; `send_queued_now` manda na hora com a tarefa parada
  (também depois de falha ou cancelamento: foi o usuário quem pediu) e, com um turno em andamento, põe a mensagem
  no começo da fila e marca o pedido (`Inner.send_now`).
- **Na sessão viva, o `Runner` a entrega no meio do turno** (`pull_now`): escreve a mensagem e manda
  `Control::SendNow`. É a única exceção à regra da 0028 de nunca escrever duas mensagens sem um `result` entre elas.
  A mensagem nova passa a ser a que o turno espera (`lt.mine`): se ela entrou no turno, o `result` a lista e a
  tarefa assenta uma vez; se a CLI fechou o turno antes de lê-la, ela abre o seguinte e o trabalho só assenta depois
  dele. Uma CLI que não conhece `send_now` só interrompe, e a mensagem abre o turno seguinte.
- Com um pedido de aprovação aberto, a mensagem espera a decisão (a interrupção o cancelaria); a que pede outra
  invocação sai no fim do turno. No modo por turno e no Antigravity, "enviar agora" só põe a mensagem na
  frente, e a fila diz que ela sai no fim. O Codex e o Oh My Pi entraram na [0052](0052-paridade-entre-as-clis.md).

### Imagens

- **A imagem do usuário vai na mensagem da sessão viva como bloco `image`**, quando é PNG, JPEG, GIF ou WebP, até
  3,75 MB (o base64 fica abaixo dos 5 MB por imagem da API) e até 12 MB somadas na mensagem (o eco cabe na linha que
  o daemon lê). O caminho fica no texto para o agent usar o arquivo. A que passa disso, o modo por turno e o Oh My Pi
  seguem pelo caminho, e a ferramenta de leitura da CLI a reduz.
- **As imagens que o usuário anexou abrem no visualizador** das imagens das ferramentas ([0029](0029-imagens-das-ferramentas.md)).
- **Imagem de fora na resposta do agent não carrega sozinha.** O Markdown da conversa troca a imagem `https` por
  um botão "Mostrar imagem de {host}"; com o clique, o app pede `GET /api/tasks/{id}/remote-image?url=`, e o daemon
  só baixa a URL que está numa mensagem do agent daquela tarefa, pelas regras do `remote_image` (endereço público,
  sem credencial, tipo pelos bytes). A rota fica fora da tabela de escopos. A CSP do app continua sem rede externa.

## Consequências

- Uma tarefa do usuário em `edit` ou `read_only` passa a abrir a sessão viva com o canal de pedidos; o
  comportamento das outras ferramentas não muda, porque o daemon nega na hora o que a CLI negaria.
- `PermissionDecision` ganha `answers` (vazio não serializa); eventos antigos continuam lendo.
- A conversa fica mais cara com imagem em bloco do que com o caminho só quando o agent não leria a imagem; em troca,
  o modelo a vê sem gastar uma chamada de ferramenta.
- A mensagem do "enviar agora" pode cortar um comando em primeiro plano para o segundo plano: a tarefa passa a
  esperá-lo como qualquer comando em segundo plano (0028).

## Alternativas consideradas

- **Pergunta por uma ferramenta MCP do daemon.** Funcionaria também no modo por turno, mas o modelo usa o
  `AskUserQuestion` por conta própria, e a CLI já entrega o pedido pelo canal que o daemon usa nas aprovações.
- **Plano guardado pelo adapter.** Exigiria estado entre turnos no adapter, que é sem estado por desenho, e não
  valeria para o log antigo.
- **"Enviar agora" interrompendo o turno e mandando a mensagem depois.** Perde o trabalho em andamento; o `send_now`
  o mantém.
- **Carregar a imagem de fora direto no app.** Afrouxaria a CSP e mandaria o IP e o navegador do usuário a um
  servidor que o agent escolheu.
