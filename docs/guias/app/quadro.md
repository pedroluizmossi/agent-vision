# Quadro

O **Quadro** (`#/board`, ou `#/board/<projeto>` para um projeto) mostra as tarefas em colunas por
estado. Arrastar um cartão pede uma ação ao daemon, e o cartão muda de coluna quando o daemon avisa.

No alto, **Execuções** e **Planejamento** trocam o que as colunas mostram. Esta página trata das
execuções; o quadro dos itens planejados (épicos, features e tarefas pelo estado do item) está em
[Planejamento](planejamento.md).

## Colunas e ações

As tarefas isoladas que terminaram e ainda não foram mescladas ficam em **Para revisar**, com o resumo do
diff.

| Arrastar para | Efeito |
| --- | --- |
| **Cancelada** | interrompe a tarefa |
| **Na fila** | reenvia como tarefa nova |
| de **Para revisar** para **Concluída** | mescla a worktree na branch do projeto |

As mesmas ações, e a revisão do diff, estão no menu `…` de cada cartão.

**Aguardando subtarefas** e **Entrega retida** só aparecem quando há cartões nelas.

## Cartões

Os cartões mostram:

- modelo e esforço, a branch da worktree, custo e quantas mensagens a tarefa recebeu;
- as etiquetas (clicar numa delas filtra o quadro por ela; o filtro **Etiqueta** volta a mostrar tudo);
- o resultado ou o motivo da falha, com a causa provável (ver [Tela da tarefa](tarefa.md#falhas));
- enquanto rodam, a ferramenta ou mensagem mais recente do agent;
- quanto a tarefa rodou (ícone de cronômetro) nas paradas, e o tempo correndo nas que rodam;
- a origem, quando a tarefa saiu de uma issue ou work item.

Uma tarefa **Na fila** diz por que ainda não começou: agendada para um horário, esperando a tarefa
anterior terminar ou esperando vaga no projeto (`Task.waiting`, que some quando ela começa). Num projeto
pausado, o cartão diz "o projeto está pausado". O mesmo motivo aparece na tela da tarefa e no mural.

Uma tarefa rodando que não manda evento há mais que o limite de **Configurações → Tarefas → Avisar de
tarefa parada** (padrão 10 min) ganha o aviso "sem atividade há N min" no quadro, no mural Ao vivo e
na tela dela. O daemon guarda em memória a hora do último evento de cada CLI aberta
(`GET /api/tasks/activity`).

### Subtarefas

As subtarefas delegadas pelos agents não viram cartões nem entram nas contagens das colunas:

- O cartão da tarefa mãe mostra um chip por subtarefa (agent e estado) e quantas já foram concluídas;
  um clique abre a lista com o link de cada uma.
- O cartão de quem delegou também mostra o custo da árvore inteira, com uma barra de progresso. Passar
  o mouse mostra quantas estão rodando, concluídas, com falha e canceladas.
- A árvore é buscada logo quando o quadro sabe que a tarefa tem subtarefas (pelas subtarefas recentes)
  e, senão, só ao passar o mouse ou focar o cartão.
- **Subtarefas como cartões no quadro** (Configurações → Geral) volta a mostrar cada subtarefa como um
  cartão próprio.
- **Mostrar custo da árvore nos cartões** (Configurações → Geral) desliga o custo e a barra.

A delegação entre agents está em [Orquestração](../orquestracao.md).

## Seleção e ações em massa

**Selecionar** liga o modo de seleção:

- Cada cartão ganha uma caixa de marcar. Shift+clique marca um intervalo dentro da coluna, e o botão no
  topo de cada coluna marca todas as carregadas nela.
- A barra de ações em massa cancela as que rodam ou estão na fila, reenvia ou apaga as paradas e mescla
  as que estão em revisão, mostrando a quantas cada ação se aplica.
- **Mensagem** manda o mesmo texto (ex.: "rode os testes") para todas as tarefas paradas selecionadas
  que têm sessão, continuando a conversa de cada uma.
- As tarefas são processadas aos poucos e um único aviso resume o resultado ("3 reenviadas, 1
  falhou"); as que falharam continuam marcadas.
- Esc ou **Concluir** sai do modo.

## Filtros e faixas

- Cada coluna é paginada e filtrada pelo daemon: por projeto, agent, texto do prompt ou função e
  período (hoje, 7 dias ou tudo). O período não esconde o que está ativo nem o que aguarda revisão.
- Colunas podem ser recolhidas.
- O campo **Agrupar** divide o quadro em faixas: por projeto (em **Todos os projetos**) ou por
  etiqueta. Por etiqueta, uma tarefa com várias etiquetas aparece em cada faixa e as sem etiqueta ficam
  em **Sem etiqueta**.
- As faixas repartem as tarefas já carregadas, e **Carregar mais tarefas** busca a próxima página de
  todas as colunas.

Essas preferências ficam no navegador (`av.board`).

## Work items ao lado do quadro

O botão **Work items** do cabeçalho do quadro abre, ao lado (em cima, em telas estreitas), o board do
Azure DevOps do projeto, ou as issues do GitHub, com as colunas do board na ordem do fluxo (novo, em
andamento, revisão, feito).

- Uma linha liga cada cartão do Azure às tarefas que saíram dele: tracejada na fila, andando enquanto o
  agent trabalha e tracejada quando o cartão está rolado para fora da coluna.
- **Linhas até as tarefas** escolhe entre só as ativas, todas ou nenhuma. Passar o mouse num item ou
  numa tarefa destaca as linhas dele.
- Os filtros **Atribuídos a mim** e **Sprint atual** são os mesmos da janela **Work items**. Clicar num
  cartão abre o item nela, e o botão de enviar abre o Delegar com o item escolhido.
- Em **Todos os projetos**, o board mostra o projeto escolhido nele.
- No cabeçalho do board, **Mover para baixo das tarefas** (ou **para o lado**) troca a posição, e
  **Expandir** faz o board ocupar a área inteira do quadro (apertar de novo traz as tarefas de volta).
- O painel aberto, a posição, o expandido, o modo das linhas e os tamanhos ficam em `av.board` e
  `av.layout.board-items*`.

A configuração das fontes e a janela **Work items** estão em [Azure DevOps](../integracoes/azure-devops.md)
e [GitHub](../integracoes/github.md).

## Teclado

O quadro funciona pelo teclado, fora de campos de texto e diálogos:

| Tecla | Ação |
| --- | --- |
| `J`/`K` (ou ↓/↑) | próximo ou anterior cartão da coluna |
| `H`/`L` (ou ←/→) | coluna à esquerda ou à direita |
| `Enter` | abre a tarefa em foco |
| `X` | marca ou desmarca (ligando o modo de seleção) |
| `Esc` | limpa o foco e a seleção |

Essas teclas aparecem na ajuda de atalhos (`?`) e mudam, como as outras, em **Configurações →
Atalhos**. Teclas do quadro só valem nele e podem repetir as do resto do app (ver
[Atalhos e paleta](atalhos-e-paleta.md)).
