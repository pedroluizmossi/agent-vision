---
id: quadro
title_en: Board
category: tutorial
order: 60
icon: SquareKanban
routes: ["/board", "/board/$projectId"]
---

# Quadro

Abra **Quadro** (`#/board`) e escolha uma visão no alto. Para localizar a tarefa que acabou de
delegar, comece por **Execuções**. Para decidir o que fazer depois, abra **Plano**.

| Visão | Responde | Mostra |
| --- | --- | --- |
| **Plano** | o que falta entregar | a árvore épico › feature › tarefa ([Planejamento](planejamento.md)) |
| **Trabalho** | em que pé está | a Entrada e as tarefas planejadas pelo estado, com a execução atual dentro do cartão |
| **Execuções** | o que as CLIs estão fazendo | as execuções dos agents, em lista agrupada por estado |

A busca e o projeto valem para as três. Clicar num item abre o detalhe dele ao lado, em qualquer visão. A
visão e o item aberto ficam no endereço (`?view=plan|work|executions&item=<id>`); sem visão no endereço,
vale a última usada (`av.boardView`).

## Trabalho

As colunas são o estado do item, que é do daemon:

| Coluna | O que tem |
| --- | --- |
| **Entrada** | o que está aberto no Azure DevOps, no GitHub e nas fontes de plugin e ainda não foi trazido |
| **Aberto** | tarefas planejadas ainda sem trabalho |
| **Em andamento** | tarefas com trabalho em curso |
| **Esperando você** | em espera de uma decisão ou em revisão |
| **Aceito** | tarefas aceitas nos últimos 7 dias, em 30 dias ou todas |

Só tarefas viram cartões; uma feature ou um épico aparece quando espera você. O cartão mostra o vínculo
externo, a feature e o projeto, a dependência que falta, a nota de quem espera e a execução atual: agent,
estado, tempo, o que está fazendo agora e custo. As outras execuções do item viram **+ N tentativas**.
A linha do alto resume quantos itens esperam você, estão em andamento e estão na Entrada. Cada
número leva à coluna. A busca vale
para título, descrição, feature e número externo.

### Arrastar no Trabalho

Arrastar só pede a ação; o cartão muda de coluna quando o daemon avisa.

| Arrastar | Efeito |
| --- | --- |
| da **Entrada** para **Aberto** | traz como tarefa (na faixa de uma feature, dentro dela) |
| de **Aberto** para **Em andamento** | abre o Delegar; recusado com dependência pendente |
| de **Esperando você** para **Aceito** | aceita o item em revisão; se ele exige integração, abre o detalhe |

Nenhum outro destino aceita o cartão.

### Entrada

- Lê as fontes do projeto, ou de todos. Os filtros **Atribuídos a mim** e **Sprint atual** são os mesmos
  da janela **Work items**.
- Esconde o que já está vinculado a um item planejado, em qualquer projeto. O mesmo item vindo de dois
  projetos aparece uma vez.
