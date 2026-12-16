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

Em **Configurações → GitHub e Azure DevOps → Azure DevOps**:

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
- os itens não encerrados (fora dos estados Closed, Done, Removed, Completed e Cut), com a coluna do board
  de cada um. Resolved conta como aberto: o item ainda espera verificação ou deploy.

Com o time configurado, o daemon lê também as colunas do board do nível escolhido, na ordem dele (em
**todos** os níveis, vale o de requisitos), por `az devops invoke` nos recursos `backlogs` e `columns` da
área `work`. Elas ordenam os painéis do app e ficam guardadas por cinco minutos. Sem time não há board.

Trazer um item para o plano ([GitHub](github.md#trazer-um-item-para-o-plano)) usa, por projeto, o nível
escolhido para cada tipo (User Story, Bug, Feature, Epic...).

Ao abrir um item, o daemon busca também o pai e os filhos (até 50, numa consulta WIQL por id) e os
comentários (por `az devops invoke`). Se essas consultas extras falharem, o item vem sem elas. Além do
que o GitHub traz, as instruções do Delegar ganham os passos para reproduzir, os critérios de aceite, o
item pai e os filhos.

## Texto, imagens e anexos

A descrição, os passos, os critérios e os comentários em HTML viram Markdown: títulos, listas (também as do Quill,
com recuo por classe), tabelas, código, links e imagens. O que é texto é escapado, então um `#` ou um `<` digitado no
item aparece como foi escrito. Um JSON colado com um item de lista por linha vira um bloco de código. Campo que o
Azure DevOps já guarda em Markdown não é convertido. É esse Markdown que vai nas instruções do Delegar.

- **Imagem anexada ao item** (`/_apis/wit/attachments/` da organização): o daemon baixa pelo `az`, com o seu login, e
  o app mostra na janela **Work items**. Só png, jpeg, gif, webp e avif, até 10 MB (SVG não, por ser conteúdo de terceiros).
- **Imagem de outro site** (Zendesk, GitHub...): o daemon também baixa e o app mostra, sem credencial, cookie nem
  `Referer`. Só `https` na porta padrão, só a que está no texto do item, até 10 MB e 20 s, e nunca de um endereço da
  rede interna, nem por redirecionamento. O site vê o IP da sua máquina. Se ela exigir login, aparecem o motivo e
  **Abrir no navegador**.
- **Outros anexos** aparecem em **Anexos**, com nome e tamanho, e abrem no navegador (com o seu login do Azure
  DevOps).

## Vigia do board

O daemon relê de tempos em tempos a lista de cada board, com o seu login do `az` (padrão: a cada 5 min,
`AV_WORK_WATCH_SECS`). Projetos que usam o mesmo board dividem a leitura. A mesma vigia vale para os repositórios
do GitHub, pelo `gh`; fontes de plugin ficam de fora. Comparando com a leitura anterior, ela avisa:

- item que entrou na lista (novo no board ou atribuído a você) ou que saiu dela (fechado, reatribuído, movido de
  área ou apagado);
- comentário novo, pelo número de comentários (um comentário editado não conta);
- mudança de estado, coluna, responsável, prazo ou bloqueio. Uma edição em outro campo, de uma regra do processo
  ou de um bot, não avisa;
- menção a você nos últimos 30 dias (`@RecentMentions`). As menções aparecem também na janela **Atividade**.

O que você muda pelo app (estado, comentário do resultado) não volta como aviso; o que você faz direto no Azure
DevOps avisa como qualquer outra mudança. O cartão ganha um ponto de novo, a janela **Work items** mostra quantos
itens mudaram e quando foi a última leitura, e sai uma notificação, que pode ser desligada em Configurações →
Notificações. Abrir o item lê ele de novo na hora e apaga o ponto.

Tudo fica só na memória do daemon. Depois de reiniciar, a primeira leitura serve só de referência e não avisa nada.
Se o Azure DevOps falhar, vale o último resultado, com o erro à vista, e o daemon espera mais a cada falha seguida
(até uma hora).

## Comentar e mudar o estado

A janela **Work items** pede também pai, prioridade, bloqueio (`Blocked`), prazo, iteração, criador e a data em
que o item entrou no estado. Se a organização não tiver algum desses campos, a consulta é refeita só com o básico.
O motivo do bloqueio é um campo criado por cada processo: vale o `Custom.*` com "motivo" ou "reason" e
"imped", "bloque" ou "block" no nome. Pull requests do Azure Repos abrem direto; nos do GitHub, o Azure DevOps
não informa o repositório, e o botão abre o item.

O comentário do resultado é publicado com `az boards work-item update --discussion`, e a mudança de
estado usa os estados do tipo do item ([Mudar o estado do item](github.md#mudar-o-estado-do-item)).
