# 0126. Tarefas em outra máquina: a máquina é a dona, e o central guarda a fila e uma cópia

- **Estado:** aceita
- **Data:** 2027-01-01

## Contexto

A ligação do [ADR 0125](0125-a-maquina-liga-para-o-daemon-central.md) só respondia `status`. As fases 1 e 2 do Multi-daemon (#402, #403) pedem
mandar uma tarefa a outro computador, acompanhá-la ao vivo, conversar com ela e revisar o resultado, sem que uma queda de rede a faça rodar duas
vezes ou perca o que ela respondeu.

## Decisão

1. **O contrato é `av_core::remote`.** Seis métodos na ligação: `catalog`, `task.create`, `tasks.sync`, `task.events`, `task.act` e `task.review`.
   A API da máquina não é exposta: cada método confere o central, a tarefa, o projeto e a permissão.
2. **Quem libera é a máquina.** Nenhum projeto vem liberado. `av machine share` na máquina escolhe o projeto e as permissões: conversar, ver o diff, mexer na
   worktree e publicar o PR. Criar, ler, cancelar e apagar vêm com a liberação, menos apagar com uma worktree aberta (da tarefa ou de uma subtarefa
   dela): isso descarta o trabalho, e pede a permissão da worktree. `full` é à parte, desligado por padrão, e vale o que está liberado **na hora de
   cada turno**: tirar a liberação impede o próximo, e tirar só a de conversar segura na fila as mensagens do central, e não as da máquina, até
   a permissão voltar. Publicar,
   mesclar, descartar e apagar conferem de novo logo antes do efeito. O que já aconteceu não se desfaz: a resposta é `denied`, sem os dados da
   tarefa, e a referência guarda o resultado. Sair do central ou entrar em outro apaga as liberações.
3. **O central só vê o que ele pediu.** As tarefas locais da máquina não aparecem, nem as que outro central pediu. O central é o id dele **mais a
   impressão do certificado** que o TLS confere: o mesmo id com outro certificado é outro. O pedido leva o id do projeto, nunca um caminho.
4. **Gravar antes de enviar.** O central grava o pedido com um id, que é a referência do envio. A máquina grava a referência, o resumo do corpo e a
   tarefa na mesma transação: repetir devolve a mesma tarefa, outro corpo é `conflict`, e a apagada é `gone`. As ações têm a própria referência, com a mesma regra, e ela
   fica com a lápide da tarefa apagada. Uma resposta a pergunta do agent grava junto a mensagem, a pergunta fechada e a referência.
5. **Máquina fora do ar não é erro.** O pedido espera (`waiting`) e sai sozinho quando ela volta. Mensagem, resposta, cancelar e apagar também esperam;
   mesclar, descartar e publicar dependem do que o usuário está vendo, e pedem a máquina no ar.
6. **Na dúvida, o usuário decide.** O envio que saiu sem resposta é repetido só para a mesma entrada da máquina e a mesma geração. Se ela foi removida,
   entrou de novo ou voltou de um backup, ele fica `unsure`.
7. **Avisos são dicas.** A máquina avisa que há novidade; o dado sai de `tasks.sync` e `task.events`, com cursor gravado na mesma transação da cópia.
   Sem avisos, o central consulta de tempos em tempos. Cada estado leva a revisão dele na máquina, e uma resposta atrasada não cobre uma mais nova. Só
   uma exclusão explícita apaga a cópia; o que o central não entende a deixa como está. A tarefa que aparece ali foi aceita, mesmo que aqui
   constasse como recusada.
8. **A cópia no central** tem o estado, a conversa e a resposta final, e se lê com a máquina desligada. Fica até o usuário apagar a tarefa, com um
   limite de espaço opcional. Worktree, arquivos, logins e o histórico interno das CLIs não saem da máquina, e o diff vem quando pedido.
9. **O que é omitido, e o que não é.** A tarefa sai sem o id de sessão da CLI, as instruções de sistema, as pastas extras, o `meta` e a origem. Ela
   leva os caminhos da pasta do projeto e da worktree na máquina, com que o app encurta os da conversa; o catálogo e o diff não os levam. A conversa sai
   como está, com os caminhos e as saídas de ferramentas que aparecem nela: liberar um projeto é confiar no central, e a confirmação diz isso.

## Alternativas descartadas

- **Repassar a API REST da máquina pela ligação:** qualquer rota nova passaria a ser alcançável de fora, e o central escolheria caminhos.
- **Misturar as tarefas remotas com as locais no banco:** filas, limites, custos e worktrees do central as tratariam como suas.
- **Replicar o SQLite:** dois donos para o mesmo dado, e migrações presas à versão dos dois lados.
- **Uma liberação só, tudo ou nada:** publicar usa o login do provedor da máquina, e ler não.

## Consequências

- Um agent em `full` no central lê o token mestre e, com ele, pede o que a máquina liberou.
- `read_only` impede escrever, mas o agent ainda pode ler fora da pasta do projeto.
- As tarefas que a remota delegar rodam na máquina e não aparecem no central.
- Os passos de workflow em outra máquina e o envio de commits continuam na fase 3 (#404).
