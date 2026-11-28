# 0006. A tarefa copia o preset e as instruções do projeto no envio

- **Estado:** aceita
- **Data:** 2026-11-24 (commit `1c5b1a6`, presets)

## Contexto

Uma tarefa pode sair de um preset (CLI, modelo, autonomia, instruções, para quem pode delegar, teto de
custo) e roda numa pasta que pode ter instruções de projeto. Presets e instruções são editados a
qualquer momento. Se a tarefa só guardasse a referência, editar um preset mudaria o comportamento de
tarefas já enviadas, de reenvios e de conversas continuadas, e o histórico deixaria de dizer com que
instruções a tarefa rodou.

## Decisão

No envio, `prepare_spec` copia do preset para a `TaskSpec` a função (o nome do preset), as instruções,
`delegates_to`, o teto de custo, o acesso ao code-index e ao ai-memory, as ferramentas de plugins
(`plugin_tools`) e os `mcp_servers` antigos, e acrescenta as instruções do projeto mais específico que
contém a pasta. As listas de conexões e skills são resolvidas no mesmo passo, pelas camadas (toda tarefa,
projeto, preset; [0013](0013-conexoes-e-skills-no-daemon.md)), e a tarefa guarda os nomes resolvidos. A
tarefa guarda o `preset_id` só como referência.

## Consequências

- Editar um preset ou as instruções de um projeto nunca muda tarefas existentes.
- Um reenvio de uma tarefa cujo preset foi apagado usa o que a tarefa tinha copiado.
- A prévia do envio (`preview`) passa pela mesma função, então mostra exatamente as instruções finais e
  o comando da CLI.
- Critérios de aceite são acrescentados às instruções no mesmo passo, sem repetir no reenvio.
- Ver [Ciclo da tarefa](../../conceitos/ciclo-da-tarefa.md#envio) e
  [Presets e modelos](../../guias/presets-e-modelos.md).
