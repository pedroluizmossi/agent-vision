# 0119. O detalhe das ferramentas tem teto na gravação e, se o usuário quiser, prazo

- **Status:** aceita
- **Data:** 2027-01-01

## Contexto

Quase todo o banco é o log das tarefas, e quase todo o log são as chamadas de ferramenta e as saídas delas. A saída já tinha um teto
(`AV_TOOL_OUTPUT_CHARS`). A entrada não: cada `Write` guardava o arquivo inteiro, que também está no disco.

Nada saía sozinho. `AV_PRUNE_DAYS` apaga a tarefa inteira, com a conversa, e deixa de fora as que aguardam revisão. Quem queria um banco menor
perdia o que mais relê, a conversa, para se livrar do que quase nunca abre, a saída de um comando antigo.

## Decisão

1. **O arquivo que uma chamada escreve inteiro tem o mesmo teto da saída.** Vale para o `Write` do Claude Code, o `write` do Oh My Pi e o
   `write_file` do Antigravity. O `file_change` do Codex só traz as contagens, e o patch dele, lido no
   terminal, é uma edição: fica inteiro. O corte acontece antes do barramento e do banco, e o evento diz quantos caracteres e
   linhas o arquivo tinha (`full_content`).
2. **Nenhuma outra entrada é cortada.** O diff da conversa sai do `Edit`, a interface de um plugin recebe a entrada inteira, e o pedido de permissão é o
   que o usuário aprova. No Oh My Pi, o `write` num endereço (`agent://`, `xd://`) não é um arquivo.
3. **A retenção encurta, não apaga.** Nas tarefas paradas há mais de 30, 90 ou 180 dias, cada saída e cada arquivo escrito ficam com 2.000 caracteres.
   Mensagens, diffs, imagens, custo e busca não mudam, e o tamanho original continua no evento.
4. **Nasce desligada**, porque não tem volta. Para fazer na hora, a tela conta primeiro e só encurta com outro clique.
5. **Vale também para as que aguardam revisão**: o trabalho delas está na worktree. A que está na fila, rodando ou com um turno aberto nunca é tocada.
6. **A passada não atrapalha quem trabalha.** É uma transação por tarefa, com a leitura fora da conexão que grava, e o espaço volta ao disco em fatias.
   `history_shortened` guarda até onde cada tarefa foi, e a passada seguinte só lê o que é novo.

## Alternativas descartadas

- **Apagar os eventos antigos de ferramenta:** a conversa perderia os passos, e a contagem de uso das ferramentas mudaria.
- **Comprimir o JSON:** as consultas usam `json_extract` na coluna, e os índices também.
- **Mover para outro arquivo:** mais um lugar para copiar, migrar e apagar junto.
- **Ligar por padrão:** o usuário perderia texto sem ter escolhido.

## Consequências

- O evento deixa de ser só de inserção. A mudança é um `UPDATE`: os gatilhos da busca são de `INSERT`, e a busca continua achando o que achava.
- O app que está com uma conversa antiga aberta mostra o texto inteiro até relê-la.
- O cartão de um plugin numa conversa encurtada recebe só o item de que o resultado fala, como já acontecia com um resultado grande. A proposta de
  serviço encurtada deixa de abrir como cartão.
- Ferramenta nova que escreva um arquivo inteiro entra em `adapters::written_content`, e o app precisa contar as linhas por `full_content`.
