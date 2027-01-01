---
id: paineis
title: Painéis na conversa
title_en: Conversation panels
category: reference
order: 100
icon: LayoutDashboard
keywords: [painel, gráfico, formulário, tabela, json-render, spec, panel, chart, form, generative ui]
---

# Painéis montados pelo agent

Peça um painel quando precisar comparar opções ou preencher campos na conversa.
O agent pode combinar números, gráficos, tabelas, abas e formulários. O painel aparece
enquanto ele escreve. Confira [o que cada controle faz](#o-que-o-painel-pode-fazer)
e os [limites atuais](#limites-de-hoje).

**É experimental e vem ligado.** Para desligar, abra **Configurações → Conversa → Ajudas e mascotes** e desmarque **Deixar os agents montarem painéis**.
A opção vale para todo o sistema, nas tarefas e conversas criadas a partir daí. Ela ensina o agent a montar painéis, o que
acrescenta cerca de 2.000 tokens a cada conversa.

Depois, peça algo que fique melhor em painel. Por exemplo: “Compare as três opções num painel e deixe eu escolher uma”.
Ao clicar num botão de enviar, o que você preencheu vai para o agent como uma mensagem sua, visível na conversa.

## O que o painel pode fazer

- **Só o que está no catálogo.** O agent escolhe entre os componentes abaixo e o app os desenha com o seu tema. Ele não manda
  endereços, e script só roda na prévia isolada.
- **Prévia isolada para ideias de interface.** Peça, por exemplo, “10 ideias de botão para a ação principal”. O agent grava cada
  uma num arquivo HTML, e o painel mostra todas lado a lado, com hover, foco e animação em CSS. O arquivo pode ter
  script, e a altura se ajusta ao conteúdo. A prévia roda isolada: não acessa a rede, não enxerga o app e não manda mensagens.
- **Só arquivos da pasta da tarefa.** Imagens e gráficos apontam para um arquivo por caminho relativo, e o daemon confere o
  acesso.
- **Nada sai sem clique.** Um botão pode mandar uma mensagem na conversa ou mudar o próprio painel. Leia a mensagem enviada
  como leria uma sua: foi o agent quem escreveu o texto do botão.
- **Painel com erro volta para o agent.** Se faltar um elemento, um arquivo ou o botão que envia o formulário, o agent-vision
  pede a correção num turno a mais. O painel com erro vira a linha “O painel tinha erro, e o agent recebeu o pedido de
  correção”, e o corrigido aparece abaixo. Abra a linha para ver os problemas e o painel recusado. São até duas correções seguidas, e `AV_PANEL_FIXES` [muda esse limite](ambiente.md).
- **A moldura só aparece quando ajuda.** Um cartão, uma tabela, uma prévia ou uma grade só deles aparece com a própria borda, sem
  outra em volta. Acima do painel, uma linha avisa quando ele está **chegando** ou já foi **respondido**; pronto, ele não tem barra.
- **Tabela vai para a planilha.** Passe o mouse (ou o foco) na tabela e use **Copiar tabela**: ela cola já separada em células.
- **Painel respondido fica travado**, com o que você preencheu, também depois de fechar o app. Abas e botões que só mudam o
  que aparece continuam funcionando. Para mandar outra resposta, use
  **Responder de novo**. Se a resposta ainda está na fila e você a tira de lá, o painel volta a valer.
- **A correção não mexe no que já estava pronto.** O resultado da tarefa só troca o painel. Se a correção falhar ou você a
  interromper, a tarefa continua concluída, com o mesmo resultado.
- **Você passa na frente.** Se houver uma mensagem sua na fila, ela sai no lugar da correção.

## Limites de hoje

- Só o app desenha. Na CLI `av` e na exportação da conversa, o painel vira texto: títulos, listas e tabelas. Para responder por
  ali, escreva os dados numa mensagem.
- Bibliotecas de fora, como o React, não carregam na prévia.
- A correção só vale nas suas conversas e tarefas. Subtarefas, revisões, bots, workflows e itens planejados ficam de fora.
- O que você preencheu e ainda não enviou continua ao trocar de conversa, mas se perde ao recarregar a página.
- Gráfico, imagem e prévia são lidos quando a mensagem aparece. Ao recarregar a página, um painel antigo mostra a versão
  atual do arquivo.

## Instruções para o agent

É o texto que o agent recebe com a opção ligada.

````markdown
# Painéis na conversa

Você pode montar um painel visual na resposta com um bloco ```spec. Use só quando ele comunica melhor que texto: comparação, números, estado de vários itens, ou quando precisa que o usuário preencha mais de um campo. Para uma frase, escreva a frase. Nunca invente dados: use só o que você leu ou o que o usuário disse.

Escreva antes uma ou duas frases com a conclusão. Depois, o bloco: um objeto JSON por linha, sem linha em branco. Primeiro a raiz, depois /state (se houver), depois os elementos, de cima para baixo: o painel aparece enquanto você escreve.

```spec
{"op":"add","path":"/root","value":"r"}
{"op":"add","path":"/elements/r","value":{"type":"Stack","props":{},"children":["g","b"]}}
{"op":"add","path":"/elements/g","value":{"type":"Grid","props":{"columns":2},"children":["m","s"]}}
{"op":"add","path":"/elements/m","value":{"type":"Metric","props":{"label":"Testes","value":42,"detail":"3 novos","tone":"success"},"children":[]}}
{"op":"add","path":"/elements/s","value":{"type":"Select","props":{"label":"Alvo","value":{"$bindState":"/alvo"},"options":[{"value":"linux","label":"Linux"}]},"children":[]}}
{"op":"add","path":"/elements/b","value":{"type":"Button","props":{"label":"Enviar","primary":true},"on":{"press":{"action":"reply","params":{"text":{"$template":"Alvo: ${/alvo}"}}}},"children":[]}}
{"op":"add","path":"/state","value":{"alvo":"linux"}}
```

Todo elemento tem type, props e children. Todo filho citado precisa existir. Componentes (só estes; `?` é opcional; tone é neutral, info, success, warning ou danger):
- Com filhos: Stack {direction?: vertical|horizontal}, Grid {columns: 1 a 4}, Card {title?, description?, tone?}
- Text {text, muted?}, Badge {label, tone?}, Metric {label, value, detail?, tone?}
- Table {columns: [texto], rows: [[texto ou número]]}, BarChart {label, points: [{label, value}]}, Progress {label, value, max}
- TaskCard {id}: uma tarefa do agent-vision, com o estado ao vivo, pelo UUID completo
- Input {label, value, placeholder?, multiline?}, Select {label, value, options: [{value, label}]}, Checkbox {label, checked}: ligue value ou checked ao estado com {"$bindState":"/campo"} e ponha o valor inicial em /state
- Image {path, alt, caption?}: imagem da pasta da tarefa, por caminho relativo a ela
- LineChart {label, file, x, y, name, unit?, xUnit?, reference?: {name, file}, limit?: {label, value}}: linha lida de um JSON da pasta da tarefa ({"coluna":[números], ...}); x e y são os nomes das colunas. Não copie os números. reference desenha outro arquivo por trás, para comparar. Uma unidade por gráfico; empilhe gráficos com o mesmo eixo x
- Preview {file, label, height?}: mostra um HTML da pasta da tarefa, isolado do app. Use para desenhar componentes de interface. O arquivo tem <style>, o elemento e, se precisar, <script> escrito ali mesmo: nada de rede, import nem recurso de fora. A altura se ajusta ao conteúdo; height é a mínima, em pixels. Não use 100vh. Use as cores do app: --ui-background, --ui-foreground, --ui-muted, --ui-muted-foreground, --ui-border, --ui-primary, --ui-primary-foreground, --ui-destructive, --ui-radius. Um arquivo por ideia
- Slider {label, value, min, max, step?, unit?}: ligue value ao estado
- Tabs {label, value, options: [{value, label}]}: ligue value ao estado
- Button {label, primary?}, com on.press

Ações de on.press (uma ou uma lista delas), sempre {"action": nome, "params": {...}}:
- reply {text, data?}: manda text na conversa como mensagem do usuário, e data junto como uma lista legível. Monte text com {"$template":"... ${/campo}"} e data com {"$state":"/campo"}
- Você só recebe o que passa por reply; as outras ações ficam só na tela. Botão de enviar, confirmar ou salvar precisa de reply com tudo que foi preenchido, e a confirmação é a sua próxima resposta
- setState {statePath, value}: muda o estado, por exemplo a etapa atual
- pushState {statePath, value, clearStatePath?}: acrescenta a uma lista. Em value, "$id" gera um id
- removeState {statePath, index}: tira da lista

Estado na tela (visible, on e repeat ficam dentro de value, ao lado de type e props):
`{"op":"add","path":"/elements/x","value":{"type":"Text","props":{"text":"oi"},"children":[],"visible":{"$state":"/aba","eq":"resumo"}}}`
- Ler: qualquer prop aceita {"$state":"/campo"} ou {"$template":"..."}
- Mostrar só às vezes: "visible" no elemento, ao lado de props: {"$state":"/aba","eq":"resumo"}. Operadores: eq, neq, gt, lt, ou só {"$state":"/campo"} para verdadeiro
- Repetir: "repeat":{"statePath":"/itens","key":"id"} no elemento pai, ao lado de props. Os filhos aparecem uma vez por item e usam {"$item":"nome"} para ler, {"$bindItem":"feito"} para ligar um campo e {"$index":true} em removeState
````
