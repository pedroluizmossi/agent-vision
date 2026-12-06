# 0034. Bots genéricos, vínculos reutilizáveis e agendamentos

- **Data:** 2026-12-06
- **Estado:** aceita (amplia a [0033](0033-bot-de-documentacao.md))

## Contexto

O bot de documentação da [decisão 0033](0033-bot-de-documentacao.md) nasceu centrado num PR: o usuário colava
o endereço em **Analisar PR**, e todo o resto (pedido, parecer, lacunas) girava em torno dele. Funciona para
um caso, mas o que se quer é ter **vários bots, cada um com um trabalho**: um que revisa documentação, outro
que revisa PRs, outro que faz um relatório toda segunda. Cada bot deveria ser cadastrado uma vez e depois
agir sozinho, pelo que acontece nos projetos ou pelo relógio, sem o usuário apertar um botão por evento.

Três coisas estavam presas dentro do bot de documentação e servem a mais gente:

- os **vínculos** entre projetos (quem pode ler e editar o quê) eram uma lista dentro de cada bot, e dois
  bots sobre os mesmos projetos repetiam a mesma configuração;
- não havia **agenda** de verdade no app: só `start_at` com `repeat_daily` numa tarefa;
- bots e presets não tinham **rosto**: numa lista de vinte presets, todos são o mesmo ícone.

## Decisão

**Um bot é um agent com identidade, missão, alcance e gatilhos.**

- **Identidade:** nome, descrição e avatar.
- **Missão:** instruções que valem em toda execução, por cima do preset do bot (o agent, o modelo e o esforço)
  e das instruções do projeto (`prepare_spec`, como qualquer tarefa).
- **Alcance:** os vínculos que ele usa e o projeto da casa, onde as execuções rodam.
- **Gatilhos:**
  - **Pedido direto**, sempre disponível: o usuário pede, de qualquer lugar do app.
  - **Eventos de PR** nos projetos de origem dos vínculos: aberto, commit novo, mesclado.
  - **Agendamentos.**

**Cada gatilho de evento escolhe uma ação**, e a revisão de documentação da 0033 vira uma delas:

- **Rodar**: abre uma tarefa do bot com o pedido do gatilho, que aceita variáveis do PR.
- **Revisão de documentação**: abre ou atualiza o pedido do PR e faz o parecer conferido.

Todas as regras da 0033 continuam: quem diz onde procurar é o vínculo, o parecer é conferido e publicar é
clique do usuário.

**A execução de um bot é uma tarefa comum.**

- Ela passa por `submit` e `prepare_spec` e leva `meta` `bot.id`, `bot.name` e `bot.source` (e `schedule.id`
  quando veio da agenda).
- Por isso aparece no quadro, na Atividade, no Uso e nas notificações sem nada novo, e a lista de execuções
  de um bot é uma consulta por `meta`.
- Execução sem o usuário na frente (evento, agenda) usa `Autonomy::unattended` do preset.
- Bot pausado só aceita pedido direto.

**Eventos de PR não disparam pelo passado.**

- Ligar um gatilho num repositório com trinta PRs abertos não abre trinta tarefas: a primeira volta da vigia
  só registra o que já existia.
- O que já foi visto (PR e head SHA, por gatilho) fica gravado, para um reinício não disparar de novo.
- A tarefa leva um `client_ref` tirado de bot, gatilho, PR e commit, então a mesma combinação abre uma tarefa só.

**Vínculo é cadastro próprio, reutilizado.**

- Um vínculo diz "mudanças públicas em A podem afetar B" e quanto o bot pode fazer em B: ler, propor ou editar,
  com o teto de autonomia e a política de publicação.
- O bot guarda só os ids dos vínculos.
- Mudar um vínculo vale para todos os bots que o usam, e apagar um vínculo em uso é recusado (`link_in_use`)
  com os nomes dos bots.
- Os vínculos que estavam dentro dos bots migram para a tabela com o mesmo id, para as lacunas e os pedidos
  continuarem apontando para eles.

**Agendamento é do app, não do bot.**

