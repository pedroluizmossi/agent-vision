# Azure DevOps

Como o agent-vision lê os work items do Azure DevOps (pelo board do time ou pelo remote do projeto) para
delegar tarefas a partir deles. O Delegar a partir de um item, a janela **Work items** e o comentário do
resultado funcionam igual ao GitHub e estão descritos em [GitHub](github.md#delegar-a-partir-de-um-item).

## Requisitos

O daemon usa a CLI oficial `az` com a extensão `azure-devops`, com o login que você já tem nela
(`az login` ou `az devops login`); ele não guarda token nenhum. `GET /api/system/tools`, usado pelo diálogo de
Configurações, mostra a versão, a conta e se a extensão está instalada.

```sh
az extension add --name azure-devops
az login
```

## Configuração

Em **Configurações → Integrações → Azure DevOps**:

- Cole a URL do board, por exemplo `https://dev.azure.com/org/Projeto/_boards/board/t/Time/Stories`:
  organização, projeto, time e nível do backlog são preenchidos.
- **só atribuídos a mim** e **só a sprint atual**.
- **Testar conexão** confere a CLI e o login com o que está na tela, antes de salvar.

A configuração fica no SQLite do daemon (tabela `settings`, chave `integrations`).

## Board configurado ou remote

- **Com um board configurado**, ele vale para **todos os projetos**, mesmo os que têm o código no GitHub.
- **Sem board**, os projetos com remote no Azure DevOps (`dev.azure.com`, `*.visualstudio.com` e os
  endereços SSH deles) usam esse remote: o projeto inteiro, com os itens alterados nos últimos 180 dias.

## O que a lista mostra

A lista segue o board do time:

- as áreas do time (`az boards area team list`);
- o nível do backlog (Stories = categoria de requisitos: User Story, PBI, Requirement ou Issue);
- os itens não encerrados (fora dos estados Closed, Done, Removed, Resolved, Completed e Cut), com a
  coluna do board de cada um.

Ao abrir um item, o daemon busca também o pai e os filhos (até 50, numa consulta WIQL por id) e os
comentários (por `az devops invoke`). Se essas consultas extras falharem, o item vem sem elas. Além do
que o GitHub traz, as instruções do Delegar ganham os passos para reproduzir, os critérios de aceite, o
item pai e os filhos.

O comentário do resultado é publicado com `az boards work-item update --discussion`, e a mudança de
estado usa os estados do tipo do item ([Mudar o estado do item](github.md#mudar-o-estado-do-item)).
