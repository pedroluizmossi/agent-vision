# 0024. O quadro tem Plano, Trabalho e Execuções

- **Estado:** aceita; emenda a [0016](0016-planejamento-e-execucao-de-tarefas.md)
- **Data:** 2026-11-30

## Contexto

A [0016](0016-planejamento-e-execucao-de-tarefas.md) separou o item de trabalho da execução, mas as telas não
seguiram a separação. O mesmo trabalho aparecia em vários lugares: o backlog do projeto, o quadro de
planejamento (com épicos, features e tarefas como cartões do mesmo tipo), o quadro de execuções e o board da
fonte ao lado, ligado aos cartões por linhas.

- Misturar níveis num kanban conta o mesmo trabalho duas ou três vezes, e a feature muda de coluna sozinha.
- O board lateral repetia o Azure Boards ou o GitHub, e as linhas não diziam o que fazer com cada item.
- Pôr um item da fonte no plano eram duas operações (criar e vincular). Se a segunda falhasse, sobrava um item
  solto; e o mesmo externo podia ser vinculado a vários itens.
- Uma execução de item vinculado nascia sem origem: não dava para comentar o resultado na issue.

## Decisão

**O quadro tem três visões: Plano (a hierarquia), Trabalho (as tarefas, por estado) e Execuções (o que as CLIs
fazem). Um item da fonte só entra no plano por um pedido explícito, que cria o item e o vínculo numa operação
atômica.**

### As três visões

- **Plano** é a árvore épico › feature › tarefa, e a **Entrada**: os itens abertos da fonte ainda sem vínculo em
  nenhum projeto. Substitui o backlog do projeto como tela à parte.
- **Trabalho** é o kanban. **Só tarefas são cartões.** Feature e épico aparecem ali só quando pedem uma decisão
  (em espera ou em revisão). **Esperando você** reúne em espera e em revisão. Agrupar em faixas usa a feature.
- **Execuções** é a fila: um cartão por execução, com item planejado ou sem.
- O detalhe do item abre num painel, sobre qualquer visão, com as execuções, os critérios, o vínculo e as ações.
- O estado é do daemon. Arrastar um cartão pede a ação daquele estado (delegar, aceitar, pedir ajustes, reabrir);
  a coluna só muda quando o daemon muda o item.

### Trazer da fonte

- `POST /api/projects/{project_id}/work/import` lê o item na fonte e grava o item e o vínculo na mesma transação.
  O título e o corpo vêm de lá; critérios não são inventados. O usuário escolhe o nível e o pai, e
  `SyncPolicy.import` guarda, por projeto e provedor, o nível de cada tipo da fonte.
- **Um externo fica em um item só**, entre todos os projetos cadastrados. O endereço o identifica; sem endereço
  (fonte de plugin sem página), valem o provedor e o id no mesmo projeto. Vincular à mão segue a mesma regra.
- Nada é escrito na fonte fora da política de sincronização da 0016, que continua manual por padrão.
- Trazer pode **ligar a execução que já saiu do item** (`adopt`): quem delegou direto da fonte não precisa executar de
  novo. O item nasce em revisão, nunca aceito, porque a execução não viu critérios nem declarou a entrega. O uso já
  gravado dela não é reatribuído ao item.
- Só o token mestre traz, como as outras rotas do plano.

### Execução de item vinculado

- A execução leva o `source` do vínculo, com o título do item, quando quem envia não escolheu outro. Uma subtarefa
  com `work_item` leva o do próprio item; sem vínculo, herda o do pai.
- **Responder** é uma mensagem na execução: o item em espera volta a andar quando o turno começa, e a nota sai.
  **Pedir ajustes** devolve o item em revisão e depois manda a mensagem. Se a execução não pode continuar (a
  worktree foi mesclada, outra execução responde pelo item), a recusa diz o motivo, e o caminho é uma execução nova.

### O board da fonte

As linhas e o board lateral saíram. No lugar há um **painel da sprint**, opcional e **só leitura**, que mostra
os itens nas colunas da fonte, na ordem dela (`GET /api/projects/{id}/work-item-columns`).

## Consequências

- Cada informação tem um lugar: o que entregar no Plano, o que falta fazer no Trabalho, o que roda em Execuções.
- `GET /api/work` traz os vínculos (`links`), e a Entrada sabe o que já está no plano sem consultar item a item.
- Trazer depende da CLI da fonte na hora do pedido. Um item trazido não acompanha edições do título nem do corpo.
- Vínculos repetidos gravados antes desta decisão continuam lá e sincronizam; só não dá para criar outros.
- As colunas do Azure DevOps dependem do time. Sem ele, o painel agrupa pelo estado.

## Alternativas consideradas

- **Trazer tudo sozinho da sprint.** O plano viraria uma cópia da fonte, com itens que ninguém pretende
  executar aqui, e um filtro mudado lá criaria ou tiraria itens daqui.
- **Mostrar os itens da fonte como cartões do kanban, sem trazer.** Eles não têm critérios, execução nem aceite:
  metade das ações não valeria, e arrastar pareceria escrever na fonte.
- **Manter o board lateral com as linhas.** Duas cópias do mesmo trabalho lado a lado, e as linhas só funcionavam
  com os dois cartões visíveis.
- **Criar e vincular em duas chamadas no app.** Deixa item solto quando a segunda falha, e dois pedidos ao mesmo
  tempo vinculam o externo duas vezes.
- **Épicos e features como cartões, com filtro de nível.** Era o quadro anterior: o estado deles segue os
  filhos, então arrastar não quer dizer nada.
