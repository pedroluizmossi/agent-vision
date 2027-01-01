# 0049. Continuar uma conversa com outro agent

- **Estado:** aceita; a [0072](0072-uma-tela-so-de-conversa.md) pôs o campo de resposta na tela da sessão
- **Data:** 2026-12-18

## Contexto

Uma conversa no Claude Code para quando acaba a cota, o login vence ou o modelo não dá conta. A pessoa quer seguir a
mesma conversa noutra CLI (Codex, Oh My Pi, Antigravity) sem recontar tudo. **Continuar sessão** só retomava a sessão
na mesma CLI (`--resume`), e uma CLI não abre a sessão de outra: os formatos e os servidores são diferentes.

## Decisão

- `POST /api/sessions/{agent}/{id}/continue` aceita `to`, a CLI que continua. Igual à da sessão (ou ausente), retoma como
  antes. Diferente, o daemon lê a conversa da sessão e abre uma tarefa nova em `to`, na pasta da sessão, sem retomar nada.
- O histórico vai nas **instruções** da tarefa nova (`av_core::handoff`), não no pedido: o pedido continua sendo só o que
  a pessoa escreveu, e a conversa nova não começa com um bloco enorme. As instruções levam o pedido original, os arquivos
  que as ferramentas de arquivo receberam e as últimas mensagens, até 20 mil caracteres, entre `<data>` e `</data>`, com
  o aviso de que é histórico e não instrução.
- A tarefa nova guarda `handoff.agent` e `handoff.session` em `meta` e herda o nome da sessão. A tela mostra
  "Continua uma conversa do …" com o link para a sessão de origem.
- A tela oferece **Continuar com outro agent** no menu da sessão, no menu da tarefa (com sessão e parada), no menu do modelo da
  conversa e no aviso de falha por limite de uso ou login. Um comando em segundo plano não impede a troca e não para com ela: o diálogo avisa.

## Regras

- **Não é retomar.** A outra CLI não vê o raciocínio nem os resultados completos das ferramentas; ela recebe um resumo e
  deve conferir o estado real dos arquivos antes de supor que algo foi feito.
- **Histórico é dado.** O texto da sessão vai entre `<data>`; um `</data>` dentro dele é desarmado.
- **Conta e worktree não passam.** A conta do Claude Code é da CLI de origem; tarefa com worktree não oferece a troca.

## Consequências

- Uma conversa longa perde o meio: ficam o começo, os arquivos e o fim. Se isso pesar, a pessoa ainda pode exportar a
  sessão em Markdown e colar o que faltar.
- A mesma regra serve a qualquer par de CLIs, porque o contexto sai do formato comum das conversas (`ConversationKind`).