- Agrupa pela coluna da fonte (ou pelo estado), em grupos que recolhem; o que não é de nenhuma coluna do board
  fica em **Fora do board**. O cartão é o da janela [Work items](../integracoes/github.md#janela-work-items).
- **Não executados** esconde o que já teve tarefa, e **Tipo** filtra o que veio da fonte.
- O botão de trazer cria o item planejado já vinculado. O nível sugerido vem do tipo na fonte e da política do
  projeto; uma feature ou um épico trazido abre no Plano. A seta ao lado traz os outros níveis, **Trazer e
  delegar** e o projeto. Trazer não escreve nada na fonte.
- Com o mesmo board em vários projetos, a primeira vez pergunta o projeto, e as seguintes usam o mesmo.
- **Ligar execução existente** aparece quando uma tarefa que terminou bem já saiu do item e não responde por
  outro: ele entra **Em revisão** com ela, sem rodar de novo, e quem aceita é você. O custo que ela já teve
  não passa a contar no item.
- **Buscar na fonte ou nº**, no alto da coluna, consulta o Azure DevOps, o GitHub e as fontes de plugin pelo
  título (a partir de duas letras) ou pelo número. Ela procura em todos os itens abertos da fonte, fora de
  **Atribuídos a mim**, da **Sprint atual** e dos 50 listados; pelo número, também acha um item fechado. O
  que já foi trazido aparece como link para o item. A busca do alto do quadro faz o mesmo, junto com as colunas.
- Clicar no título abre o item na janela **Work items**.
- Uma fonte com erro ou sem a CLI não derruba as outras: o aviso no alto da coluna abre a lista. Cada fonte lista até 50 itens, e
  a coluna avisa quando cortou.

A configuração das fontes está em [Azure DevOps](../integracoes/azure-devops.md) e
[GitHub](../integracoes/github.md).

### Espaço

A Entrada é redimensionável. Uma coluna vazia fica estreita e cresce quando pode receber o cartão arrastado.

### Faixas

**Agrupar** divide o Trabalho por feature ou por projeto, com um cabeçalho de colunas só no topo e a
Entrada fixa à esquerda. A faixa da feature mostra o progresso, a execução coordenadora e as ações dela;
a de uma feature aceita começa recolhida. As colunas e faixas recolhidas, o agrupamento e o período ficam
no navegador (`av.boardWork`).

### Painel da sprint

O botão **Painel da sprint** (ou **Painel da sprint no quadro**, em Configurações → Trabalho → Planejamento e quadro) mostra embaixo,
só para leitura, o board da fonte dos itens. Os filtros **Atribuídos a
mim** e **Sprint atual** da Entrada valem também aqui: com **Sprint atual** desligado, aparece o board
inteiro, com os itens que não estão em sprint nenhuma. Só entram itens não encerrados. As colunas
seguem a ordem da fonte, com as vazias; as que ela não listou vão no fim. Cada item ligado mostra o estado
da execução, ou do item planejado, e abre o detalhe; os outros abrem na janela **Work items**. O painel
segue o projeto do quadro ou, em **Todos os projetos**, o escolhido nele. O tamanho fica em
`av.layout.board-sprint`.

## Execuções

As execuções ficam numa lista agrupada por estado. As tarefas isoladas que terminaram e ainda não foram
mescladas ficam em **Para revisar**, com o resumo do diff. **Aguardando subtarefas** e **Entrega retida**
só aparecem quando há execuções nelas.

Interromper, reenviar, mesclar e revisar o diff estão no menu `…` de cada linha.

### O que cada execução mostra

Cada linha mostra:

- modelo e esforço, a branch da worktree, custo e quantas mensagens a tarefa recebeu;
- as etiquetas (clicar numa delas filtra a lista por ela; o filtro **Etiqueta** volta a mostrar tudo);
- o resultado ou o motivo da falha, com a causa provável (ver [Tela da tarefa](tarefa.md#falhas));
- enquanto rodam, a ferramenta ou mensagem mais recente do agent;
- quanto a tarefa rodou (ícone de cronômetro) nas paradas, e o tempo correndo nas que rodam;
- a origem, quando a tarefa saiu de uma issue ou work item.

Uma tarefa **Na fila** diz por que ainda não começou: agendada para um horário, esperando a tarefa
anterior terminar ou esperando vaga no projeto (`Task.waiting`, que some quando ela começa). Num projeto
pausado, a linha diz "o projeto está pausado". O mesmo motivo aparece na tela da tarefa e no mural.

Uma tarefa rodando que não manda evento há mais que o limite de **Configurações → Trabalho → Acompanhamento → Avisar de
tarefa parada** (padrão 10 min) ganha o aviso "sem atividade há N min" no quadro, no mural Ao vivo e
na tela dela. O daemon guarda em memória a hora do último evento de cada CLI aberta
(`GET /api/tasks/activity`).

### Chats

Os seus [chats](chat.md) entram nas Execuções junto com as tarefas, com uma marca de chat ao lado do estado, e abrem na tela
de chat. Os antigos da Ajuda e os do planejamento ficam de fora. Na visão Trabalho só há tarefas planejadas.

**Chats no quadro e nas contagens** (Configurações → Geral) desligado deixa só as tarefas aqui, nas contagens, na página do
projeto, na tabela, no CSV e no resumo do dia. As conversas continuam na lateral e em **Aguardando você**.

### Subtarefas

As subtarefas delegadas pelos agents não viram linhas próprias nem entram nas contagens dos estados:

- A linha da tarefa mãe mostra um chip por subtarefa (agent e estado) e quantas já foram concluídas;
  um clique abre a lista com o link de cada uma.
- A linha de quem delegou também mostra o custo da árvore inteira, com uma barra de progresso. Passar
  o mouse mostra quantas estão rodando, concluídas, com falha e canceladas.
- A árvore é buscada logo quando o quadro sabe que a tarefa tem subtarefas (pelas subtarefas recentes)
  e, senão, só ao passar o mouse ou focar a linha.
- **Subtarefas como cartões no quadro** (Configurações → Trabalho → Planejamento e quadro) volta a mostrar cada subtarefa numa
  linha própria.
- **Mostrar custo da árvore nos cartões** (Configurações → Trabalho → Planejamento e quadro) desliga o custo e a barra.

A delegação entre agents está em [Orquestração](../orquestracao.md).

### Seleção e ações em massa

**Selecionar** liga o modo de seleção:

- Cada linha ganha uma caixa de marcar. Shift+clique marca um intervalo dentro do estado, e o botão no
  cabeçalho de cada estado marca todas as carregadas nele.
- A barra de ações em massa cancela as que rodam ou estão na fila, reenvia ou apaga as paradas e mescla
  as que estão em revisão, mostrando a quantas cada ação se aplica.
- **Mensagem** manda o mesmo texto (ex.: "rode os testes") para todas as tarefas paradas selecionadas
  que têm sessão, continuando a conversa de cada uma.
- As tarefas são processadas aos poucos e um único aviso resume o resultado ("3 reenviadas, 1
  falhou"); as que falharam continuam marcadas.
- Esc ou **Concluir** sai do modo.

### Filtros

- A lista é paginada e filtrada pelo daemon: por projeto, agent, **Quem pediu**, etiqueta, texto do título, do prompt ou da função e
  período (hoje, 7 dias ou tudo). O período não esconde o que está ativo nem o que aguarda revisão, e a
  tarefa mesclada conta também pela hora do merge.
- Os grupos de estado podem ser recolhidos.

### Teclado

A lista funciona pelo teclado, fora de campos de texto e diálogos:

| Tecla | Ação |
| --- | --- |
| `J`/`K` (ou ↓/↑) | próxima ou anterior execução |
| `H`/`L` (ou ←/→) | estado anterior ou seguinte |
| `Enter` | abre a tarefa em foco |
| `X` | marca ou desmarca (ligando o modo de seleção) |
| `Esc` | limpa o foco e a seleção |

Essas teclas aparecem na ajuda de atalhos (`?`) e mudam, como as outras, em **Configurações →
Atalhos**. Teclas do quadro só valem nele e podem repetir as do resto do app (ver
[Atalhos e paleta](atalhos-e-paleta.md)).
