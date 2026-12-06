# GitHub

Como o agent-vision lê as issues do GitHub para delegar tarefas a partir delas, comenta o resultado de
volta e muda o estado da issue. Esta página também descreve o que vale para todas as fontes (GitHub,
[Azure DevOps](azure-devops.md) e as [fontes de plugins](fonte-por-plugin.md)): o Delegar a partir de um
item, a janela **Work items**, o comentário do resultado e a mudança de estado.

## Configuração

Em **Configurações → Integrações → GitHub**:

- liga/desliga;
- **só atribuídas a mim**;
- **Testar conexão** confere a CLI e o login com o que está na tela, antes de salvar.

A integração vale para os projetos cujo remote do git está no GitHub: `github.com`, hosts `*.ghe.com` e
hosts do GitHub Enterprise configurados no `gh` (`GH_HOST` ou uma entrada no `hosts.yml` dele).

O daemon usa a CLI oficial `gh`, com o login que você já tem nela (`gh auth login`); ele não guarda token
nenhum. A configuração fica no SQLite do daemon (tabela `settings`, chave `integrations`).

O [bot de documentação](../app/bot-de-documentacao.md) usa o mesmo `gh` para ler PRs, releases e o branch
padrão e para publicar as edições da documentação como PR.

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

A lista traz até 50 itens. O daemon guarda cada lista por um minuto; as chamadas às CLIs têm 30 s de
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
  filtros da configuração só na janela. **Tipo** e **Tag** filtram o que já veio da fonte.
- **Agrupar por** coluna, tipo ou execução (esperando você, rodando, sem tarefa, falhou ou foi cancelada,
  concluída). Na coluna, o que não é de nenhuma do board fica em **Fora do board**. Os grupos recolhem, e
  durante uma busca todos abrem. As escolhas ficam em `av.workItems`, menos tipo e tag.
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
- O botão de atualizar consulta a CLI de novo, sem a cópia de um minuto do daemon.

## Comentar o resultado

Numa tarefa parada que saiu de uma issue ou work item, **Comentar na issue** (ou **no work item**) abre o
resultado da tarefa (mensagem final, branch e custo) num campo editável e publica como comentário, com o
seu login:

- GitHub: `gh issue comment`.
- Azure DevOps: `az boards work-item update --discussion`.

## Mudar o estado do item

No detalhe de um item da janela **Work items** (ou no menu dele na lista), o botão do estado lista os estados para os quais o item
pode ir (o atual vem marcado). Escolher um muda o item na origem, com o seu login; levar o item a um estado
que o fecha (`closed` no GitHub; Closed, Done, Removed, Resolved e afins nas outras fontes) pede
confirmação antes. Um erro da origem aparece na hora, e a lista é relida depois.

- **GitHub:** `open` e `closed`, por `gh issue reopen` e `gh issue close`. A fonte lista só issues; se o
  número for de um pull request (o `gh issue view` também os acha), só o estado atual aparece e mudar é
  recusado.
- **Azure DevOps:** os estados do tipo do item no processo do projeto (lidos pela API REST com
  `az devops invoke --resource workItemTypeStates`, já que o `az boards` não lista), e a mudança por
  `az boards work-item update --state`. Se a lista falhar, só o estado atual aparece; um estado que o
  processo não aceita volta com a mensagem do `az`.
- **Fonte de plugin:** os estados e a mudança são os que o plugin oferece
  ([Fonte por plugin](fonte-por-plugin.md)).

Pela CLI, `av source-state <tarefa>` lista os estados do item de onde a tarefa saiu (o atual com `*`) e
`av source-state <tarefa> <estado>` muda ([CLI](../../referencia/cli.md)). As rotas são
`GET /api/projects/{id}/work-items/{item}/states` e `POST .../state`, com os escopos `work_items:read` e
`work_items:write` ([API REST](../../referencia/api-rest.md)). Mudar o estado descarta as listas que o
daemon guardava da fonte.

## Estado dos repositórios

Além das issues, o daemon consulta o estado dos repositórios GitHub dos projetos cadastrados (CI, PRs,
issues) com `gh api graphql`, em lotes de até 50 repositórios por host. O resultado fica num cache próprio
com validade `AV_GITHUB_STATUS_SECS` (padrão 180 s; ver [Ambiente](../../referencia/ambiente.md));
adicionar ou remover um projeto invalida o cache. Rota: `GET /api/github/status` (ver
[API REST](../../referencia/api-rest.md)).

## Por dentro

As integrações ficam em `crates/core/src/integrations.rs`, atrás da trait `Integration` (listar, ler,
comentar, estados, mudar o estado e colunas do board). O provedor de um item é um id de texto (`github`, `azure_devops` ou o
id de um plugin); as duas embutidas são variantes em `Provider`/`Source`, e as fontes de fora do core
chegam pelo ponto de extensão `ExternalSources`, que o daemon preenche com as dos plugins. Abrir PRs ainda
não existe. As rotas (`/api/integrations*`, `/api/projects/{id}/integrations`, `/work-items`) estão na
[API REST](../../referencia/api-rest.md).
