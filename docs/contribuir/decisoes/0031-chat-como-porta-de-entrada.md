# 0031. O chat é uma porta de entrada do app

- **Estado:** aceita; a [0072](0072-uma-tela-so-de-conversa.md) uniu a tela do chat à da tarefa
- **Data:** 2026-12-05

## Contexto

Quem vem do Claude Code no terminal ou do Claude Desktop trabalha conversando: abre, escreve, vê o agent editar.
No agent-vision o motor dessa conversa já existia (sessão viva, aprovações, perguntas, plano, fila, imagens,
[0028](0028-sessao-viva-do-claude-code.md) a [0030](0030-perguntas-plano-e-fila-na-conversa.md)), mas o produto a
tratava como um extra:

- o chat morava no painel inferior, atrás de **+ → Novo chat**, e a tela inicial e a ação principal eram de tarefas;
- a edição do agent aparecia na conversa como o JSON da ferramenta;
- não havia os comandos de barra nem um atalho para trocar o modo.

Três defeitos nas listas também apareceram:

- **Conversas**, na lateral, filtrava por projeto os 30 chats mais recentes de todos os projetos;
- o bot de ajuda e o assistente do planejamento também criam chats, e entravam nessas listas e no **↑**;
- a subtarefa de um chat nascia fora da marca e aparecia no quadro sem o pai.

## Decisão

- **Tela de chat na rota principal** (`#/chat`, `#/chat/<id>`), com link no cabeçalho, a ação **Novo chat** (tecla
  `c`, `Ctrl+Shift+O`) e um bloco **Novo chat** na Visão geral, primeiro na coluna principal. A pasta começa no
  projeto da rota, quando ela diz qual é. O começo de chat é um componente só (`NewChatForm`), usado pela tela, pela
  Visão geral e pelo painel, que continua para as conversas laterais. Clicar numa conversa da lateral abre a tela
  de chat.
- **A tela de chat tem o mesmo painel lateral da tarefa** (`TaskSidePanel`), recolhível, com as abas **Detalhes**,
  **Linha do tempo** e **Comunicação**, a identificação e origem da conversa (ID, copiar pedido, pai, retentativa),
  ambiente (pasta, branch, conta, modelo e metadados extras quando existirem), contexto e custo, alterações da
  conversa somadas e git da pasta, servidores, subtarefas, subagentes abertos pela CLI, em segundo plano, ferramentas,
  servidores MCP da CLI, etiquetas, critérios e notas. A conversa do projeto também oferece esse painel recolhível ao
  lado da conversa. Originalmente esta decisão mantinha um recorte menor e delegava linha do tempo, comunicação,
  etiquetas e critérios para **Abrir como tarefa**; como o chat é o mesmo `Task` no banco com os mesmos eventos, a
  paridade evita obrigar a trocar de tela para inspecionar a execução. O resumo final e as ações completas de tarefa
  continuam em **Abrir como tarefa**.
- **A origem do chat é um campo do spec** (`TaskSpec.chat_kind`: `panel`, `help`, `planning`; sem ele, `panel`),
  gravado no envio e filtrado pelo daemon (`?chat_kind=`). As listas de conversas do usuário pedem `chat=true`,
  `chat_kind=panel`, `roots=true`; a da lateral pede também o `project`, e o cache dela é relido quando um chat novo
  aparece (só o daemon sabe de qual projeto ele é, por causa dos projetos aninhados).
- **A subtarefa herda a marca e a origem do pai** (`Manager::delegate`), e `promote_chat` tira a marca da árvore.
- **Cada edição fica à vista na conversa, com o diff recolhido** (2026-12-28; antes, o diff vinha aberto): Edit,
  MultiEdit e Write (e o `edit`/`write` do Oh My Pi) viram uma linha abaixo da ferramenta, mesmo com o bloco fechado,
  com o arquivo e as linhas a mais e a menos. A linha abre o diff. Aberto por padrão, ele enchia a tela quando o agent
  fazia várias edições seguidas, o comum no Code Mode do Claude Code. O `file_change` do Codex vira a lista de arquivos.
  A prévia é a do cartão de aprovação (`permissionPreview`), com o limite de linhas da conversa. O diff compara as linhas
  do trecho: as iguais são contexto e não entram na contagem. A preferência **Edições do agent** o põe só dentro da
  ferramenta.
- **Os comandos de barra vêm da CLI.** O `system/init` do Claude Code traz `slash_commands` (embutidos, do projeto e
  skills) e, à parte, `terminal_slash_commands` (só da TUI). O adapter guarda os primeiros em
  `SessionStarted.commands`, sem os internos (`__`), e o campo da conversa os oferece ao digitar `/` no campo vazio.
  O comando vai como texto da mensagem; quem o executa é a CLI. As outras CLIs informam a lista por um pedido
  (`skills/list` no Codex, `get_available_commands` no Oh My Pi, `GetSlashCommands` no hub do Antigravity), e o daemon só
  trata como comando o que está nela: qualquer outro texto com `/` segue para o modelo. No Oh My Pi, ficam de fora os
  embutidos que mudam a sessão por trás do daemon e os que são código, que podem abrir um diálogo sem ninguém para responder.
- **Atalho de modo `Alt+M`**: Pode editar → Perguntar → Somente leitura. Total fica fora (tem aviso próprio no
  menu). Não é o Shift+Tab do Claude Code: no app ele volta o foco, e tirá-lo quebraria a navegação por teclado; o
  atalho pode ser trocado em Configurações → Atalhos.

## Consequências

- O `SessionStarted` de cada turno do Claude Code leva a lista de comandos (até 300 nomes) para o log.
- Chats antigos da ajuda e do planejamento, gravados sem `chat_kind`, contam como `panel` e continuam nas listas de conversas.
- A lateral faz uma consulta de conversas por projeto aberto nela.
- O começo de um chat não tem o menu de `/`: a lista só existe depois do primeiro turno da sessão.

## Alternativas consideradas

- **Tornar a Visão geral um chat.** Tirava de quem usa o app como orquestrador a tela que ele já tem; o bloco e a
  rota dão a porta de entrada sem trocar a tela inicial.
- **Unir o chat e a conversa do projeto com o coordenador** ([0018](0018-feature-executada-por-um-coordenador.md)).
  Os dois são conversas, mas o coordenador delega e fica no quadro; a união pede uma decisão própria.
- **Marcar a origem em `meta`.** `meta` é do usuário e editável, e o filtro precisaria de "sem a chave".
