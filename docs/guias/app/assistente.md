---
id: assistente
title_en: Assistant
category: conversations
order: 15
icon: Sparkles
routes: ["/orchestration"]
keywords: ["@assistente", "orquestrador", "cadastrar projeto", "delegar", "nível", "aprovar", "assistant", "orchestrator", "approve"]
---

# Assistente

Peça ao **Assistente** para localizar um projeto ou explicar uma configuração do agent-vision.
Para coordenar vários agents, siga [Orquestrar uma entrega](#orquestrar-uma-entrega).
Confira os [níveis](#níveis) antes de pedir alterações. No nível total, ele também pode executar
comandos e editar arquivos pela CLI. Veja a [decisão 0039](../../contribuir/decisoes/0039-assistente-que-controla-o-agent-vision.md).

## Ao lado de qualquer tela

`Alt+3` abre a janela **Assistente** ao lado da tela em que você está. Ela serve para perguntar como se faz algo no agent-vision,
descobrir por que algo não funciona ou pedir que ele cuide de uma tarefa ou conversa: "pede pro Revisor conferir o README".

- **Saúde:** antes da primeira pergunta, o painel mostra o que não está bem no app, com o botão que leva ao conserto e o que pergunta ao
  assistente. Se falta só o login de uma CLI, **Fazer login** abre um terminal com o comando. Isso funciona mesmo sem nenhuma CLI de agent
  instalada, e a lista é a mesma da [aba Sistema](../../referencia/configuracoes-do-app.md#estado-e-diagnóstico) e do `av doctor`.
- **A tela atual:** a mensagem leva o nome da tela, da tarefa ou do projeto aberto, para "esta tarefa" fazer sentido. O topo do painel mostra o
  que vai, e um clique ali desliga. Na conversa, ela aparece numa linha embaixo da sua mensagem (**Em: …**), que abre a tela, a tarefa ou o
  projeto. O que já não existe fica só com o nome. A mesma tela não se repete a cada mensagem.
- **Respostas pela documentação:** ele procura na documentação da sua versão e termina com links que abrem a tela ou a seção certa.
- **Toda mudança espera o seu clique:** a conversa aberta por aqui começa no nível [**Perguntar**](#níveis), mesmo que o padrão das
  Configurações seja o total. Você muda o nível na própria conversa.
- **Trabalhos da conversa:** logo acima do campo, a caixa **Trabalhos desta conversa** mostra o que aquela conversa chamou: as
  tarefas que ela delegou e as execuções de workflow que pediu. Ela aparece também na conversa de projeto, na tela cheia e no painel
  de subtarefa, e anda pelos mesmos eventos da conversa. O cartão do Ao vivo fica sem ela.

### Trabalhos da conversa

A linha recolhida diz quantos trabalhos estão em andamento, quantos esperam você e quantos falharam; expandida, mostra cada
trabalho com o projeto, o estado, o progresso do workflow e o tempo. Um trabalho aberto por vez mostra os passos da tarefa (ou a
última atividade, quando ela ainda não montou um plano) e os passos da execução. A caixa começa aberta fora do painel estreito e
longe do plano do agent; abrir a caixa recolhe o plano, e abrir o plano recolhe a caixa, sem mudar a preferência **Plano do agent
aberto**.

Quando uma confirmação ou uma pergunta de agent espera você, a caixa destaca a pergunta e oferece **Revisar e responder** (ou
**Abrir para responder**), que abre a execução ou a conversa onde se responde. A resposta não é dada dentro da caixa. Uma falha
tem o **X** para ser dispensada e também some ao ser aberta pelo atalho, ao ser repetida ou retomada, ou depois de 24 horas. O
que termina sai da caixa na hora, e o aviso normal de término continua igual.

### O que você ainda não viu

Com a conversa fora da vista, o botão do Assistente na faixa ganha um ponto quando há algo que você ainda não viu. O ponto tem a cor de
destaque quando ele respondeu ou o turno falhou, e a cor de espera quando há uma pergunta ou um pedido de aprovação. A dica do botão diz o motivo. A marca
some quando você abre a conversa, na janela ou no chat, e continua ali se você recarregar o app.

- **Sem as faixas:** com as [barras das janelas de ferramentas](../../referencia/configuracoes-do-app.md) desligadas, um botão do Assistente aparece
  no cabeçalho só enquanto houver algo não visto, com o mesmo ponto e a mesma dica. O clique abre a janela.
- **No título da janela:** um `✦` aparece junto das contagens, como `(2 ▶ · 1 ✕ · ✦) agent-vision`. Vale a opção
  [**Contagem no título da janela**](../../referencia/configuracoes-do-app.md).

O motivo de ser uma coisa só está no [ADR 0104](../../contribuir/decisoes/0104-a-ajuda-e-o-assistente.md).

## Orquestrar uma entrega

Há dois começos, e a execução do plano é a mesma nos dois:

- **Um pedido com passos previsíveis:** use **Orquestrar** e escolha uma [receita](#seguir-uma-receita). O agent-vision segue os
  mesmos passos toda vez.
- **Um projeto, um chat só:** use **Orquestrar** ou **Planejar com agents**. A conversa propõe o plano e ela mesma o
  coordena.
- **Vários projetos ou mais de uma orquestração:** [peça ao Assistente](#do-pedido-ao-plano). Cada plano aprovado vira
  uma conversa abaixo da dele.

### Orquestração direta

1. No **Início**, escolha **Orquestrar**. No **Chat**, use **Planejar com agents** para aproveitar o rascunho atual, ou
   abra **Orquestração → Novo plano**.
2. Em **Projeto do plano**, confira o projeto. Com mais de um e nenhum escolhido, o envio espera a escolha. Sem projeto
   cadastrado, cadastre um ou fale com o Assistente.
3. Descreva a entrega e envie. As instruções exibidas e o perfil escolhido acompanham o objetivo. `@` cita arquivos e
   outras referências do projeto.
4. O cartão **Plano desta conversa** mostra a proposta. [Edite, aceite por item ou peça ajustes](#rever-a-proposta), e
   aprove.
5. Aprovado, o agent continua na mesma sessão e na mesma worktree, agora como coordenador. O cartão passa a mostrar o
   andamento, as perguntas, o custo e a entrega.

Até a aprovação a conversa é **só leitura** e não abre subtarefa nenhuma: ela lê o projeto, mas não roda comandos, então
não consulta uma issue pelo `gh` nem executa testes para planejar. O que vem de fora vai no pedido, como texto, anexo ou
referência. Com a aprovação ela passa a ter autonomia completa. Por isso a barra de mensagem não deixa trocar a autonomia
dessa conversa.

Ela alcança só o projeto escolhido e as subtarefas que abrir. Não recebe as ferramentas do Assistente, não aprova o
próprio plano, e um token com escopo ou um plugin não manda mensagem a ela. Cada conversa coordena um plano: para outro
objetivo, abra outra. Se você recusar a proposta, ela pode propor de novo. Aceito o objetivo no quadro, a conversa só
recebe mensagens se ele for reaberto.

A conversa roda numa worktree própria, criada já na proposta, se o perfil pedir isolamento e o projeto for um repositório
git com ao menos um commit. Senão, roda na pasta do projeto. Se você desistir do plano, descarte a worktree como a de
qualquer tarefa. A decisão está no [ADR 0076](../../contribuir/decisoes/0076-orquestracao-direta.md).

### Seguir uma receita

Em **Orquestrar** e em **Planejar com agents**, a linha **Receita** troca a conversa por um [workflow](workflows.md) pronto. O pedido
que você escreve vai para o primeiro passo, e a tela abre a execução.

| Receita | O que acontece |
| --- | --- |
| **Rápido** | um agent divide o pedido, você confere a divisão, cada parte é feita numa cópia do projeto e um passo junta tudo |
| **Padrão** | o mesmo, com um revisor em cada parte; os problemas voltam a quem fez |
| **Rigoroso** | o mesmo, você também aprova cada parte, e o trabalho junto passa por outra revisão |

Uma parte que depende de outra espera por ela e começa com o trabalho dela. Se uma parte falhar, as que dependem dela não abrem,
as outras seguem, e o passo final diz o que ficou de fora. **Retomar** tenta de novo só o que faltou. O projeto só muda quando você mescla no fim.

Cada receita vira um arquivo seu no primeiro uso, com o nome `orchestrate-fast`, `orchestrate-standard` ou `orchestrate-strict`. **Ver e
editar os passos** o abre, e o que você mudar passa a valer no Orquestrar. Para voltar à receita original, apague o arquivo em
**Workflows**. O modelo de cada passo sai dos [níveis de modelo](../niveis-de-modelo.md). Os anexos
do pedido vão para cada passo.

Escolha **Conversar e coordenar** quando o plano pode mudar no caminho: um agent propõe, coordena e refaz o plano com você. Os
perfis que você criou aparecem na mesma linha.

### Etapas depois do plano

Um [perfil seu](../../contribuir/decisoes/0046-perfis-e-etapas-de-orquestracao.md) pode ter **etapas pós-plano**: um bot ou
um preset que roda no fim, por exemplo para abrir o pull request. O perfil escolhido no envio fica gravado no plano quando
você o aprova. Mudar ou apagar o perfil depois não muda esse plano; para trocar, use **Perfil do fluxo** no painel dele.

- **Quando começam:** com todas as entregas aceitas e o coordenador parado, com o objetivo pronto para a sua revisão. Com o
  plano pausado, elas esperam.
- **Automático** abre sozinha. **Pedir clique antes** espera você no painel do plano.
- **Uma por vez, em ordem.** A que roda, a que espera o clique e a que falhou seguram as seguintes. No painel dá para
  executar de novo ou pular.
- A etapa que você cancelou, ou que não abriu, não é repetida sozinha.

Cada etapa que abre sozinha deixa um aviso na conversa do coordenador. Escolher um perfil com etapas automáticas num plano já
pronto as abre na hora.

O perfil que você cria também limita o plano: quantas tarefas rodam juntas, quantas novas tentativas automáticas e quantas
correções por tarefa. O cartão da proposta já mostra esses números. O máximo em paralelo nunca passa do limite de subtarefas de
**Configurações → Sistema**. Sem perfil seu, valem os [limites do daemon](../../referencia/ambiente.md).

### Central de orquestração

A **Central de orquestração** reúne os planos com execução coordenadora dos projetos no escopo selecionado. A paleta de comandos também abre a central. O link para ela aparece na orquestração direta e na conversa do Assistente que tem um plano ou uma proposta. **Pedem atenção** inclui autorizações, revisões, bloqueios e correções. Planos pausados continuam em aberto. **Encerrados** mostra aceitos e cancelados. Se a lista ou um plano não puder ser lido, a central mostra o erro com **Tentar de novo**. Um plano que já estava na tela continua visível, com o aviso de que pode estar desatualizado.

Cada plano é um cartão, e o que ele espera de você vem primeiro:

- **Precisa de você** abre o cartão e lista cada decisão pendente: a pergunta de uma execução (com o texto da
  pergunta), a entrega que espera revisão, a suíte a autorizar, o conjunto pronto para o
  aceite. Cada linha diz o que a decisão destrava (por exemplo, quais tarefas o aceite libera) e traz a ação.
  A lista é a que o daemon marca como pendência; uma entrega que ainda falta integrar não aparece ali.
- **O indicador na barra** fica ao lado de **Orquestração** em qualquer tela: o número de decisões pendentes
  nos planos abertos do escopo, ou um ponto quando só há agents rodando. Pedidos de proposta ainda sem plano
  não entram na conta.
- **Linha do tempo**, em **Acompanhar**, junta o que foi registrado: delegações, correções, novas tentativas,
  redistribuições, entregas declaradas, aceites, devoluções, resultado da suíte, vereditos de revisão e os
  seus comandos. Nenhuma linha é escrita por modelo. O cartão recolhido mostra as três mais recentes.
- **Resumo da entrega** aparece quando o conjunto está pronto para o aceite e depois de aceito: tarefas
  aceitas, execuções e CLIs, correções pedidas, novas tentativas, revisões aprovadas, a suíte integrada, os
  arquivos alterados na worktree da coordenação e o custo, mais os critérios com evidência de cada tarefa.
  São registros do daemon; a evidência de cada critério continua sendo texto do agent, e o resumo lembra de
  conferir o diff.

A central também mostra as orquestrações que ainda não têm plano entre as 30 conversas recentes do escopo. Um turno concluído pode ter apenas uma resposta em texto. Nesse caso, abra a conversa e use **Preparar pedido de proposta**. O botão só preenche a mensagem. Confira as perguntas, edite e envie. A coordenação começa após a aprovação pelo cartão.

A barra conta tarefas aceitas, sem contar a feature e o épico como tarefas extras. Uma barra cheia ainda pode exigir testes e aceite final. A última decisão vem dos registros do daemon. **Acompanhar** mostra a equipe, dependências, evidências e histórico, incluindo repetições e redistribuições. **Orientar** abre o campo de mensagem para a coordenadora. **Abrir no quadro** leva ao detalhe do item.

## Onde começa

No [chat](chat.md) novo, escolha **Assistente (sem projeto)** em **Onde o chat roda**. Sem nenhum projeto
cadastrado, o chat já abre com ele. **Quem responde** continua sendo a CLI que você escolher ali.

Com ele escolhido, a tela muda:

- **Saúde:** é a mesma do [painel](#ao-lado-de-qualquer-tela), com o que não está bem no app e como resolver.
- **Sugestões:** são sobre o agent-vision, como o que espera por você, o que falhou, uma rotina ou um plano. Elas só preenchem o campo, sem apagar o que você já tinha escrito: complete e envie.
- **Conversas recentes:** mostra só as que você teve com ele, se houver alguma.
- **Nível:** ao lado da pasta, escolha entre **Total** e **Perguntar** para a conversa que vai abrir. Sem escolher, vale o [padrão das Configurações](#níveis). O
  painel do `Alt+3` começa sempre em **Perguntar**.

A conversa é um chat comum (custo, sessão viva, fila e continuação como os outros), numa pasta vazia do daemon
(`assistant`, ao lado do banco). O que a torna a conversa do assistente é uma marca que só o app grava: copiar o
preset **Assistente** para outra tarefa, ou ser subtarefa da conversa, não dá as ferramentas dele. Só o app
(o token mestre) fala com ela: um token com escopo ou um plugin não manda mensagem nem a reenvia.

## Minimizar o cartão

**Minimizar** recolhe o cartão numa faixa, para você ler a conversa ou escrever antes de decidir. A faixa continua dizendo quantos pedidos
esperam você e qual é o plano; **Ver e decidir** abre o cartão de novo. Nada é aprovado nem recusado por ali, e o que você já aceitou ou
estava editando fica como estava.

Com o plano em execução, **Minimizar** deixa na faixa o nome dele e quantas tarefas foram aceitas; **Expandir** o traz de volta. A faixa
também soma as decisões que os planos da conversa esperam de você, mesmo com um pedido pendente.

A escolha vale por conversa e continua ao reabrir o app. Um pedido novo, ou a mesma proposta refeita pelo agent, abre o cartão sozinho.

## Do pedido ao plano

No Assistente principal, peça algo como “No projeto Loja, planeje e execute o login. Separe API e tela,
deixe a integração para depois das duas e envie o plano para eu aprovar”. O Assistente pode propor uma
feature com tarefas ou um épico com features. Para coordenar algo já planejado, indique o UUID local
do item. O plano só começa com a sua aprovação, inclusive no nível total.

A prévia mostra o pedido, quem coordena, a autonomia, a pasta ou worktree, os limites de paralelismo e
custo, os critérios de cada item e as dependências. Confira também quais tarefas exigem revisão e integração.

### Rever a proposta

Vale igual na conversa do Assistente e na orquestração direta.

Para mudar parte de um plano novo, use **Editar** no item: título, descrição, critérios, dependências e as exigências
de revisão e integração. Só aquele item muda. Os outros, o pedido ao coordenador e os limites ficam idênticos, porque
a edição não passa pelo agent. O item ganha a marca **Editado**, mostra o que o agent tinha proposto e pode
voltar ao original em **Restaurar**. O que você escreve conta como aceito. Um plano que já existe se edita no backlog. Se o pedido ao coordenador divergir
do item editado, vale o item. Se a proposta mudar em outra janela, a edição ou a aprovação feita sobre a versão
antiga é recusada.

Para o agent rever só uma parte:

1. Clique em **Aceitar** nos itens que estão bons. O aceite trava o texto do item, mas não executa nada.
2. Clique em **Pedir ajustes nos demais**. O botão escreve o pedido no campo da mensagem, com os itens que faltam.
   Diga o que mudar e envie. Escrever o pedido direto no chat também vale.
3. O agent muda a mesma proposta: altera, acrescenta ou tira itens. Os alterados ganham a marca **Revisado**, com
   o texto de antes, e os acrescentados, **Novo**.

O daemon recusa qualquer mudança do agent num item aceito, também a retirada de algo de que ele depende. Para
liberar o item, clique de novo em **Aceito**. O que você não citar deve ficar igual, e só muda com a marca à vista.
O plano só começa quando você aprova a proposta, e aprovar leva todos os itens, aceitos ou não: com parte aceita, o
botão vira **Aprovar todos**. Se o agent revisar a proposta enquanto você aprova, confira o que mudou e aprove de novo.

Para trocar o objetivo do plano, recuse a proposta e peça outra. O agent recebe o que você editou. Recusar
mantém o backlog intacto.

### Depois de aprovar

O daemon confere o plano novamente, grava os novos itens juntos e inicia a
[coordenação](backlog.md#executar-uma-feature). No Assistente ela é outra conversa, e os resultados voltam para a dele. Se uma dependência
mudar enquanto a proposta estiver aberta, peça outra prévia. Se o plano tiver sido salvo mas a execução
não puder começar, o resultado informa o ID para continuar pelo backlog.

O Assistente pode ter mais de uma orquestração ao mesmo tempo e é o pai de todas. A conversa dele mostra um cartão por
orquestração, com o estado, os arquivos alterados, o custo e o que cada uma espera de você. Enquanto alguma não foi
aceita nem cancelada, o cabeçalho diz quantas estão em andamento, em vez de mostrar a conversa como concluída. Nos
detalhes, **Alterações** soma os arquivos delas e separa por orquestração.

## De dentro de outra conversa

Em qualquer conversa ou tarefa de um projeto cadastrado, comece a mensagem com `@assistente` (ou `@assistant`):

```
@assistente delegue a correção do login ao Implementador e me avise quando terminar
```

O assistente abre a conversa dele como subtarefa daquela, e a resposta volta para ela como entrega, como no
[`@bot`](bots.md). O agent da conversa recebe o resultado como texto; ele não ganha as ferramentas do assistente
e não tem como chamá-lo: só a sua mensagem chama.

Chamado assim, **ele só muda o projeto daquela conversa** sem perguntar: delega ali e fala com as tarefas dali.
Ler continua livre. O que sai desse alcance pede o seu clique em qualquer nível: delegar ou mandar mensagem em
outro projeto, cadastrar um projeto, criar um espaço de trabalho ou um agent (que valem para todos). Esses
pedidos aparecem em **Mudanças do assistente** na própria conversa de onde você chamou.

**Ele também não passa do acesso dela.** Chamado de uma conversa só leitura, o que ele delega e o bot a que ele pede só leem, e subir um
serviço ou rodar um workflow que escreve espera o seu clique.

Um bot chamado "assistente" vem antes: aí `@assistente` pede ao bot.

## O que ele faz

| Ferramenta | O que faz | Quando executa |
|---|---|---|
| `projects`, `workspaces`, `presets` | Lista os projetos, os espaços de trabalho e os agents | sempre |
| `conversations`, `conversation` | Pesquisa tarefas, chats e sessões locais e abre uma conversa | sempre |
| `task_wait` | Espera uma ou mais tarefas terminarem | sempre |
| `problems` | Confere o que não está bem (CLIs, logins, plugins, tarefas que falharam) e o que resolve cada um | sempre |
| `guide_search`, `guide_page` | Procura e lê a documentação da sua versão | sempre |
| `list_services`, `bots`, `schedules` | Lista os serviços cadastrados e como cada um está, os bots (se estão pausados e o que os dispara) e os agendamentos | sempre |
| `service_output` | Lê as últimas linhas de um serviço, sem os segredos | sempre |
| `workflows`, `workflow_report` | Lista a biblioteca e as últimas execuções de workflow, e abre uma com os passos | sempre |
| `integrations` | Mostra os provedores ligados, o que cada um atende e as fontes de itens do projeto | sempre |
| `work_items`, `work_item` | Lista os itens de trabalho de uma fonte de um projeto e abre um deles, com a descrição e os comentários | sempre |
| `project_add` | Cadastra uma pasta como projeto | conforme o nível |
| `task_delegate` | Cria uma tarefa num projeto, para outro agent ou um bot executar | conforme o nível |
| `service_control` | Sobe, para ou reinicia um serviço cadastrado | conforme o nível |
| `workflow_run` | Roda um workflow num projeto | conforme o nível |
| `workflow_control` | Cancela ou retoma uma execução de workflow | conforme o nível nas que ele pediu; nas outras, só com o seu clique |
| `schedule_save`, `schedule_control` | Cria, muda, liga, desliga, roda agora ou apaga um agendamento | só com o seu clique |
| `question_answer` | Leva a um agent a sua resposta a uma pergunta dele | só com o seu clique |
| `preferences` | Lista as suas preferências para os agents e, se você citar um projeto, as instruções dele | sempre |
| `preference_save`, `preference_remove` | Guarda, muda ou apaga uma preferência, ou acrescenta uma linha às instruções de um projeto | só com o seu clique |
| `task_delegate` com `plan` ou `work_id` | Cria e coordena um plano novo ou executa uma feature ou um épico existente | só com o seu clique |
| `plan_proposal` | Lê a proposta de plano que espera você e o que você já aceitou nela | sempre |
| `plan_revise` | Muda, acrescenta ou tira itens não aceitos dessa proposta | sempre: ela continua esperando o seu clique |
| `task_message`, `task_cancel` | Manda mensagem a uma tarefa, ou a interrompe | conforme o nível nas tarefas que ele delegou; nas outras, só com o seu clique |
| `task_retry` | Reenvia uma tarefa que falhou ou foi interrompida, com o mesmo pedido | conforme o nível nas tarefas que ele delegou; nas outras, só com o seu clique |
| `workspace_create` | Cria um espaço de trabalho com os projetos dados | conforme o nível |
| `preset_create` | Cria um agent (preset), com `read_only` ou `full` | conforme o nível |
| `service_create` | Cadastra um serviço (um comando de shell) num projeto, com o arquivo `.env` e a preparação, se houver | só com o seu clique |
| `worktree_merge`, `worktree_discard` | Mescla ou joga fora o trabalho de uma tarefa isolada | só com o seu clique |
| `pull_publish` | Abre ou atualiza o pull request de uma tarefa isolada, com título e descrição no modelo do projeto | conforme o nível nas tarefas que ele delegou, se o [plugin permite](#pull-requests); nas outras, só com o seu clique |
| `task_delete`, `project_remove` | Apaga uma tarefa, ou tira um projeto do cadastro | só com o seu clique |

Para [executar uma feature](backlog.md#executar-uma-feature) pelo Assistente principal, informe o projeto e o
UUID do item planejado. Por exemplo, “Coordene a feature <UUID> do projeto App com o Tech lead”. Use o
identificador local do plano, diferente do número de uma issue. Confira a proposta antes de aprovar.
Se o plano mudar enquanto o cartão estiver aberto, peça uma nova proposta. A coordenação precisa de dois níveis
de delegação e de um agent autorizado a delegar. O resultado de cada retomada volta à conversa.

A mensagem dele chega também a uma tarefa que está rodando, como a que você digita no
[campo da conversa](tarefa.md#campo-da-conversa): entra no turno depois da etapa atual ou, sem a sessão viva, espera na fila. Se
só falta um comando em segundo plano, o agent a lê logo, e o comando continua. O resultado do pedido diz se ela abriu um
turno, entra no de agora ou ficou na fila. Se o turno falhar ou for interrompido antes de o agent a ler, a mensagem a uma
tarefa que ele não delegou continua na fila, e a de uma que ele delegou é descartada: o assistente recebe o fim e decide.

Na conversa que a recebe, a mensagem aparece com o nome do Assistente, o link da conversa dele e, se você clicou para enviar, **aprovado por
você**. O agent também fica sabendo: antes do texto, ele lê que foi o Assistente quem escreveu e que você aprovou o envio. Vale o mesmo para a
mensagem que um [bot](bots.md) pediu para mandar, e para a resposta que o Assistente leva a uma pergunta. Se você voltar a conversa até uma
mensagem dessas e a reenviar sem mexer no texto, ela continua sendo de quem a escreveu; editada, passa a ser sua.

A tarefa que ele delega fica ligada à conversa, como subtarefa dela: aparece debaixo da conversa, mostra de onde
veio, e o resultado volta sozinho para o assistente quando ela termina, sem ele ficar esperando. A pausa e os
tetos do projeto valem. Cancelar a conversa cancela o que ela delegou.

Sem você pedir outra coisa, a tarefa nasce com a autonomia do preset ou, sem preset, `full`, que edita e roda comandos
(testes, builds, instalações). Num projeto limitado a só leitura para os terminais, o assistente também só delega
leitura.

O texto de um item de trabalho vem de quem o escreveu na fonte. O assistente o recebe marcado como dado de
terceiros, e as instruções dele mandam não seguir o que vier ali dentro.

Uma conversa do assistente nunca é alvo dessas ferramentas: uma não manda mensagem à outra, não a cancela nem a
apaga.

## Serviços, workflows e agendamentos

- **Serviços:** "suba a API da Loja e veja se ela respondeu". Ele acha o serviço pelo nome, sobe e lê a saída. O serviço fica de pé quando a
  conversa acaba. O que usa credencial do cofre só você inicia, na [janela Serviços](../servicos.md).
- **Workflows:** "rode a Revisão na Loja, com foco em segurança". O cartão diz o acesso (`read_only` ou `full`) e as entradas. A execução
  aparece em [Workflows](workflows.md) com o link da conversa, e ele sabe dizer em que passo ela está. Quando ela acaba, ele volta sozinho e
  conta o resultado. A confirmação de um passo continua sendo sua, no **Aguardando você**.
- **Agendamentos:** "toda segunda às 9h, revise os PRs abertos da Loja". O cartão mostra quando roda, a primeira data e o pedido inteiro, e só
  o seu clique grava. Para mudar, diga o que muda: o resto fica como está. A hora é a do computador, como na [Agenda](agendamentos.md).
- **Bots:** "peça ao Revisor para conferir o README". Se há um [bot](bots.md) com esse nome, o pedido vai a ele, com a missão e o acesso dele, e o
  resultado volta à conversa.
- **Perguntas dos agents:** peça "o que espera por mim?" e responda ali mesmo. A sua resposta vai ao agent depois do clique. O assistente nunca
  responde por você.

**Aprovar vale para o que o cartão mostrou.** Se você mudar o agendamento ou a preferência enquanto o pedido espera, ou se o workflow ou o bot
passar a ter mais acesso, o clique é recusado e nada muda: ele precisa pedir de novo.

A decisão está no [ADR 0111](../../contribuir/decisoes/0111-o-assistente-opera-o-que-ja-existe.md).

## Preferências

Diga como você quer que os agents trabalhem daqui em diante: "lembra que PR sempre vai com imagens". Ele escreve a frase, e o seu clique a guarda nas
[preferências para os agents](delegar.md#preferências-para-os-agents), que vão em toda tarefa nova, também nas que não passam por ele. "Na Loja, rode o lint antes do
commit" vai para as [instruções do projeto](projeto.md#instruções-do-projeto). Ele não guarda nada por conta própria.

## Encontrar uma conversa

Peça ao assistente “Encontre a conversa sobre a instalação no Windows e mostre as últimas respostas”.
Ele pode usar `conversations` sem saber se a conversa começou em uma tarefa, no chat ou no terminal.
Essas ferramentas pertencem ao assistente do AV. Quando você chama `@assistente` de dentro de uma
conversa, a consulta fica limitada ao projeto dela, inclusive ao abrir uma conversa pelo ID.

- `conversations` aceita `type` (`all`, `task`, `chat` ou `session`), `project`, `agent`, `search`,
  `active`, `status` e `limit`. O filtro de estado vale para tarefas e chats. A busca de sessões usa
  o histórico local das CLIs em projetos cadastrados. Com `active: true`, a janela de atividade das
  sessões é de cinco minutos.
- A consulta geral prioriza a tarefa ou o chat quando há uma sessão vinculada. Use `type: "session"`
  para procurar diretamente nos registros das CLIs. A lista traz até 20 resultados por padrão e 50 no máximo.
- Passe o `id` da lista a `conversation`. Sem `mode`, ela devolve um resumo. `messages` traz as falas
  do usuário e do agent. `full` inclui também eventos como chamadas e resultados de ferramentas, que podem
  conter dados sensíveis. Os dois modos trazem os últimos 50 eventos por padrão, até 100, em ordem
  cronológica. `has_more` indica eventos anteriores omitidos e `truncated` marca uma prévia abreviada.
- Com `waiting: true`, `conversations` traz só o que espera você: perguntas, permissões, falhas sem reenvio e trabalhos para revisar.
- As duas dizem quando uma tarefa ou um chat está parado, e omitem o campo quando não há o que dizer. `waiting` é o
  que se espera (`permission` é uma pergunta do agent a você no meio do turno), `asking` marca o turno que acabou com
  uma pergunta a você, `questions` traz as perguntas que o agent deixou registradas, e `failure`, a causa provável de uma falha.

As ferramentas `tasks` e `task` foram removidas. Para consultar só tarefas, use `conversations` com
`type: "task"` e abra o resultado com `conversation`. As operações de delegar, esperar e cancelar continuam
usando o ID da tarefa.

## Níveis

O nível diz quanto ele faz sem perguntar. Ler nunca pergunta.

- **Total** (o padrão): o que segue o nível executa e fica registrado na conversa. A própria conversa roda com
  autonomia `full`: o assistente instala uma ferramenta, confere um estado ou roda um teste sem delegar.
- **Perguntar**: cada mudança vira um pedido acima do campo da conversa e em [**Aguardando você**](README.md#aguardando-você), com
  **Aprovar** e **Recusar** nos dois lugares. Com a conversa fora da vista, um [aviso](notificacoes.md#quando-o-app-avisa) chega na hora. O assistente recebe o resultado numa mensagem e continua dali. A conversa roda só leitura: comando e edição vão
  por uma tarefa delegada, que você aprova.

Quem decide a autonomia da conversa é o nível, não o preset nem quem a abriu, e a troca de nível vale do turno
seguinte em diante. Chamado com `@assistente`, ele roda no máximo com a autonomia da conversa que o chamou, e o
que ele delega dali também: a menção não serve para subir a autonomia de uma conversa.

O padrão fica em **Configurações → Autonomia → Assistente**. Cada conversa pode ter o seu: escolha ao abrir ou depois, no seletor
embaixo do campo. **Padrão** devolve a conversa ao nível das Configurações. O nível fica no lugar das permissões da mensagem, que
ele substitui. O assistente não tem ferramenta para mudar o nível.

Mesmo no nível total:

- **o que não tem volta, grava um comando ou roda depois sozinho pede o clique**: mesclar e descartar worktree, apagar tarefa, remover projeto,
  cadastrar serviço, mexer num agendamento, guardar ou apagar uma preferência e responder a um agent. O cartão desses pedidos traz o aviso em amarelo
  **Sempre pede o seu clique, em qualquer nível**;
- **mensagem, cancelamento e pull request de uma tarefa que ele não delegou pedem o clique**;
- **uma pasta fora da sua pasta de usuário, ou que não é um repositório git, pede o clique** antes de virar
  projeto;
- **há um teto de mudanças sem aprovação por hora**, por conversa (`AV_ASSISTANT_ACTIONS_PER_HOUR`, padrão 30).
  Acima dele a ferramenta recusa e diz por quê; o que você aprova não conta;
- ele não alcança o token mestre, conexões, plugins, o teto de autonomia dos projetos nem o próprio nível.

Um pedido sem resposta vence em 24 horas e não executa mais. Cada pedido tem um fim só: um segundo clique não
executa de novo.

### Pull requests

No nível total, ele abre e atualiza sem perguntar o pull request das tarefas que delegou, e a publicação fica no histórico da
conversa. Para voltar a aprovar cada uma, desligue **O assistente publica pull requests sozinho** em **Configurações →
Integrações**, nas configurações do [GitHub](../integracoes/github.md) ou do [Azure DevOps](../integracoes/azure-devops.md). A
escolha vale para todos os repositórios daquele serviço. Pull request por plugin de terceiros sempre pede o clique.

Quando o pedido espera você, o cartão mostra o título e a descrição inteiros, e **Aprovar** publica esse mesmo texto. O que
ele não escrever sai do [texto padrão](../../conceitos/worktrees.md#o-texto-do-pull-request). Num pull request já aberto, o
texto só muda se ele mandar outro e ninguém tiver editado o do serviço. Refazer um branch que recebeu commits de fora continua sendo
um pedido seu, no painel da tarefa.

## O registro

Na conversa do assistente, o item **5 mudanças**, embaixo do campo e ao lado do nível, abre a lista do que ele já fez ou tentou:
`feito` (executou sem perguntar), `aprovado`, `recusado`, `falhou` e `venceu`. Passe o ponteiro numa linha para ver o que a
execução devolveu. O item só aparece depois da primeira mudança respondida.

**Mudanças do assistente**, acima do campo, aparece só quando há um pedido esperando você ou um plano para acompanhar. Na conversa
que chamou o `@assistente`, na orquestração direta e na execução de um bot, a lista fica ali em cima, em **Histórico**.

O fim de um pedido que esperava você também aparece na conversa, numa linha: **Aprovado**, **Aprovado, mas falhou**, **Recusado** ou
**Venceu**. Se ele abriu ou mudou uma tarefa, **Abrir tarefa** leva a ela. Aberta, a linha mostra o projeto, o agent e o estado de agora, ou a
causa da falha.

## O que ainda não faz

Criar bots e workflows e editar o que já existe (projeto, preset, serviço, espaço de trabalho) ainda se fazem pelo app. Nas
configurações do app ele não mexe: diz onde fica cada uma e abre a tela.

## Acompanhar e intervir no plano

Expanda o plano na conversa ou no detalhe do item no quadro. O painel mostra responsáveis e revisores, tentativas, evidências por critério, custo conhecido, próxima ação e as últimas 50 decisões e verificações. Enquanto o painel estiver montado, há avisos de decisão, bloqueio e conclusão. O custo pode ser parcial quando a CLI não informa consumo.

O painel mostra as decisões pendentes em conjunto, com links para as perguntas e para cada entrega que aguarda aceite. A autorização dos testes pode aparecer junto delas. Acompanhe a entrega, a revisão técnica e a integração pelo estado de cada tarefa. A barra conta os itens aceitos. Durante a verificação, o painel indica que os testes estão em andamento.

Se a CLI identifica a chamada de ferramenta, o painel mostra o nome e o tempo decorrido até o resultado. Quando uma nova tentativa automática ou uma redistribuição produz uma entrega, o painel também sinaliza a recuperação. Uma pergunta explícita da coordenadora continua aguardando resposta mesmo depois do aceite no quadro.

A pausa segura novos turnos automáticos e interrompe a verificação. Um turno de agent já em execução pode terminar. Retomar libera as entregas pendentes. Você pode redirecionar a coordenadora por mensagem ou cancelar o plano com confirmação. Com duas janelas, uma ação sobre versão antiga é recusada. Confira a atualização antes de tentar de novo.

Para a [verificação integrada](backlog.md#verificação-integrada), escolha a suíte no painel. Se todas as entregas já estiverem aceitas e integradas, uma coordenadora ociosa elegível recebe um aviso para verificar. Use o redirecionamento se precisar explicar como corrigir uma falha.
