# 0008. Sessões locais das CLIs somente leitura

- **Estado:** aceita
- **Data:** 2026-11-24 (commits `1c1dae9` e `1c7fb32`)

## Contexto

O Claude Code, o Codex e o Oh My Pi guardam o histórico das conversas em pastas próprias
(`~/.claude`, `~/.codex`, `~/.omp/agent`). Mostrar essas sessões no agent-vision (lista, conversa, uso,
limites, comunicação entre agents) é útil, mas as pastas são das CLIs: escrever nelas pode corromper o
histórico ou mudar o comportamento da CLI, e elas guardam conversas de projetos que o usuário não
cadastrou.

## Decisão

O daemon lê as sessões locais **somente leitura** e **só dentro dos projetos cadastrados**. A leitura
começou no app Tauri e foi para o `av-core` (`sessions.rs`), servida pela API, também no navegador.

A regra dos projetos cadastrados vale para as conversas. As configurações e as pastas de skills das CLIs
(`~/.claude.json`, `~/.codex/config.toml`, `~/.agents/skills`...) são lidas fora dos projetos, sem gravar,
só quando o usuário pede para importar ([0013](0013-conexoes-e-skills-no-daemon.md)).

## Consequências

- Nada no código escreve nas pastas das CLIs. As exceções são duas, e só a pedido do usuário: o
  statusline do Claude Code (`statusline.rs`), que troca o `statusLine` do `settings.json` da conta e
  guarda o anterior num backup, e ligar as CLIs ao agent-vision (`cli_link.rs`,
  [0013](0013-conexoes-e-skills-no-daemon.md)), que registra o `av mcp` pelo `mcp add` da própria CLI ou,
  no Oh My Pi, no `mcp.json` dele com backup. A ligação também permite instalar e remover os
  [hooks de sessão](../../guias/app/ao-vivo.md#estado-das-sessões-do-terminal) explicitamente.
- Para não reler arquivos grandes, o daemon mantém um índice próprio no banco (`session_files`,
  `session_usage`, `session_tools`, `comms_events`), que pode ser apagado e refeito a partir das pastas.
- O custo das sessões não é gravado: é calculado na consulta.
- Continuar uma sessão local cria uma tarefa nova que retoma a sessão pela própria CLI.
- Ver [Armazenamento](../../conceitos/armazenamento.md#índice-das-sessões-locais).
