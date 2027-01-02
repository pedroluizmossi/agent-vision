# 0082. Um serviço é alcançado de qualquer lugar, e a conversa cadastra um novo

- **Estado:** aceita e implementada (`crates/core/src/manager/service_prefs.rs`, `manager/watches.rs`,
  `crates/daemon/src/service_tools.rs`)
- **Data:** 2026-12-29

## Contexto

As ferramentas de serviço ([0032](0032-servicos-e-segundo-plano-na-conversa.md)) valiam só para o projeto da conversa, e o agent só
propunha: o usuário salvava. Quem analisa um problema num projeto e precisa do servidor de outro tinha de trocar de conversa e perder o
contexto. O agent também só sabia que um serviço caiu se consultasse de tempos em tempos.

## Decisão

**O projeto de um serviço é a pasta onde ele roda, e não quem o alcança.** Uma conversa opera os serviços de qualquer projeto, sem
liberação.

- O nome vale primeiro no projeto da conversa e depois nos outros, se for de um só. Repetido, `project` decide.
- O de outro projeto roda na pasta dele, também quando quem chama está numa worktree
  ([0037](0037-servicos-na-worktree-da-tarefa.md)): a worktree é do repositório da conversa.
- A autonomia continua valendo: quem só lê não sobe, não para e não cadastra. O serviço com credencial do cofre só o usuário inicia.

**Cada projeto guarda quais serviços mostrar**, de qualquer projeto. A janela Serviços, os servidores da conversa e a ferramenta
`services` seguem a escolha. Ela organiza, e não impede: o serviço fora dela continua subindo pelo nome. Sem escolha, aparecem
todos, e o espaço de trabalho só filtra fora da tela de um projeto: senão, o serviço recém-cadastrado em outro projeto nasceria escondido.

**Revisto em 2027-01-02** ([#319](https://github.com/pedroluizmossi/agent-vision/issues/319)): sem escolha, os detalhes da conversa listam só os
serviços do projeto dela. Os de fora aparecem num grupo à parte, e só rodando ou se caíram depois de a conversa os iniciar. A janela
Serviços e a ferramenta `services` continuam mostrando todos.

**A conversa cadastra um serviço novo com `service_add`**, a pedido do usuário. Revê a 0032, em que só o usuário cadastrava.

- Uma tarefa em `full` já roda qualquer comando ([0050](0050-dois-niveis-de-autonomia.md)). O que o cadastro acrescenta é um comando
  que fica, e por isso ele aparece inteiro num cartão na conversa (com a preparação e as variáveis) e não é executado ao ser gravado.
- **Só cria.** Mudar ou apagar um que existe seguiria para um comando que o usuário já roda sem olhar, talvez com credencial do
  cofre. A mudança continua em `service_propose`, com o usuário salvando. Sem `project`, o nome que só existe em outro projeto é
  recusado, com os projetos que o têm: pode ser a mudança daquele ou um novo aqui, e adivinhar salvaria no lugar errado.
- **Só a conversa em que o usuário fala e a sessão do terminal**, onde a CLI dele aprova. Subtarefa, revisão, passo de workflow e bot leem
  texto de fora sem ele por perto, e só propõem.
- **E só no turno que o usuário pediu** (`Task.asked_by_user`). A conversa dele também recebe turnos que ele não abriu: o aviso de uma
  espera, o resultado de uma subtarefa, a mensagem de um plugin. Cada turno guarda quem o pediu, e só o token mestre (o app e a `av`), a
  CLI aberta no terminal da tarefa e o reenvio do pedido dele marcam que foi o usuário. O padrão é não, e uma origem nova já nasce
  sem poder. Com hora marcada ou à espera de outra tarefa, também não. A mensagem de fora que entra no meio de um turno do usuário tira a
  marca, e a dele no meio de um turno de fora não a põe. O daemon confere a cada chamada, porque a lista de ferramentas da CLI fica
  aberta entre os turnos.
- O usuário desliga o cadastro por projeto. As duas escolhas só mudam com o token mestre, e por isso não moram nos padrões do projeto.

**`service_watch` avisa a queda pelo mecanismo das esperas** ([0079](0079-esperas-por-tarefas-de-fora.md)), na mesma tabela, com o alvo
marcado como serviço.

- **Queda é sair sem ninguém pedir**, com qualquer código. Parar e reiniciar não são, e a espera segue. Desligar o
  daemon para os serviços, então também não é queda.
- **O daemon conta a queda**, porque o estado do serviço é só da memória dele. A espera é gravada antes de ele conferir que o serviço está de
  pé, e a queda entre as duas coisas não se perde.
- **O aviso leva o nome e o código de saída**, e não o log: o agent lê o log com `service_logs`, que passa pelo filtro de segredos.
- Valem o prazo, o limite de esperas e o de turnos seguidos, e só a conversa que fala com o usuário recebe a ferramenta.

## Consequências

- Toda conversa lê o log e a configuração de todo serviço, inclusive a tarefa só leitura. A exceção são os valores das variáveis, que podem
  ser segredos: `service_propose` devolve só os nomes, e o app completa os valores ao abrir o diálogo.
- O serviço que a conversa subiu em outro projeto também para quando ela é encerrada.
- O serviço cadastrado pela conversa entra na escolha do projeto dela, para não nascer escondido.
- Pedir "investigue com um subagent e depois cadastre" acaba numa proposta: o turno do cadastro foi aberto pelo resultado, e não pelo usuário.
- Um script que usa a `av` ou o token mestre conta como o usuário: o token é o mesmo.
- As sessões do terminal (`av mcp`) não recebem `service_watch`: o daemon não abre turnos nelas.

## Alternativas consideradas

- **Listar as origens que não cadastram** (agendamento, trabalho contínuo, plugin). A tarefa de um token de API não leva marca, a mensagem de
  um plugin entra numa conversa do usuário, e toda origem nova nasceria liberada.
- **Soltar o serviço do projeto.** A pasta, o `.env` e a worktree são conferidos dentro da pasta do projeto, e sem ele o cadastro aceitaria
  qualquer caminho da máquina.
- **Uma lista de projetos liberados para cada projeto.** O usuário teria de prever de onde vai precisar de cada serviço.
- **Deixar a escolha do que mostrar também impedir.** O usuário esconderia um serviço para limpar a lista e o agent deixaria de achá-lo.
- **Avisar também quando a saúde deixa de responder.** Ela oscila durante uma compilação, e cada oscilação gastaria um turno.
