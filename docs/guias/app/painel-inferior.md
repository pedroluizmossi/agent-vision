# Painel inferior

O **painel inferior** é a janela de ferramentas **Chats e terminais**: guarda chats e terminais soltos,
em abas, abaixo de qualquer tela.

## Abrir e posicionar

- Abre pelo botão no cabeçalho, por `Ctrl+J` (ou `Alt+2`) ou pela paleta.
- O botão **Chats e terminais**, também no cabeçalho, abre o mesmo painel no lugar da tela atual, ao
  lado da lateral de projetos (a tela volta ao sair da tela cheia); clicar de novo fecha.
- Na barra do painel, **Ocupar a janela** e **Voltar para o painel embaixo** alternam entre os dois
  modos.
- Posição, tamanho e tela cheia são da janela de ferramentas **Chats e terminais** (ver
  [Janelas de ferramentas](README.md#janelas-de-ferramentas)).

## O botão +

- **Novo chat**: uma conversa com o agent escolhido, numa pasta de projeto, com a autonomia padrão do
  projeto ou, sem ela, a das Configurações (em destaque, com aviso, quando é **Total**). Por
  baixo é uma tarefa com `chat: true`: tem custo, busca e continuação como as outras, mas fica **fora do
  quadro, das listas e das contagens** (`GET /api/tasks` só traz os chats com `?chat=true`, ou tudo com
  `?chat=all`). **Virar tarefa** (`POST /api/tasks/{id}/promote`) a põe no quadro; **Chats recentes**
  reabre uma conversa. Na lateral, cada projeto lista os chats abertos na pasta dele em **Conversas**; clicar
  abre o chat aqui, e o que está na aba ativa fica marcado. Um chat que já está aberto na tela principal (pela
  rota da tarefa) não se repete no painel, que só avisa isso; em tela cheia ele aparece. O lápis ao lado do nome **renomeia** o chat (o nome aparece na aba e na lista).
  Já na primeira mensagem dá para anexar arquivos, citar arquivos do projeto com **@**, escolher modelo
  e esforço (botão ao lado de **Enviar**; o menu traz também os modelos dos outros agents, e escolher um
  deles troca o agent; com vários providers, cada um vira um submenu) e usar **↑** para trazer pedidos dos chats recentes. Depois, o
  campo da conversa é o mesmo da tela da tarefa (fila, arquivos, modelo e esforço; ver
  [Tela da tarefa](tarefa.md#campo-da-conversa)), e o rascunho também: o que você começou a escrever num
  lugar continua no outro.
- **Terminal**: o shell do daemon (`AV_SHELL`; sem ela, o seu `$SHELL`) num PTY, na pasta da tarefa aberta ou de um projeto (ver
  [Shell solto](terminais.md#shell-solto)).
- **Terminal do Claude Code / Oh My Pi / Codex**: a TUI do agent numa conversa nova.

Continuar uma sessão local como **chat do painel** também abre uma aba aqui (ver
[Sessões locais](sessoes.md#continuar-sessão)). O chat é o mesmo da tela da tarefa e da janela
**Ajuda**.

## Fechar

- Fechar a aba de um terminal encerra o processo; a de um chat só sai da tela.
- Esconder o painel não encerra nada.
- As abas abertas ficam salvas (`av.layout.panel`).

Os terminais em si (PTY, scrollback, efeitos) estão em [Terminais](terminais.md).
