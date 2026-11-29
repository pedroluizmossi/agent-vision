# 0019. O terminal de uma tarefa abre um turno dela

- **Estado:** aceita e implementada (`crates/core/src/manager/terminal.rs`, `adapters::interactive_tools`,
  `crates/daemon/src/routes/terminals.rs`)
- **Data:** 2026-11-29

## Contexto

**Abrir no terminal** rodava só `claude --resume <sessão>` (ou o equivalente do Codex e do Oh My Pi). A
CLI interativa não recebia o MCP da tarefa, que só chega a um turno que o daemon roda. Um Tech lead aberto
no terminal não conseguia delegar, esperar nem mesclar as subtarefas dele. O custo do que rodava no
terminal também se perdia: a saída de um PTY é tela, não o JSON que o runner lê, e o leitor de sessões
deixa de fora as sessões das tarefas para não contar em dobro.

## Decisão

**O terminal de uma tarefa abre um turno dela, com o mesmo MCP do chat, e o fecha quando o processo sai.**

- `POST /api/terminals` com `task_id`: o daemon tira da tarefa o agent, a pasta, a sessão e a conta (o
  cliente não escolhe), soma um turno (`turns + 1`), emite o token da tarefa e roda a CLI com o MCP dela
  (`adapters::interactive_tools`). O token vai só pela variável `AV_MCP_TOKEN`, nunca no argv. O modo de
  permissão e o modelo ficam com quem digita.
- Enquanto o terminal está aberto, a tarefa fica `running` e no mapa `running` do `Manager`: o chat põe as
  mensagens na fila (`Task.queue`) em vez de retomar a mesma sessão ao mesmo tempo, `delegate` funciona e
  `cancel` fecha o terminal.
- Quando o processo sai, o turno fecha como no runner: o token cai, a declaração do item planejado vale
  (`finish_work`), e os avisos de subtarefa e a fila da conversa são entregues.
- **A conversa e o custo vêm do arquivo da sessão.** A cada 2 segundos, e ao fechar, o daemon lê o trecho
  novo do arquivo que a CLI grava. A conversa vira eventos da tarefa, entre dois eventos `terminal`
  (`open`), e a tela separa o que veio de lá. O uso é precificado pelo catálogo (custo estimado, salvo o
  que a CLI informa). A posição só avança com o uso gravado, e os eventos têm numeração própria.
- **A troca de sessão (`/clear`) é seguida pelo processo**, nunca pelo arquivo mais novo da pasta: o Claude
  Code grava `sessions/<pid>.json`, e o Codex e o Oh My Pi são vistos pelo arquivo que mantêm aberto. Só
  uma sessão nascida depois da abertura é adotada; um `/resume` para outra conversa não é.
- **Queda do daemon:** a tarefa com o terminal aberto volta como concluída, sem falha e sem retomada automática.
- Tarefa com a worktree encerrada ou sem sessão abre só a sessão, sem turno. Item planejado já entregue não
  impede o turno: declarar de novo continua recusado, e devolver uma tarefa de um pai aceito também.
  Tarefa rodando recebe 409.

## Consequências

- O token da tarefa vale enquanto o terminal estiver aberto, o que pode durar horas. Quem digita é o dono
  do token mestre, então o alcance não aumenta: o token continua só abrindo `/mcp/{id}` daquela tarefa.
- `notify` não acorda uma sessão interativa: os avisos esperam o terminal fechar e saem pela conversa. No
  terminal, o agent usa `wait`.
- As mensagens do terminal aparecem completas, com até 2 segundos de atraso, sem o texto sendo digitado.
- Se o daemon cair com o terminal aberto, o processo cai junto, e o que não foi lido até ali se perde.
- Linha do tempo: os passos do terminal entram, sem marca de onde vieram. Subagentes do Claude Code gravam
  em arquivos próprios, e o uso deles no terminal não é contado.
- Sem achar o processo da CLI (um script que a embrulha, por exemplo), a troca de sessão não é notada.
- A conversa e o custo dependem do formato do arquivo de sessão de cada CLI, o mesmo risco do leitor de sessões.

## Alternativas consideradas

- **Só o MCP do terminal (`av mcp`) com o token mestre.** Já existe, mas não tem as ferramentas da tarefa:
  delegar exige uma tarefa rodando, e dar o token mestre à CLI alargaria o alcance.
- **Ler o custo da saída do PTY.** A TUI não imprime uso estruturado.
