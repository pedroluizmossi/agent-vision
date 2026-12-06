# Bots

Um bot é um agent cadastrado uma vez, com nome e rosto, que você chama quando quiser ou que age sozinho quando
algo acontece nos projetos ou numa hora marcada. Um revisa a documentação a cada PR, outro revisa o código do
PR, outro faz um relatório toda segunda às 9h. Toda execução de um bot é uma tarefa comum: aparece no quadro,
na Atividade, no Uso e nas notificações. As razões do desenho estão na
[decisão 0034](../../contribuir/decisoes/0034-bots-genericos-vinculos-e-agendamentos.md).

Um bot tem quatro partes:

| Parte | O que é |
| --- | --- |
| **Identidade** | nome, descrição e avatar (arte do app, ícone com cor ou imagem sua) |
| **Agent e missão** | o preset que roda (agent, modelo, esforço) e as instruções que valem em toda execução |
| **Alcance** | o projeto da casa, onde as execuções rodam, e os [vínculos](#vínculos) com outros projetos |
| **Gatilhos** | o pedido direto, os eventos de PR e os [agendamentos](agendamentos.md) |

## Criar um bot

Em **Bots** (no cabeçalho), **Novo bot**. O assistente vai em passos:

1. **Modelo**: escolha um ponto de partida.
   - **Revisor de documentação**: PRs abertos ou com commit novo disparam a
     [revisão de documentação](bot-de-documentacao.md).
   - **Revisor de PR**: cada PR aberto vira uma tarefa de revisão.
   - **Relatório diário**: um agendamento diário pede o relatório.
   - **Em branco**: você monta tudo.
2. **Identidade**: nome (único), descrição e avatar.
3. **Agent e missão**: o preset do bot (sem preset, o agent padrão do app), a missão e o projeto da casa. A
   missão vai para toda execução, depois das instruções do preset e do projeto.
4. **Vínculos**: escolha os vínculos que o bot usa, ou crie um ali mesmo.
5. **Gatilhos**: ligue os eventos de PR e escolha a ação de cada um. **Rodar** abre uma tarefa com o pedido do
   gatilho, que aceita `{{pull.url}}`, `{{pull.title}}`, `{{pull.number}}`, `{{pull.repo}}`, `{{bot.name}}` e
   `{{project.name}}`. **Revisão de documentação** faz o parecer conferido. No mesmo passo, crie os
   agendamentos do bot.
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

### Pela CLI e pelos agents

- **CLI:** `av bot ls` lista os bots com o estado, `av bot run <bot> "pedido"` pede (`--project` troca o projeto,
  `--wait` acompanha até o fim) e `av bot runs <bot>` mostra as execuções. Os agendamentos ficam em
  `av schedule ls`, `av schedule run` (rodar agora) e `av schedule on|off`. Veja a [referência da CLI](../../referencia/cli.md).
- **Agents no terminal:** uma sessão do Claude Code, do Codex ou do Oh My Pi ligada ao agent-vision (`av mcp`) tem
  `list_bots` e `ask_bot`. A execução é o mesmo pedido direto, e a sessão a acompanha com `wait` e `result`. Ela é
  recusada se o bot roda com mais autonomia do que o teto dos terminais no projeto (ver
  [MCP](../../referencia/mcp.md#bots-só-nas-sessões-do-terminal)). As tarefas do agent-vision não pedem a bots.

## Acompanhar

A tela do bot tem:

- **Visão geral**: a missão, os vínculos e os gatilhos e agendamentos escritos em frases.
- **Execuções**: as tarefas do bot, das mais novas para as mais antigas, com a origem (pedido, agenda ou PR), o
  estado ao vivo e o custo. Clique para abrir a tarefa.
- **Pedidos de PR** e **Pendências**: quando o bot faz revisão de documentação (ver
  [Bot de documentação](bot-de-documentacao.md)).
- **Histórico**: o que a vigia e você fizeram.

A lista de bots mostra, em cada cartão, se ele está pausado, quantas execuções estão rodando, as pendências, a
última execução e o próximo agendamento.

Fora da tela do bot, a tarefa aberta por ele leva o rosto do bot: no cabeçalho da tarefa, um selo diz de onde veio
("Pedido a Revisor", "Agendamento Diário", "PR #42 aberto") e leva às execuções do bot ou aos agendamentos; o
painel de detalhes repete o bot e a origem; na barra de projetos, no quadro e no mural ao vivo, o avatar pequeno
aparece ao lado do agent. Em **Todas as tarefas**, o filtro **Aberta por** mostra só as de um bot (ou de qualquer
bot); ele aparece quando há tarefas de bot carregadas.

## Eventos de PR

A vigia (`AV_DOCBOT_WATCH_SECS`, ver [Variáveis de ambiente](../../referencia/ambiente.md)) lista pelo `gh` os
PRs abertos dos projetos de origem dos vínculos de cada bot que tem um gatilho ligado:

| Evento | Quando dispara |
| --- | --- |
| **PR aberto** | um PR que o bot ainda não tinha visto |
| **Commit novo no PR** | o head do PR mudou |
| **PR mesclado** | um PR acompanhado foi mesclado |

Ao ligar um gatilho, os PRs que já estavam abertos **não** disparam: a primeira volta só registra o que existe.
O que já foi visto fica gravado, e reiniciar o daemon não repete nada. A mesma combinação de bot, gatilho, PR e
commit abre uma tarefa só. Execuções por evento rodam sem ninguém olhando, com a autonomia do preset limitada
como nas demais tarefas sem usuário. Precisa do [`gh`](../integracoes/github.md) com login; só GitHub.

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
| **O que pode ler no destino** | padrões (`**`, `*`, `?`); vazio vale os `.md` e `.mdx` |
| **Superfície pública da origem** | os arquivos da origem cuja mudança importa; vazio vale todo arquivo alterado |
| **Edição** | **Desligada**, **Propor** (você inicia) ou **Permitida** (o daemon inicia) |
| **Teto de autonomia** | o máximo das tarefas de edição no destino, nunca `full` |
| **Publicar sem aviso** | **Na hora**, **Depois do merge da origem** ou **Depois do release da origem** |
| **Instruções** | vão para o bot quando ele trabalha com este vínculo |

Nas execuções genéricas, o bot recebe a lista dos projetos vinculados, com o caminho, o papel, o que pode ler e
se pode editar. Na revisão de documentação, o vínculo é quem diz onde procurar (ver
[Bot de documentação](bot-de-documentacao.md#vínculos)).

## Pausar e apagar

**Pausar** faz o bot ignorar eventos e agendamentos; o pedido direto continua. Apagar um bot não apaga as
tarefas que ele abriu, e os agendamentos que apontavam para ele passam a falhar com o motivo, até você
mudar o alvo ou apagá-los.

## Levar para outra máquina

Bots, vínculos e agendamentos vão no arquivo de **Configurações → Manutenção → Exportar**. Na outra máquina, os
gatilhos de PR e os agendamentos novos chegam desligados (ver
[Exportar e importar](../presets-e-modelos.md#exportar-e-importar)).

As rotas estão em [API REST](../../referencia/api-rest.md#bots).
