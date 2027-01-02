# 0130. Passos de workflow em outra máquina: o motor fica no central, e os commits vão e voltam pela ligação

- **Estado:** aceita
- **Data:** 2027-01-02

## Contexto

Com o [ADR 0126](0126-tarefas-em-outra-maquina.md), o usuário manda tarefas separadas a cada computador. A fase 3 do Multi-daemon (#404) pede um mesmo
trabalho entre vários: um passo define o contrato, dois o implementam em máquinas diferentes, outro testa as duas partes juntas. O código precisa ir
de um computador ao outro sem publicar um pull request no meio, e um passo não pode partir de uma entrega velha, incompleta ou reprovada.

## Decisão

1. **O motor continua um só, no central.** O passo `agent` com `machine` vira uma tarefa na fila do ADR 0126, com o id tirado da execução, do passo,
   da rodada e da tentativa: repetir depois de uma queda não cria outra. `machine` aceita o nome, o id ou uma entrada (`{{ inputs.x }}`), e
   `machine_project` diz o projeto de lá quando o nome é outro. Sem `machine`, tudo roda como antes. Os outros tipos de passo rodam no central.
2. **Uma tarefa daqui guarda o trabalho.** O passo que escreve ganha no central uma tarefa parada, sem sessão, dona de uma worktree que nasce com o
   código dos passos anteriores. O HEAD dela é o commit de partida. Quando a tarefa remota acaba, os commits chegam com o **mesmo SHA** e a worktree
   avança até eles. Junção, conflito, revisão, rodadas e a mescla pela pessoa funcionam como num passo local. Não se conversa com ela: a conversa
   está na tarefa remota. O passo só de leitura parte do commit do projeto e não traz código.
   **Quem escreve em outra máquina não divide a worktree com quem escreve ao mesmo tempo.** Sem `worktree` no YAML, o passo ganha uma própria
   quando outro parte do mesmo trabalho sem dependência entre os dois, ou quando os itens do laço dele são paralelos; em sequência, continua na
   do anterior. A regra é pura (`workflows/place.rs`). O que sobra, como um passo que só lê ao lado de um que escreve, espera, e a linha diz por quê.
3. **Quatro fases, gravadas:** `sending` (o código vai), `running`, `receiving` (o trabalho volta) e `done`. A tarefa só é pedida depois de a máquina
   confirmar o commit de partida, e o passo só conclui depois de o trabalho estar aqui. Cada fase recomeça de onde parou depois de um reinício.
4. **A tarefa remota roda sempre numa worktree**, no commit exato. Um passo que escreve nunca usa a pasta do projeto de nenhum dos dois lados, e
   `worktree: false` com escrita é erro antes de começar.
5. **Commits vão num pacote do git, pela ligação.** O central pergunta à máquina que commits ela já tem, e o pacote leva só o que falta, em pedaços
   conferidos por tamanho e SHA-256. **O pacote não tem deltas**: cada objeto vai inteiro, comprimido com zlib, uma vez só. Quem recebe lê o arquivo
   todo em código próprio antes de a libgit2 ver o primeiro byte, e grava objetos e uma referência em `refs/agent-vision/`: nenhuma branch muda, e nada é executado. Só
   o central pede; a máquina não escolhe o que mandar.
6. **Recusas.** Dois projetos sem nenhum commit em comum, pacote corrompido, incompleto, com um objeto que o commit anunciado não alcança ou acima do
   limite (`AV_REMOTE_CODE_MB`, dos dois lados), e um
   trabalho que não parte do commit enviado. Do mesmo limite saem os tetos do que há dentro: um arquivo não passa dele, e tudo descomprimido não passa de
   quatro vezes ele. São fixos, também com o limite em `0`: 16 MB por commit, árvore ou tag, 500 mil objetos e 50 mil commits por pacote, 1 milhão
   de arquivos numa worktree e 4 minutos de conferência. A recusa falha o passo com o motivo. Ligação caída não é recusa: o passo espera, e o prazo da
   execução continua valendo.
7. **Permissão própria, `code`.** Trocar commits dá ao central o histórico inteiro do projeto que a máquina tem até aquele ponto, e por isso não vem
   com `review`. Um passo remoto pede `talk` e `code`, e `full` se escreve. A falta de qualquer uma é dita antes de a execução começar, pelo último catálogo, e a
   máquina confere de novo em cada pedido.
8. **A revisão do passo roda no central**, sobre os commits que chegaram. O revisor lê exatamente o que os próximos passos vão usar, e a máquina não
   precisa ter o agent de revisão. Um pedido de mudança volta como mensagem à mesma tarefa remota, e a entrega seguinte é buscada de novo.
   O que a pessoa pede na conversa de lá enquanto o passo está em revisão, ou espera a aprovação dela, entra antes: o passo busca o turno novo e o
   confere de novo, sem gastar uma correção. Uma aprovação nunca vale para um trabalho que já mudou.
   O que o revisor deixa solto na worktree daqui não trava a entrega seguinte: se a pasta estava limpa antes dele e continua como ele a deixou, o
   solto vai para um commit em `refs/agent-vision/revisao/`, sai da pasta, e o passo avisa. Na dúvida é da pessoa: fica onde está, e a pergunta
   diz a pasta e os arquivos.
   **Depois de o passo acabar, a conversa de lá continua valendo.** Um turno novo que acaba bem é buscado pela mesma troca, só como continuação do
   que já veio, sem reabrir o passo nem a execução. Quem parte daquela worktree, a retomada inclusive, e quem a mescla espera a busca. Se a worktree
   foi encerrada ou mudou aqui, nada é buscado, e o passo avisa que aquilo não voltou.
9. **Perguntas e confirmações** da tarefa remota aparecem na execução do central e param o prazo do passo, como as locais.
10. **Na dúvida, o usuário decide.** O envio `unsure` segura o passo até ele resolver. Máquina removida ou pedido recusado falham o passo. Cancelar a
    execução cancela também as tarefas remotas: com a máquina fora do ar, o cancelamento espera na fila, e a execução diz qual ficou sem confirmação.
11. **Publicar nunca é automático.** O resultado fica numa worktree do central, e mesclar ou publicar é um pedido à parte.

## Alternativas descartadas

- **Push para o provedor do projeto:** exige um provedor e uma branch por passo, e publica trabalho incompleto.
- **Ligação direta entre as máquinas:** cada uma precisaria alcançar e confiar nas outras. Pelo central, só existe a ligação que já há.
- **Enviar um diff no lugar de commits:** perde a identidade. Não dá para provar que o testado é o entregue.
- **Deixar os deltas do git no pacote:** ele seria menor, mas quem manda escolheria quanto trabalho e quanta memória o outro lado gasta. Um pacote de
  16 KB punha a libgit2 num laço sem fim, e outro virava centenas de megabytes, antes de qualquer conferência.
- **Revisar na máquina que fez:** o revisor leria a worktree viva, e não o que foi entregue, e a mesma máquina diria que o próprio trabalho está bom.
- **Dividir a execução entre motores:** dois donos para o mesmo estado, e nenhum sabe sozinho se a execução acabou.

## Consequências

- O central é o ponto por onde o código passa. Com ele desligado, as tarefas que já saíram terminam, mas nenhum passo novo começa.
- O limite é por pacote: entregas seguidas de commits novos somam no disco até as referências vencerem e o `git gc` passar.
- Sem deltas, várias versões de um arquivo grande ocupam o tamanho de cada uma. Um projeto muito atrasado na outra máquina pode passar do limite: a
  saída é atualizá-lo lá, ou aumentar o limite nos dois lados.
- As dependências instaladas e os arquivos ignorados pelo git não viajam: a máquina prepara a worktree com a configuração dela.
- Submódulos e Git LFS não são levados: vai só a referência que está no commit.
- Skills e anexos do pedido não vão com o passo remoto.
- A escolha da máquina é do usuário. Não há escolha automática, nem está prevista.
