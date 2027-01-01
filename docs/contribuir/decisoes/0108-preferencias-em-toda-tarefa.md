# 0108. As preferências do usuário vão em toda tarefa nova

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

O usuário repetia as mesmas instruções a cada pedido, como "PR sempre com imagens". As instruções do projeto guardam o que vale para um projeto, e as do preset, o
que vale para um papel. Faltava um lugar para o que vale para qualquer agent, em qualquer projeto. Uma memória só do assistente não resolveria: quem abre o PR é
outra tarefa.

## Decisão

1. **Uma lista curta no daemon**, com até 20 frases de até 300 caracteres (`av_core::preferences`). Ela vai nas instruções de toda tarefa nova, de qualquer origem e
   CLI, depois das do projeto. O bloco diz que o pedido e as regras do projeto vêm antes.
2. **Copiada no envio**, como as instruções do projeto. Mudar a lista não mexe no que já existe. O bloco leva marcas, então o reenvio troca o antigo pelo de agora.
3. **O que vale para um projeto só vai para as instruções dele**, que já existem. Não há preferência com projeto.
4. **Só o usuário a muda.** Ele escreve nas Configurações ou por `av preferences`. O assistente propõe, e a proposta espera o clique em qualquer nível, com o texto
   inteiro no cartão. A lista mostra quais vieram dele.
5. **Texto com cara de segredo é recusado**, porque iria para todo agent e para os provedores deles.
6. **Uma rota por item**, só do token mestre: a tela e o assistente podem mexer juntos sem um apagar o do outro.

## Alternativas descartadas

- **O assistente guardar sozinho o que aprender:** ele lê textos de outras pessoas, como issues e logs. Uma frase plantada ali chegaria a todo agent, e o usuário não
  veria quando entrou.
- **Escrever no `CLAUDE.md` e no `AGENTS.md` do usuário:** são três arquivos em formatos e pastas diferentes, e valem também fora do agent-vision.
- **Um campo de texto livre:** o assistente teria de reescrever tudo para mudar uma linha, e não daria para saber de onde cada uma veio.

## Consequências

- Cada preferência ocupa contexto em toda tarefa nova. Os limites seguram a lista cheia em cerca de 6 mil caracteres.
- Quem lê o pedido de uma tarefa pela API, com `tasks:read`, vê o bloco dentro das instruções, como já via as do projeto.
- O agent recebe a preferência como instrução, e não como regra que o daemon confere: ele pode deixar de seguir.
