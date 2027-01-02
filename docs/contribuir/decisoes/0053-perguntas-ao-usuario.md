# 0053. Perguntas do agent ao usuário, no Aguardando você

- **Estado:** aceita
- **Data:** 2026-12-22
- **Origem:** as Pendências do fork de Patrick Alves ([PR 118](https://github.com/pedroluizmossi/agent-vision/pull/118)),
  refeitas em cima do que o app já tinha.

## Contexto

Só o Claude Code perguntava ao usuário, no meio do turno e por até 30 minutos ([0030](0030-perguntas-plano-e-fila-na-conversa.md)).
A subtarefa sabia perguntar, mas a quem a delegou ([0026](0026-subtarefa-pergunta-e-avisa-quem-delegou.md)). Nas outras
tarefas, o agent adivinhava.

O fork resolve com uma tela **Decisões**, uma tabela própria e cinco ferramentas. O app já tem um lugar para o que espera o
usuário, o **Aguardando você**, e um caminho para a resposta, a mensagem da conversa.

## Decisão

- **Duas formas de perguntar.** Sem mais nada a fazer, o agent termina o turno com "Pergunta:" e as opções. Com trabalho que
  não depende da resposta, registra a pergunta (`question_create`) e continua. O texto de sistema ensina as duas.
- **Um lugar só.** As duas aparecem no **Aguardando você** e na conversa, e se respondem ali.
- **As perguntas moram na tarefa** (`Task.questions`), como a fila de mensagens. Não há tabela, evento nem rota de lista.
- **A resposta é uma mensagem comum.** Se o agent a lê antes, por `question_status` ou `question_wait`, ela sai da fila.
  Se o usuário a tira da fila antes disso, a pergunta fica aberta de novo.
- **Na conversa há um campo só** (2026-12-25). Com pergunta aberta, a mensagem do campo é a resposta, e o usuário pode dizer
  que não é. Antes o cartão tinha um campo próprio, e quem respondia pelo da conversa deixava a pergunta aberta.
- **Só o usuário responde.** Nenhuma ferramenta responde, e a rota é só do token mestre. O agent recomenda, muda a
  recomendação ou cancela, sempre nas próprias perguntas.
- **Ignorar também é só do usuário** (2027-01-01). Ele fecha a pergunta registrada sem responder, pela rota do token mestre. O
  estado é próprio, `ignored`, com a hora: não é resposta, nem a desistência do agent (`cancelled`). O `question_status` e o
  `question_wait` o mostram.
  - **Com o agent trabalhando**, um aviso curto entra no turno pela fila. Se o turno acaba antes de ele o ler, o aviso sai da
    fila: viraria um turno a mais, e a resposta dele trocaria o resultado da tarefa.
  - **Com o agent parado**, nenhum turno abre. Ignorada a última pergunta, o turno que acabou perguntando vale como o fim do
    trabalho, e seguem o item planejado, a revisão automática, o workflow e a tarefa encadeada.
  - **A pergunta do fim do turno fica de fora.** Ela é só o texto da resposta, sem número nem registro, e ignorá-la pediria
    outro mecanismo. A que só repete uma registrada é ignorada junto com ela, no mesmo turno.
- **Pergunta aberta no fim do turno é trabalho por acabar**: a tarefa fica em `asking`, o item planejado espera, a revisão
  automática não abre e a tarefa encadeada não começa.
- Só a tarefa que fala com o usuário recebe as ferramentas. A só leitura não liga o MCP por causa delas, como na 0026.

## Alternativas descartadas

- **A tela Decisões.** Seria uma segunda caixa para olhar.
- **Prazo, séries e desenhos com imagem.** Ficam para quando o uso pedir.
- **Só a pergunta no fim do turno.** Deixa parado o que não depende da resposta.
- **Só as ferramentas.** Um agent sem o MCP, como o de uma tarefa só leitura, ficaria sem perguntar.

## Consequências

- Cinco ferramentas a mais no catálogo de cada tarefa do usuário. `AV_AGENT_QUESTIONS=0` as tira, com a orientação.
- Uma tarefa cujo preset não delega passa a ligar o MCP do daemon, para receber as perguntas.
- Uma resposta clicada com o agent trabalhando só chega no fim do turno, se ele não a procurar antes.
- Uma versão anterior a `ignored` não lê a tarefa que tem uma pergunta ignorada.
