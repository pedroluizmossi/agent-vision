---
id: app
title: Navegação no app
title_en: App navigation
category: tutorial
order: 20
icon: BookOpen
panels: ["help"]
---

# App desktop

Use a lateral para escolher o projeto e o cabeçalho para abrir uma tela. Para acompanhar o trabalho
sem perder a conversa, abra uma [janela de ferramentas](#janelas-de-ferramentas).
Se acabou de instalar o app, siga o roteiro da [primeira tarefa](../../comecar/primeira-tarefa.md#pelo-app).

Como compilar e abrir o app está em [Instalação](../../comecar/instalacao.md#app-desktop). O app usa um
daemon que já esteja rodando ou abre o dele. Ao fechar a janela com algo rodando, você escolhe se os
agents continuam ([O daemon do app](../../comecar/daemon-e-app.md#o-daemon-do-app)).

## Documentação no app

O livro no pé da faixa da direita (ou no cabeçalho, sem as faixas) abre **Documentação** no assunto da tela atual. A mesma ação está na paleta
(`Ctrl+K`). Para consultar um painel específico, abra **Documentação** no menu de opções dele.
Para ver a **Central de guias**, use o ícone de casa (**Início da documentação**) no topo ou procure **Central de guias** na paleta.
Os cartões levam a assuntos frequentes. **Primeiros passos** inclui a instalação e a primeira tarefa.
Siga o **Tutorial do app** para conhecer as telas, abra o **Guia avançado** para orquestração e worktrees
ou consulte **Referência** para comandos, rotas e variáveis de ambiente. **Início do app** explica a tela inicial do AV.

Em **Buscar guia**, digite parte do título ou uma expressão do texto, mesmo sem acentos.
Por exemplo, procure `cinco referencias`, acrescente `por mensagem` e escolha **Contexto na mensagem** no grupo **Chat**.
Os resultados aparecem por guia, com os termos destacados. Use ↑ e ↓ para escolher uma seção e `Enter` para abrir.
No campo de busca, `Enter` abre o primeiro resultado. `Esc` limpa a busca e volta ao menu.
A paleta de comandos também encontra guias pelo título, categoria ou palavra-chave.
Clique no nome de uma categoria para recolher ou expandir seus guias. O caminho no topo indica a categoria e o guia aberto.

Em **Nesta página**, escolha uma seção para ir direto ao trecho. O índice acompanha a leitura.
Para compartilhar uma seção, passe o ponteiro sobre o título ou use `Tab` e escolha **Copiar link da seção**.
O link leva à versão publicada no site. No guia **Chat**, as abas em [Onde começa](chat.md#onde-começa)
trazem exemplos de pedidos. O botão de copiar deixa o texto na área de transferência para você colar e editar antes de enviar.

Quando a janela fica estreita, use os botões **Nesta página** e **Guias** no topo para consultar as listas.
Use **Maximizar documentação** para ocupar a janela e **Restaurar tamanho da janela** para voltar ao tamanho anterior.

No fim do texto, **Guia anterior** e **Próximo guia** seguem a ordem do menu. Para voltar pelo histórico de leitura,
use **Página anterior** no topo. Pressione `Esc` para fechar a documentação sem sair da tela de trabalho.
No guia **Chat**, a seção [Por dentro do Chat](chat.md#por-dentro-do-chat) explica quando o app captura o contexto de uma mensagem.

## Telas e janelas

| Página | O que cobre |
| --- | --- |
| [Visão geral](visao-geral.md) | a tela inicial (`#/`): blocos, Novo chat, Delegar rápido, limites do plano, Resumo, Personalizar |
| [Chat](chat.md) | `#/chat`: conversar com um agent numa pasta, as listas de conversas, comandos de barra, modo e diffs |
| [Delegar tarefa](delegar.md) | o diálogo de envio: modelo, esforço, agenda, encadeamento, tentativas, comparação |
| [Quadro](quadro.md) | colunas por estado, seleção em massa, filtros, faixas, board de work items, teclado |
| [Backlog do projeto](backlog.md) | épicos, features e tarefas; delegar uma tarefa, executar uma feature com um coordenador, revisão e aceite |
| [Planejamento no app](planejamento.md) | onde épicos, features e tarefas aparecem fora do backlog: lateral, execução, quadro, paleta, visão geral e uso |
| [Tela da tarefa](tarefa.md) | conversa, linha do tempo, detalhes, revisão do diff, mesclar, falhas, exportar |
| [Comunicação entre agents](comunicacao.md) | a aba **Comunicação** e as mensagens entre agents na conversa |
| [Todas as tarefas, Busca e Comparar](tarefas.md) | `#/tasks`, `#/search` e `#/compare` |
| [Mural ao vivo](ao-vivo.md) | `#/live`: tarefas, sessões, ajudantes e serviços rodando |
| [Assistente](assistente.md) | O agent que cuida do agent-vision: cadastra projetos e delega, os níveis e o registro das mudanças |
| [Bots](bots.md) | `#/bots`: criar um bot (modelo, identidade, missão, vínculos, gatilhos), pedir ao bot, execuções, vínculos |
| [Workflows](workflows.md) | `#/workflows`: montar um processo de vários passos, rodar, acompanhar e responder as confirmações |
| [Agendamentos](agendamentos.md) | `#/schedules`: rodar um bot ou uma tarefa numa hora marcada, de uma vez ou sempre |
| [Loja](loja.md) | `#/store`: temas, visuais, mascotes, plugins, servidores MCP, skills, presets e workflows; experimentar, instalar, atualizar e remover |
| [Visão do projeto](projeto.md) | `#/projects/<id>`: entregas, commits, padrões, instruções, pausa |
| [Sessões locais](sessoes.md) | as conversas das CLIs fora do app: ler, buscar, continuar, exportar |
| [Uso](uso.md) | `#/usage`: custo, tokens, gráficos, CSV e a regra de custo |
| [Terminais](terminais.md) | a TUI do agent e o shell num PTY do daemon |
| [Painel inferior](painel-inferior.md) | a janela **Chats e terminais** |
| [Contas do Claude Code](contas.md) | várias pastas de configuração do Claude Code e os limites de cada uma |
| [Atividade](atividade.md) | a janela **Atividade**: jobs em segundo plano, tarefas, serviços e terminais rodando |
| [Revisão](revisao.md) | a janela **Revisão**: o que espera por você, conflitos antes do merge e arquivos em disputa |
| [Notificações](notificacoes.md) | avisos de fim de tarefa, alerta de custo, resumo do dia, **Não perturbe** |
| [Manutenção](manutencao.md) | apagar tarefas antigas, exportar/importar configuração, worktrees abertas |
| [Atualizar](atualizar.md) | o aviso de versão nova, baixar, instalar e esperar as tarefas |
| [Atalhos e paleta de comandos](atalhos-e-paleta.md) | a paleta, os atalhos de uma tecla e como mudá-los |

Janelas e assuntos com página própria fora desta pasta:

- **Serviços**: [Serviços](../servicos.md).
- **Work items** e o board do Azure DevOps ou do GitHub: [Azure DevOps](../integracoes/azure-devops.md) e
  [GitHub](../integracoes/github.md).
- Statusline do Claude Code: [Statusline](../statusline.md).
- Presets: [Presets](../presets-e-modelos.md).
- Webhook de fim de tarefa: [Webhook](../integracoes/webhook.md).
- Todas as preferências da janela **Configurações**, aba por aba:
  [Configurações do app](../../referencia/configuracoes-do-app.md).

## Projetos

O app trabalha por **projetos**: adicione as pastas em **Adicionar**, na lateral (no desktop há um
seletor de pasta nativo).

- **Vários de uma vez:** escolha a pasta que guarda os projetos. O app procura os repositórios e as pastas com
  manifesto (`package.json`, `pom.xml`, `pyproject.toml`...) dentro dela, até oito níveis, e mostra a árvore
  para você marcar um projeto ou uma pasta inteira. Digitando o caminho, use **Procurar projetos dentro**. Para
  cadastrar a própria pasta como um projeto só, use **Adicionar só esta pasta**.
- **Pastas na lateral:** os projetos aparecem dentro das pastas em que estão no disco, a partir da pasta comum a
  todos. Pastas que só levam a outra viram uma linha (`devops / k8s`). Recolhida, a pasta soma a atividade do que
  tem dentro. Até 12 projetos elas começam abertas. Para voltar à lista simples, desligue **Agrupar projetos por
  pasta** em **Configurações → Lateral**.
- Só os projetos cadastrados têm as sessões locais do Claude Code, do Codex e do Oh My Pi lidas. Quem lê
  é o daemon, então elas aparecem no desktop e no navegador.
- Delegar uma tarefa exige escolher um projeto.
- Tarefas criadas pela CLI em outros diretórios aparecem à parte, no fim da lista, como **Fora dos projetos**.
  O menu da pasta tem **Adicionar como projeto** e [**Ocultar da lateral**](#ocultar-uma-pasta-da-lateral).
- Remover um projeto para a leitura das sessões e oculta a pasta dele da lateral. As tarefas são mantidas, e os
  arquivos também, a menos que você marque **Apagar também a pasta do disco** num projeto clonado pelo app.

## Espaços de trabalho

Na barra superior, abra **Todos os projetos** e escolha **Criar espaço de trabalho**.
Dê um nome e marque os projetos. O seletor continua acessível com a lateral fechada.
Busque pelo nome do espaço. O número ao lado indica quantos projetos ele reúne.
Por exemplo, inclua Front e API em Loja. Você pode incluir o mesmo Front em Admin.
O seletor filtra a lateral, a busca, a tabela de tarefas, o quadro, a atividade e o uso. **Todos os projetos**
mostra Front uma vez. **Sem espaço de trabalho** mostra os projetos sem vínculo.
Na lateral, use a seta junto de **Projetos** para recolher a lista do espaço.
Para editar ou excluir o espaço ativo, abra o seletor e escolha **Editar espaço de trabalho**.
Na aba **Projetos**, busque por nome ou pasta. A busca mantém a seleção.
As abas **Padrões** e **Ferramentas** reúnem as opções compartilhadas. Os projetos e o histórico ficam intactos.

Para trazer um espaço do VS Code, use **Importar do VS Code** no seletor e escolha o arquivo `.code-workspace`. O espaço
leva o nome do arquivo, e as pastas que ainda não são projetos são cadastradas. Se já houver um espaço com esse nome, os
projetos são acrescentados a ele. As pastas que não existem no computador ficam de fora, com aviso. Do arquivo, só entra a
lista de pastas.

Com um espaço escolhido, **Exportar para o VS Code** grava o arquivo na pasta que você indicar. Se ele já existir, o app
pergunta antes, troca só a lista de pastas e mantém o resto, como `settings`; os comentários se perdem. Os dois lados não
ficam em sincronia: importe ou exporte de novo depois de mudar.

O primeiro espaço fornece os padrões. No projeto, use **Usar padrões de** para trocar a
origem ou escolher **Somente projeto**. Se remover a origem, o projeto volta a usar só
suas configurações. As instruções do espaço vêm antes das do projeto. As escolhas locais
de agent, preset, autonomia e isolamento têm prioridade. As pausas valem em todos os espaços vinculados.

Para consultar a API numa conversa de Front, digite `@`, escolha API em **Projetos do espaço**
e selecione um arquivo de texto. Confira a prévia antes de enviar. Se o trecho mudar,
revise a nova versão. Se perder acesso, remova a referência ou refaça a seleção.
O trecho acompanha só aquela mensagem. A execução continua em Front. Dois projetos
precisam compartilhar diretamente pelo menos um espaço para usar essa referência.

### Front e back na mesma tarefa

Para um agent trabalhar nos dois projetos de uma vez, como num workspace do VS Code, abra o espaço e
ligue **Agents leem e editam todos os projetos do espaço**, na aba **Projetos**. Vem desligado.

- Uma tarefa nova em Front também alcança a pasta de API, e o agent é avisado de que ela existe. Vale para
  Claude Code, Codex, Oh My Pi e Antigravity.
- A autonomia é a mesma nas duas pastas: uma tarefa **só leitura** só lê.
- **A outra pasta é alterada direto.** Numa tarefa isolada, a worktree e a revisão cobrem só o projeto da
  tarefa; confira a outra pasta pelo git antes de commitar.
- Tarefas existentes mantêm as pastas do envio. Se o projeto pertence a vários espaços que dividem
  pastas, a tarefa nova recebe as pastas de todos eles.

### Conversa no espaço

Escolha o espaço na lateral e clique em **Nova conversa no espaço**. Confira a pasta inicial e a autonomia
antes de enviar. O agent recebe os nomes, caminhos e branches atuais dos projetos disponíveis e as instruções
do espaço. Essa conversa inclui as pastas do espaço escolhido mesmo com o compartilhamento geral desligado.
Para consultar os projetos sem editá-los, escolha **Só leitura**. A conversa fica no histórico do projeto inicial.

## Lateral

A lateral de projetos é a janela de ferramentas **Projetos**. Ela também abre e fecha pelo botão no
canto do cabeçalho.

- Use o **+** de **Conversas** para iniciar um chat na pasta do projeto e o de **Tarefas** para abrir
  a delegação com o projeto selecionado. Os dois funcionam mesmo quando a lista está vazia.
- Passe o mouse ou mova o foco para uma linha e use **⋯** para abrir suas ações. O clique direito
  também abre o menu.
- Cada projeto lista as tarefas dele. A lista carrega 50 tarefas por vez (**Carregar tarefas mais
  antigas**).
- O alfinete ao lado do estado **fixa** a tarefa ou o chat no topo da lista do projeto.
- As subtarefas ficam dentro da tarefa ou do chat que as delegou, recolhidas: abaixo dela, uma linha **↳ N** com a cor do
  estado do grupo (rodando, senão falhou, senão concluída) abre e fecha a lista. A escolha fica em
  `av.sidebar`.
- Uma tarefa que **aguarda subtarefas** mostra quantas das diretas já acabaram (`3/10`), a barra e quantas rodam
  ou estão na fila, contando as tarefas carregadas.
- O filtro **Sua vez** mostra as tarefas principais para revisar, com entrega retida ou que falharam. Ele só
  tem número com **Contar subtarefas** desligado e sem **Só fixadas** nem etiqueta, que se somam a ele.
- Uma subtarefa cuja mãe não está carregada aparece solta, e **Tarefas · N** conta só as tarefas
  principais.
- Abra **Filtros adicionais de tarefas** no topo para combinar **Só fixadas** e o **Filtro de etiquetas**
  com o estado. O número no botão indica quantos filtros adicionais estão ativos. As escolhas ficam em `av.sidebar`.
- O seletor ao lado de **Sessões** filtra por agent em todos os projetos. Escolha **Todas** para limpar.
- As etiquetas das tarefas aparecem na lateral; a causa provável de uma falha também.
- A seção **Sessões** lista as sessões locais das CLIs (ver [Sessões locais](sessoes.md#na-lateral)).

O que a lateral mostra se ajusta em **Configurações → Lateral** (ver
[Configurações do app](../../referencia/configuracoes-do-app.md#lateral)).

### Ocultar uma pasta da lateral

Para tirar da lista uma pasta fora dos projetos, abra o menu dela e escolha **Ocultar da lateral**. Nada é
apagado: as tarefas continuam na busca e no quadro. Remover um projeto com o app aberto já oculta a pasta dele,
com as subpastas e worktrees.

- A pasta volta sozinha quando recebe uma tarefa nova. As antigas não a trazem de volta.
- Para reexibi-la antes disso, abra **1 pasta oculta** (o número acompanha a quantidade) no fim da lateral e
  clique em **Mostrar**. O botão aparece quando há tarefas carregadas de alguma pasta oculta.
- Cadastrar a pasta de novo como projeto também desfaz a ocultação.

A escolha vale ao reabrir o app e fica neste app, em `av.sidebar`.

## Menus de contexto

Clique com o botão direito no item que quer usar. Se a conversa A está aberta, clicar com o
botão direito na tarefa B e escolher **Fixar no topo da lateral** fixa B e mantém A aberta.
No cabeçalho de projeto também dá para usar o botão ⋯ ou focar o nome e pressionar
`Shift+F10`. Use as setas para escolher e `Esc` para fechar.

| Onde clicar | Ações disponíveis conforme o estado do item |
| --- | --- |
| Projeto na lateral | Abrir visão geral, conversa, quadro, planejamento, arquivos ou configurações. Delegar, abrir editor ou terminal, copiar caminho, exportar CSV, pausar, retomar, parar tarefas ou remover o projeto. Uma pasta fora dos projetos oferece cadastro e **Ocultar da lateral**. |
| Tarefa ou chat | Abrir a conversa, renomear, fixar, editar e reenviar, copiar prompt, link ou conversa, baixar Markdown, encerrar ou reabrir. Conforme o estado, iniciar agora, continuar em nova tarefa, comparar, revisar, comentar na origem, abrir editor ou terminal, reenviar, cancelar ou excluir. Um chat pode virar tarefa. |
| Sessão e subagent | Abrir e copiar ID. Para sessões disponíveis, copiar ou baixar a conversa e abrir no terminal quando há pasta. **Continuar sessão** pede o destino (chat ou tarefa) e a próxima instrução. |
| Arquivo na árvore, na lista de alterações ou na aba | Abrir, comparar mudanças, copiar caminho relativo, referenciar no chat, pedir ao agent ou abrir a pasta de trabalho no editor externo. |
| Mensagem ou código | Copiar e abrir uma tarefa com o texto preenchido. **Continuar em novo chat** abre a mensagem em um formulário para revisar antes do envio. Em conversa editável, **Citar na resposta** acrescenta a mensagem ao rascunho. Com um trecho selecionado, o menu passa a ser [o do trecho](tarefa.md#achar-um-ponto-da-conversa). |
| Plano, trabalho e backlog da lateral | Abrir, copiar ID, editar, criar item filho, decompor, delegar ou coordenar, responder, aceitar, solicitar ajustes, concluir ou reabrir conforme o estado. As verificações de dependências e integração continuam valendo. |
| Entrada e work items | Copiar ID ou URL, trazer para o planejamento, trazer e delegar ou vincular uma execução compatível. A lista de work items também permite mudar o estado na origem. |
| Revisão e worktrees | Revisar mudanças, mesclar ou pedir correção de conflitos na fila de revisão. Na lista de worktrees, descartar com confirmação. |
| Serviço | Abrir log, copiar URL ou abrir a porta no navegador, iniciar, parar, reiniciar, preparar, editar ou excluir. |
| Bot, agendamento e vínculo | Consultar histórico, executar, pausar ou retomar bots, editar gatilhos e agendar. A agenda permite ligar, desligar e rodar agora. Os três cadastros oferecem edição e exclusão. |
| Resumo e atividade | Copiar, gerar novamente ou excluir a versão do resumo. Ver detalhes de uma operação e cancelar quando permitido. |
| Configurações | Editar e excluir conexões ou skills, ativar e desativar conexões, administrar plugins e consultar permissões ou revogar tokens. |
| Faixa de ferramentas | Mover, maximizar, restaurar, destacar ou ocultar a janela, conforme o modo. |
| Aba do painel inferior | Maximizar, restaurar ou fechar. Fechar uma aba de terminal encerra o processo. |
| Terminal na tela ou no painel | Copiar a seleção ou o caminho, colar, limpar, encerrar ou reabrir depois que o processo terminar. |

O menu de tarefas também aparece no Início, na pesquisa, na árvore de tarefas, nas execuções,
na visão do projeto, no mural ao vivo e na atividade. Na lista de execuções, o botão ⋯ abre
as mesmas ações da linha. O menu usa o estado do item clicado para mostrar as opções disponíveis.

Os [plugins habilitados](../../referencia/extensoes.md) podem acrescentar opções. Ações de
mensagem mostram o trecho para revisão antes do envio ao plugin.

## Cabeçalho e título da janela

- As contagens do resumo de [Atividade](atividade.md), dos filtros da lateral e do título da
  janela contam só as tarefas principais, não as subtarefas que os agents delegaram: um pedido que
  delegou a outros dois agents conta uma vez. **Contar subtarefas** (Configurações → Geral) soma as
  subtarefas também. Os seus [chats](chat.md) contam junto, a menos que você desligue
  [**Chats no quadro e nas contagens**](quadro.md#chats). Só os filtros da lateral somam também as tarefas de
  [outras máquinas](tarefa.md#tarefa-em-outra-máquina), que aparecem ali.
- **Em execução**, na Atividade, no título da janela e na Home, é o que saiu da fila e não acabou: rodando,
  aguardando subtarefas ou com entrega retida. A dica da Atividade e a Home dizem quantas estão em cada espera.
- O título da janela mostra quantas tarefas estão em execução e quantas falharam desde a última vez que você
  olhou, por exemplo `(2 ▶ · 1 ✕) agent-vision`. Um `✦` diz que o Assistente tem algo
  [que você ainda não viu](assistente.md#o-que-você-ainda-não-viu) (desligue em **Configurações → Geral → Contagem no
  título da janela**).
- O resumo no alto da janela [Atividade](atividade.md) soma o que as tarefas e as sessões locais das CLIs consumiram hoje (fuso local), pelo
  momento de cada turno, como a tela **Uso**: uma tarefa criada ontem e retomada hoje entra com o que
  gastou hoje. O valor se atualiza a cada turno que muda o custo de uma tarefa e segue
  **Configurações → Sistema → Custo e manutenção → Custo mostrado**, por exemplo `US$ 1,23 hoje` (desligue em **Configurações → Geral → Gasto de hoje na Atividade**).
- A caixa de entrada é o [**Aguardando você**](#aguardando-você).
- Também ficam no cabeçalho as telas, a busca (paleta de comandos), as Configurações e **Novo trabalho**.
- Dois avisos só aparecem quando existem: o daemon conectando ou fora do ar, e o **Não perturbe** ligado (ver
  [Notificações](notificacoes.md#não-perturbe)).
- **Atividade**, **Chats e terminais** e a documentação ficam nas [faixas das janelas de ferramentas](#janelas-de-ferramentas).
  Com as faixas desligadas, os três passam para o cabeçalho, e o Assistente ganha um botão ali enquanto tiver algo
  [que você ainda não viu](assistente.md#o-que-você-ainda-não-viu).

### Aguardando você

A caixa de entrada do cabeçalho reúne o que espera por você, das tarefas, dos chats e do que eles delegaram. O número
colorido conta o que pede ação (respostas e falhas) e fica vermelho com uma falha ou uma entrega retida. O número cinza
conta as revisões. Com um espaço de trabalho escolhido, valem só os projetos dele. Enquanto as listas carregam, ou se uma delas falha, a
caixa diz isso em vez de mostrar que nada espera você. As tarefas de [outras máquinas](tarefa.md#tarefa-em-outra-máquina) ficam fora dos
números: uma linha no alto da caixa diz quantas esperam você e leva a elas. A de um [passo de workflow](workflows.md#rodar-um-passo-em-outra-máquina)
conta como a execução dela, que entra em **Responder** quando o agent de lá pergunta.

A lista tem três partes:

- **Responder**: perguntas dos agents, entregas retidas, workflows parados numa confirmação e pedidos de aprovação do assistente, de uma
  orquestração ou de um bot.
- **Falharam**: mostra o motivo e [o que resolve](tarefa.md#falhas), como **Reenviar** ou **Fazer login**. A que já foi reenviada não aparece.
- **Para revisar**: as worktrees que terminaram, com as linhas mudadas e o que impede o merge. **Revisar** abre as mudanças, e
  **Abrir Revisão** leva à [janela Revisão](revisao.md). As tarefas do mesmo lote ficam num grupo: as do mesmo projeto com o
  mesmo começo de título (`Melhoria no app: a câmera`) ou as que a mesma conversa delegou. Com mais de cinco revisões, os
  grupos começam fechados.

Como cada item funciona:

- **Pergunta**: mostra o texto e as opções. Clicar numa opção, ou escrever outra resposta, manda a mensagem para o agent
  sem sair da tela. **Ignorar** fecha a [pergunta registrada](tarefa.md#pergunta-sem-parar-o-trabalho) sem responder. Uma tarefa pode ter
  várias, também com o agent trabalhando. A pergunta de uma subtarefa só abre a conversa, porque quem responde é a tarefa que a delegou.
- **Aprovação**: um pedido do [assistente](assistente.md) ou de um [bot](bots.md#pedidos-de-aprovação), de qualquer conversa aberta. O cartão traz o
  motivo e tudo o que vai sair, e **Aprovar** e **Recusar** valem ali mesmo. A proposta de um plano só abre a conversa, onde dá para lê-la inteira e editá-la.
  Se o pedido é mesclar ou publicar o trabalho de uma tarefa, **Revisar** mostra as mudanças antes. O item sai quando você responde, quando o pedido vence ou
  quando você já fez aquilo por outro caminho, como mesclar pela Revisão. Ele não se dispensa. Até lá, essa worktree e a de quem pediu não aparecem em **Para revisar**.
- O nome abre a tarefa ou o chat, e o **X** dispensa o item ou o grupo, também de **Sua atenção** na
  [visão geral](visao-geral.md). Ele volta se a tarefa mudar. **Dispensar tudo** limpa só a parte em que está, e **Mostrar
  dispensados**, no fim, traz tudo de volta. A pergunta com o agent parado no meio do turno não se
  dispensa, nem por **Dispensar tudo**: responda ou use **Pular**.

## Janelas de ferramentas

O layout é ajustável. O lugar dos ícones das faixas (lado, ordem e modo) vale em todas as janelas do app e no navegador;
o que está aberto, a tela cheia e os tamanhos ficam em cada janela (`av.layout.*`). Como numa IDE, as
**janelas de ferramentas** ficam em volta da tela atual:

| Janela | O que é | Atalho |
| --- | --- | --- |
| **Projetos** | a lateral | `Alt+1` (ou `[`) |
| **Chats e terminais** | o [painel inferior](painel-inferior.md) | `Alt+2` (ou `Ctrl+J`) |
| **Assistente** | o [assistente](assistente.md#ao-lado-de-qualquer-tela), ao lado da tela em que você está | `Alt+3` |
| **Serviços** | ver [Serviços](../servicos.md) | `Alt+4` |
| **Work items** | ver [Azure DevOps](../integracoes/azure-devops.md) | `Alt+5` |

- Cada janela fica numa posição (esquerda, direita ou embaixo), com um botão nas faixas das bordas da
  tela. Clicar no botão abre e fecha. O botão da janela aberta ganha uma borda na cor de destaque.
  Passe o mouse ou navegue até um botão com o teclado para ver o nome da ferramenta e seu atalho.
  O botão de **Serviços** mostra quantos serviços estão rodando em todos os projetos, e o de **Atividade**, quantas
  tarefas e jobs.
- Arraste o botão para mudar a janela de lugar. Na faixa, vale qualquer altura, e uma linha mostra entre quais botões ele
  vai ficar: na da esquerda, a parte de cima é a posição da esquerda e a de baixo, a de baixo. Você também pode soltar perto de uma borda da
  tela: a prévia mostra o espaço, e a janela já abre ali. No meio da tela nada muda, e `Esc` desiste. **Mover para**, no menu ⋮ da
  janela ou no clique direito do botão, faz o mesmo.
- Uma janela por posição aparece de cada vez (as telas de plugins do mesmo lado [dividem a delas](../plugins.md#integrar-uma-tela-ao-app)), e a largura (ou altura) de cada uma fica salva.
- O menu ⋮ também tem **Ocupar a tela** (a janela toma o lugar da tela atual, que continua aberta por
  baixo), **Flutuar**/**Encaixar** (a Ajuda) e **Ocultar**.
- Abrir ou fechar uma janela nunca recarrega a tela atual.
- `Shift+Esc` esconde a janela em foco; `Esc` devolve o foco à tela atual (e fecha o Assistente flutuante);
  `Ctrl+Shift+F12` esconde todas e, de novo, restaura.
- **Restaurar o layout padrão das janelas** fica na [paleta de comandos](atalhos-e-paleta.md).
- As faixas somem em **Configurações → Aparência → Barras das janelas de ferramentas**; os botões do
  cabeçalho e os atalhos continuam valendo.
- O lugar dos ícones vale em todas; qual janela está aberta e a tela cheia ficam em `av.layout.windows`, e os tamanhos, em `av.layout.workbench*`.

Os atalhos mudam em **Configurações → Atalhos** (ver [Atalhos e paleta](atalhos-e-paleta.md)).

## Tamanho de cada tela e janela

Segure `Ctrl` e gire a rodinha sobre uma tela ou janela para aumentar ou diminuir só ela, de 50% a 300%. Cada aba guarda o seu
tamanho, e mudar uma não mexe nas outras:

- Cada conversa, projeto e quadro, na tela ou no painel ao lado, e cada tela do topo.
- Cada janela de ferramentas, como **Projetos** e **Serviços**, e a conversa do **Assistente**.
- Cada aba do painel inferior. Nos terminais, muda o tamanho da letra.
- Cada tela de plugin, na janela de plugins e na rota dela.

O botão com a porcentagem aparece no cabeçalho (ou no cabeçalho da janela, ou acima do corpo quando a tela de plugin está sozinha)
quando o tamanho não é 100%, e volta ao normal.
Pelo teclado, `Ctrl+=`, `Ctrl+-` e `Ctrl+0` valem para a área com o foco ou, sem ele, para a última que você usou. As teclas e o gesto
[podem ser trocados](atalhos-e-paleta.md#mudar-as-teclas).

Um arquivo aberto tem [o tamanho dele](../arquivos-da-tarefa.md#tamanho-do-texto), e nos diagramas interativos a rodinha continua sendo o
zoom do diagrama. O **Navegador** fica de fora: ele desenha uma página de verdade por fora do CSS e mede posições. Um plugin com zoom
próprio, como o **Excalidraw**, continua com o dele.

## Primeiros passos

Na primeira abertura (sem projetos, sem tarefas), o app abre o **assistente de configuração**,
um modal no centro da tela com o app esmaecido atrás. São seis passos, e todo passo pode ser pulado:

1. **Idioma, tema e avisos**: as mesmas linhas de **Configurações** para o idioma, o modo (claro, escuro ou do
   sistema), o tema e os [avisos de fim de tarefa](notificacoes.md) (ligar, onde avisar, **Pedir permissão** do
   sistema com o estado dela e **Testar notificação**). Tudo vale na hora, inclusive o idioma do próprio
   assistente, e é o único passo que funciona sem o daemon.
2. **CLIs**: um cartão por CLI (Claude Code, Codex, Oh My Pi), com o caminho, a versão, as contas do
   Claude Code e o login de cada uma. A CLI ausente mostra como instalar, só com o que funciona no seu
   computador: o comando do `winget` no Windows, o do `npm`, ou o aviso de que falta o Node.js. Sem o Git, o passo avisa: o app funciona,
   menos para clonar projetos, mas os agents costumam precisar dele. O login vem do comando de status da
   própria CLI (`claude auth status`, `codex login status`), conferido quando um passo precisa dele (e guardado
   por alguns minutos) ou em **Conferir de novo**; o Oh My Pi não tem esse comando, então mostra só binário e
   versão. Com mais de uma conta do Claude Code, o passo dá o apelido de cada uma e escolhe a **Conta das
   tarefas novas** (as mesmas peças de [Configurações → CLIs → Claude Code](contas.md)).
3. **Projeto**: o mesmo cadastro do **Adicionar projeto**, mais as pastas onde as CLIs já têm sessões e que
   ainda não são projetos (só o caminho, as CLIs e a data da última sessão). Cadastrada a pasta, o assistente
   mostra o que o daemon vê nela: se é repositório git, se tem `AGENTS.md` ou `CLAUDE.md` e se tem remoto do
   GitHub ou do Azure DevOps.
4. **Como você delega**: CLI padrão (só entre as CLIs encontradas, cada uma com **Com login** ou **Sem
   login**), autonomia padrão e **Isolar as tarefas numa worktree**. Grava nas mesmas preferências de
   **Configurações → IA**. Se a CLI padrão está sem login e outra tem, o passo já começa com a que tem.
   Embaixo, os **Presets prontos** que o daemon criou na primeira subida (nome, agent e para que servem), com
   **Gerenciar presets**.
5. **Ligações** (opcional): um botão por CLI encontrada, que a liga ao agent-vision e instala a skill. Depois de ligada, ela oferece
   os eventos de sessão. As CLIs ausentes e **O que muda ao ligar** ficam recolhidos. O passo também importa os servidores MCP delas
   como conexões e mostra o estado das integrações. Nada acontece sem clique. Se faltar o `av`, **Instalar o av** o baixa
   ([Terminal](../conexoes.md#terminal)).
6. **Primeira tarefa**: pedidos prontos só leitura que abrem o Delegar preenchido com o projeto do passo 3,
   ou **Escrever o meu**. **Quem faz** escolhe a CLI padrão ou um dos presets. Se a CLI disse que o agent
   escolhido está sem login, o passo avisa antes, com o comando de login e **Ir ao passo CLIs**; login não
   conferido ou CLI sem comando de status não geram aviso. Delegar conclui o assistente.

**Com o daemon fora do ar** na primeira abertura, o assistente abre assim mesmo: o primeiro passo funciona, e
os outros mostram o endereço, o que fazer no seu caso (app desktop ou navegador; ver
[Daemon e app](../../comecar/daemon-e-app.md)) e seguem sozinhos quando a conexão volta. Quem já concluiu ou
fechou o assistente, ou já viu projetos e tarefas nesta sessão, não o vê abrir só porque o daemon parou.

**Fechar o assistente** o dispensa. Ele volta pela paleta (**Abrir o assistente de configuração**) e por
**Configurações → Geral → Assistente de configuração**. Concluído ou dispensado, o guia **Primeiros passos**
da visão geral lista o que ficou pendente, também os passos opcionais pulados (ligar as CLIs, importar
conexões), cada um com o atalho para o passo dele, até você escondê-lo. Idioma, tema e avisos sempre têm um
valor e não entram no guia. O estado do assistente é preferência do app (`av.setup`).

## Configurações → Sistema

A aba **Sistema** é só leitura: mostra cada CLI encontrada com a versão (ou o erro, quando ela não
responde) e os valores em uso das variáveis do daemon. Detalhes em
[Configurações do app](../../referencia/configuracoes-do-app.md#sistema).

## Wayland e NVIDIA

O app desktop usa **Tauri 3** com o runtime **CEF** (Chromium embutido), no lugar do WebKitGTK. Com isso,
não há mais necessidade de `__NV_DISABLE_EXPLICIT_SYNC=1` nem `WEBKIT_DISABLE_DMABUF_RENDERER=1` para evitar
o crash `Error 71` do WebKitGTK em Wayland + NVIDIA ou manter a fluidez em monitores de alta frequência.

- No Linux, o `tauri-runtime-cef` roda o host GTK4 em X11/Xwayland (`--ozone-platform=x11` e
  `GDK_BACKEND=x11`) e o diálogo de pasta usa o `xdg-portal` (sem misturar GTK3 no processo).
  Sem o XWayland o app não abre: veja
  [O app não abre no Linux](../../comecar/daemon-e-app.md#o-app-não-abre-no-linux).
- Em sessão Wayland, o app desliga por padrão o **VSync da GPU** para evitar quedas de FPS no XWayland em
  monitores de alta frequência. Ele desenha com Vulkan ou, no driver da NVIDIA, com OpenGL: ali o Vulkan pode
  derrubar o processo de GPU e deixar a **janela cinza** até reabrir o app. Dá para trocar entre **Automático**, **Vulkan**, **Máximo**
  (na taxa do monitor mais rápido) e **Padrão do CEF** em
  **Configurações → Geral → Renderização gráfica (Linux)** (vale ao reabrir) ou com `AV_CEF_RENDERER`
  ([Ambiente](../../referencia/ambiente.md#outras-variáveis)).
- O app define `RESOURCE_NAME` e `prgname` como `agent-vision-app` antes do GTK iniciar, para casar
  o `WM_CLASS` da janela com o arquivo `.desktop`.
- As duas mudanças valem só para o app: terminais, serviços, agents e o editor abertos pelo daemon
  do app, e o navegador que abre os links, recebem `GDK_BACKEND` e `RESOURCE_NAME` como estavam quando o
  app abriu. Um programa gráfico rodado num terminal do app continua no Wayland e com o próprio ícone na barra.