- Um agendamento tem nome, recorrência e alvo, que é um bot (com o pedido) ou uma tarefa comum (projeto,
  preset e pedido).
- Recorrências:
  - uma vez;
  - a cada N minutos, com mínimo de 15;
  - diário na hora local, com os dias da semana;
  - mensal, nos dias 1 a 28.
- O cálculo da próxima data é puro e testado, inclusive no horário de verão: a hora que não existe pula para a
  próxima válida, e a hora repetida vale a primeira.
- O daemon confere a cada 15 segundos (`AV_SCHEDULES=0` desliga).
- Com **Recuperar atrasadas** (`catch_up`), a hora que passou com o daemon desligado roda uma vez na volta.
- Com **Pular se ainda roda** (`skip_if_running`), que é o padrão, uma execução não começa em cima da anterior.
- A tela mostra as próximas cinco datas enquanto o usuário edita, para a recorrência nunca ser adivinhada.

**Bots e presets têm avatar:**

- uma arte embutida no app;
- um ícone com uma cor da paleta;
- ou uma imagem enviada (PNG, JPEG ou WebP até 1 MiB, conferida pelos bytes), guardada em `<dados>/avatars`.

Sem avatar, o app sorteia uma arte pelo nome, sempre a mesma.

## Consequências

- O bot de documentação vira um **modelo** na tela de novo bot, com os gatilhos de PR apontando para a revisão
  de documentação. Bots antigos continuam acompanhando os pedidos abertos e ganham esses gatilhos desligados,
  para o usuário ligar.
- Toda automação (bot ou agenda) gera tarefas, com o custo e o andamento onde o usuário já olha. A contrapartida
  é que um gatilho mal configurado gasta do plano: por isso a primeira volta não dispara, o agendamento pula
  quando a anterior ainda roda e o intervalo mínimo é de 15 minutos.
- Eventos de PR dependem do `gh` e só funcionam com GitHub, como na 0033. Outros eventos (work item novo,
  tarefa que falhou) entram como novas variantes de `TriggerEvent`, sem mudar o resto.
- Entraram assim `task_failed` (uma tarefa de usuário falhou num projeto que o bot alcança, vista pelo barramento) e
  `work_item_added` (item novo visto pela vigia dos work items), só com a ação `run`, uma vez por tarefa ou item e
  nunca pela tarefa de um bot ou subtarefa. A cadeia de reenvios abre uma investigação só, e o item só dispara se foi
  criado depois de o gatilho ligar. Toda execução por evento conta num teto por bot e por hora
  (`AV_BOT_RUNS_PER_HOUR`, padrão 10).
- **Pedido com tarefa mãe** (issue #57): o pedido direto ao bot pode vir de uma tarefa ou conversa (`parent_id` em
  `POST /api/bots/{id}/run`, que o `@bot` da conversa usa, e `ask_bot` no MCP das tarefas, além do terminal). A
  execução nasce como subtarefa da mãe e passa pela entrega da [0022](0022-entrega-de-subtarefas.md): o resultado
  volta para quem pediu. A autonomia é a menor entre a que a execução teria e a da mãe (`ask` conta como `edit`, e a
  mãe só leitura deixa a execução só leitura), e o pedido conta nos limites da árvore (`AV_MAX_DEPTH`,
  `AV_MAX_TREE_TASKS`, custo máximo), mas não no teto por hora, que continua só dos eventos. Por ser subtarefa e
  execução de bot, ela nunca dispara `task_failed`. Antes disso as tarefas não recebiam `list_bots`/`ask_bot`, porque
  a execução não herdava o teto de quem pedia. Sem projeto escolhido, ela roda no projeto da mãe quando o bot o
  alcança; o pedido pode levar as últimas mensagens da mãe (`context`) e continuar uma execução anterior do mesmo bot
  pedida pela mesma mãe (`continue_id`), na mesma sessão.
- `repeat_daily` das tarefas continua valendo; agendamentos novos usam a tela de Agendamentos.
- A imagem enviada como avatar não vai no bundle de configuração: ao importar sem o arquivo, o preset fica
  sem avatar e o app usa a arte sorteada.
