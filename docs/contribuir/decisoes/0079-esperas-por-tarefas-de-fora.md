# 0079. Uma conversa pode esperar uma tarefa que ela não delegou

- **Estado:** aceita e implementada (`crates/core/src/manager/watches.rs`, `store/watches.rs`)
- **Data:** 2026-12-28

## Contexto

Um agent só era avisado do fim do que ele mesmo delegou ([0022](0022-entrega-de-subtarefas.md)). Para continuar depois de
uma tarefa de outra árvore, ele consultava de tempos em tempos ou deixava um comando esperando por fora do agent-vision.

## Decisão

**A ferramenta `watch` registra a espera, o agent encerra o turno e o daemon abre outro quando o alvo para ou o prazo
acaba.** Nesta versão, o alvo é uma tarefa ou um chat, e a condição é uma só: terminou, falhou, foi cancelado, foi apagado ou
parou numa pergunta.

- **O banco decide que aconteceu**, na transação que grava o alvo (`task_watches`, mudada pelo `upsert_task`), como nas
  entregas. Um laço no daemon só abre o turno e confere os prazos. Por isso a espera sobrevive a um reinício, e o que
  aconteceu com o daemon parado é avisado na volta.
- **Uma vez por pedido.** O aviso só conta como dado quando a CLI abre o turno. Se ela ou o daemon cair antes disso, ele sai de
  novo com o mesmo id, e o texto manda ignorar a repetição. Se o alvo volta a trabalhar antes de o aviso sair, a espera continua: o que o agent lê é verdade na hora em que ele lê. Se o alvo já tinha parado, a resposta da
  ferramenta é o aviso, sem gastar um turno.
- **O alvo só parou quando não vem outro turno.** Com uma mensagem na fila ele abre o próximo, e a falha com reenvio automático
  passa a espera para a tentativa nova. Avisar no intervalo entregaria uma resposta parcial e gastaria a espera.
- **A espera não muda o estado da conversa.** Ela continua concluída, porque o alvo não é trabalho dela, e o app mostra a espera
  à parte, com o botão de cancelar. Em `waiting` ela seguraria a revisão, a mesclagem e as tarefas encadeadas.
- **A vez é do usuário.** Turno aberto, mensagem na fila, projeto pausado, conversa em falha ou pergunta sem resposta seguram o aviso. Os que ficam
  prontos juntos vão num turno só, até 10. Cancelar ou encerrar a conversa e parar tudo retiram as esperas.
- **O alcance é o que a conversa já tem:** o projeto dela, os projetos do espaço cujas pastas ela recebeu e a própria árvore. A conversa
  do assistente que alcança tudo acompanha qualquer projeto. O alvo fora disso e o que não existe dão o mesmo erro.
- **O aviso leva o estado, o título e o começo da resposta final** (1.500 caracteres). O texto do alvo vai entre `<data>`, como
  dado, e não como instrução.
- **Custo e laços.** São 5 esperas por conversa (`AV_MAX_WATCHES`, também no app), com prazo de um dia e no máximo sete. Duas
  conversas não esperam uma pela outra. Depois de 10 turnos seguidos abertos por avisos, só uma mensagem do usuário libera
  outra espera, o que também para um laço entre três ou mais.

## Consequências

- Três ferramentas a mais no catálogo da conversa que fala com o usuário. A só leitura não liga o MCP por causa delas, como nas
  perguntas ([0053](0053-perguntas-ao-usuario.md)).
- **Uma subtarefa, uma revisão e um passo de workflow não esperam.** O resultado deles já foi entregue no fim do turno, e ninguém
  leria o que fizessem depois. Quem coordena é que espera.
- Uma tarefa comum não acompanha outro projeto. Para isso, o usuário pede ao assistente ou abre a conversa num espaço de trabalho.
- A pergunta que o alvo registra e segue trabalhando (`question_create`) só avisa no fim do turno dele.
- Uma origem nova (execução de workflow, serviço, PR, comando da conversa) entra na mesma tabela, com o tipo do alvo e a condição
  dela.

## Atualização de 2026-12-31: os checks de um pull request

No histórico de um usuário, os agents passaram perto de 13 horas presos em `gh pr checks --watch`, `gh run watch` e `sleep`, cada um
ocupando uma sessão viva. O `watch` passou a aceitar o endereço de um pull request:

- **A mesma ferramenta, e não outra.** O esquema de cada ferramenta ocupa contexto, e o que muda é só o alvo.
- **Quem decide é o `Manager`**, que lê o PR pela capacidade `links` do provedor a cada 20 segundos, só com espera aberta. O banco não tem
  como saber do CI. A espera continua na mesma tabela (coluna `pull`) e segue as mesmas regras de vez, prazo e limite.
- **A primeira falha já avisa.** Esperar os outros checks atrasaria a correção.
- **Nenhum check não é o fim** nos primeiros 3 minutos: o commit recém-enviado ainda não tem nenhum. *Corrigido em 2027-01-01:* o prazo conta
  do último commit visto, e não do pedido de espera, que um envio no meio dela deixava vencido.
- **O provedor fora do ar não encerra a espera**: quem a encerra é o prazo.

## Alternativas consideradas

- **Usar `task_deliveries`.** O estado de quem espera sai das entregas abertas, e a espera seguraria a conversa.
- **Ler o feed `task_changes` com um cursor.** Ele guarda 7 dias e não traz a pergunta no meio do turno. A linha mudada na
  transação do alvo não depende de quanto tempo o daemon ficou parado.
- **Avisar só o id e o estado.** O agent gastaria outra chamada para ler o resultado, e a tarefa comum não tem ferramenta para isso.
- **Deixar toda tarefa acompanhar qualquer projeto.** O aviso leva a resposta final, e ela passaria a ler o que não alcança.
