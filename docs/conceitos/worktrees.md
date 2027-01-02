---
id: worktrees
title: Worktrees
title_en: Worktrees
category: advanced
order: 30
icon: GitBranch
keywords: [isolamento, merge]
---

# Worktrees

Como funcionam as tarefas isoladas numa `git worktree`: onde ficam, como o trabalho volta para o
projeto (mesclar ou descartar), a limpeza das worktrees e das pastas órfãs, e por que o daemon usa a
libgit2 em vez do binário `git`. O código está em `crates/core/src/git.rs` e
`crates/core/src/manager/projects.rs`.

## Para que serve

**Isolar numa worktree** (ao delegar, ou `av run -w`) faz o agent trabalhar numa branch própria, numa
`git worktree` fora da pasta do projeto. Assim vários agents podem mexer no mesmo repositório ao mesmo
tempo sem se atropelar, e nada chega à sua pasta até você revisar e mesclar.

Exige um repositório git com pelo menos um commit. Mudanças sem commit do projeto e arquivos ignorados
(como `node_modules`) **não vão junto**: a worktree parte do `HEAD`. Para levar o `.env` e outros arquivos que o
projeto precisa para rodar, use o [`.worktreeinclude`](#arquivos-que-o-git-ignora).

## Como é criada

No envio da tarefa, antes de abrir a CLI, o daemon:

1. acha o repositório que contém a pasta da tarefa;
2. cria a branch `av/<id>` no `HEAD`, ou no último commit da [branch de partida](#escolher-a-branch-de-partida) (o `<id>` são os 8 primeiros caracteres do id da tarefa);
3. cria a worktree `av-<id>` dessa branch em `<pasta de worktrees>/av-<id>`;
4. grava na tarefa (`Task.worktree`) o repositório, a pasta, a branch, o commit de partida (`base`) e o
   estado `active`.

O agent roda na pasta da worktree **equivalente** à pasta da tarefa: se você delegou em
`repo/app/web`, ele roda em `<worktree>/app/web`. Essa subpasta é criada se não existir (ela pode não
ter nada rastreado). Fora de um repositório, ou num repositório sem commits, o envio é recusado.

### Escolher a branch de partida

A worktree parte da branch aberta na pasta do projeto. Para partir de outra, escolha-a ao lado de **Worktree isolada**, na
conversa nova, ou em **Branch de partida**, no Delegar (`base_branch` na API). A pasta do projeto continua na branch em que está.

- **O trabalho volta para a branch escolhida**: é nela que o merge entra e é contra ela que o pull request abre. Sem escolha,
  vale a branch que o projeto tiver aberta ao mesclar e, no pull request, a padrão do repositório.
- **A pasta do projeto só muda se essa branch estiver aberta nela.** Se ela estiver aberta em outra pasta, o merge é recusado: troque
  a branch de lá ou abra um pull request.
- **Uma branch remota** (`origin/x`) aparece se não há uma local com o mesmo nome. Para mesclar aqui, crie a local antes; o pull
  request não precisa dela. A lista é a da última busca (`git fetch`): o daemon não consulta o remoto.
- Para o pull request, a branch precisa estar publicada no serviço.

### Arquivos que o Git ignora

Crie um `.worktreeinclude` na raiz do repositório, com a sintaxe do `.gitignore`, para dizer quais arquivos ignorados
cada worktree nova recebe. É a mesma convenção do Claude Code:

```gitignore
# Variáveis de ambiente, em qualquer pasta
.env
.env.local
# Uma pasta inteira
certificados/
# Dentro de uma pasta que o Git ignora, dê o caminho
config/chaves/*.pem
```

Ao criar a worktree, o daemon copia do checkout de onde a tarefa parte os arquivos que casam com um padrão **e** que o Git
ignora ali. O que é versionado já está na worktree, e o que não é ignorado não vai. Sem o arquivo, nada é copiado. A
conversa mostra os nomes do que foi copiado e do que ficou de fora, com o motivo. Uma falha na cópia não impede a tarefa.

- **Vale para toda worktree de tarefa**: a sua, a de um bot, a de um passo de workflow e a de uma subtarefa. A subtarefa de
  um agent isolado copia da worktree dele, então versione o `.worktreeinclude` (ou liste-o nele mesmo).
- **Um padrão sem caminho não entra em pasta ignorada**: `.env` não procura em `node_modules`.
- **Limites**: 10 MiB por arquivo, 100 MiB e mil arquivos por worktree, e a busca para depois de 50 mil entradas.
- **Links simbólicos** não são seguidos nem copiados, nada sai de `.git`, e um arquivo que já está na worktree não é
  trocado. No Linux, as permissões são mantidas: um `.env` só seu continua só seu.
- **A cópia é da tarefa**: o que o agent mudar nela não volta para o projeto e se perde com a worktree.

O que foi copiado não entra no diff, no merge nem no pull request, mesmo que o agent mude o `.gitignore`. Se ele puser um
desses arquivos num commit, o merge é recusado até o commit ser refeito sem o arquivo, e o pull request sai sem ele. A
proteção vale para o caminho copiado: uma cópia que o agent faça com outro nome (`cp .env outro.txt`) entra como trabalho dele, e um
`git push` feito por ele não passa por essa conferência.

Para desligar a cópia em todos os projetos, use **Configurações → Trabalho → Delegação → Copiar os arquivos do
.worktreeinclude para as worktrees**.

### Onde ficam

Na pasta `worktrees` ao lado do banco (`~/.local/share/agent-vision/worktrees` no Linux, com o banco
no lugar padrão), ou em `AV_WORKTREES`. A aba **Sistema** mostra a pasta em uso. Ver
[Ambiente](../referencia/ambiente.md).

### Subtarefas

Uma subtarefa delegada por outro agent vê a mesma pasta que o pai (inclusive a worktree do pai, se ele
estiver numa). Se o pedido não disser se ela deve ser isolada:

- um preset que não pede worktree roda na pasta do pai;
- uma subtarefa só leitura roda na pasta do pai;
- as outras tentam uma worktree própria e, fora de um repositório git, rodam na pasta do pai.

Na pasta do pai, a subtarefa vê tudo o que está lá, inclusive o que o pai editou e não commitou. Na worktree
própria, não: ela parte do último commit quando a subtarefa abre.

O pai leva o trabalho da subtarefa para a pasta dele com as ferramentas `merge` e `discard` do MCP
([Orquestração](../guias/orquestracao.md)).

### Passos de workflow

Num workflow, o trabalho isolado segue as dependências. O passo com `worktree: true` abre uma worktree, e quem depende
dele continua nela, vendo tudo o que ele mudou. Quando chega mais de um trabalho isolado, o passo diz o que quer:

- `worktree: true`: uma worktree nova, que já nasce com todos juntos. Cada um entra como num merge; um conflito falha o
  passo dizendo os arquivos. Acerte pela conversa de um dos passos e retome a execução. O mesmo vale para um submódulo
  com mudanças sem commit, ou num commit que nenhuma branch do remoto dele tem: só o ponteiro viajaria.
- `worktree: false`: a pasta do projeto, sem ver o que está isolado.

Um laço com `worktree: true` abre uma por item, e por isso conta como mais de um. O item que
[espera outros](../referencia/workflows.md#itens-que-esperam-outros) já nasce com o trabalho deles. Quem revisa um passo trabalha na
mesma pasta de quem fez, sem abrir outra.

Se o pedido cita a pasta do projeto pelo caminho inteiro, o agent recebe um aviso para trabalhar só na cópia.

A worktree é da tarefa do passo que a abriu, e é nela que você revisa o trabalho de todos. Entre dois passos, como numa
confirmação, mesclar vale: o seguinte abre outra worktree a partir do projeto, que já tem o trabalho. Quando a execução
termina sem falhas, o daemon encerra as worktrees cujo trabalho já está inteiro na de outro passo, e sobra uma revisão só.

### Passos em outra máquina

O passo com [`machine`](../referencia/workflows.md#passo-em-outra-máquina) trabalha numa worktree da outra máquina, criada no commit exato de
onde ele deve partir. Um passo que escreve nunca usa a pasta do projeto, de nenhum dos dois lados.

- **Aqui fica uma worktree para receber o trabalho.** Ela nasce com o que os passos anteriores fizeram, e é de uma tarefa parada, sem conversa,
  que aparece em `review`. Mandar mensagem a ela, reenviar, bifurcar ou abrir no terminal é recusado: a conversa é a da tarefa remota.
- **O que volta entra por fast-forward**, com os mesmos commits. A partir daí vale o de sempre: o passo seguinte continua nela, a junção é um
  merge, um conflito diz os arquivos, e você revisa e mescla aqui.
- **Continuando a worktree de um passo daqui**, o que estava solto nela vira um commit antes de ir. Dois passos não a dividem ao mesmo tempo se
  um deles escreve e está em outra máquina: o que escreve lá [ganha uma própria](../referencia/workflows.md#passo-em-outra-máquina) se o outro
  também escreve, e senão o segundo espera e diz por quem.
- **Um passo só de leitura** sem trabalho isolado antes dele parte do último commit do projeto e não abre worktree aqui. Se a pasta tem mudanças sem commit, o passo avisa
  que elas não foram.
- **O que você pede lá depois de o passo acabar** também entra nela, se ela continua como estava
  ([o que acontece em cada caso](../referencia/workflows.md#passo-em-outra-máquina)).
- **Sem nada recebido**, a worktree de um passo que falhou ou foi cancelado é apagada.
- **A retomada** só reaproveita o passo se o commit que voltou ainda está na worktree dele.

### Worktree aberta pelo agent

O agent também pode abrir uma worktree por conta própria no meio da conversa, como o Claude Code faz com o `EnterWorktree`.
Ela é dele, e não do agent-vision:

- A tela mostra a pasta e a branch em que ele está (`Task.agent_folder`) e volta às da tarefa quando ele sai. Isso vale
  também depois de recarregar o app e de retomar a conversa.
- Ela não ganha **Mesclar** nem **Descartar**, não passa pela limpeza e não muda o estado da tarefa.
- As subtarefas e o terminal da tarefa continuam na pasta em que ela começou.
- Um `cd` num comando não conta como troca. Hoje só o Claude Code informa a pasta
  ([paridade entre as CLIs](../referencia/paridade-entre-clis.md)).

## Revisar, mesclar e descartar

Uma tarefa que termina bem com a worktree aberta fica em `review` (**para revisar**); mesclar ou descartar a
leva a `completed`. Em **Revisar mudanças**, no app,
ou com `av diff`:

- **Diff:** compara o commit de partida com o estado atual da worktree, incluindo arquivos novos e
  mudanças sem commit. Mostra até 300 arquivos (os outros são contados como omitidos), e o patch de cada
  arquivo é cortado em 256 KiB. Depois do merge, compara com o commit mesclado.
- **Se a branch passa a partir de outro commit** (`git reset --hard origin/main`, um rebase), o diff, o texto
  original dos arquivos e o pull request [passam a partir dele também](#de-onde-a-branch-parte).
- **Patch:** o diff inteiro, sem cortes, em formato `git apply` (`GET /api/tasks/{id}/patch`, que baixa
  `tarefa-<id>.patch`, ou `av diff --patch`).

E escolha:

- **Mesclar** (`av merge`): o que estiver solto na worktree vira um commit (mensagem: a primeira linha
  do prompt, até 72 caracteres; autor: o do `git config` do repositório, ou `agent-vision
  <agent-vision@localhost>`). Esse commit entra na [branch de partida](#escolher-a-branch-de-partida) escolhida, ou na atual do projeto, por fast-forward ou por um
  commit de merge (`Merge da branch 'av/<id>'`), e a pasta do projeto é atualizada se a tiver aberta. Depois a worktree e
  a branch são removidas, e a tarefa guarda o commit (o histórico do projeto mostra qual tarefa gerou
  cada commit).
  Num repositório entra um merge por vez, e um commit feito no projeto enquanto isso continua na branch: o merge parte dele. Se
  outro git estiver segurando a branch, o merge é recusado com um aviso para tentar de novo.
- **Descartar** (`av discard`): apaga a worktree e a branch. O que não foi mesclado se perde. Excluir a
  tarefa faz o mesmo.

O merge **não mexe em nada** quando:

- a tarefa não alterou nenhum arquivo (menos a entrega de um [plano isolado](../guias/app/backlog.md#verificação-integrada),
  que encerra como integrada);
- o projeto está com o `HEAD` destacado (faça checkout de uma branch antes);
- há conflito entre a branch da tarefa e a do projeto (a mensagem lista os arquivos; peça ao agent para
  atualizar a branch, continuando a conversa, ou resolva pelo terminal);
- o projeto tem mudanças locais em arquivos que a tarefa alterou (faça commit ou guarde-as antes);
- o agent parou com um conflito não resolvido ou um rebase pela metade na worktree (peça a ele para terminar ou desfazer).
  Um `git merge` já resolvido, só sem o commit, entra normalmente;
- a worktree saiu da branch da tarefa (`HEAD` destacado ou outra branch) e os commits dela ficariam de fora: a limpeza
  apaga a branch. Peça ao agent para voltar a ela ou trazer os commits;
- um commit da tarefa tem um arquivo [copiado do projeto](#arquivos-que-o-git-ignora);
- um submódulo inicializado na worktree tem mudanças sem commit, ou um commit que nenhuma branch do remoto dele tem: o
  repositório do submódulo sai junto com a worktree, e esse trabalho se perderia. Faça o commit e o push dentro dele.

Descartar funciona em todos esses casos.

Só uma tarefa parada pode ser mesclada ou descartada, e sem revisor rodando na worktree dela: enquanto a
revisão (a automática ou a pedida com `review`) estiver na fila ou rodando, mesclar e descartar são recusados com
"um revisor ainda roda nesta worktree"; espere ela terminar ou cancele-a. Apagar a tarefa, que leva a worktree
junto, é recusado do mesmo jeito, e uma revisão não abre numa worktree que está sendo mesclada, descartada ou
publicada. O mesmo vale enquanto um passo de workflow ou outra conversa (um ramo dela, uma subtarefa que você
retomou) trabalha nela. A worktree de uma subtarefa de um
agent isolado parte da dele: enquanto ela tiver mudanças que só existem lá, mesclar e descartar a de cima são recusados
("mescle ou descarte a dela antes"). Depois de mesclar ou descartar, a
worktree deixa de existir e a conversa não pode ser retomada; reenvie como tarefa nova.

Antes de remover a pasta, o daemon fecha as sessões paradas que ainda estão nela, a da tarefa e as de quem a
revisou. Se mesmo assim a pasta não sair (no Windows, basta um programa ou terminal aberto nela), o merge ou o
descarte vale do mesmo jeito: a tarefa mostra que a pasta ainda está em uso, e o daemon tenta de novo em intervalos
de 2 segundos a 10 minutos, também depois de reiniciar.

Enquanto a worktree está aberta, dá para continuar a conversa nela, inclusive mandando comentários
feitos nas linhas do diff (**Enviar N comentários ao agent**), abrir um terminal ou o editor nela.
A [revisão automática](ciclo-da-tarefa.md#revisão-automática) roda na mesma worktree.

### De onde a branch parte

O commit em que a worktree nasceu fica em `base`, mas o agent pode levar a branch para outro. O daemon lê o reflog do
`HEAD` da worktree para saber de onde ela parte agora. O **tronco** é a branch que recebe o trabalho (a escolhida no
envio ou a atual do projeto; se ela só existe no remoto, a de lá), o upstream dela e a
`main` ou `master`, local e de cada remoto. A branch do projeto deixa de contar enquanto for a da própria tarefa, como
depois de um `git checkout` dela, ou da branch do pull request, para testar.

| O que aconteceu na worktree | De onde o diff parte |
| --- | --- |
| Commits, `git commit --amend`, `reset` para um commit da própria tarefa, rebase abortado ou desfeito | De onde partia naquele ponto |
| `git reset`, `git checkout` ou rebase para um commit do tronco | Do commit novo |
| O mesmo para um commit fora do tronco: a branch da tarefa publicada, a de um subagente, outra branch do projeto | Da base mais nova que o commit contém: uma que a tarefa já teve ou o ponto em que ele se separa do tronco. O que há dali em diante aparece no diff, também o que é de outra pessoa |
| Fast-forward para o tronco, antes do primeiro commit | Do commit novo |
| Fast-forward para uma branch fora do tronco | De onde já partia, com os commits trazidos no diff |
| `git merge main` | De onde já partia, com o que veio da `main` no diff |
| `git update-ref` na branch da worktree | De onde já partia, mesmo se a branch foi para um commit do tronco |

Na dúvida, o diff mostra a mais em vez de esconder o que a tarefa fez. Para trabalhar sobre outra branch sem ver o
conteúdo dela no diff, deixe o projeto nela antes de delegar.

Um caso para conferir antes de publicar: o trabalho da tarefa foi integrado à mão numa branch do projeto que não é a
`main` (uma `dev`, por exemplo), e a worktree fez rebase para ela. O diff mostra também o que é da `dev`, e o primeiro
pull request levaria esses arquivos.

No começo e no fim de cada turno, o daemon grava onde o `HEAD` estava e a base dali (`trail`). Mesclar, apagar ou trocar
de branch no projeto depois disso não muda a base já conferida.

O git apaga as linhas antigas do reflog. Se o `HEAD` andou sem registro e o tronco se separa da branch mais adiante do
que a base conhecida, não há como saber de onde ela parte: o app avisa em vez de mostrar o diff, e o pull request não é
publicado. Peça ao agent para rodar `git rebase --force-rebase <branch do projeto>` na worktree e o diff volta. Sem o
`--force-rebase`, uma branch que já está sobre a do projeto não muda, e o reflog segue sem o registro. **Mesclar**
continua valendo, no app e no `av merge`, porque segue o histórico do git e não a base. A tarefa mesclada assim continua
com o aviso no lugar do diff.

No diff do **Último turno**, uma troca feita no meio do turno também não conta como mudança dele. A tarefa mesclada
guarda em `start` o ponto de partida que valia ao mesclar.

## Abrir um pull request

Em vez de mesclar na sua pasta, a tarefa em revisão pode virar um pull request no serviço do repositório, se o provedor dele
atende [`pulls`](../referencia/provedores.md#capacidades), como o GitHub e o Azure DevOps (decisão
[0038](../contribuir/decisoes/0038-pull-request-da-tarefa.md)). **Abrir pull request**, nos detalhes da tarefa,
ou **Verificar duplicatas e abrir pull request**, no menu, executa estes passos.

1. lê o que a worktree mudou desde o commit de partida (arquivos novos e mudanças sem commit incluídos);
2. cria o commit pela API do serviço, com o seu login, numa branch `av/<título>-<id>`. Não há `git push`: o
   binário `git` executaria a config e os hooks de pastas que os agents editam;
3. abre o PR contra o branch padrão do repositório, com o [texto](#o-texto-do-pull-request) que descreve a mudança.

Antes de criar uma branch, o daemon procura PRs abertos nas branches da worktree e da publicação.
Se encontrar algum, a criação para e você pode [vincular o PR nos detalhes](../guias/app/tarefa.md#pull-request).
Se a consulta falhar, tente novamente quando a conexão com o serviço voltar.

### O texto do pull request

O título é o mesmo no PR e no commit. Sem um título informado, vale o assunto do commit do agent, quando a worktree tem um
só desde o commit de partida. Senão, vale o título da tarefa, sem Markdown e cortado entre palavras.

A descrição padrão traz a resposta final do agent e a origem (a tarefa, a CLI e o modelo). O pedido não sai: ele pode ter
instruções internas. Na descrição e no título padrão, os caminhos da worktree ficam relativos e os outros caminhos da sua
máquina são removidos. Pelo app, você [revisa e edita os dois](../guias/app/tarefa.md#pull-request) antes de publicar, e
o que sai é o texto que está na tela. Nesse rascunho, se o repositório tem um modelo de pull request, a resposta do agent
entra na primeira seção dele. Sem revisão, o modelo não é usado. Todo texto passa pelo filtro de segredos, e as menções `@nome` são desarmadas.

### Acompanhar e atualizar

A tarefa **continua em revisão, com a worktree aberta**, e passa a mostrar o PR e os checks do CI. O daemon
consulta o serviço a cada `AV_TASK_PR_WATCH_SECS` (ou em **Consultar o pull request agora**). Com um check
falhando, **Enviar falhas do CI ao agent** continua a conversa com a lista do que falhou; depois da correção,
**Atualizar pull request** publica um commit novo em cima do anterior e não mexe no título nem na descrição do PR. A sessão viva da tarefa continua aberta
durante a publicação, e uma mensagem enviada nesse tempo é entregue quando ela termina, tenha dado certo ou não.

**Editar título e descrição** troca só o texto do PR, a partir do que está no serviço. Se alguém o editou depois que você
abriu o diálogo, a troca é recusada. Um pedido que não passou por essa revisão, como o do assistente, só troca o texto que
saiu do agent-vision e ninguém editou; senão, é recusado antes de publicar.

Se o branch do PR recebeu commits que não saíram daqui (o **Update branch** do GitHub, um push de outra pessoa),
atualizar avisa antes de publicar. **Refazer o branch** publica o trabalho da worktree de novo, a partir do commit
de partida, e tira esses commits do pull request. O aviso é o mesmo se a worktree passou a
[partir de outro commit](#de-onde-a-branch-parte) depois da última publicação.

Não publica quando:

- o repositório não tem o remote de um provedor que atende pull requests;
- o commit de onde a tarefa partiu não está no provedor (publique a branch do projeto antes);
- a tarefa não mudou nenhum arquivo, ou mudou mais de 100, ou há link simbólico, submódulo ou arquivo acima de
  4 MiB entre eles;
- o PR já foi mesclado ou fechado;
- o PR vinculado usa a branch padrão como origem ou o commit que ele tinha no momento do vínculo
  ainda não está no histórico da worktree. Nesse caso, integre o commit antes da primeira atualização.

O daemon não mescla o PR. Depois que ele é mesclado no provedor, a tarefa mostra **mesclado**. O PR aberto pelo agent-vision tem um commit
próprio, e os arquivos continuam soltos na worktree: descarte-a para encerrar. Com os commits do agent no PR, ela
[se encerra sozinha](#quando-o-pull-request-é-mesclado). Mesclar na pasta e descartar continuam valendo a qualquer momento.

### Quando o pull request é mesclado

Se o agent fez os commits e o PR saiu deles, aberto por ele ou por outra tarefa, o daemon encerra a worktree um dia depois de achar o trabalho
entregue. A conversa fica para leitura, com "Encerrada porque o PR #N foi mesclado" na linha do tempo, mas não continua. Isso só acontece com **tudo**
isto ao mesmo tempo:

- a tarefa está em revisão ou concluída, e nenhum PR criado por ela está aberto, em qualquer repositório. O só citado ou ligado à mão não conta;
- o último commit da worktree é o do PR mesclado, ou um anterior dele. Com squash vale o mesmo: a comparação é com a origem do PR;
- não há nada fora de um commit: arquivo modificado, no índice ou novo. Um arquivo ignorado também segura, se não existe igual no projeto
  (um `.env` editado). As pastas ignoradas inteiras, `*.log` e `*.tsbuildinfo` não contam;
- ninguém usa a pasta nem vai voltar a ela: turno, mensagem na fila, pergunta aberta, espera, subtarefa, revisor, serviço ou terminal.

| Situação | O que acontece |
| --- | --- |
| Três PRs, todos mesclados, nada novo | encerra depois do prazo |
| Dois mesclados e um aberto | espera |
| Um mesclado e um fechado sem mesclar | encerra só se o último commit entrou pelo mesclado |
| Todos mesclados, mas há commit ou arquivo novo | continua aberta, e a tarefa mostra o que sobrou |
| A pasta já não existe | vale a ponta da branch da tarefa; sem a branch, nada acontece |

O prazo de 24 horas conta da primeira conferência em que tudo isso vale, e continua contando se o daemon reiniciar. Uma mensagem nova, outro
commit, um arquivo solto ou um PR aberto recomeça a contagem; a pasta em uso só adia. Vencido o prazo, o daemon consulta o provedor e confere a pasta outra vez antes de encerrar.

Os detalhes da tarefa e **Worktrees abertas** dizem em que pé está: "O PR #12 foi mesclado. A tarefa se encerra um dia depois; uma mensagem nova adia."
ou, com algo de fora, "O PR #12 foi mesclado, mas a worktree tem 2 commits e 1 arquivo fora dele." A linha some quando um turno abre e é conferida de
novo na passada seguinte.

O daemon confere a cada 10 minutos, até 20 tarefas por vez, e não repete a mesma consulta antes de 30, a não ser a que encerra. Se ela falha, ou se o
commit do PR não está no repositório local, a worktree fica como está. Passos de workflow e entregas de um plano têm o próprio fechamento e ficam de fora. Para desligar, use
[Encerrar a tarefa quando o PR for mesclado](../guias/app/manutencao.md#encerrar-quando-o-pr-é-mesclado)
(decisão [0121](../contribuir/decisoes/0121-worktree-entregue-e-build-das-paradas.md)).

## Limpeza

Worktrees ocupam disco, então o daemon oferece estes caminhos:

- **Encerrar quando o PR é mesclado** ([acima](#quando-o-pull-request-é-mesclado)): apaga a pasta e a branch do que foi entregue há um dia.
- **Coveiro** ([Revisão](../guias/app/revisao.md#coveiro-o-que-já-morreu)): diz quais tarefas em revisão não têm mais o que aproveitar e descarta as que você
  marcar, com uma cópia de cada uma.
- **Build das worktrees paradas** ([Manutenção](../guias/app/manutencao.md#limpar-o-build-das-worktrees-paradas)): apaga só o `target` do Cargo e o do
  Maven. O do Cargo é quase todo o espaço de um projeto Rust. O trabalho fica, e o próximo build recomeça do zero.
- **Worktrees abertas** (**Configurações → Manutenção**, `GET /api/worktrees`): lista cada worktree que
  ainda existe com tarefa, branch, idade e espaço em disco, com um botão para descartar. O tamanho
  soma os arquivos sem seguir links e para depois de 200 mil entradas; nesse caso aparece como parcial.
- **Pastas órfãs:** a mesma lista mostra as pastas `av-*` da pasta de worktrees que não pertencem a
  nenhuma tarefa com worktree aberta (por exemplo, de uma tarefa apagada à mão ou de um banco antigo).
  O daemon só as aponta; apague-as você mesmo.
- **Limpeza de tarefas antigas** (**Manutenção**, `av prune`, ou `AV_PRUNE_DAYS`): apagar uma tarefa apaga
  junto a worktree dela, se ainda estiver aberta. As que aguardam revisão só entram se você marcar, e a
  limpeza automática nunca as apaga.

Remover uma worktree apaga a pasta só se ela for mesmo uma worktree ligada (com `.git` como arquivo ou ainda
registrada no repositório naquele caminho), e remove também a branch `av/<id>`.

## Por que libgit2

O daemon lê e escreve no git pela libgit2 (crate `git2`, com a libgit2 vendorizada no build), não pelo
binário `git`. O `git status` executa comandos da configuração do repositório (`core.fsmonitor`,
filtros, hooks), e os agents editam essas pastas: um agent poderia fazer o daemon executar o que ele
quisesse só mudando o `.git/config`. A libgit2 só lê os dados. Ver o
[ADR 0004](../contribuir/decisoes/0004-libgit2-em-vez-do-binario-git.md).

Consequências no código:

- Não troque chamadas da `git2` por `std::process::Command::new("git")`.
- A libgit2 é síncrona: o `Manager` chama as operações por `spawn_blocking`.
- A busca pelo repositório de um projeto não sobe até a pasta pessoal, para um repositório de dotfiles
  em `~` não "conter" todo projeto fora de um repositório.
