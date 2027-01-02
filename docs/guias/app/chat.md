---
id: chat
title_en: Chat
category: conversations
order: 10
icon: MessagesSquare
routes: ["/chat", "/chat/$taskId", "/projects/$projectId/conversation"]
keywords: ["por dentro", "mensagem", "inside", "message"]
---

# Chat

Abra **Chat** para conversar com um agent na pasta do projeto. Comece com uma pergunta,
acompanhe a resposta e envie outra mensagem para continuar. Para incluir arquivos ou uma tarefa
anterior, veja [Contexto na mensagem](#contexto-na-mensagem).

## Onde começa

<!-- av:static -->
Confira a pasta em **Onde o chat roda** e a CLI em **Modelo e esforço**. Experimente perguntar
“Mostre como este projeto está organizado e indique por onde começar a ler o código”.
<!-- /av:static -->

<!-- av:interactive chat-exemplos -->

**O que esperar:** a resposta aparece enquanto é escrita, e a conversa ganha uma aba. Confira os caminhos citados: clique num deles para
abrir o arquivo ao lado. Para continuar, envie outra mensagem no mesmo campo, por exemplo “Quais testes cobrem esse fluxo?”.

Para revisar alterações em **Somente leitura**, cole o diff na mensagem. Nesse nível de
[autonomia](../../referencia/autonomia.md), o agent não executa comandos como `git diff`.

### Abrir e escolher a pasta

- **Chat** no cabeçalho, ou a tecla **C** (e `Ctrl+Shift+O`), abre a tela de chat (`#/chat`). Aberta da página ou do
  quadro de um projeto, a pasta já começa nele (`#/chat?project=<id>`); senão, na última usada.
- **Planejar com agents** transforma o rascunho numa [orquestração](assistente.md#orquestração-direta): a conversa propõe um
  plano e, aprovado, coordena os agents nela mesma.
- **Assistente (sem projeto)**, em **Onde o chat roda**, abre a conversa com quem cuida do próprio agent-vision. A tela passa a mostrar a saúde
  do app, as sugestões e o nível [dele](assistente.md#onde-começa).
- O bloco **Novo chat** da [Visão geral](visao-geral.md) é o mesmo começo, sem sair da tela inicial.
- **+ → Novo chat no painel** abre a conversa ao lado da tela atual, no [painel inferior](painel-inferior.md).

O começo tem o campo, **Modelo e esforço** (com a CLI), a [conta do Claude Code](contas.md#com-que-conta-uma-tarefa-roda) quando há mais de uma, **Onde o chat roda** (a pasta) e a autonomia, com a padrão do projeto ou, sem ela, a
das Configurações. Com agents salvos cadastrados, a autonomia se escolhe no menu de **Sem preset**, à direita.

Num projeto com Git, **Onde o agent trabalha** fica ao lado da pasta e mostra a branch aberta nela:

- **Na pasta** muda direto os arquivos do projeto. Se outra tarefa ou conversa já escreve ali, um aviso oferece **Isolar**.
- **Worktree isolada** dá à conversa uma branch e uma cópia próprias, e você [revisa e mescla](../../conceitos/worktrees.md) depois. Ao lado, escolha
  [de qual branch ela parte](../../conceitos/worktrees.md#escolher-a-branch-de-partida).

A conversa começa com o padrão do projeto ou, sem ele, com **Começar as conversas numa worktree**, das Configurações. Em **Planejar com agents**, que
já trabalha isolado, só a branch se escolhe.

O agent, a conta e o modelo começam pelos padrões do projeto e pelos seus; o que você não mudar fica com eles. O primeiro envio cria o chat e abre a conversa (`#/chat/<id>`), na largura toda.

Cada novo chat de pasta começa **Sem preset**, mesmo quando há um único agent salvo. Para usar um,
abra o menu **Sem preset** à direita, abaixo da mensagem, e escolha o nome dele. Para conversar sem agent salvo, passe por
**Sem preset** nesse menu e escolha a autonomia ao lado: **Total** ou **Somente leitura**. O agent salvo usa a
autonomia dele, e por isso o menu não a mostra. Se voltar a um rascunho
ainda sem enviar, a escolha continua nele.
A conversa usa as instruções, ferramentas, permissões e opções de execução desse agent. Você pode trocar
a CLI escolhendo um modelo no submenu dela em **Modelo e esforço**. O primeiro botão abaixo do campo
mostra a CLI, o modelo e o esforço. Em projetos Git, também dá para escolher entre a pasta e uma worktree.
Essas escolhas valem só para o chat. Volte a **Sem preset** para usar as opções anteriores.
O seletor aparece nos chats de pasta com agents cadastrados. O Assistente, o planejamento com agents
e os chats de espaço têm fluxos próprios.

Desde a primeira mensagem, use **+** para anexar um arquivo ou inserir uma referência. Em um projeto, digitar
`@` também abre o seletor. Escolha o modelo e o esforço na linha abaixo do campo. Como na
[tela da tarefa](tarefa.md#campo-da-conversa), o texto cresce para cima quando ocupa mais de uma linha.
Os atalhos de plugins, como **Meus TODOs**, ficam abaixo das sugestões.

### Rascunhos

O que você ainda não enviou (texto, anexos, referências, pasta e opções) continua no campo quando você vai a outra
aba e volta, até o envio dar certo. A tela de chat tem um rascunho só, com a pasta em que ele começou: abrir o **Chat** a
partir de outro projeto traz o mesmo rascunho. O bloco da Visão geral, cada aba do painel inferior, a conversa de cada
projeto ou espaço e a janela **Assistente** têm os seus. Fechar a aba do painel descarta o dela.

Ao fechar ou recarregar o app, só o texto da Visão geral e o da tela de chat (com um rascunho para cada espaço de
trabalho) são recuperados: confira a pasta ao voltar e escolha os anexos de novo.

A tela é a mesma da [tarefa](tarefa.md): arquivos e editor ao lado, terminal, **Encerrar**, o menu **Mais** e os avisos.
Um link de tarefa para um chat abre aqui, e um arquivo citado na resposta abre ao lado da conversa.

### Abas

Cada conversa ocupa uma aba. Para mudar a ordem, arraste a aba pelo título: ela segue o mouse, as outras
abrem espaço, e a barra rola sozinha perto das pontas. Não é preciso manter o mouse sobre a barra, e `Esc` desiste.
Com espaço livre na barra, a aba cresce para mostrar o nome inteiro, até 40rem; abas de nome curto não encolhem.
Quando as abas não cabem, as de nome longo encurtam até um mínimo e uma barra de rolagem fina aparece embaixo delas.
Pelo teclado, `Alt+Shift+PageUp` e `Alt+Shift+PageDown` movem a aba ativa; o clique direito na aba também tem **Mover para a
esquerda** e **Mover para a direita**.

Para ver duas abas lado a lado, arraste uma delas até a direita da tela: a prévia mostra o espaço que ela vai ocupar. **Abrir ao lado**, no
clique direito, faz o mesmo. Vale para conversas, projetos, quadros e sessões locais.

Quando as abas não cabem na barra, a ponta esmaece e aparece um botão com todas elas, com busca pelo nome. `Alt+Shift+A` abre essa
lista a qualquer momento.

Para juntar abas do mesmo assunto, use **Adicionar a um novo grupo**, no clique direito, e dê um nome e uma cor. O nome fica na barra, antes das
abas do grupo, e a cor dele junta todas. Em [**Configurações → Aparência → Layout e
movimento**](../../referencia/configuracoes-do-app.md) você escolhe o estilo (fundo preenchido ou linha), de que lado fica a linha e a cor da aba
ativa:

- **Recolher ou expandir:** clique no nome. Recolhido, ele mostra quantas abas tem, e só a que está na tela continua à vista.
- **Editar:** clique com o botão direito no nome para mudar o nome e a cor, desagrupar ou fechar as abas dele.
- **Mover:** arraste o nome para levar o grupo inteiro. O clique direito nele também tem **Mover grupo para a esquerda** e **Mover grupo
  para a direita**.
- **Pôr e tirar abas:** arraste a aba para cima das do grupo, ou para fora delas. A cor do grupo na aba mostra, antes de
  soltar, se ela está dentro. O clique direito na aba tem **Adicionar ao grupo** e
  **Remover do grupo**.

Uma aba fixada não fica em grupo: fixar tira dele. **Reabrir aba fechada** devolve a aba ao grupo em que ela estava.

As abas fixadas ficam à esquerda e só trocam de posição entre si. O app lembra a ordem e os grupos ao reabrir.
Em janelas com menos de 1920 px de largura, as abas ficam numa linha própria, abaixo dos botões.

### Conversa longa e início lento

Uma conversa longa abre pelo fim, e as mensagens antigas entram conforme você rola para cima. Enviar uma mensagem volta ao fim. Para ver tudo de
uma vez, use **Mostrar N mensagens anteriores**, no topo. Ao trocar de aba e voltar, a conversa reabre na
mensagem em que você parou, seja chat, tarefa ou sessão local.

Se o agent demorar mais de 20 segundos para iniciar na primeira mensagem, aparece um aviso acima do
campo. O tempo começa quando o pedido sai da fila e vai até a abertura da sessão ou o primeiro sinal
de atividade do agent. O aviso mostra a duração até o próximo turno. Para mudar o prazo ou desligar o
aviso, abra **Configurações → Trabalho → Acompanhamento → Avisar de inicialização lenta**.

## Contexto na mensagem

No chat novo, na conversa do projeto ou numa tarefa aberta, digite `@` ou clique em **Inserir referência**.
Além de [arquivos e pastas](delegar.md) e [bots](bots.md), em projetos cadastrados você pode escolher:

- **Alterações do Git** para consultar a branch, o último commit e os caminhos alterados, sem anexar o conteúdo dos arquivos.
- **Tarefas** e **Conversas** para citar o pedido e o resultado de outro trabalho do mesmo projeto.
  O menu busca por título, texto do pedido (todas as palavras, sem diferenciar acentos) ou início do ID entre os 100 trabalhos principais mais recentes do projeto.
  A própria conversa fica de fora.
- **Issues e work items** das fontes do projeto: o título, o estado, a descrição e os cinco últimos comentários. Digite `#` e o número para achar também um item fechado.
- **Pull requests** do repositório do projeto: a branch, o CI com os checks que falharam, o que falta para o merge e a descrição. O número acha também um já fechado.
- **Itens de plugins**, num grupo com o nome de cada plugin que [os oferece](../../referencia/provedores.md#itens-para-o-).

Issues, pull requests e itens de plugins precisam do plugin do serviço ligado e com login. Citar não muda nada no serviço.

Cada referência de contexto aparece acima do texto. Clique nela para ver a prévia ou no **×** para remover.
Você pode combinar até cinco referências por mensagem. Trocar de projeto limpa a seleção.
Num pedido a um [bot](bots.md) ou ao `@assistente`, e numa receita de **Planejar com agents**, elas vão com o pedido.

Ao enviar, o app consulta o daemon de novo e manda o contexto com a mensagem, à parte do que você escreveu. Se a consulta falhar,
confira as referências e tente de novo. Para uma mensagem na fila, vale o contexto do momento em que ela entrou na fila.

### O que foi com a mensagem

Cada referência, comando executado ou item de plugin fica numa linha fechada embaixo da sua mensagem. Abra a linha para ler o que o agent
recebeu e use:

- **Copiar** para levar o texto.
- **Abrir** ou **Abrir no serviço** para ir à tarefa, ao arquivo ou à página de onde veio.
- **Citar de novo** para pôr o mesmo conteúdo no campo. Com o campo no limite, o app avisa que não coube.
- **Ver como está agora** para ler a referência outra vez. O app diz se ela mudou desde o envio, sem mexer na mensagem.

A marca **encurtada** diz que o contexto estava quase cheio e o agent recebeu só o começo do texto. O cartão mostra o texto inteiro. Isso só
acontece com **Encurtar referências com o contexto quase cheio** ligado ([Ajudas ao agent](../../referencia/configuracoes-do-app.md#ajudas-ao-agent)).

### Quando a mensagem volta ao campo

Editar uma mensagem da fila, parar o turno, [voltar a uma mensagem](tarefa.md#voltar-ramificar-e-perguntar-em-paralelo) ou trazer a última com **↑** devolve o texto e o que foi com
ele, cada coisa num item acima do campo. O **×** tira o que não deve ir de novo. Se juntar mais de cinco referências ou cinco itens de
plugins, todos ficam no campo e **Enviar** espera você tirar os que sobram: a linha embaixo deles diz quantos.

O reenvio leva o conteúdo que já tinha ido. Para mandar o estado atual de uma referência, clique no item e em **Atualizar**: o app avisa se
ela mudou. Os comandos de uma mensagem que saiu da fila voltam à lista dos que vão com a próxima. O **↑** não traz a tela em que você
estava nem a pergunta que respondeu: valem as de agora. Num chat novo, ele traz só as referências e os itens de plugins.

### O que não foi você que escreveu

O agent recebe textos que o app, o daemon ou outro agent escreveram. A conversa os separa dos seus:

- **O pedido de uma subtarefa** aparece como mensagem de quem a delegou, com o começo à vista. **Ver tudo** abre o resto, e o nome leva à conversa de origem.
- **O pedido de um passo de workflow** fica numa linha fechada, com o workflow e o passo. Dentro dela, os dados que entraram no pedido ficam à parte.
- **As regras de Planejar com agents**, com o perfil, e **a conversa que vai com o pedido a um bot** ficam fechadas embaixo da sua mensagem.
- **O pedido de uma automação ou de um plugin** fica numa linha fechada, com o nome de quem pediu.
- **Os avisos do agent-vision**, como a retomada depois de reiniciar ou quando o limite do plano renova, viram uma linha. Clique para ler o texto inteiro.

Uma mensagem antiga pode não dizer quem pediu. Ela aparece como as suas. Para ver só os pedidos de um tipo, use **Quem pediu** no
[índice da conversa](tarefa.md#achar-um-ponto-da-conversa) ou na [Busca](tarefas.md#busca).

## Painéis na resposta

O agent pode montar tabelas, gráficos e formulários dentro da resposta. É experimental e vem ligado:
desligue em **Configurações → Conversa → Ajudas e mascotes** e veja [Painéis montados pelo agent](../../referencia/paineis.md).

## Detalhes da conversa

O painel à direita da tela de chat (o botão no cabeçalho da conversa abre e fecha; o app lembra a escolha) traz o
que serve a quem conversa. O chat, a [tarefa](tarefa.md#detalhes) e a [sessão local](sessoes.md#detalhes-da-sessão)
usam o mesmo painel para os dados em comum. No cabeçalho, **Personalizar painel** permite
[escolher um layout e ajustar as seções](../../referencia/configuracoes-do-app.md#painel-de-detalhes).
O topo do chat identifica o agent, o estado, o modelo usado e o [esforço](tarefa.md#detalhes). O botão ao lado do modelo copia o identificador técnico.

- **Ambiente**: a pasta, o branch (o da worktree, quando o chat roda numa, ou o da pasta; se o agent
  [entrar em outra worktree](../../conceitos/worktrees.md#worktree-aberta-pelo-agent), os dela), a conta do Claude Code
  quando não é a principal, a autonomia e a duração do turno medida pelo daemon. O tempo ao lado da resposta
  vem da CLI e pode diferir do tempo do turno. Passe o mouse sobre o diretório para ver o
  caminho completo. Os botões ao lado do diretório e do branch copiam esses valores.
- **Contexto e custo**: a barra do contexto ocupado e, embaixo dela, [o que ocupa o contexto](#composição-do-contexto). Em
  **Total da conversa** ficam o custo da conversa (com o das subtarefas, quando ela delega) e os tokens acumulados: é a soma de todos
  os turnos, e não o tamanho da conversa. Com um modelo só, tokens, cache e turnos ficam num bloco; com vários, os totais
  ficam à vista e **Por modelo (N)** abre o detalhe de cada um. A sessão local mostra o que o índice do histórico
  traz (ver [Sessões](sessoes.md)). Os tokens acumulados aparecem com os valores exatos.
  Quando a CLI informa o contexto usado sem o limite, o painel mostra o consumo sem calcular uma porcentagem.
- **Alterações**: os arquivos que a conversa mudou somados de todos os turnos, com as linhas a mais e a menos
  (contadas pelo que o agent mandou às ferramentas, não pelo git), e o estado do git da pasta: mudanças fora de
  commit e commits para enviar ou trazer. A seção começa recolhida com o total de arquivos e de linhas no título,
  e a lista é a mesma do resumo de fim de turno, com o acumulado da conversa.
  Numa tarefa com worktree, se o agent só editou por comandos (um script, por exemplo), o total e a lista vêm do
  diff da worktree contra o commit de partida, incluindo o que já virou commit.
  Selecione a contagem de mudanças fora de commit para expandir a lista de arquivos da pasta do projeto.
  Use o botão de cópia para copiar o caminho exibido. Clique num caminho do projeto ou da worktree para
  abrir o arquivo no editor ou ver o diff quando disponível. O lápis ao lado de um diff abre o editor.
- **Servidores**: os [serviços](../servicos.md) do projeto da conversa, com o estado, a porta (que abre no
  navegador) e os botões de rodar, reiniciar e parar; clicar no nome abre o serviço na janela Serviços. O serviço que
  a conversa subiu pelas ferramentas do agent leva **iniciado por esta conversa**. O botão **Abrir Serviços** leva ao gerenciador.
  A seção começa recolhida. Os serviços de outros projetos ficam no grupo **Outros projetos**, só enquanto rodam ou se caíram depois de esta conversa os
  iniciar; os parados continuam na janela Serviços. Se o projeto [escolheu o que aparece](../servicos.md#escolher-o-que-aparece), vale a escolha.
- **Subagentes** (só quando há): os [subagentes da CLI](tarefa.md#subagentes-da-cli) abertos ao longo da conversa, com
  estado, tipo, tempo e última ação. O clique abre a conversa dele ao lado. Numa sessão local, ou sem o histórico dele no
  computador, o clique leva a rolagem até o bloco dele na conversa, também quando ele está nas mensagens antigas.
- **Em segundo plano** (só quando há): os comandos que o agent deixou rodando e que seguram o turno, com o tipo e há
  quanto tempo rodam. Clique no nome para ver (e copiar) o comando completo e a saída, que se atualiza sozinha enquanto o diálogo
  está aberto. Se a saída estiver vazia, o comando pode ser do tipo que só escreve no fim. Quando ele termina, o que já
  tinha aparecido fica na tela até você fechar.
  **Parar** encerra só aquele comando; parado o último, a conversa assenta. No Oh My Pi não há **Parar**, porque a CLI
  não encerra um comando sozinho: cancele a tarefa ([o que muda em cada CLI](../../referencia/paridade-entre-clis.md)).
- **Ferramentas** (conexões, skills e MCP), **Subtarefas**, quando o chat delega, e **Notas**.

O agent usa os mesmos serviços pelas ferramentas `services`, `service_logs`, `service_start`, `service_restart` e
`service_stop` ([referência](../../referencia/mcp.md#serviços-do-projeto)): para um servidor de desenvolvimento ele
sobe o serviço em vez de rodar o comando em segundo plano, lê o log e reinicia depois de mudar o código. Ele alcança
os serviços de [qualquer projeto](../servicos.md#de-qualquer-projeto) e, quando você pede, [cadastra um novo](../servicos.md#criar-pela-conversa):
a conversa mostra um cartão com o comando e a pasta, que leva à janela Serviços. A mudança num que existe ele propõe, e **Revisar a
mudança** abre o diálogo preenchido para você salvar. Quando você encerra a conversa, o serviço que ela subiu para, a menos que você o tenha iniciado ou
reiniciado pelo app depois (decisão [0032](../../contribuir/decisoes/0032-servicos-e-segundo-plano-na-conversa.md)).

O topo do painel alterna entre **Detalhes**, **Linha do tempo** e **Comunicação**, exatamente como na
[tela da tarefa](tarefa.md#detalhes), e também inclui identificação/origem, etiquetas, critérios e metadados extras
quando presentes. Na conversa do projeto, o botão do painel no cabeçalho abre esse mesmo painel lateral. Em telas
estreitas o painel cobre a conversa.

## Onde ficam as conversas

- Na lateral, cada projeto lista em **Conversas** os chats abertos na pasta dele, lidos do daemon já filtrados pelo
  projeto; clicar abre a conversa na tela de chat, e a aberta fica marcada. As [fixadas](tarefa.md#fixar) ficam no topo, os
  filtros de estado, fixadas e etiqueta da lateral valem para elas, e as subtarefas que o chat delegou ficam dentro dele.
- As mais recentes também estão na [paleta de comandos](atalhos-e-paleta.md) e, ao terminar, no [Início](visao-geral.md).
- Uma falha, uma entrega retida ou uma worktree para revisar entra em [**Aguardando você**](README.md#aguardando-você), também quando
  é de uma subtarefa do chat.
- **+ → Chats recentes**, no painel, reabre um dos últimos de todos os projetos.
- O **↑** no campo vazio do começo traz os pedidos dos chats recentes.

Essas listas mostram só as suas conversas (`chat_kind` `panel`): as antigas do bot de ajuda e as do assistente do
planejamento ficam nas telas delas. Veja como [transformar a conversa em tarefa](#transformar-uma-conversa-em-tarefa).

## Composição do contexto

Em **Detalhes → Contexto e custo**, abra **Composição do contexto**. A seção começa fechada e só busca os dados quando você a abre; aberta, ela se
atualiza no fim de cada turno.

- **Os tipos**: mensagens, ferramentas, skills, prompt do sistema, regras e memória, MCP. Abra um tipo para ver os maiores itens. A barra
  de cima passa a separar as mensagens do resto. É a estimativa da CLI no fim do último turno, e a soma pode não bater com o total.
- **Compactar** manda o `/compact` da CLI, que resume as mensagens; o resto continua igual. O app pergunta antes, porque isso abre um
  turno e gasta do seu plano. Com o agent trabalhando, o pedido espera na fila. O botão só aparece se a CLI oferece o comando.
- **Novo chat** começa outra conversa no mesmo projeto.
- **Contexto por turno**: a linha mostra o tamanho da conversa no fim de cada turno, e a tracejada, o limite. Na compactação a linha cai, com
  uma marca embaixo. Um turno sem medida interrompe a linha. Até três saltos bem acima do crescimento típico ficam em destaque. Passe o
  mouse ou, com o foco no gráfico, use as setas, **Page Up**, **Page Down**, **Home** e **End** para ler qualquer turno. Com um ou dois
  turnos, uma frase substitui o gráfico.

A partir de 80% e de 95% do limite, um aviso escrito aparece junto com a cor. O Codex informa só o tamanho do contexto, sem dizer o que
ocupa. Nas outras CLIs, a composição falta nos turnos de antes de o app guardá-la e quando a CLI não responde.

Para comparar tarefas, use o bloco [Contexto da tela Uso](uso.md#contexto).

## No campo da conversa

- **/** no campo vazio (ou **+ → Comandos de barra**) abre os [comandos do agent-vision](#comandos-do-agent-vision), os comandos de barra e as
  skills que a CLI do agent informou na sessão. O escolhido vai no começo da mensagem. Os da CLI, quem os executa é ela: os que só funcionam
  na TUI ficam de fora, e os de uma conversa que ainda não informou nenhum são os que a CLI disse ter no projeto, na última conversa que os trouxe. Por isso o menu também abre
  num chat novo, sem os que só valem com a conversa aberta (`/compact`). Num projeto em que a CLI nunca os informou, ele não aparece. Os que você escolheu por último com aquela CLI vêm no topo, depois os comandos e as
  skills, cada um com a descrição que a CLI dá, em que a busca procura quando nenhum nome casa. O que cada CLI oferece:
  - **Claude Code**: os embutidos, os do projeto e as skills (`/compact`, `/code-review`...).
  - **Codex**: `/compact`, `/review` (as mudanças sem commit, ou o que você escrever depois dele) e as skills.
  - **Oh My Pi**: `/compact`, `/context`, `/usage`, as skills (`/skill:nome`), os comandos em arquivo e os prompts de MCP.
  - **Antigravity**: os da CLI (`/plan`, `/goal`...) e as skills. O `/compact` não está disponível.

  No Codex, no Oh My Pi e no Antigravity, o menu depende da [sessão viva](../../conceitos/ciclo-da-tarefa.md#sessão-viva).
- O **anel** na linha abaixo do campo mostra quanto da janela do modelo a conversa ocupa. Ele muda de cor a partir de
  80% e de 95%. Clique para ver os tokens, os três tipos que mais [ocupam o contexto](#composição-do-contexto) e os limites do plano da
  conta que responde, quando a CLI os informa. **Ver detalhes** abre a seção no painel Detalhes, e **Ver tudo**, a tela de uso.
- **Alt+M** alterna a próxima mensagem entre **Total** e **Somente leitura**, como o Shift+Tab do
  Claude Code (o Shift+Tab continua voltando o foco). O
  atalho muda em Configurações → Atalhos.
- A linha de um bloco de ferramentas soma as linhas a mais e a menos das edições. Abra o bloco para ver os arquivos, cada
  um numa linha com as edições dele somadas; clique no arquivo, ou use Enter, para abrir os diffs dos trechos trocados
  (ou o arquivo novo), com até 400 linhas cada. As linhas iguais dos dois lados aparecem como contexto e não entram na
  contagem. No Claude Code, reescrever um arquivo que já existia mostra só o que mudou. A edição que falhou fica dentro da
  ferramenta. **Edições do agent**, em Configurações → Conversa → Resultado das ferramentas, também mostra uma linha por edição na conversa, com o bloco
  fechado, ou põe o diff só dentro da ferramenta. No fim do turno (na sessão local, no fim de cada resposta), um único **Mudou N arquivos**, recolhido,
  junta todos os arquivos do turno com o total de linhas a mais e a menos; aberto, lista cada arquivo com o caminho
  relativo à pasta da conversa (a worktree, o repositório ou a pasta da tarefa; fora delas, o caminho inteiro) e as
  linhas dele. A lista de arquivos de cada edição do Codex (com as contagens recuperadas do histórico local, quando
  disponíveis) fica dentro da chamada, em qualquer opção, para não repetir o resumo. Quando só parte das edições
  tem contagem, o total aparece como parcial.

## Comandos do agent-vision

Estes comandos valem com qualquer CLI e rodam um [workflow](workflows.md) a partir da conversa. Escreva, por exemplo, `/av:fix o login aceita senha
vazia`:

| Comando | O que acontece |
| --- | --- |
| `/av:fix` | Um agent reproduz o erro, corrige e testa. Outro revisa, e os problemas voltam a quem corrigiu. Sem texto, trata do último problema da conversa. |
| `/av:optimize` | Um agent mede e propõe. Você confirma, outro aplica e mede de novo. Sem ganho, ele desfaz o que mudou. |
| `/av:review` | Dois modelos revisam as mudanças sem ver um ao outro, e um terceiro confere e junta os problemas. Não muda nada, e não abre sem mudanças para olhar. |

- **Onde aparece:** um cartão na conversa mostra o estado e os passos, com **Abrir execução** e, numa confirmação, **Responder**. No fim, o
  agent da conversa recebe o resultado e continua dali.
- **Onde trabalha:** na mesma pasta da conversa. Numa conversa isolada, é a worktree dela.
- **Com que acesso:** até o da conversa. O `/av:fix` e o `/av:optimize` pedem **Total**. Se ela é **Somente leitura**, o comando é recusado, a não ser
  que você escolha **Total** para essa mensagem.
- **Quando:** com o agent parado, numa conversa que já começou, um comando por vez. Enquanto um passo com acesso total trabalha, a conversa não
  aceita mensagem: os dois mexeriam nos mesmos arquivos. Com o comando parado esperando você, ela aceita, e a sua resposta a ele espera o
  agent terminar. Só você roda um comando: um agent não consegue.
- **Anexos** não vão com o comando.

Para mudar o que um deles faz, ou criar o seu, dê a um workflow o [campo `command`](../../referencia/workflows.md#comando-da-conversa). Os plugins
podem oferecer os deles, com o nome do plugin na frente (`/jira:sync`). O que um plugin responde aparece no cartão e vai ao agent com a sua próxima
mensagem.

## Transformar uma conversa em tarefa

Abra **Mais → Virar tarefa**. A conversa sai da lista de chats e passa à lista de tarefas
com as subtarefas que delegou. Confira a mudança no [quadro](quadro.md#chats).

## Por dentro do Chat

Como saber quais mudanças entraram numa revisão? Imagine que você anexou **Alterações do Git** e pediu
“Resuma o que mudou nesta branch”. Se você editar mais um arquivo enquanto espera, ele entra na revisão?
A resposta depende de [quando o contexto foi capturado](#contexto-na-mensagem).

Se editar o arquivo depois da prévia e antes de enviar, a nova consulta pode incluir esse caminho.
Se a mensagem já entrou na fila, envie outra com a referência atualizada para incluir a mudança.

Para conhecer os componentes do sistema e consultar as métricas do daemon no app, abra [Arquitetura](../../conceitos/arquitetura.md).

O daemon registra cada chat como uma tarefa com `chat: true`. Por isso, o chat participa das contagens
e do resumo do dia e usa as mesmas regras de custo, fila, aprovação e continuação de uma tarefa.
Veja as decisões [0031](../../contribuir/decisoes/0031-chat-como-porta-de-entrada.md) e
[0072](../../contribuir/decisoes/0072-uma-tela-so-de-conversa.md).

<!-- av:interactive chat-guias -->
