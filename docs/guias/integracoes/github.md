# GitHub

Como o agent-vision lê as issues do GitHub para delegar tarefas a partir delas, comenta o resultado de
volta e muda o estado da issue. Esta página também descreve o que vale para todas as fontes (GitHub,
[Azure DevOps](azure-devops.md) e as [fontes de plugins](fonte-por-plugin.md)): o Delegar a partir de um
item, a janela **Work items**, o comentário do resultado e a mudança de estado.

## Configuração

O GitHub é um [plugin que já vem com o app](../plugins.md#os-que-já-vêm-com-o-app), ligado de início. Em **Configurações → Integrações →
GitHub**, abra **Configurações**:

- **Listar as issues dos projetos.** Desligado, os pull requests, o CI e os vínculos continuam;
- **Só as atribuídas a mim**;
- **Hosts do GitHub Enterprise**, separados por vírgula. O endereço colado do navegador (`https://git.empresa.com/`) também serve;
- **O assistente publica pull requests sozinho** (ligado). Vale no nível Total, para as tarefas que ele delegou; ver
  [Pull requests do assistente](../app/assistente.md#pull-requests);
- **Testar conexão** confere o login com o que está na tela, antes de salvar, e diz qual dos hosts escritos falhou.

**Desligar** para tudo: issues, estado dos repositórios, pull requests das tarefas, vínculos da conversa e gatilhos de PR dos bots. O que já
está vinculado continua guardado.

A integração vale para os projetos cujo remote do git está no GitHub: `github.com`, `*.ghe.com` e os hosts escritos na
configuração. Os que o `gh` já conhecia são preenchidos na primeira vez que esta versão sobe.

O login é o que você já tem no `gh` (`gh auth login`, ou `gh auth login --hostname <host>` em cada servidor próprio). O daemon o pede ao
`gh`, usa só nos pedidos à API do GitHub e não o grava ([Segurança](../../conceitos/seguranca.md)). A configuração fica no SQLite do
daemon (tabela `settings`, chave `plugin:github`).

## Delegar a partir de um item

Em **Delegar tarefa**, escolha um item aberto (busca pelo título, pelo número, ou colando o link, inclusive o de um board). Quando o projeto tem
as duas fontes, escolha antes entre GitHub e Azure DevOps.

- As instruções são preenchidas com o título, a descrição, os comentários mais recentes e o link do item
  (no Azure DevOps, também os passos para reproduzir, os critérios de aceite, o item pai e os filhos).
- A tarefa guarda a origem, que aparece no cartão do quadro e na tela da tarefa. Subtarefas delegadas
  por ela herdam a mesma origem.
- O conteúdo do item foi escrito por outras pessoas e vai para o prompt: vêm os 10 comentários mais
  recentes, cada um cortado em 4000 caracteres.
- A tarefa se vincula a um item, que recebe o comentário e conta nas listas, e guarda até 10 itens de
  **referência**, que subtarefas não herdam. Escolher outro item troca o texto do anterior no mesmo lugar (se ele
  não foi editado); desvincular tira o texto do item; o vínculo volta ao reabrir o Delegar com o texto
  ainda no rascunho.
- Trocar de projeto mantém o vínculo quando a fonte do item é a mesma no novo projeto: o mesmo repositório
  ou o mesmo board (o board configurado do Azure DevOps vale para todos os projetos). Enquanto confere, o
  Delegar não envia. Se a fonte for outra, não tiver página ou a conferência falhar, o vínculo é desfeito e
  o texto fica. Trocar de novo durante a conferência também o desfaz.
- Se as instruções citarem um item que não é o vinculado (texto editado ou vínculo desfeito ao trocar de
  projeto), o Delegar avisa e oferece **Vincular**, ou **Adicionar como referência** se já houver um vinculado.
  O texto não muda. Link de outra organização ou repositório é recusado.

A lista traz até 50 itens. O daemon guarda cada lista por um minuto; as chamadas ao serviço têm 30 s de
limite.

## Trazer um item para o plano

A **Entrada** do [quadro](../app/quadro.md) lista os itens abertos da fonte que ainda não estão no plano.
Trazer é sempre um pedido seu: o daemon lê o item e cria o épico, a feature ou a tarefa com o mesmo título e
descrição, já vinculado a ele. Nada é escrito na fonte, e critérios de aceite não são inventados.

- Um item da fonte fica em um item do plano só, entre todos os projetos. Trazer ou vincular de novo é
  recusado até o primeiro ser desvinculado.
- O título passa a ser do plano: mudar um lado não muda o outro. O estado só é sincronizado pela política do
  projeto, que começa manual ([Planejamento](../app/planejamento.md)).
- Uma execução do item vinculado já leva a origem, e o resultado pode ser comentado nela.

## Janela Work items

A janela de ferramentas **Work items** (à direita, fechada no começo; `Alt+5` ou o botão na faixa)
mostra os itens do projeto escolhido (o da tela de projeto aberta, se houver) agrupados pela coluna do
board, ou pelo estado nas issues.

- Os botões **Atribuídos a mim** e **Sprint atual** (só com time do Azure DevOps configurado) trocam os
  filtros da configuração só na janela. **Tipo** e **Tag** filtram o que já veio da fonte, e **Só o
  que mudou** aparece quando há itens com mudança que você ainda não viu.
- **Agrupar por** coluna, tipo ou execução (esperando você, rodando, sem tarefa, falhou ou foi cancelada,
  concluída). Na coluna, o que não é de nenhuma do board fica em **Fora do board**. Os grupos recolhem, e
  durante uma busca todos abrem. As escolhas ficam em `av.workItems`, menos tipo, tag e só o que mudou, que valem só para aquele projeto e aquela fonte.
- O item mostra o tipo, a prioridade, o pai, o prazo, os comentários, o bloqueio, há quanto tempo está no estado
  atual (ou, sem esse dado, há quanto tempo mudou), as tags e, sem **Atribuídos a mim**, o responsável. Os
  `[colchetes]` e códigos do começo do título vão para a linha de baixo, e o prefixo que a maioria repete
  some; o título inteiro fica no tooltip e no detalhe. Isso e as tags que indicam bloqueio se ajustam em
  **Configurações → Integrações**.
- `↑` e `↓` andam pelos itens, e `Enter` abre. Com a janela larga, o item abre ao lado da lista, que
  encolhe com a busca e os filtros; ali as ações de cada item aparecem no mouse ou no foco.
- Cada item diz quantas tarefas saíram dele e o estado (rodando, se alguma está ativa; senão o da mais recente),
  atualizado ao vivo. Contam as de **qualquer projeto** cuja fonte é a mesma organização do Azure DevOps ou o mesmo
  repositório do GitHub; as subtarefas não entram no número. Quem só citou o item como referência aparece à parte.
  Uma fonte de plugin conta só as do projeto.
- O detalhe lista as tarefas com agent, projeto, turnos, duração (do último turno), custo, branch e resumo, e o total de todas.
- Clicar abre o detalhe: descrição, pai e filhos (clicáveis), relacionados, pull requests, comentários
  recentes e as tarefas do item.
- **Delegar** abre o Delegar com o projeto e o item já escolhidos. O botão também está em cada item
  da lista, e o menu ao lado abre no navegador e muda o estado.
- O botão de atualizar consulta a fonte de novo, sem a cópia de um minuto do daemon.

## Comentar o resultado

Numa tarefa parada que saiu de uma issue ou work item, **Comentar na issue** (ou **no work item**) abre o
resultado da tarefa (mensagem final, branch e custo) num campo editável e publica como comentário, com o
seu login.

## Mudar o estado do item

No detalhe de um item da janela **Work items** (ou no menu dele na lista), o botão do estado lista os estados para os quais o item
pode ir (o atual vem marcado). Escolher um muda o item na origem, com o seu login; levar o item a um estado
que o fecha (`closed` no GitHub; Closed, Done, Removed, Resolved e afins nas outras fontes) pede
confirmação antes. Um erro da origem aparece na hora, e a lista é relida depois.

- **GitHub:** `open` e `closed`. A fonte lista só issues; se o número for de um pull request, só o estado atual aparece e
  mudar é recusado.
- **Azure DevOps:** os estados do tipo do item no processo do projeto. Se a lista falhar, só o estado atual aparece; um
  estado que o processo não aceita volta com a mensagem do serviço.
- **Fonte de plugin:** os estados e a mudança são os que o plugin oferece
  ([Fonte por plugin](fonte-por-plugin.md)).

Pela CLI, `av source-state <tarefa>` lista os estados do item de onde a tarefa saiu (o atual com `*`) e
`av source-state <tarefa> <estado>` muda ([CLI](../../referencia/cli.md)). As rotas são
`GET /api/projects/{id}/work-items/{item}/states` e `POST .../state`, com os escopos `work_items:read` e
`work_items:write` ([API REST](../../referencia/api-rest.md)). Mudar o estado descarta as listas que o
daemon guardava da fonte.

## Estado dos repositórios

Além das issues, o daemon consulta o estado dos repositórios dos projetos cadastrados (CI, PRs, issues). No GitHub, em lotes de até 50
por host; no Azure Repos, com [alguns pedidos por repositório](azure-devops.md#estado-dos-repositórios). O resultado fica num cache próprio com validade `AV_REPO_STATUS_SECS` (padrão 180 s; ver
[Ambiente](../../referencia/ambiente.md)); adicionar ou remover um projeto invalida o cache. Rota: `GET /api/repos/status` (ver
[API REST](../../referencia/api-rest.md)).

## Por dentro

O código fica em `crates/official-plugins/src/github.rs`, atrás do [contrato dos provedores](../../referencia/provedores.md). O core
(`crates/core/src/integrations.rs` e `providers/`) não conhece o GitHub: pergunta pela capacidade. As rotas estão na
[API REST](../../referencia/api-rest.md).
