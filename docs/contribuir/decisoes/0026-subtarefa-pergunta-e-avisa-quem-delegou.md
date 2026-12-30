# 0026. A subtarefa pergunta pelo fim do turno e avisa por notas

- **Estado:** aceita e implementada (`crates/core/src/store/notes.rs`, `manager/deliveries.rs`, `adapters/mod.rs`)
- **Data:** 2026-12-02. A [0093](0093-avisos-no-meio-do-turno.md) leva o aviso ao turno em andamento e deixa o achado grave abrir um.

## Contexto

Uma subtarefa só falava com quem a delegou pela resposta final ([0022](0022-entrega-de-subtarefas.md)). Ela não
sabia que tinha um pai: diante de uma dúvida, chutava. E um aviso que mudava o trabalho do pai ("mudei a API")
só chegava no fim. Ao mesmo tempo, o Claude Code corta uma chamada de ferramenta MCP em ~60 s sem um `timeout`
próprio no servidor, e o `wait` segura a chamada por até 300 s.

Medido com as CLIs reais (Claude Code 2.1.334, Codex 0.172, Oh My Pi 19.4): as três seguram uma chamada de
ferramenta por mais de 300 s desde que o prazo esteja configurado. Codex com `tool_timeout_sec`; Claude Code com
`timeout` (ms) no servidor do `--mcp-config`, que vale também sobre o corte por silêncio de 300 s; Oh My Pi pela
extensão, sem prazo próprio.

## Decisão

- **O MCP da tarefa no Claude Code leva `timeout` de 600 s**, o par do `tool_timeout_sec=600` do Codex.
- **A subtarefa pergunta encerrando o turno.** O prompt de sistema de toda subtarefa que responde a quem a
  delegou (`SUBTASK_GUIDE`, nas três CLIs; a revisão, automática ou pedida por `review`, só devolve o parecer e
  fica de fora) diz que quem lê a resposta é a tarefa que a delegou e que uma dúvida que bloqueia vira o fim do turno,
  começando por "Pergunta:". O pai responde com `send`, e ela continua a mesma conversa, pela entrega de 0022.
- **O daemon reconhece a pergunta** (`asks_question`): o fim de turno que rodou a CLI (no app ou no terminal) e
  acabou bem com a resposta começando por "Pergunta:" (ou "Question:") marca `Task.asking`; o texto é o
  `summary`. O começo do turno seguinte limpa a marca, e o fim do trabalho pelas entregas (`reassess`, sem abrir a
  CLI) não mexe nela. Com ela:
  - a revisão automática (`review_with`) não abre, porque o trabalho não acabou;
  - o item planejado da execução fica `waiting`, com a pergunta como nota, como num `update_work_item` com
    `waiting`, e volta a andar no turno seguinte;
  - a entrega e o `wait`/`result` avisam o pai: "terminou com uma pergunta, responda com `send` antes de mesclar
    ou aceitar";
  - o app mostra o selo "fez uma pergunta" nos cartões e a pergunta no detalhe da tarefa, sem repetir a regra.
- **A subtarefa avisa sem parar com `notify_parent`**, uma ferramenta própria (fora de `TOOLS`), oferecida a
  toda subtarefa que responde a quem a delegou e já recebe o MCP do daemon. A tarefa só leitura não liga o MCP
  só por ela: no Claude Code isso a tiraria do modo `plan` ([autonomia](../../referencia/autonomia.md)), e a
  pergunta no fim do turno não precisa de ferramenta. A nota fica em `task_notes` e **não mexe no estado de
  ninguém**: vai junto no próximo `wait` do pai (em `notes`, lida na hora) ou no próximo turno de entrega (lida
  quando a CLI confirma, como a entrega; sem confirmação, volta para a fila).
- **A comunicação da árvore mostra a conversa inteira** (`comms::invocation_messages`): a instrução de cada
  invocação, o relatório do fim de cada turno invocado (também o lido pelo `wait`, sem turno de entrega) e os
  avisos, com a marca `tag` (`instruction`, `question`, `notice`, `urgent_notice`). O aviso `task_note` do
  barramento faz o app reler. `GET /api/tasks/{id}/notes` lista os avisos de uma tarefa.
- **Só a nota `urgent` acorda o `wait`**, uma a cada 5 minutos por subtarefa; no máximo 5 notas sem ler por
  subtarefa, até 2.000 caracteres. Nenhuma nota abre turno num pai parado.

## Alternativas descartadas

- **`ask_parent` que segura a chamada até a resposta:** funciona nas três CLIs, mas pede tabela de perguntas,
  `reply`, prazo e tela, e não poupa o cache do modelo, que expira por tempo e não pelo processo da CLI.
- **Nota que abre turno no pai parado:** cada aviso viraria uma chamada ao modelo do pai.
- **Usar o envio entre sessões do Claude Code:** só junta sessões do Claude e não vê as tarefas do daemon.

## Consequências

- Cada pergunta custa uma retomada da subtarefa e um turno do pai; com o cache de 1 h das CLIs, quase sempre
  lida do cache.
- Avisos comuns não custam turno do pai; o urgente custa no máximo uma volta do `wait`.
- Uma subtarefa só leitura recebe `notify_parent` só quando já tem o MCP do daemon por outro motivo (code-index,
  conexões...); a do Oh My Pi também, desde a [0052](0052-paridade-entre-as-clis.md). A orientação de perguntar ela recebe sempre.
