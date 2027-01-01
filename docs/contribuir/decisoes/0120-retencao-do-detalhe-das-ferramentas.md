# 0120. O detalhe das ferramentas encurta nas tarefas antigas, só se o usuário ligar

- **Status:** aceita
- **Data:** 2027-01-01

## Contexto

Quase todo o banco é o log das tarefas, e quase todo o log são as chamadas de ferramenta e as saídas delas. A saída tem um teto na gravação
(`AV_TOOL_OUTPUT_CHARS`). A entrada não: a chamada que escreve um arquivo guarda o conteúdo inteiro.

Nada saía sozinho. `AV_PRUNE_DAYS` apaga a tarefa inteira, com a conversa, e deixa de fora as que aguardam revisão. Quem queria um banco menor
perdia o que mais relê, a conversa, para se livrar do que quase nunca abre, a saída de um comando antigo.

O arquivo escrito nem sempre continua no disco. Numa worktree descartada ou numa pasta temporária, o histórico pode ser a única cópia.

## Decisão

1. **Na gravação, o arquivo escrito fica inteiro.** Quem diminui o histórico é só a retenção, e só a pedido do usuário.
2. **A retenção encurta, não apaga.** Nas tarefas paradas há mais de 30, 90 ou 180 dias, cada saída e cada arquivo escrito ficam com 2.000 caracteres.
   Mensagens, diffs, imagens, custo e busca não mudam. O evento diz o tamanho original: `full_chars` na saída, `full_content` (caracteres e linhas) no arquivo.
3. **Só o arquivo escrito inteiro conta**: o `Write` do Claude Code, o `write` do Oh My Pi e o `write_file` do Antigravity. Nenhuma outra entrada muda: o
   diff da conversa sai do `Edit`, a interface de um plugin recebe a entrada inteira, e o pedido de permissão é o que o usuário aprovou. No Oh My Pi, o
   `write` num endereço (`agent://`, `xd://`) não é um arquivo. O `file_change` do Codex só traz as contagens, e o patch dele, lido no terminal, é uma edição.
4. **Nasce desligada**, porque não tem volta. Para fazer na hora, a tela conta primeiro e só encurta com outro clique.
5. **Vale também para as que aguardam revisão**: o trabalho delas está na worktree. A que está na fila, rodando ou com um turno aberto nunca é tocada.
6. **A passada não atrapalha quem trabalha.** É uma transação por tarefa, com a leitura fora da conexão que grava, e o espaço volta ao disco em fatias.
   `history_shortened` guarda até onde cada tarefa foi, e a passada seguinte só lê o que é novo.

## Alternativas descartadas

- **Cortar o arquivo escrito já na gravação, no mesmo teto da saída:** chegou a ser implementado e saiu antes de ir para uma versão. Arquivos comuns passam
  desse teto, e o corte tiraria texto de quem não escolheu, às vezes da única cópia que sobrou.
- **Ligar a retenção por padrão:** pelo mesmo motivo.
- **Apagar os eventos antigos de ferramenta:** a conversa perderia os passos, e a contagem de uso das ferramentas mudaria.
- **Comprimir o JSON:** as consultas usam `json_extract` na coluna, e os índices também.
- **Mover para outro arquivo:** mais um lugar para copiar, migrar e apagar junto.

## Consequências

- Com a retenção desligada, o banco continua crescendo com os arquivos que os agents escrevem.
- Com ela ligada, o arquivo de uma tarefa antiga que só existia no histórico se perde, menos o começo.
- O evento deixa de ser só de inserção. A mudança é um `UPDATE`: os gatilhos da busca são de `INSERT`, e a busca continua achando o que achava.
- O app que está com uma conversa antiga aberta mostra o texto inteiro até relê-la.
- O cartão de um plugin numa conversa encurtada recebe só o item de que o resultado fala, como já acontecia com um resultado grande. A proposta de
  serviço encurtada deixa de abrir como cartão.
- Ferramenta nova que escreva um arquivo inteiro entra em `adapters::written_content`, e o app precisa contar as linhas por `full_content`.
