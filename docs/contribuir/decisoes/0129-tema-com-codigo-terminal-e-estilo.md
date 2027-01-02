# 0129. O tema pode trazer as cores do código e do terminal, e sugerir um estilo

- **Estado:** aceita
- **Data:** 2027-01-02
- **Complementa:** [0099](0099-loja-com-catalogo-assinado.md), em que um tema eram dez cores

## Contexto

Trocar o tema mudava só a interface. O código usava sempre as cores do GitHub, o editor, as do VS Code, e o terminal, uma lista fixa para o
claro e outra para o escuro. Um tema como o Gruvbox parava na borda do que a pessoa mais olha. Também não dava para fazer um tema sem editar
um arquivo à mão.

## Decisão

- **O `theme.json` ganha três partes opcionais:** `code` (7 cores), `terminal` (as 16 do ANSI) e `style`. Um tema antigo continua valendo.
- **As cores continuam sendo só números** (`oklch(L C H)`), conferidas na loja, no core e no app. Não entra CSS.
- **O estilo é uma lista fechada de opções que já existem** (forma, cantos, densidade, janelas e fontes) e **nunca se aplica sozinho**: quem
  escolheu uma fonte pode querer ficar com ela. Fonte instalada e valores "do tema" ficam de fora.
- **No código, cada cor do GitHub vira um papel.** O realce escreve `var(--av-code-keyword, #D73A49)`. Trocar as cores é só CSS: nada é
  marcado de novo, e sem paleta o resultado é o de antes. O editor e o terminal desenham fora do CSS e se repintam quando `data-av-look` muda.
- **Código e terminal se escolhem à parte**, com **Do tema** como padrão. Os sete temas de editores do app ganharam a paleta deles.
- **Os gráficos têm uma escolha própria**, com **Padrão do app** como padrão: no Uso, a cor de cada marca e projeto diz quem é quem, e só some
  se a pessoa pedir. As cores de um tema nos gráficos saem do terminal dele, sem uma parte nova no `theme.json`.
- **Os temas da pessoa ficam nas preferências** (`myThemes`, id `my:<id>`), e por isso valem em todas as janelas. O contraste baixo avisa, sem
  impedir: a regra é da loja, não do computador dela.

## Alternativas descartadas

- **Um terceiro tema no Shiki**, com variáveis: marcaria todo o código três vezes, também para quem não usa paleta.
- **Um tipo de pacote só para paletas:** a escolha separada já deixa usar o código de um tema com as cores de outro.
- **Vidro no estilo:** esses efeitos só existem nos quatro temas de vidro, que um pacote não consegue ser.

## Consequências

- Quem usava um tema de editor vê o código e o terminal mudarem ao atualizar. **Padrão do app** traz de volta as cores de antes.
- A lista de cores e de estilos existe em três lugares: `packages/look.rs`, `app/src/lib/` e `scripts/theme.py`, na loja. Um teste compara os
  dois primeiros.
- Um tema com essas partes pede `min_app` da versão que as trouxe. Uma versão antiga ignoraria os campos e mostraria só as dez cores.
