# 0090. Revisão dentro do passo e itens que esperam outros nos workflows

- **Estado:** aceita e implementada
- **Data:** 2026-12-30

## Contexto

Os modos da orquestração (Rápido, Padrão e Rigoroso) descrevem um processo fixo: dividir, fazer, revisar, corrigir e juntar. O motor
de workflows já fazia quase tudo, mas o laço repetia um passo só e tratava os itens como independentes. Não cabia "cada parte é feita,
revisada e corrigida" nem "a tela espera a API".

## Decisão

1. **A revisão é um campo do passo** (`review`), e não outro passo. O passo só acaba com ela resolvida, então quem vem depois, o laço, as
   worktrees e a retomada não precisam saber dela.
2. **Uma conversa de cada lado.** Os problemas voltam a quem fez, e a correção volta a quem revisou, sempre na mesma conversa.
3. **Quem revisa responde com a ficha** ([0089](0089-ficha-da-revisao-e-etapas-finais.md)). A tarefa dela leva a marca
   `workflow-run.review`, do daemon.
4. **O trabalho nunca se perde por causa da revisão.** Se ela cai, não se decide ou gasta as correções, vale o `on_reject`, que por
   padrão pergunta à pessoa com os problemas à vista.
5. **A pergunta pode ser de um item.** Os outros itens seguem, e quem espera a pessoa não ocupa vaga.
6. **A ordem sai da própria lista** (`item_id` e `item_needs`), porque quem divide o trabalho é que sabe dela. O item que espera outro
   nasce com o trabalho isolado dele.
7. **A lista é conferida na resposta de quem a escreveu**, e não só quando o laço abre: assim o próprio agent a corrige.

8. **Rápido, Padrão e Rigoroso são modelos de workflow** (`orchestrate-*`). O Orquestrar os copia para a biblioteca da pessoa no primeiro
   uso e roda a cópia, então editar a receita não pede outro editor nem outro formato.
9. **A conversa que coordena continua**, para o plano que muda no caminho. É o que vem escolhido até a pessoa trocar.

## Alternativas descartadas

- **Trocar toda a orquestração por workflows.** Um workflow segue passos escritos antes: não corrige o rumo, não responde a um agent no
  meio e não usa o backlog do projeto.
- **Rodar a receita direto do binário**, sem arquivo. Uma execução sem workflow na biblioteca não teria o que abrir, copiar ou editar.

- **Passos dentro do laço** (`steps:` no `for_each`). Cobre mais casos, mas pede estado, condição e worktree por passo de cada item, e um
  laço de correção à parte. Nenhum uso de hoje precisa disso.
- **Abrir outra tarefa a cada rodada.** Cada uma releria tudo, e a pessoa teria uma lista de conversas para seguir.
- **Falhar por padrão quando as correções acabam.** Jogaria fora horas de trabalho por um problema que a pessoa resolve numa linha.

## Consequências

- O `review` era recusado como campo de outro formato. Agora vale no passo de agent.
- Uma versão anterior do agent-vision recusa o arquivo que usa os campos novos.
- A retomada aproveita os itens prontos do laço, se os passos de que ele depende também foram aproveitados: aí a lista é a mesma.
- A execução que terminou com um item que falhou diz qual e pode ser retomada. As worktrees das partes prontas já foram encerradas na da
  junção, e o daemon anota em qual (`workflow-run.absorbed`): a retomada parte dela.
- O motivo de uma pergunta (`AskReason`) e os fins do dia a dia (`WorkflowCause`) vão como dado, e a tela os diz no idioma dela. O erro de
  quem escreve o workflow continua em texto, em português.
