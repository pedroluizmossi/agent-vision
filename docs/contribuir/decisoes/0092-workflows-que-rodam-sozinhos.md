# 0092. Workflows que rodam sozinhos, e a divisão que a pessoa muda

- **Estado:** aceita e implementada
- **Data:** 2026-12-30

## Contexto

Um workflow só começava com um clique ou pela API. Na confirmação de uma receita, a pessoa lia a divisão do trabalho como JSON cru e, para
mudar um detalhe, pagava outra rodada do agent. A execução não dizia quanto gastou, e as receitas recusavam anexos.

## Decisão

1. **Agendamentos e gatilhos de bot ganham um destino a mais**, e não um motor novo: `target.kind = "workflow"` no agendamento e
   `action = "workflow"` no gatilho. A execução guarda quem a pediu (`origin` e `origin_id`).
2. **O agendamento roda como a pessoa, e o bot, com o teto dele.** Quem agenda escolhe o workflow e as entradas. Já o gatilho de um bot reage a texto
   de fora, então vale a autonomia que o bot tem sem ninguém olhando. Um workflow que pede mais é recusado, em vez de rodar com menos do que
   o arquivo diz.
3. **O texto de fora entra numa entrada só como dado**, pela mesma cerca do pedido ao bot. Uma entrada que só cita um número ou endereço fica
   só com o valor.
4. **O mesmo pedido não abre duas execuções.** O id da execução sai do `client_ref` da hora marcada ou do evento.
5. **A pessoa pode trocar a resposta revisada ao aprovar.** A versão dela passa pelas conferências da resposta do agent (`schema`, nomes e ordem do
   laço), e a linha guarda que foi mudada. Só vale para resposta em JSON.
6. **Os cartões saem do próprio workflow.** O laço que consome a lista diz qual campo é o nome (`item_id`), de quem o item espera
   (`item_needs`) e o nível. Nenhum nome de campo fica fixo no app.
7. **Os anexos do pedido vão para cada passo de agent**, cada um com a própria cópia, porque quem executa começa sem o contexto dos outros.
   `attachments: false` dispensa um passo.
8. **O pedido que cita a pasta do projeto pelo caminho inteiro leva um aviso** quando o passo roda numa cópia isolada. Quem planeja roda no projeto e
   escreve o caminho dele. Seguido ao pé da letra, o agent gravava no projeto e deixava a cópia vazia.

## Consequências

- O gasto é somado das tarefas na leitura, e não gravado: uma tarefa apagada sai da conta.
- Uma confirmação num workflow agendado segura as próximas vezes, porque a execução ainda está aberta.
- Uma versão anterior não lê o agendamento de workflow nem a execução aberta por agendamento ou bot. Para voltar, use a
  [cópia do banco](../../conceitos/armazenamento.md) feita na troca de versão. O gatilho de workflow é só ignorado.
