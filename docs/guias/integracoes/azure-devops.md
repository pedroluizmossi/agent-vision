# Azure DevOps

Como o agent-vision lê os work items do Azure DevOps (pelo board do time ou pelo remote do projeto) para
delegar tarefas a partir deles, e como trabalha com os [pull requests e repositórios](#pull-requests) do Azure Repos. O Delegar a partir de um item, a janela **Work items** e o comentário do
resultado funcionam igual ao GitHub e estão descritos em [GitHub](github.md#delegar-a-partir-de-um-item).

## Requisitos

O login é o que você já tem no `az`: rode `az login` uma vez. O daemon pede ao `az` um token do Azure DevOps, usa só nos pedidos à sua
organização e não o grava. A extensão `azure-devops` não é necessária.

Para usar um token pessoal, defina `AZURE_DEVOPS_EXT_PAT` no ambiente do daemon. Ele vale antes do `az login`; se o serviço o recusar
(um token vencido), o daemon passa ao login do `az`. Com mais de um tenant no `az`, ele acha o da organização. O token que o `az devops login`
guarda no chaveiro não é lido.

## Configuração

O Azure DevOps é um [plugin que já vem com o app](../plugins.md#os-que-já-vêm-com-o-app), ligado de início. Em **Configurações →
Integrações → Azure DevOps**, abra **Configurações**:

- Cole o **Link do board**, por exemplo `https://dev.azure.com/org/Projeto/_boards/board/t/Time/Stories`. Ele vale para a organização, o
  projeto e o time, mesmo com os campos de baixo preenchidos. O nível do backlog do endereço vale com **O do link, ou todos**.
- **Só os atribuídos a mim** e **Só a sprint atual do time**.
- **O assistente publica pull requests sozinho** (ligado). Vale no nível Total, para as tarefas que ele delegou; ver
  [Pull requests do assistente](../app/assistente.md#pull-requests).
- **Testar conexão** confere o login com o que está na tela, antes de salvar.

A configuração fica no SQLite do daemon (tabela `settings`, chave `plugin:azure-devops`).

## Board configurado ou remote

- **Com um board configurado**, ele vale para **todos os projetos**, mesmo os que têm o código no GitHub.
- **Sem board**, os projetos com remote no Azure DevOps (`dev.azure.com`, `*.visualstudio.com` e os
  endereços SSH deles) usam esse remote: o projeto inteiro, com os itens alterados nos últimos 180 dias.

## O que a lista mostra

A lista segue o board do time:

- as áreas do time;
- o nível do backlog (Stories = categoria de requisitos: User Story, PBI, Requirement ou Issue);
- os itens não encerrados (fora dos estados Closed, Done, Removed, Completed e Cut), com a coluna do board
  de cada um. Resolved conta como aberto: o item ainda espera verificação ou deploy.

Com o time configurado, o daemon lê também as colunas do board do nível escolhido, na ordem dele (em
**todos** os níveis, vale o de requisitos). Elas ordenam os painéis do app e ficam guardadas por cinco minutos. Sem time não há board.

Trazer um item para o plano ([GitHub](github.md#trazer-um-item-para-o-plano)) usa, por projeto, o nível
escolhido para cada tipo (User Story, Bug, Feature, Epic...).

Ao abrir um item, o daemon busca também o pai e os filhos (até 50) e os
comentários. Se essas consultas extras falharem, o item vem sem elas. Além do
que o GitHub traz, as instruções do Delegar ganham os passos para reproduzir, os critérios de aceite, o
item pai e os filhos.

## Texto, imagens e anexos

A descrição, os passos, os critérios e os comentários em HTML viram Markdown: títulos, listas (também as do Quill,
com recuo por classe), tabelas, código, links e imagens. O que é texto é escapado, então um `#` ou um `<` digitado no
item aparece como foi escrito. Um JSON colado com um item de lista por linha vira um bloco de código. Campo que o
Azure DevOps já guarda em Markdown não é convertido. É esse Markdown que vai nas instruções do Delegar.

- **Imagem anexada ao item** (`/_apis/wit/attachments/` da organização): o daemon baixa com o seu login, e
  o app mostra na janela **Work items**. Só png, jpeg, gif, webp e avif, até 10 MB (SVG não, por ser conteúdo de terceiros).
- **Imagem de outro site** (Zendesk, GitHub...): o daemon também baixa e o app mostra, sem credencial, cookie nem
  `Referer`. Só `https` na porta padrão, só a que está no texto do item, até 10 MB e 20 s, e nunca de um endereço da
  rede interna, nem por redirecionamento. O site vê o IP da sua máquina. Se ela exigir login, aparecem o motivo e
  **Abrir no navegador**.
- **Outros anexos** aparecem em **Anexos**, com nome e tamanho, e abrem no navegador (com o seu login do Azure
  DevOps).

## Vigia do board

O daemon relê de tempos em tempos a lista de cada board, com o seu login (padrão: a cada 5 min,
`AV_WORK_WATCH_SECS`). Projetos que usam o mesmo board dividem a leitura. A mesma vigia vale para os repositórios
do GitHub e para as fontes dos outros plugins ligados. Sem ninguém usando o app há 10 minutos, ela lê cinco vezes menos
(`AV_IDLE_WATCH_FACTOR`), a menos que um [bot](../app/bots.md#eventos) espere itens novos; ao voltar, a lista é relida na hora. Comparando com a leitura anterior, ela avisa:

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

O comentário do resultado entra na discussão do item, e a mudança de
estado usa os estados do tipo do item ([Mudar o estado do item](github.md#mudar-o-estado-do-item)).

## Pull requests

Num projeto com o remote no Azure Repos, valem as mesmas telas dos outros provedores: [abrir e atualizar o pull
request](../../conceitos/worktrees.md#abrir-um-pull-request) de uma tarefa, [acompanhar os
checks](../app/tarefa.md#pull-request), os [vínculos da conversa](../app/tarefa.md#prs-e-issues-da-conversa) e os [gatilhos de PR dos
bots](../app/bots.md). O repositório é sempre o do remote, mesmo com o board configurado em outro projeto.

**Checks.** Contam as políticas de build e de status da branch de destino, os status postos no pull request e os do último commit, cada um
uma vez. Um build que passou e expirou conta como pendente. Se uma dessas consultas for recusada, o agent-vision diz o motivo em vez de
mostrar só uma parte.

**O que falta para mesclar.** O pull request só aparece pronto se o merge de teste passou e todas as políticas obrigatórias foram
aprovadas. Um voto de espera ou de rejeição conta como mudança pedida. O tamanho em linhas não aparece: a API não o informa.

**Permissões.** Publicar pede **Contribute** e **Contribute to pull requests** no repositório. **Refazer o branch** pede também **Force
push**: o commit novo passa por uma branch temporária (`<branch>-av-…`), que some no fim. Um token pessoal precisa de **Code (Read &
write)** e **Build (Read)**, além do de work items.

**Limites do serviço:**

- **Permissão de execução.** A API não grava o bit de execução. Se um script sair sem ele, o agent-vision deixa um comentário no pull
  request com a lista e o comando para corrigir.
- **Descrição.** Vai até 4.000 caracteres. A mais longa é cortada ao abrir e recusada ao editar.
- **Clone.** O login do `az` não vale para o `git`: ao [clonar](../app/projeto.md) por HTTPS, use o credential helper da máquina ou SSH.
- **Vínculos.** O `az repos pr create` responde em JSON, sem o endereço da página, então o que o agent cria com ele não entra sozinho nos
  vínculos. Cite o endereço numa mensagem ou use **Vincular outro**. Os work items ligados a um pull request também não entram:
  concluir o pull request nem sempre os fecha.
- **Gatilhos dos bots.** A lista de concluídos cobre os últimos 30 dias, até 100 pull requests.

## Estado dos repositórios

O resumo mostra o último commit que teve build na branch padrão, os pull requests abertos (os seus, os seus com check falhando e os que
esperam a sua revisão, sem contar os pedidos feitos a um grupo) e os work items abertos do projeto, até 2.000. Dos seus, os checks de até 10
são conferidos. O que não puder ser lido fica de fora, com o motivo.
