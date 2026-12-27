# 0039. Um assistente que controla o agent-vision

- **Data:** 2026-12-14
- **Estado:** aceita e implementada (`crates/core/src/assistant.rs`, `manager/assistant.rs`, `store/assistant.rs`;
  `crates/daemon/src/assistant_tools.rs`, `routes/assistant.rs`)

## Contexto

Quem abre o app sem projeto nem espaço de trabalho cadastrado tem um chat e nada mais: para o agent
trabalhar, alguém precisa antes cadastrar a pasta, escolher um preset e delegar, sempre pelo app. Um agent
não faz nada disso. As ferramentas de orquestração de uma tarefa só alcançam as subtarefas dela
([0007](0007-orquestracao-por-mcp-e-nao-acp.md)), as das sessões do terminal só delegam no projeto da pasta
([0020](0020-delegacao-pelas-sessoes-do-terminal.md)), e a CLI `av` só lista projetos.

Já existe um assistente sem projeto, o **Assistente code-index** da janela Ajuda (`ChatKind::Help`, preset
embutido, pasta `help` ao lado do banco): ele só lê e só responde. O que falta é um agent que **aja** sobre o
próprio agent-vision: cadastrar um projeto, montar um espaço de trabalho, criar um preset ou um serviço,
delegar em qualquer projeto e acompanhar o resultado.

Um agent com esse alcance é, na prática, o token mestre nas mãos de um modelo. Ele lê conteúdo que não é
confiável (README, issue, resposta de outro agent), e uma instrução plantada ali poderia cadastrar a pasta
errada e mandar um agent sem aprovações rodar nela. As regras que já valem apontam o caminho: o que abre
shell, lê ou grava arquivos ou mexe na configuração do daemon fica fora da tabela de escopos
(`crates/daemon/src/scopes.rs`); o agent propõe e o usuário salva (`service_propose`,
[0032](0032-servicos-e-segundo-plano-na-conversa.md)); publicar é sempre clique do usuário
([0033](0033-bot-de-documentacao.md), [0038](0038-pull-request-da-tarefa.md)).

## Decisão

1. **O assistente é o orquestrador mestre, e é um papel, não um poder de toda tarefa.** Um preset embutido,
   **Assistente**, dá as instruções; o poder vem de uma marca na conversa. Ele nasce normalmente de um chat: o
   chat sem projeto abre com ele. As ferramentas de controle são uma fonte nova (`ToolSource`), entregue só à
   tarefa com a meta `assistant.role` e sem tarefa mãe (`assistant::is_conversation`). O namespace `assistant.*`
   da `meta` é do daemon, como `bot.*` e `schedule.*`: só o token mestre (o app) o grava, então um token com
   escopo ou um plugin não abre uma conversa dessas. Copiar o preset, reenviar a tarefa ou ser subtarefa dela não
   herda o poder. A conversa continua sendo um chat comum (`ChatKind::Panel`), para aparecer nas listas de
   conversas. A CLI é a que o usuário escolhe ao abrir o chat, e o preset nasce com ela na primeira vez.
2. **A conversa roda com a autonomia do nível.** Ela abre numa pasta vazia do daemon (`assistant`, ao lado do
   banco, como a `help`). No nível total a CLI roda `full`: o assistente executa direto o que é rápido e delega
   o que é longo, paralelo ou merece revisão. No nível perguntar roda só leitura, e o que executa é a tarefa
   delegada com o clique. Quem impõe é o daemon, no envio e a cada turno (`assistant_spec_autonomy`), venha o
   que vier do cliente ou do preset. A do `@assistente` não passa da autonomia de quem chamou, e o que ela
   delega também não.

   *Revisto em 2026-12-14.* A primeira versão deixava a conversa sempre só leitura, para não juntar no mesmo
   agent as ferramentas de administração e o shell. A separação não protegia nada: no total ele já criava,
   sem clique, uma tarefa `full` que roda qualquer comando. Sobrava uma sessão a mais, o custo e a espera.
