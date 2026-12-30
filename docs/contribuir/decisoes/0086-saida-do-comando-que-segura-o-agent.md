# 0086. A saída do comando que segura o agent

- **Estado:** aceita e implementada (completa a [0063](0063-ver-o-comando-em-segundo-plano.md))
- **Data:** 2026-12-30

## Contexto

A linha acima do campo dizia o comando e há quanto tempo ele rodava. Num teste de vários minutos, isso não separa o que anda do que
travou. A saída já existia no daemon, mas só para o comando em segundo plano.

## O que foi conferido

Com o Claude Code 2.1.358 real, no Linux: em primeiro plano ele também grava a saída num arquivo,
`<tmp>/claude-<uid>/<pasta>/<sessão>/tasks/<id>.output`, e o apaga quando o comando acaba. O evento `task_started` traz o `id` e a
chamada (`tool_use_id`). A CLI não documenta esse caminho.

## Decisão

- **A mesma rota serve os dois casos.** `GET /api/tasks/{id}/background/{task_id}` aceita também o id da chamada em andamento.
- **A pasta sai do `init` da sessão e o nome sai do `task_started`**, nunca do texto do agent. Valem as regras da 0063: o id não pode
  sair da pasta, e um link não é seguido.
- **O app só pergunta depois de 3 segundos**, a cada 2, e só na conversa aberta. Ele mostra a última linha; clicar abre o fim da saída.
- **A linha tem altura fixa.** A saída, o tempo e o botão entram nela sem mexer no campo.
- **A preferência Saída do comando ao vivo desliga** a leitura e a linha.

## Consequências

- Codex e Oh My Pi usam o que o daemon já guardava em memória. O Antigravity não conta a saída em primeiro plano, e nele não aparece
  nada. Nenhum dos três foi conferido com a CLI real nesta mudança.
- Se o Claude Code mudar o caminho, a saída deixa de aparecer e o resto continua.
- Sem a sessão viva (o modo por turno) não há saída.
- Não foi conferido no Windows.
