# 0067. O usuário pede a aparência, e o assistente escreve o CSS

- **Estado:** aceita
- **Data:** 2026-12-25
- Completa a [0039](0039-assistente-que-controla-o-agent-vision.md) e a [0066](0066-layout-da-conversa.md).

## Contexto

Tema, fontes e cantos são escolhas prontas. Quem quer “o Enviar redondo e roxo” não tinha como. Uma lista de opções por botão
cobriria alguns casos e seria mais uma tela para manter.

## Decisão

- **O estilo é CSS livre**, num arquivo só (`<dados>/ui/custom.css`), aplicado por último na página. Pode ser editado à mão, e o
  app acompanha.
- **O assistente só mostra uma prévia** (`appearance_preview`). Quem grava é o usuário, em **Manter**, numa rota do token mestre. A resposta
  diz qual prévia estava na tela. O que havia antes vai para um histórico de 20 versões.
- **A tela tem marcas estáveis** para o CSS mirar: `data-piece`, `data-ui` e `data-action-id`. O guia que o assistente lê fica em
  `av_core::appearance`, e um teste do app confere que ele cita todas as peças.
- **Nada é carregado de fora.** `@import` e endereços são recusados pelo daemon, ao gravar e ao ler, porque o CSS consegue mandar para
  fora o que está na tela. Imagem só embutida (`data:image/`), e por isso a CSP do app passou a aceitar `data:` em `img-src`.
- **O que pede autorização aparece com o visual original.** Com um pedido de permissão, um pedido do assistente ou a aprovação de um
  plugin na tela, o estilo próprio sai do app inteiro. Proteger só o cartão não basta: outro elemento poderia cobri-lo.
- **Sempre há saída.** Um atalho liga e desliga o estilo, e a prévia que deixa o **Desfazer** fora do alcance é descartada sozinha.

## Alternativas descartadas

- **Opções por botão** (cor, forma, tamanho). Mais previsível entre versões, mas limita o que se pode pedir.
- **CSS e JavaScript.** O script alcançaria o token mestre.
- **O assistente gravar direto no nível total.** Ele lê textos de terceiros, e uma mudança de aparência sem clique poderia vir deles.

## Consequências

- Um estilo pode desalinhar quando o conteúdo de uma peça muda numa versão nova. As marcas são o contrato; o miolo delas, não.
- Tirar ou renomear uma marca quebra estilos existentes.
- Tela nova que pede autorização chama `useOriginalLook`.
