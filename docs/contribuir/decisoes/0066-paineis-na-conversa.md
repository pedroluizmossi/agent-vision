# 0066. Painéis na conversa: escritos no texto, conferidos pelo daemon

- **Estado:** aceita
- **Data:** 2026-12-25 ([issue 195](https://github.com/pedroluizmossi/agent-vision/issues/195))

## Contexto

O agent passou a montar painéis na resposta, com gráficos, tabelas e formulários. O usuário quer o painel aparecendo
enquanto o agent escreve, nas quatro CLIs, e o agent precisa saber quando errou.

Uma ferramenta MCP resolveria o segundo ponto, porque a chamada devolve o erro. Medimos se ela atende ao primeiro:

| CLI | Argumentos da ferramenta | O mesmo conteúdo no texto |
| --- | --- | --- |
| Claude Code 2.1.358 | Aos poucos | Aos poucos |
| Oh My Pi 19.8.6 | Aos poucos | Aos poucos |
| Codex 0.179.0 (modelo simulado) | Só no fim | Aos poucos |
| Antigravity 1.6.4 | Só no fim | Aos poucos |

Nos testes, dois erros passaram pela validação da biblioteca e pareciam certos na tela: abas que apareciam todas juntas e um
botão de enviar que nunca mandava nada ao agent.

## Decisão

- **O painel é um bloco `spec` no texto da resposta.** O app o desenha com o json-render, de um catálogo fechado.
- **O daemon confere no fim do turno** (`panels.rs`) e, se há erro, abre outro turno com a lista do que corrigir. O turno
  começa com um evento próprio (`panel_refused`), e não com uma mensagem em nome do usuário.
- **A correção tem limite** (`AV_PANEL_FIXES`, padrão 2). Esgotado, a conversa diz o que continua errado.
- **A correção não desfaz o trabalho.** Falhou, foi interrompida ou o daemon caiu: a tarefa volta a concluída, com o resultado
  de antes. Deu certo: o resultado só troca o painel (`panels::replace_panels`).
- **O usuário passa na frente:** com mensagem na fila, projeto pausado ou outro turno aberto, não há correção.
- **Só na conversa de quem fala com o usuário.** Subtarefa, revisão, bot, passo de workflow e item planejado ficam de fora:
  outra coisa já leu o fim deles.
- **Um catálogo só.** O app é a fonte, e `panels/catalog.json` é gerado dele. Um teste falha se os dois divergirem.
- **Uma opção só liga o recurso, para todo o sistema**, ligada de fábrica. A tarefa guarda no envio se aprendeu a montar
  painéis, e mudar a opção não mexe nas que já existem.
  Ela nasceu desligada e passou a vir ligada: sem o guia, o agent não sabe que o painel existe e responde só com texto. Quem
  já tinha desligado continua com ela desligada, e o custo é de cerca de 2.000 tokens por conversa.
- **HTML e script do agent só na prévia isolada.** Ela roda numa página fixa do daemon (`GET /api/preview-frame`), com
  `sandbox` e uma CSP sem rede no cabeçalho. Um `srcdoc` não serve: ele herda a CSP do app desktop, que barra o script. A
  página executa o script do agent ela mesma, depois de apagar o WebRTC, que a CSP do Chrome não barra. A
  rota dispensa o token, porque um iframe não manda cabeçalho, e por isso não devolve dado nenhum.
- **A resposta do usuário fica na tarefa** (`panel_answers`), como as perguntas, e o painel aparece travado. O id leva a
  mensagem: o mesmo formulário mandado de novo é outro painel.
- **Fora do app, o painel vira Markdown** (`panels::to_text`).

## Alternativas descartadas

- **Só ferramenta MCP.** O Codex e o Antigravity mostrariam o painel inteiro no fim.
- **MCP em duas CLIs e texto nas outras.** Dois caminhos para ensinar, conferir e testar.
- **Só o app conferir.** O agent continuaria sem saber do erro, e nada funcionaria com o app fechado.

## Consequências

- Um painel com erro custa um turno a mais, que gasta tokens.
- O que o app conserta sozinho não pode virar erro no daemon. As duas listas precisam andar juntas: `panels/cases.json` roda nos
  testes dos dois lados.
- A tarefa fica pronta e volta a rodar quando há correção. Quem depende do fim dela pode agir antes.
- Um script pesado na prévia pode deixar o app lento. O isolamento protege os dados, não o processador.
- O painel recusado continua no histórico, recolhido numa linha. O evento leva a marca dele, calculada igual no daemon
  (`panels::id`) e no app (`panelId`).
- Se todas as CLIs passarem a transmitir os argumentos das ferramentas, vale rever.
