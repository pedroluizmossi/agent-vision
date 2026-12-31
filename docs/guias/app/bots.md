---
id: bots
title_en: Bots
category: automation
order: 10
icon: Bot
routes: ["/bots", "/bots/$botId", "/agents", "/links"]
---

# Bots

Um bot é um agent cadastrado uma vez, com nome e rosto, que você chama quando quiser ou que age sozinho quando
algo acontece nos projetos ou numa hora marcada. Um revisa o código do
PR, outro faz um relatório toda segunda às 9h. Toda execução de um bot é uma tarefa comum: aparece no quadro,
na Atividade, no Uso e nas notificações. As razões do desenho estão na
[decisão 0034](../../contribuir/decisoes/0034-bots-genericos-vinculos-e-agendamentos.md).

Um bot tem quatro partes:

| Parte | O que é |
| --- | --- |
| **Identidade** | nome, descrição e avatar (arte do app, ícone com cor ou imagem sua) |
| **Agent e missão** | o [agent](#agents) que roda (CLI, modelo, autonomia, comandos e ferramentas) e as instruções que valem em toda execução |
| **Alcance** | o projeto onde as execuções rodam e os [vínculos](#vínculos) com outros projetos |
| **Gatilhos** | o pedido direto, os [eventos](#eventos) (PR, tarefa que falhou, item novo, evento de plugin) e os [agendamentos](agendamentos.md) |

## A área de Bots

**Bots**, na barra do cabeçalho, tem três abas:

- **Bots**: os cartões dos bots, cada um com o agent com que roda (o nome leva à aba Agents), os gatilhos ligados
  e as últimas execuções.
- **Agents**: o cadastro dos agents (os [presets](../presets-e-modelos.md#presets-de-agent)), que antes era um
  diálogo do cabeçalho. O agent aberto fica na URL (`#/agents?preset=<id>`). Cada agent mostra **Bots com este
  agent** e **Criar bot com este agent**, que abre o assistente
  com ele já escolhido.
- **Vínculos**: os [vínculos](#vínculos) entre projetos.

Os agendamentos ficam na [Agenda](agendamentos.md), item próprio do cabeçalho, porque valem para o app inteiro (um
agendamento também abre tarefa comum, sem bot). O **Como funciona** da área de Bots mostra o fluxo em cinco
passos (agent, bot, vínculos, quando age, acompanhar), cada um com o atalho para o lugar.

### Agents

A tela do bot tem o bloco **Agent**, com o rosto, a CLI, o modelo, a autonomia e as
ferramentas de plugins do agent, e o atalho **Abrir em Agents**. Mudar o agent muda as próximas
execuções de todos os bots que o usam.

## Criar um bot

Em **Bots** (no cabeçalho), **Novo bot**. O assistente vai em passos:

1. **Ponto de partida**: escolha um modelo. O agent já escolhido, como o de **Criar bot com este agent**, continua.
   - **Revisor de PR**: cada PR aberto vira uma tarefa de revisão.
   - **Cuida do CI**: cada falha no CI de um PR vira uma investigação dos logs, e a correção [espera o seu clique](#pedidos-de-aprovação) para começar.
   - **Investigador de falhas**: cada tarefa que falha vira uma investigação da causa, sem editar. O reenvio ou a correção também espera o seu clique.
   - **Triagem de itens**: cada work item novo vira uma triagem (resumo, estimativa e próximo passo).
   - **Relatório diário**: um agendamento diário pede o relatório.
   - **Em branco**: você monta tudo.
2. **Identidade**: nome (único), descrição e avatar.
3. **Agent e missão**: o agent do bot (sem agent, a CLI padrão do app), a missão e o projeto onde o bot roda.
   Logo abaixo, um cartão resume o agent escolhido; **Editar agent** e **Novo agent** abrem o editor de agents por
   cima do assistente, sem perder o que já foi preenchido, e um agent novo salvo ali já vira o agent do bot. Um
   agent **Só leitura** não roda comandos como `git log`, `gh` ou testes, e o assistente avisa. A missão vai para
   toda execução, depois das instruções do agent e do projeto.
4. **Vínculos**: escolha os vínculos que o bot usa, ou crie um ali mesmo.
5. **Gatilhos**: escolha os [eventos](#eventos) e escreva o pedido de cada tarefa. Use `{{bot.name}}`,
   `{{project.name}}` e as variáveis do evento. No mesmo passo, crie os agendamentos do bot. Eles são criados junto com o bot: se um falhar, continua em
   rascunho para você ajustar e tentar de novo. O bot já criado continua na lista se você sair.
6. **Revisão**: o resumo, em frases, do que o bot vai fazer e quando.

## Pedir ao bot

Na tela do bot, **Pedir ao bot**, ou **Pedir ao bot…** na [paleta](atalhos-e-paleta.md). Escreva o pedido e,
se quiser, troque o projeto. A execução abre como tarefa, com o título `<bot>: <pedido>`, e você acompanha
como qualquer outra. O pedido direto funciona mesmo com o bot pausado.

Também de outros lugares:

- **Novo trabalho → Pedir a um bot…**, no cabeçalho: escolhe o bot (com o rosto de cada um) e, na tela de um
  projeto, já começa nele.
- No diálogo **Delegar tarefa**, **ou peça a um bot** leva o texto já escrito e o projeto para o pedido ao bot.
- Na visão do projeto, o bloco **Bots e agendamentos deste projeto** lista os bots que rodam ali ou o alcançam
  por vínculo e os agendamentos com alvo nele, com **Pedir** e **Novo agendamento** já apontados para o projeto.

### Na conversa: `@bot`

Na caixa de mensagem de uma conversa ou tarefa, o `@` lista os arquivos e as pastas do projeto e, numa seção à parte, os bots
(com o rosto de cada um). Escolher um bot põe `@<bot>` no começo da mensagem: ao enviar, o resto do texto vira o
pedido àquele bot, e não uma mensagem ao agent da conversa. A execução abre como subtarefa da conversa e, quando
termina, o resultado é entregue à conversa, que continua com ele num turno novo.

- **Onde roda:** no projeto da conversa, quando o bot o alcança (é a casa dele ou uma ponta de um vínculo); senão, no
  projeto da casa do bot.
- **Contexto:** com **Levar o contexto da conversa** marcado (o padrão), o pedido leva as últimas mensagens da
  conversa como referência, até 12 mensagens e 8.000 caracteres. Anexos não vão ao bot.
- **Cartão "Pedido ao <bot>":** cada pedido fica no histórico da conversa, no horário em que foi feito, com o
  andamento, o resumo do resultado, o link da tarefa e as ações: **Cancelar** enquanto roda, **Responder ao bot**
  quando para, e **Trazer as mudanças** ou **Descartar as mudanças** (pede confirmação) quando ele trabalhou numa worktree. O **×**
  esconde o cartão (o app lembra disso); a tarefa do bot e a entrega do resultado continuam.
- **Responder ao bot** continua a mesma execução, na mesma sessão do bot, em vez de abrir outra: o próximo
  `@<bot>` vai para ela (**Fazer um pedido novo** desfaz).
- **Na primeira mensagem** (chat novo e conversa do projeto): o `@` também lista os bots. Como o resultado só volta a
  uma conversa que já existe, ela abre com um aviso ao agent (o pedido é do bot, e ele só confirma que vai esperar) e o
  pedido vai ao bot logo em seguida, como subtarefa dela e sem contexto. Anexos não vão ao bot. Com **Assistente (sem projeto)** escolhido, o `@` não lista
  bots: a mensagem vai ao assistente.

A execução nunca roda com mais autonomia do que a conversa: numa conversa só leitura, o bot também só lê. Ela
conta nos limites de subtarefas da conversa (níveis e quantidade), como uma delegação.

### Pela CLI e pelos agents

- **CLI:** `av bot ls` lista os bots com o estado, `av bot run <bot> "pedido"` pede (`--project` troca o projeto,
  `--wait` acompanha até o fim) e `av bot runs <bot>` mostra as execuções. Os agendamentos ficam em
  `av schedule ls`, `av schedule run` (rodar agora) e `av schedule on|off`. Veja a [referência da CLI](../../referencia/cli.md).
- **Agents no terminal:** uma sessão do Claude Code, do Codex ou do Oh My Pi ligada ao agent-vision (`av mcp`) tem
  `list_bots` e `ask_bot`. A execução é o mesmo pedido direto, e a sessão a acompanha com `wait` e `result`. Ela é
  recusada se o bot roda com mais autonomia do que o teto dos terminais no projeto (ver
  [MCP](../../referencia/mcp.md#bots)).
- **Tarefas do agent-vision:** a tarefa que pode delegar também tem `list_bots` e `ask_bot`. A execução nasce como
  subtarefa dela, com a autonomia limitada pela dela, e o resultado chega a ela como o de uma delegação.

## Acompanhar

A tela do bot tem:

- **Visão geral**: a missão, os vínculos e os gatilhos e agendamentos escritos em frases, e os **Números** das
  últimas execuções: quantas, quantas deram certo entre as que terminaram, o custo médio e de onde vieram (conversa
  ou tarefa, terminal, agenda, evento ou pedido direto).
- **Execuções**: as tarefas do bot, das mais novas para as mais antigas, com a origem (pedido, agenda, PR, CI, tarefa
  que falhou ou item novo), o
  estado ao vivo e o custo. Clique para abrir a tarefa.
- **Histórico**: o que a vigia e você fizeram.

A lista de bots mostra, em cada cartão, o rosto e a descrição, se ele está pausado, quantas execuções estão
rodando, os gatilhos ligados em pílulas ("PR aberto", "Dias úteis às 09:00"), as últimas cinco
execuções como bolinhas na cor do estado (passe o mouse para ver o título e quando; clique para abrir a tarefa), a
última execução e o próximo agendamento.

No alto de **Bots**, **Vínculos** e **Agendamentos**, **Como funciona** resume o fluxo em quatro passos (criar o
bot, vincular projetos, escolher quando ele age e acompanhar), cada um com o botão que leva ao lugar. A ajuda vem
aberta enquanto não há bots; se você a abrir ou recolher, o app lembra.

Fora da tela do bot, a tarefa aberta por ele leva o rosto do bot: no cabeçalho da tarefa, um selo diz de onde veio
("Pedido a Revisor", "Agendamento Diário", "PR #42 aberto", "CI falhou no PR #42", "Tarefa que falhou", "Item novo #7", "Sentry: Alerta novo") e leva às execuções do bot ou aos agendamentos; o
painel de detalhes repete o bot e a origem; na barra de projetos, no quadro e no mural ao vivo, o avatar pequeno
aparece ao lado do agent. Em **Todas as tarefas**, o filtro **Aberta por** mostra só as de um bot (ou de qualquer
bot); ele aparece quando há tarefas de bot carregadas.

## Pedidos de aprovação

O que um bot não deve fazer sozinho vira um pedido, com o motivo e o texto inteiro do que vai sair. Ele aparece em
[**Aguardando você**](README.md#aguardando-você) e na tarefa do bot, e nada acontece antes de você clicar em **Aprovar**.

| O bot pode pedir para | Por exemplo |
| --- | --- |
| abrir uma tarefa | ele achou a causa da falha, e a correção é clara |
| reenviar uma tarefa que falhou | a falha era da rede, e rodar de novo basta |
| abrir ou atualizar um pull request, ou mesclar uma worktree | o trabalho dele está pronto |
| mandar uma mensagem a uma tarefa, ou cancelá-la | outra tarefa mexe no mesmo arquivo |

- **Onde:** só nos projetos que ele alcança, o da casa e as duas pontas dos vínculos.
- **O trabalho da própria execução** só pode ser publicado ou mesclado depois que ela para.
- **A sua resposta não abre outra execução do bot.** Ela fica no histórico, na tarefa dele. Se ele pediu para abrir uma tarefa, o resultado dela
  volta a ele.
- **Antes de responder:** no pedido de mesclar ou publicar, **Revisar** abre as mudanças. Se você já mesclou ou reenviou por outro lugar, o
  pedido sai da lista sozinho.
- **Limites:** um pedido vence em 7 dias, um igual ao que já espera é recusado, e cada bot tem no máximo 10 esperando você.

Para ele pedir algo, ou deixar de pedir, diga na missão: "se a correção for clara, peça para abrir uma tarefa com ela". A execução pedida por uma
conversa não faz pedidos, porque responde a ela. Com um agent **Só leitura**, o bot só pede se esse agent também usa plugins, conexões ou skills.
A decisão está no [ADR 0109](../../contribuir/decisoes/0109-o-bot-pede-e-voce-aprova-na-caixa.md).

## Eventos

| Evento | Quando dispara | Onde | Variáveis do pedido |
| --- | --- | --- | --- |
| **PR aberto** | um PR criado depois de o gatilho ser ligado | origens dos vínculos | `{{pull.url}}`, `{{pull.title}}`, `{{pull.number}}`, `{{pull.repo}}` |
| **Commit novo no PR** | o head do PR mudou | origens dos vínculos | as mesmas |
| **PR mesclado** | um PR acompanhado foi mesclado | origens dos vínculos | as mesmas |
| **CI falhou** | um check do último commit de um PR aberto falhou | origens dos vínculos | as mesmas e `{{pull.checks}}` |
| **CI passou** | todos os checks do último commit terminaram sem falha | origens dos vínculos | as mesmas e `{{pull.checks}}` |
| **Tarefa que falhou** | uma tarefa em andamento terminou com falha | casa e as duas pontas dos vínculos | `{{task.title}}`, `{{task.id}}`, `{{task.error}}` |
| **Evento de plugin** | um [plugin](../plugins.md) ligado avisa de algo, como um alerta novo | o projeto do evento, se o bot o alcança, ou a casa | `{{event.name}}`, `{{event.title}}`, `{{event.url}}`, `{{event.body}}` |
| **Item novo** | a vigia dos work items viu um item entrar num board | casa e as duas pontas dos vínculos | `{{item.title}}`, `{{item.url}}`, `{{item.id}}`, `{{item.provider}}` |

Todos aceitam também `{{bot.name}}` e `{{project.name}}`. Execuções por evento rodam sem ninguém olhando: a
autonomia é a menor entre a do preset, o teto de cada vínculo do bot e o teto do projeto, e nunca passa de **Pode
editar**. Cada bot abre no máximo 10 execuções por hora a partir de eventos (`AV_BOT_RUNS_PER_HOUR`); acima
disso o disparo fica no **Histórico** do bot com o motivo, e o PR é tentado de novo na volta seguinte. Texto que não é do bot (o título do PR, o título e o erro da tarefa, o título do item) entra no pedido
como dado, num bloco à parte, nunca como instrução: no lugar da variável fica só uma referência ao bloco.

**Rodar um workflow.** Em **O que faz**, o gatilho pode rodar um [workflow](workflows.md) no lugar de pedir ao bot. As entradas dele
aceitam as mesmas variáveis. O workflow roda no projeto do evento e não recebe a missão nem os vínculos. Se algum passo pede mais
acesso do que o bot tem sozinho, nada abre, e o **Histórico** diz o motivo. O teto por hora conta essas execuções, que aparecem em
**Execuções** com o selo **workflow**.

**Eventos de PR.** A vigia (`AV_BOT_PR_WATCH_SECS`, ver [Variáveis de ambiente](../../referencia/ambiente.md))
lista os PRs abertos dos projetos de origem dos vínculos de cada bot que tem um gatilho ligado. Ao ligar
um gatilho, os PRs que já estavam abertos **não** disparam: a primeira volta só registra o que existe. O que já foi
visto fica gravado, e reiniciar o daemon não repete nada. A mesma combinação de bot, gatilho, PR e commit abre uma
tarefa só. Precisa de um provedor de [pull requests](../../referencia/provedores.md#capacidades) ligado, como o [GitHub](../integracoes/github.md) ou o [Azure DevOps](../integracoes/azure-devops.md).

**CI de um PR.** Na mesma volta, a vigia lê os checks dos PRs em que o resultado ainda pode mudar, e o gatilho dispara uma vez por commit: a
primeira falha já conta, e o CI só passa com todos os checks prontos. O que já estava vermelho ao ligar o gatilho não dispara até vir um
commit novo. Se alguém reexecuta os checks no mesmo commit, o resultado novo vale por duas horas. Depois de três falhas seguidas do mesmo
PR, o gatilho para nele até o CI passar, para um bot que tenta consertar não gastar em laço; o **Histórico** avisa. A falha que passa ao
ser reexecutada não entra nessa conta. O nome e o endereço de cada check que falhou vão no pedido, como dado. Um login que não pode ler os
checks também é dito no **Histórico**.

**Tarefa que falhou.** O daemon acompanha as tarefas em andamento e dispara quando uma delas falha; a que já tinha
falhado antes (e que você fixa ou renomeia depois) não dispara, nem a interrompida pela parada do daemon. Com
tentativas automáticas, só a última falha dispara, e a cadeia de reenvios abre uma investigação só. Nunca
dispara pela tarefa aberta por um bot nem por uma subtarefa, para um bot não abrir outro em laço. Uma execução por
tarefa, no projeto dela. Só a ação **Rodar** vale.

**Item novo.** Vem da vigia dos work items (`AV_WORK_WATCH_SECS`), que lê os boards das fontes
dos projetos. A primeira leitura de um board depois de ligar o gatilho só registra o que existe, e o que o gatilho
viu fica gravado: dispara só o item criado depois disso (sem data de criação na fonte, o que ele nunca viu). Um item
antigo que volta à lista porque outros saíram não dispara. Uma execução por item, no projeto do board (a casa, se o
board é dela). Só a ação **Rodar** vale.

**Evento de plugin.** A opção aparece quando há um plugin ligado que declara eventos, e você escolhe qual. O plugin só avisa: quem
decide o que roda, onde e com que autonomia é o bot. O mesmo acontecimento abre uma execução só. Com o plugin desligado, o gatilho
fica como está e espera.

## Vínculos

Um vínculo diz "mudanças públicas no projeto de origem podem afetar o projeto de destino", e quanto um bot pode
fazer no destino. É um cadastro próprio, em **Bots → Vínculos**, e vários bots podem usar o mesmo vínculo.
Mudar um vínculo vale para todos os bots que o usam. Um vínculo em uso não pode ser apagado: o app diz quais
bots o usam.

| Campo | Para quê |
| --- | --- |
| **Nome** | opcional; sem nome, aparece como "origem → destino" |
| **Origem e destino** | projetos cadastrados; iguais quer dizer a documentação do próprio repositório |
| **Papel** | texto livre (`portal`, `sdk`, `readme`) que vai para o prompt e para a tela |
| **O que pode ler no destino** | padrões (`**`, `*`, `?`). Em branco, o bot não recebe restrição de caminhos |
| **Edição** | **Desligada**, **Propor** ou **Permitida**, como orientação ao bot |
| **Instruções** | vão para o bot quando ele trabalha com este vínculo |

Nas execuções genéricas, o bot recebe a lista dos projetos vinculados, com o caminho, o papel, o que pode ler e
se pode editar.

As execuções automáticas rodam com a autonomia do preset do bot, em geral **Total**. Um bot que reage a pull requests
ou issues lê texto escrito por outras pessoas, e esse texto pode tentar convencê-lo a rodar comandos na sua máquina.
Num repositório aberto ao público, dê ao bot um preset em **Somente leitura**. Um vínculo criado antes com teto de só
leitura continua valendo; o diálogo mostra **Passar para Total**.

## Pausar e apagar

**Pausar** faz o bot ignorar eventos e agendamentos; o pedido direto continua. Apagar um bot não apaga as
tarefas que ele abriu, e os agendamentos que apontavam para ele passam a falhar com o motivo, até você
mudar o alvo ou apagá-los. O selo dessas tarefas passa a levar a elas em **Todas as tarefas** (filtradas pelo bot), e a
tela de um bot apagado diz que ele foi apagado.

Apagar um preset ou um projeto tira a referência dos bots que o usavam (o bot fica sem preset ou sem projeto da
casa, e a tela avisa para escolher outro).

## Levar para outra máquina

Bots, vínculos e agendamentos vão no arquivo de **Configurações → Manutenção → Exportar**. Na outra máquina, os
gatilhos de PR e os agendamentos novos chegam desligados (ver
[Exportar e importar](../presets-e-modelos.md#exportar-e-importar)).

As rotas estão em [API REST](../../referencia/api-rest.md#bots-e-vínculos).
