# 0104. A Ajuda é o assistente ao lado de qualquer tela

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

A janela **Ajuda** (`Alt+3`) tinha um agent próprio, só leitura, que respondia sobre código por um índice externo. Com a saída do Code Index do app,
ela perdeu a fonte, e perguntas sobre código já têm lugar na conversa do projeto. Faltava quem respondesse sobre o próprio agent-vision: como se faz
algo, por que não funciona, o que está rodando e a quem pedir. O [assistente](0039-assistente-que-controla-o-agent-vision.md) já vê e muda quase tudo
isso, mas só na tela de chat, longe da tela em que a dúvida aparece.

## Decisão

1. **Uma coisa só.** A janela abre uma conversa do assistente, com o mesmo preset, as mesmas ferramentas e o mesmo registro de mudanças. O preset
   "Assistente de ajuda", o `/api/help/assistant` e a pasta `help` deixam de ser criados.
2. **Aberta pela janela, a conversa nasce no nível Perguntar.** Uma dúvida não pode virar mudança sem querer. O padrão das Configurações continua valendo
   no chat, e o usuário muda o nível de cada conversa.
3. **A documentação responde pelo app.** O core embute as páginas de uso de `docs/` na compilação, e o assistente as lê por `guide_search` e
   `guide_page`: a resposta é a da versão que está rodando, sem rede.
4. **A saúde aparece sem agent.** O painel mostra os mesmos problemas da aba **Sistema**, porque a ajuda mais faz falta quando nenhuma CLI responde.
5. **A tela atual vai na mensagem, à vista.** Uma linha diz onde o usuário está. Ele a vê no topo do painel e a desliga ali. Ela não leva o conteúdo da
   tela: só o nome e o id, que o assistente consulta se precisar. Na conversa, o app tira essa linha do texto e a mostra embaixo do balão, com o nome
   e o link, sem o id. **O app reconhece o texto** (`app/src/lib/screen-line.ts`), em vez de o daemon guardar a tela num evento, como nos avisos do
   turno ([0105](0105-avisos-ao-agent-junto-da-mensagem.md)): vale também nas mensagens antigas, e o que o agent recebe não muda. O preço é que mudar o formato da
   linha (`help.screen.*`) pede manter o anterior no reconhecimento.
6. **Os links só abrem.** `av:open/<tela>` e `av:docs/<página>` valem para uma lista fixa de telas e para páginas da documentação. O texto é de um
   agent, então nenhum link executa ou muda algo.

## Alternativas descartadas

- **Manter uma ajuda só leitura, separada:** duas conversas quase iguais, e a pessoa teria de saber em qual pedir.
- **Seguir o nível padrão das Configurações no painel:** o padrão é o total, e o painel convida a perguntas rápidas.
- **Guardar a tela à parte, no evento:** muda a API, a fila, a volta e o banco, e as mensagens já gravadas continuariam pedindo o reconhecimento do texto.
- **Mandar uma imagem ou o texto da tela:** gasta mais, e leva ao modelo o que o usuário não escolheu mandar.

## Consequências

- O preset "Assistente de ajuda" de quem já o tem continua na lista, como um preset comum, e pode ser apagado.
- As conversas antigas da Ajuda continuam no histórico. O tipo `help` de `chat_kind` segue existindo por causa delas.
- O binário cresce com o texto da documentação.
- O que ele faz por você cresceu na [ADR 0111](0111-o-assistente-opera-o-que-ja-existe.md).
