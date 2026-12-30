# 0044. Verificação por execução, diagnóstico antes do conserto e desfecho das entregas

- **Estado** aceita
- **Data** 2026-12-18

## Contexto

A [0043](0043-verificacao-do-plano.md) verifica o conjunto integrado de uma feature. Fora dela, a evidência de
uma entrega era o que o próprio agent escrevia: um "terminei" sem conferência. Num defeito, a execução ia
direto ao remendo. E o "sucesso" da saúde do projeto dizia só que a CLI terminou bem, não o que aconteceu com a
entrega depois.

## Decisão

**Suíte do projeto.** O projeto guarda uma suíte: um dos comandos fixos da 0043 ou um comando que o usuário
escreve (`custom`), que roda pelo shell do daemon como um serviço. Só o token mestre a escolhe
(`PUT /api/projects/{id}/check`, sem linha em `scopes.rs`), e ela não viaja em bundle. O modelo nunca fornece
comando nem argumento. O plano integrado continua restrito aos comandos fixos. Os comandos fixos, fora o `cargo`, vêm dos perfis
de serviço (`LanguageProfile::test_suite`), que também dizem quando a saída mostra que nenhum teste rodou: uma
linguagem nova ganha a suíte junto com o perfil, sem lista à parte.

- **Tarefa planejada.** `finish_work_item` roda a suíte na pasta da execução antes de registrar a declaração.
  A prova fica presa ao commit e à árvore conferidos, ao turno e ao comando: mudou qualquer um, deixa de
  valer, e o fim do turno devolve o item à espera. Ficam de fora a tarefa só leitura e a executora de um plano
  que já verifica o conjunto.
- **Tarefa comum.** Quando termina bem, a suíte roda à parte e o resultado vira um aviso na conversa. Nada
  volta ao agent e nenhum turno é aberto: uma suíte vermelha é decisão do usuário.

**Diagnóstico antes do conserto.** Uma tarefa com `diagnose_first` passa por um turno de diagnóstico. O daemon
garante três coisas: sem diagnóstico não há declaração de entrega; o diagnóstico é recusado se a pasta mudou
desde o começo do turno; e a liberação é do usuário, não da coordenadora (`send` é recusado enquanto o
diagnóstico espera). Uma mudança de arquivo depois do registro não é impedida, mas o fim do turno avisa no
item.

**Revisão automática com veredito** (hoje na ficha, [0089](0089-ficha-da-revisao-e-etapas-finais.md))**.** A revisão termina com `AV_APPROVED` ou `AV_CHANGES`. O veredito vira aviso
na conversa revisada e entra no registro. Os achados não são reenviados ao agent: reenviar gasta sem o usuário
decidir.

**Desfecho das entregas.** `work_outcomes` registra, por tarefa planejada, a execução que assume o item,
entrega, aceite (com o custo de todas as tentativas), devolução, reabertura, primeira rodada da suíte e
veredito de revisão, copiando a CLI e o modelo na hora. A tabela de entregas e `av deliveries` mostram os
números por CLI e modelo. **Nada escolhe agent por eles.**

## Consequências

- O comando próprio executa código do projeto com as permissões do usuário, como um serviço. Por isso fica
  atrás do token mestre e fora do alcance do modelo, de plugins e de bundles.
- A suíte não impede o agent de enfraquecer um teste para passar. Isso continua com a revisão do diff.
- Sem repositório git não há carimbo: a entrega planejada é recusada com esse motivo, e a tarefa comum fica
  sem aviso.
- Numa tarefa que roda na pasta do projeto, sem worktree, uma edição do usuário durante o turno de
  diagnóstico é indistinguível de uma do agent e também faz o registro ser recusado.
- A escolha automática de agent (etapa 7 do [plano](../plano-assistente-orquestrador.md)) fica para quando
  houver amostra: um usuário gera poucas entregas por combinação de CLI, modelo e tipo de tarefa, e decidir
  com isso seria tratar ruído como dado.
- O histórico começa na versão que cria a tabela; entregas anteriores não são reconstruídas.