3. **As ferramentas têm três classes**, e a classe decide o que acontece com a chamada:

   | Classe | Exemplos | O que acontece |
   |---|---|---|
   | Ler | projetos, espaços de trabalho, tarefas, presets, serviços, bots, agendamentos, uso | executa |
   | Mudar | cadastrar projeto, criar espaço de trabalho ou preset, delegar, mandar mensagem e cancelar (nas tarefas que ele delegou) | depende do nível (item 4) |
   | Sem volta, para fora, comando ou sem usuário na frente | remover projeto, apagar tarefas, mesclar ou descartar worktree, abrir pull request, cadastrar serviço, comentar num item, criar ou mudar bot e agendamento, mensagem e cancelamento em tarefa de outra origem | sempre o clique do usuário |

   **Fora do alcance, em qualquer nível:** o token mestre e os tokens de API, conexões e credenciais, plugins,
   o teto de autonomia dos projetos, o próprio nível do assistente, shell, editor e arquivos.

   A regra que separa as duas primeiras classes da terceira é a que já existe: **sem o clique, o assistente só
   alcança o que uma rota com linha na tabela de escopos já faz**. O que é só do token mestre (cadastrar um
   serviço, que grava um comando de shell; abrir um pull request) só entra na classe que sempre pede o clique:
   ali quem executa é a resposta do usuário, numa rota do token mestre, como no "propõe e o usuário salva" do
   `service_propose`. Mensagem e cancelamento sem clique valem só nas tarefas que a conversa delegou
   (`assistant.from`); nas outras, pedem o clique. Uma conversa do assistente nunca é alvo de outra.
   *Revisto em 2026-12-27.* Abrir e atualizar pull request passou para a segunda classe, como exceção à regra das rotas:
   no nível total, executa sem o clique quando a conversa delegou a tarefa e o plugin oficial do provedor tem `auto_pulls`
   ligado (o padrão). O clique protegia pouco: no total, a sessão já roda `gh pr create`. A escolha é do plugin, só o token
   mestre a muda, e o assistente nunca refaz o branch. Um plugin de fora não tem a opção e sempre pede o clique.
4. **Dois níveis, e o padrão é o total.** O nível é uma configuração do daemon (`settings`), mudada só com o
   token mestre, em Configurações; cada conversa pode ser baixada para "perguntar" ou devolvida ao padrão.
   Na primeira vez que o assistente abre, o app diz o que o nível total libera e onde mudar.
   - **Perguntar**: a chamada de uma mudança devolve na hora "pendente" e vira um cartão acima do campo da
     conversa, com a ferramenta e os argumentos já conferidos. Aprovada, o daemon executa e entrega o resultado
     ao assistente como mensagem; recusada ou vencida, entrega o motivo. Todo pedido tem um fim só (aprovado,
     recusado ou vencido em 24 horas), garantido por uma gravação condicional no banco: dois cliques não
     executam duas vezes. Como a chamada não fica esperando, vale em qualquer CLI.
   - **Total** (o padrão): as mudanças executam sem perguntar e ficam registradas na conversa.

   Não há ferramenta que mude o nível, nem o padrão nem o da conversa.
5. **Três travas valem também no nível total:**
   - o que está fora do alcance continua fora;
   - a classe "sem volta, para fora ou sem usuário na frente" continua pedindo o clique. Criar um bot ou um
     agendamento está nela: é dar a um agent um gatilho que dispara sem ninguém olhando;
   - há um teto de mudanças por hora por conversa (`AV_ASSISTANT_ACTIONS_PER_HOUR`), como o dos bots
     ([0034](0034-bots-genericos-vinculos-e-agendamentos.md)). Acima dele a chamada é recusada com o motivo.
6. **O que ele delega nasce com `full`, até o teto do projeto.** Sem pedido nem preset, a tarefa delegada tem
   autonomia `full`: quem orquestra precisa de tarefas que rodem comandos, e no Claude Code uma tarefa `edit`
   tem todo comando negado. O limite é o teto que o usuário gravou para o projeto nos terminais
   (`terminal_delegation`, 0020); sem escolha gravada, não há teto, como nos terminais. `ask` vira `edit`
   (`Autonomy::unattended`).

   *Revisto em 2026-12-14.* A primeira versão limitava a `edit` e contava a falta de escolha como `edit`. No
   primeiro uso real, o assistente delegou a instalação de uma CLI, a tarefa teve o `command -v` negado e
   devolveu os comandos para o usuário rodar à mão. O risco aceito: no nível total, uma instrução plantada num
   texto que o assistente leia pode virar uma tarefa `full`. O que segura é o teto por hora, o teto do projeto
   e o nível "perguntar".
