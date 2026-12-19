# 0041. Retomada da coordenação após aceite

- **Estado** aceita
- **Data** 2026-12-17

## Contexto

A entrega de uma subtarefa acorda quem delegou (ADR 0022). Um aceite humano pode chegar depois
que a coordenadora já recebeu a última entrega e encerrou seu turno. A tarefa dependente fica livre,
mas ninguém volta a coordená-la. Uma notificação apenas em memória se perderia com o daemon.

## Decisão

Usar a feature ou o épico como objetivo e a execução responsável como coordenadora. Na vinculação,
registrar as tarefas ainda sem execução e bloqueadas por dependências. Cada tarefa fica com uma única
coordenadora para retomada, a mais recente. Um aceite explícito que libera trabalho marca a pendência
na mesma transação. O daemon confere vínculo, estado, dependências e pausa antes de enviar o aviso.

O Assistente principal pode pedir essa vinculação com `task_delegate` e `work_id`. Ela exige o clique
do usuário mesmo no nível total, pois vincular uma execução ao plano é exclusivo do token mestre.
A coordenadora é subtarefa da conversa e cada retomada gera uma entrega normal para a conversa.
A coordenadora não recebe as ferramentas administrativas do Assistente.

## Consequências

O início do turno assume as pendências na transação de `start_turn`. Vincular uma tarefa liberada
remove sua pendência. Fechar o turno consome os avisos enviados. Uma interrupção pode repetir o aviso
se a tarefa ainda estiver livre, inclusive quando a retomada geral de conversas estiver desligada.
A execução do modelo e eventuais comandos externos não têm garantia de execução única.

Editar o objetivo, substituir a coordenadora ou cancelar invalida os avisos correspondentes.
O mecanismo vale para coordenações iniciadas a partir desta versão. Não se deduz autorização
retroativa a partir do histórico do projeto.

## Perda da sessão e plano novo

O adapter reconhece o diagnóstico de sessão inexistente pelo ID que a CLI tentou abrir. Antes de qualquer
trabalho do modelo, o Runner pode repetir uma vez a abertura no mesmo turno, com o pedido original e o
estado atual do plano. A sessão nova recebe outra medição e a tarefa conserva os custos já registrados.
O histórico distingue a recuperação por um aviso. A [supervisão](0042-supervisao-do-plano.md) estende essa regra à recuperação de uma executora do plano.

Para iniciar pelo chat, `task_delegate` também admite um rascunho no campo `plan`. A ferramenta normaliza
o rascunho e guarda a prévia na ação pendente da conversa. Referências entre tarefas novas usam títulos
únicos, e referências a tarefas existentes usam UUIDs do projeto. A aprovação confere as revisões antes
de salvar a árvore em uma transação. Iniciar a execução é uma operação posterior, que usa a delegação
normal. Se a abertura falhar, o plano continua disponível no backlog, com o ID na resposta.

## Revisão de 2026-12-18

A coordenadora que encerrou o turno com uma pergunta não era retomada, e o aceite que respondia a pergunta
ficava sem efeito até o usuário escrever. Agora o aceite que libera tarefas a retoma mesmo perguntando: o aviso
diz que a pergunta ficou sem resposta, manda seguir se ela era sobre o aceite e repetir no fim do turno se era
outra. A intenção continua sendo consumida uma vez, no fechamento do turno.
