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

O chat é a conversa direta com um agent numa pasta de projeto, como abrir o Claude Code no terminal: você escreve,
o agent trabalha ali mesmo e responde. Por baixo é uma tarefa com `chat: true` (custo, sessão viva, fila,
aprovações e continuação como as outras), mas fora do quadro, das listas e das contagens. **Virar tarefa** a põe no
quadro. As decisões estão no [ADR 0031](../../contribuir/decisoes/0031-chat-como-porta-de-entrada.md).

## Onde começa

- **Chat** no cabeçalho, ou a tecla **C** (e `Ctrl+Shift+O`), abre a tela de chat (`#/chat`). Aberta da página ou do
  quadro de um projeto, a pasta já começa nele (`#/chat?project=<id>`); senão, na última usada.
- O bloco **Novo chat** da [Visão geral](visao-geral.md) é o mesmo começo, sem sair da tela inicial.
- **+ → Novo chat no painel** abre a conversa ao lado da tela atual, no [painel inferior](painel-inferior.md).

O começo tem o campo, **Quem responde** (o agent), **Onde o chat roda** (a pasta) e a autonomia, com a padrão do projeto ou, sem ela, a
das Configurações. O primeiro envio cria o chat e abre a conversa (`#/chat/<id>`), na largura toda. O campo é o
mesmo da [tela da tarefa](tarefa.md#campo-da-conversa): fila, anexos, `@` de arquivos e pastas, modelo e esforço.

O que você ainda não enviou (texto, anexos, referências, pasta e opções) continua no campo quando você vai a outra
aba e volta, até o envio dar certo. A tela de chat tem um rascunho só, com a pasta em que ele começou: abrir o **Chat** a
partir de outro projeto traz o mesmo rascunho. O bloco da Visão geral, cada aba do painel inferior, a conversa de cada
projeto ou espaço e a **Ajuda** têm os seus. Fechar a aba do painel descarta o dela.

Ao fechar ou recarregar o app, só o texto da Visão geral e o da tela de chat (com um rascunho para cada espaço de
trabalho) são recuperados: confira a pasta ao voltar e escolha os anexos de novo.

Se você abrir a mesma conversa pelo chat e pela tela da tarefa, a aba mantém a posição e mostra a
última tela que você abriu. Para mudar a ordem, arraste o título de uma aba até outra e solte.
As abas fixadas ficam à esquerda e só trocam de posição entre si. O app lembra a ordem ao reabrir.

Uma conversa longa abre pelo fim, e as mensagens antigas entram conforme você rola para cima. Para ver tudo de
uma vez, use **Mostrar N mensagens anteriores**, no topo. Ao trocar de aba e voltar, o chat reabre na mensagem
em que você parou. Na [tela da tarefa](tarefa.md), a conversa sempre reabre no fim.

Se o agent demorar mais de 20 segundos para iniciar na primeira mensagem, aparece um aviso acima do
campo. O tempo começa quando o pedido sai da fila e vai até a abertura da sessão ou o primeiro sinal
de atividade do agent. O aviso mostra a duração até o próximo turno. Para mudar o prazo ou desligar o
aviso, abra **Configurações → Monitoramento → Avisar de inicialização lenta**.

## Por dentro do Chat

Como saber quais mudanças entraram numa revisão? Imagine que você anexou **Alterações do Git** e pediu
“Resuma o que mudou nesta branch”. Se você editar mais um arquivo enquanto espera, ele entra na revisão?
A resposta depende de [quando o contexto foi capturado](#contexto-na-mensagem).

Se editar o arquivo depois da prévia e antes de enviar, a nova consulta pode incluir esse caminho.
Se a mensagem já entrou na fila, envie outra com a referência atualizada para incluir a mudança.

Para conhecer os componentes do sistema e consultar as métricas do daemon no app, abra [Arquitetura](../../conceitos/arquitetura.md).

## Contexto na mensagem

No chat novo, na conversa do projeto ou numa tarefa aberta, digite `@` ou clique em **Inserir referência**.
Além de [arquivos e pastas](delegar.md) e [bots](bots.md), em projetos cadastrados você pode escolher:

- **Alterações do Git** para consultar a branch, o último commit e os caminhos alterados, sem anexar o conteúdo dos arquivos.
- **Tarefas** e **Conversas** para citar o pedido e o resultado de outro trabalho do mesmo projeto.
  O menu busca por título, texto do pedido ou início do ID entre os 100 trabalhos principais mais recentes do projeto.
  A própria conversa fica de fora.

Cada referência de contexto aparece acima do texto. Clique nela para ver a prévia ou no **×** para remover.
Você pode combinar até cinco referências por mensagem. Trocar de projeto limpa a seleção.
Os pedidos a bots usam o fluxo próprio deles e exigem remover essas referências antes de enviar.

Ao enviar, o app consulta o daemon de novo e inclui o contexto na mensagem que o agent recebe e que fica
no histórico. Se a consulta falhar, confira as referências e tente de novo. Para uma mensagem na fila, vale
o contexto do momento em que ela entrou na fila.

## Personalizar a conversa

Você escolhe onde fica cada botão e informação do cabeçalho e do campo, e o que esconder. Abra **Mais ações** (na tarefa parada, **Mais**) **→ Personalizar
conversa…** no cabeçalho, procure **Personalizar conversa** na paleta ou use **Configurações → Conversa**.

O editor desenha a conversa com as peças em cada lugar. Arraste uma peça, ou foque nela, aperte **Espaço**, leve com as setas e
aperte **Espaço** de novo. O olho mostra ou esconde. A mudança vale na hora, no chat e na [tarefa](tarefa.md).

Por exemplo, para ter os arquivos ao lado do **Anexar**, leve **Arquivos** para **No campo, à esquerda**, ou escolha o layout
**Ferramentas no campo**. **Foco** esconde o que é só informativo, e **Restaurar padrão** desfaz tudo.

Para guardar a arrumação, escreva um nome, como “revisão”, e clique em **Salvar layout**. Troque entre os prontos e os seus em
**Mais ações → Layout da conversa**, sem abrir o editor. Salvar com um nome que já existe substitui aquele layout, e o **×** ao lado do nome
o apaga. Cabem 12. Trocar com uma arrumação ainda sem nome na tela mostra **Desfazer** por alguns segundos.

- Peças com cadeado mudam de lugar, mas não se escondem: avisos, cancelar, parar, enviar, fila, pedidos do assistente e permissões da mensagem.
- Algumas peças só existem numa das telas, e o nome diz qual. As outras aparecem quando há o que mostrar.
- O painel de um [plugin](../plugins.md) também é uma peça. Em **Acima do campo** ele fica aberto na conversa; nos outros lugares, é um botão.
- Na tarefa encerrada, que não tem campo, o que você levou para ele volta ao cabeçalho.

## Detalhes da conversa

O painel à direita da tela de chat (o botão no cabeçalho da conversa abre e fecha; o app lembra a escolha) traz o
que serve a quem conversa. O chat, a [tarefa](tarefa.md#detalhes) e a [sessão local](sessoes.md#detalhes-da-sessão)
usam o mesmo painel para os dados em comum. No cabeçalho, **Personalizar painel** permite
[escolher um layout e ajustar as seções](../../referencia/configuracoes-do-app.md#painel-de-detalhes).
O topo do chat identifica o agent, o estado e o modelo usado. O botão ao lado do modelo copia o identificador técnico.

- **Ambiente**: a pasta, o branch (o da worktree, quando o chat roda numa, ou o da pasta), a conta do Claude Code
  quando não é a principal, a autonomia e a duração do turno medida pelo daemon. O tempo ao lado da resposta
  vem da CLI e pode diferir do tempo do turno. Passe o mouse sobre o diretório para ver o
  caminho completo. Os botões ao lado do diretório e do branch copiam esses valores.
- **Contexto e custo**: a barra do contexto ocupado na janela do modelo, o custo da conversa (com o das subtarefas,
  quando ela delega) e os tokens. Com um modelo só, tokens, cache e turnos ficam num bloco; com vários, os totais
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
- **Subagentes** (só quando há): os subagentes internos abertos pela própria CLI (`Agent`, `Task`, `spawn_agent`,
  `vibe_spawn`, `task`) ao longo da conversa, com estado, tipo e contagem de ferramentas executadas. Clicar em um
  item leva a rolagem direto até o bloco dele na conversa, também quando ele está nas mensagens antigas.
- **Em segundo plano** (só quando há): os comandos que o agent deixou rodando e que seguram o turno, com o tipo e há
  quanto tempo rodam. Clique no nome para ver o comando completo e a saída, que se atualiza sozinha enquanto o diálogo
  está aberto. Se a saída estiver vazia, o comando pode ser do tipo que só escreve no fim. Quando ele termina, o que já
  tinha aparecido fica na tela até você fechar.
  **Parar** encerra só aquele comando; parado o último, a conversa assenta. No Oh My Pi não há **Parar**, porque a CLI
  não encerra um comando sozinho: cancele a tarefa ([o que muda em cada CLI](../../referencia/paridade-entre-clis.md)).
- **Ferramentas** (conexões, skills e MCP), **Subtarefas**, quando o chat delega, e **Notas**.

O agent usa os mesmos serviços pelas ferramentas `services`, `service_logs`, `service_start`, `service_restart` e
`service_stop` ([referência](../../referencia/mcp.md#serviços-do-projeto)): para um servidor de desenvolvimento ele
sobe o serviço em vez de rodar o comando em segundo plano, lê o log e reinicia depois de mudar o código. Ele só
opera os serviços que você cadastrou. Para um servidor que não está cadastrado, ele propõe um com `service_propose`: a conversa mostra um
cartão com o comando, a pasta e o porquê, e **Revisar e salvar** abre o diálogo de serviço preenchido (nada é salvo
até você salvar). Depois de salvo, o cartão diz **Cadastrado** e leva o serviço à janela Serviços. Quando você encerra a conversa, o serviço que ela subiu para, a menos que você o tenha iniciado ou
reiniciado pelo app depois (decisão [0032](../../contribuir/decisoes/0032-servicos-e-segundo-plano-na-conversa.md)).

O topo do painel alterna entre **Detalhes**, **Linha do tempo** e **Comunicação**, exatamente como na
[tela da tarefa](tarefa.md#detalhes), e também inclui identificação/origem, etiquetas, critérios e metadados extras
quando presentes. Na conversa do projeto, o botão do painel no cabeçalho abre esse mesmo painel lateral. Em telas
estreitas o painel cobre a conversa. O resumo final e as ações completas de tarefa continuam em **Abrir como tarefa**.

## Onde ficam as conversas

- Na lateral, cada projeto lista em **Conversas** os chats abertos na pasta dele, lidos do daemon já filtrados pelo
  projeto; clicar abre a conversa na tela de chat, e a aberta fica marcada.
- **+ → Chats recentes**, no painel, reabre um dos últimos de todos os projetos.
- O **↑** no campo vazio do começo traz os pedidos dos chats recentes.

Essas listas mostram só as suas conversas (`chat_kind` `panel`): as do bot de **Ajuda** e as do assistente do
planejamento ficam nas telas delas. Uma subtarefa que o chat delega também fica fora do quadro, junto com ele, e
**Virar tarefa** leva a árvore inteira para o quadro.

## No campo da conversa

- **/** no campo vazio (ou o botão **/**) abre os comandos de barra que o Claude Code informou na sessão: os
  embutidos, os do projeto e as skills (`/compact`, `/code-review`...). O escolhido vai no começo da mensagem, e
  quem o executa é a CLI. Os que só funcionam na TUI ficam de fora. Nos outros agents, e antes do primeiro turno, o
  menu não aparece.
- **Alt+M** alterna a próxima mensagem entre **Total** e **Somente leitura**, como o Shift+Tab do
  Claude Code (o Shift+Tab continua voltando o foco). O
  atalho muda em Configurações → Atalhos.
- Cada edição do agent aparece como diff abaixo da ferramenta, mesmo com o bloco fechado: o arquivo, as linhas a
  mais e a menos e o trecho trocado (ou o arquivo novo inteiro), com rolagem a partir de 400 linhas. A edição que
  falhou fica dentro da ferramenta. **Edições do agent**, em Configurações → Conversa, põe o diff só dentro da
  ferramenta. No fim do turno (na sessão local, no fim de cada resposta), um único **Mudou N arquivos**, recolhido,
  junta todos os arquivos do turno com o total de linhas a mais e a menos; aberto, lista cada arquivo com o caminho
  relativo à pasta da conversa (a worktree, o repositório ou a pasta da tarefa; fora delas, o caminho inteiro) e as
  linhas dele. A lista de arquivos de cada edição do Codex (com as contagens recuperadas do histórico local, quando
  disponíveis) fica dentro da chamada, em qualquer opção, para não repetir o resumo. Quando só parte das edições
  tem contagem, o total aparece como parcial.