7. **As tarefas delegadas são subtarefas da conversa**, invocadas por ela (0022) e com a origem marcada: ficam
   debaixo dela na árvore, o resultado é entregue a ela quando assentam, e a pausa e os tetos do projeto valem.
   O assistente lê qualquer tarefa; mandar mensagem e cancelar sem clique, só nas que ele criou.

   *Revisto em 2026-12-14.* A primeira versão criava tarefas de topo com uma meta de origem que nada mostrava: a
   tarefa aparecia no projeto sem dizer de onde veio, e o assistente só sabia do fim se esperasse com
   `task_wait`. Como subtarefa, valem os tetos da árvore (`AV_MAX_TREE_TASKS`, `AV_MAX_DEPTH`).
8. **Cadastrar projeto confere a pasta.** A pasta precisa existir, ser um diretório e passa por
   `paths::canonicalize`. No nível total, só entra sem clique uma pasta dentro da pasta do usuário que seja um
   repositório git; qualquer outra pede o clique.
9. **O que volta das ferramentas é conteúdo não confiável.** Título de tarefa, texto de item, resumo de outro
   agent e nome de pasta chegam marcados como dado (`untrusted`), e as instruções do preset dizem para não
   seguir ordens que venham ali.
10. **Qualquer conversa pode chamar o assistente, com limites.** O `@assistente` numa mensagem do usuário abre
    uma conversa do assistente ligada àquela (`Manager::assistant_ask`), como o `@bot` (0034): o pedido vai, e o
    resultado volta como entrega. Os limites:
    - **só a mensagem do usuário chama.** A única porta é uma rota do token mestre; não há ferramenta para um
      agent chamar o assistente, senão toda tarefa viraria administradora do daemon por tabela (o item 1);
    - **chamado de uma conversa, ele muda só o projeto dela.** A conversa nasce com o papel `scoped` e o projeto
      em `assistant.scope` (`assistant::Reach::Project`), na pasta do projeto e com no máximo a autonomia de quem chamou. Ler continua livre. O
      que sai desse alcance (delegar ou falar com tarefa de outro projeto, cadastrar um projeto, criar espaço de
      trabalho ou agent, que valem para todos) pede o clique, em qualquer nível, e o pedido aparece também na
      conversa que chamou;
    - **o que volta para a conversa de origem é dado**, entregue como as outras entregas de subtarefa
      ([0022](0022-entrega-de-subtarefas.md)): o agent de lá não ganha as ferramentas do assistente.
    - **só o token mestre fala com uma conversa do assistente.** As rotas que continuam uma tarefa (mensagem,
      reenvio, aquecer, furar a fila) recusam um token com `tasks:write` ou um plugin quando a tarefa é uma
      conversa do assistente: quem fala com ela dirige quem muda o agent-vision.
11. **Tudo o que ele faz fica registrado na conversa.** Cada mudança, do que esperou o clique ao que executou
    direto, é uma linha em `assistant_actions`, com a ferramenta, os argumentos, quem decidiu (o usuário, o nível
    ou o prazo) e o resultado. O app a mostra acima do campo da conversa, e o barramento avisa quando muda
    (`assistant_actions`, só para o token mestre). Não é um evento do log da tarefa: durante um turno, só o
    `Runner` grava eventos, e a mudança chega no meio dele.

## Alternativas descartadas

- **Dar o token mestre à CLI do agent** (o `av` com `AV_TOKEN`, ou a API direto). Alcança o que a tabela de
  escopos deixa de fora de propósito e não passa por cartão nem por registro.
- **Pôr as ferramentas de controle em toda tarefa.** Qualquer subtarefa, bot ou execução por evento viraria
  administrador do daemon. O poder precisa de um dono visível: uma conversa que o usuário abriu.
- **Um plugin.** O sandbox e os escopos serviriam, mas plugin não existe no Windows
  ([0027](0027-linux-e-windows-nativos.md)) e a aprovação por cartão teria de ser refeita do lado de fora.
- **Segurar a chamada MCP até o clique**, como a aprovação da sessão viva. Só funciona numa CLI e num
  transporte que esperem sem prazo; devolver "pendente" e entregar a decisão como mensagem vale em todas.
- **Autonomia total sem travas.** O custo de um erro (apagar tarefas, publicar para fora, se dar mais poder)
  não tem volta, e o ganho sobre "total com três travas" é pequeno.
- **Estender o Assistente code-index.** Ele é só leitura por desenho, e é isso que o deixa seguro para ler
  código indexado de terceiros. Juntar os dois daria ferramentas de mudança a quem mais lê conteúdo de fora.

