# GitHub

Como o agent-vision lê as issues do GitHub para delegar tarefas a partir delas e comenta o resultado de
volta. Esta página também descreve o que vale para as duas integrações (GitHub e
[Azure DevOps](azure-devops.md)): o Delegar a partir de um item, a janela **Work items** e o comentário
do resultado.

## Configuração

Em **Configurações → Integrações → GitHub**:

- liga/desliga;
- **só atribuídas a mim**;
- **Testar conexão** confere a CLI e o login com o que está na tela, antes de salvar.

A integração vale para os projetos cujo remote do git está no GitHub: `github.com`, hosts `*.ghe.com` e
hosts do GitHub Enterprise configurados no `gh` (`GH_HOST` ou uma entrada no `hosts.yml` dele).

O daemon usa a CLI oficial `gh`, com o login que você já tem nela (`gh auth login`); ele não guarda token
nenhum. A configuração fica no SQLite do daemon (tabela `settings`, chave `integrations`).

## Delegar a partir de um item

Em **Delegar tarefa**, escolha um item aberto (busca pelo título, ou pelo número). Quando o projeto tem
as duas fontes, escolha antes entre GitHub e Azure DevOps.

- As instruções são preenchidas com o título, a descrição, os comentários mais recentes e o link do item
  (no Azure DevOps, também os passos para reproduzir, os critérios de aceite, o item pai e os filhos).
- A tarefa guarda a origem, que aparece no cartão do quadro e na tela da tarefa. Subtarefas delegadas
  por ela herdam a mesma origem.
- O conteúdo do item foi escrito por outras pessoas e vai para o prompt: vêm os 10 comentários mais
  recentes, cada um cortado em 4000 caracteres.
- A tarefa se vincula a um item só. Escolher outro item troca o texto do anterior no mesmo lugar (se ele
  não foi editado); desvincular tira o texto do item; o vínculo volta ao reabrir o Delegar com o texto
  ainda no rascunho.
- Se as instruções citarem um item que não é o vinculado (texto editado ou projeto trocado), o Delegar
  avisa.

A lista traz até 50 itens. O daemon guarda cada lista por um minuto; as chamadas às CLIs têm 30 s de
limite.

## Janela Work items

A janela de ferramentas **Work items** (à direita, fechada no começo; `Alt+5` ou o botão na faixa)
mostra os itens do projeto escolhido (o da tela de projeto aberta, se houver) agrupados pela coluna do
board, ou pelo estado nas issues.

- Os botões **Atribuídos a mim** e **Sprint atual** (só com time do Azure DevOps configurado) trocam os
  filtros da configuração só na janela. A escolha fica em `av.workItems`.
- Cada item mostra um selo com quantas tarefas saíram dele e o estado (rodando, se alguma está ativa;
  senão o da mais recente), atualizado ao vivo.
- Clicar abre o detalhe: descrição, pai e filhos (clicáveis), comentários recentes e as tarefas do item.
- **Delegar** abre o Delegar com o projeto e o item já escolhidos. O botão também aparece ao passar o
  mouse na lista.
- O botão de atualizar consulta a CLI de novo, sem a cópia de um minuto do daemon.

## Comentar o resultado

Numa tarefa parada que saiu de uma issue ou work item, **Comentar na issue** (ou **no work item**) abre o
resultado da tarefa (mensagem final, branch e custo) num campo editável e publica como comentário, com o
seu login:

- GitHub: `gh issue comment`.
- Azure DevOps: `az boards work-item update --discussion`.

## Estado dos repositórios

Além das issues, o daemon consulta o estado dos repositórios GitHub dos projetos cadastrados (CI, PRs,
issues) com `gh api graphql`, em lotes de até 50 repositórios por host. O resultado fica num cache próprio
com validade `AV_GITHUB_STATUS_SECS` (padrão 180 s; ver [Ambiente](../../referencia/ambiente.md));
adicionar ou remover um projeto invalida o cache. Rota: `GET /api/github/status` (ver
[API REST](../../referencia/api-rest.md)).

## Por dentro

As integrações ficam em `crates/core/src/integrations.rs`, atrás da trait `Integration` (listar, ler e
comentar). Um serviço novo é uma variante em `Provider`/`Source` e uma implementação dela. Abrir PRs ainda
não existe. As rotas (`/api/integrations*`, `/api/projects/{id}/integrations`, `/work-items`) estão na
[API REST](../../referencia/api-rest.md).