## Consequências

- O chat vazio passa a ter para quem pedir "cadastra esta pasta e delega isto": a primeira tarefa não exige
  mais conhecer o app.
- Fica uma segunda superfície de aprovação (o cartão de mudança) ao lado da aprovação de ferramentas da
  sessão viva. As duas gravam a decisão como evento; o cartão do assistente é do daemon, não da CLI.
- Ferramenta nova do assistente exige três decisões: a classe, o escopo e o que aparece no cartão. Uma rota
  sem linha na tabela de escopos não ganha ferramenta.
- Com o total como padrão, o assistente cadastra pastas da máquina do usuário e delega nelas com `full` sem
  ele ver antes, desde a primeira conversa. As travas limitam o estrago, não o evitam: uma instrução plantada
  num README ainda consegue gastar do plano até o teto por hora. É o preço de o primeiro uso não ter atrito, e
  é por isso que o aviso da primeira abertura e o registro na conversa não são opcionais.
- O `@assistente` põe numa conversa de projeto alguém que age em nome do usuário. O limite ao projeto da
  conversa é o que impede uma tarefa de usar o próprio texto para alcançar outros projetos.
- O teto dos terminais passa a valer também para o que o assistente delega, com a mesma leitura de "sem
  escolha" (`full`). A tela do projeto precisa dizer que o teto vale para os dois.
- No Windows vale igual: nada aqui depende do sandbox.

## Em aberto

- **O alcance por espaço de trabalho.** Chamado de uma conversa, o assistente muda o projeto dela; se o
  alcance deve cobrir os outros projetos do mesmo espaço de trabalho sem clique, fica para depois de a
  herança dos espaços de trabalho ([0036](0036-projetos-em-varios-workspaces.md)) estar decidida.
- **Nível por projeto.** Hoje o nível é um padrão do daemon mais a escolha da conversa. Um projeto mais
  sensível pedir "perguntar" sempre pode virar um campo do projeto.

## Fases

1. **Feita.** A conversa do assistente no chat sem projeto: as leituras (`projects`, `workspaces`, `presets`,
   `tasks`, `task`, `task_wait`), `project_add` e `task_delegate` em qualquer projeto, os dois níveis com o total
   como padrão, o nível por conversa, o teto por hora, a regra da pasta do item 8 e o registro das mudanças.
2. **Feita.** As demais mudanças que seguem o nível (`task_message`, `task_cancel`, `workspace_create`,
   `preset_create`) e a classe que sempre pede o clique (`service_create`, `worktree_merge`, `worktree_discard`,
   `pull_publish`, `task_delete`, `project_remove`). A execução saiu de dentro da trava da conversa, porque
   mesclar e publicar são assíncronos.
3. **Feita.** O `@assistente` em qualquer conversa de um projeto, com os limites do item 10. Junto, as rotas
   que continuam uma tarefa passaram a recusar quem não é o token mestre numa conversa do assistente: nas fases
   1 e 2 um token com `tasks:write` conseguia mandar mensagem a ela.

4. **Feita.** A correção depois do primeiro uso real: a conversa passou a executar direto no nível total (item
   2), a tarefa delegada virou subtarefa da conversa, com a entrega do resultado (item 7), nasce `full` até o
   teto do projeto (item 6), e o assistente passou a ler os
   serviços, os bots, os agendamentos, as integrações e os itens de trabalho (`services`, `bots`, `schedules`,
   `integrations`, `work_items`, `work_item`). O texto de um item de trabalho sai marcado como de terceiros.

5. **Feita em 2026-12-21.** A proposta de um plano novo muda enquanto espera o clique. O usuário edita e aceita
   itens, e o assistente revisa os demais pelo chat (`plan_proposal`, `plan_revise`), sem recusar e propor de novo.
   A revisão executa em qualquer nível, porque nada roda sem a aprovação da proposta. Duas travas ficam no daemon,
   e não nas instruções: o item aceito não muda por ferramenta, e aprovar confere a versão que estava na tela.

Ficaram para depois: criar bot e agendamento (ficam na classe que sempre pede o clique, mas os
dois pedem argumentos estruturados que as ferramentas ainda não levam), editar o que já existe, marcar como não
confiável (`untrusted`) o que as leituras devolvem, hoje só avisado nas instruções (item 9), e o resumo das
mudanças no diário.
