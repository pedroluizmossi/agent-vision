# 0057. Sessão viva do Antigravity pelo hub

- **Estado:** aceita
- **Data:** 2026-12-22
- Muda a parte do Antigravity na [0052](0052-paridade-entre-as-clis.md) e na [0030](0030-perguntas-plano-e-fila-na-conversa.md).

## Contexto

A sessão viva do Antigravity usava o `stream-json` do `agy`, que só lê a próxima mensagem depois do `result`. Por isso
"Enviar agora" saía no fim do turno, cancelar derrubava o processo e a tarefa não mostrava a porcentagem do contexto,
as perguntas que param o turno nem o que os subagents faziam.

O Antigravity IDE (2.10.0) usa o mesmo binário de outro jeito: abre `agy --hub`, um servidor em `127.0.0.1`, e fala com ele
por Connect RPC. O `agy acp` (Agent Client Protocol, por stdio) embrulha o mesmo servidor.

## O que foi conferido

Com o `agy` 1.6.2 real, no Linux:

| Ponto | `agy --hub` | `agy acp` |
| --- | --- | --- |
| Mensagem no meio do turno | `deliveryStrategy: NEXT_INVOCATION`; entra depois da etapa atual | entra, mas a primeira mensagem responde `end_turn` na hora, com o trabalho em andamento |
| Só leitura | regras em cada mensagem (`effectiveGrants`), que valem também para os subagents | não achamos como passar as regras |
| Subagents | cada um é uma conversa legível | só a chamada que o abriu |
| Fim do trabalho | `fullyIdle` da conversa | a resposta de cada mensagem |

O hub **ignora o `--settings`**: com o `deny` só ali, o arquivo proibido foi criado. Também recusa
`--dangerously-skip-permissions`, e o campo `images` é aceito sem que a imagem chegue ao modelo (ela vai em `media`).
Cancelar só a conversa deixa vivo o comando de um subagent; `ForceStopCascadeTree` para tudo.

## Decisão

- **O daemon abre uma ponte por tarefa, `av agy-hub`.** Ela sobe o hub, guarda o token dele e traduz os estados da conversa
  para as linhas que o adapter já lia, mais as `{"event":"hub"}`. O core continua sem rede, e fila, perguntas, segundo plano
  e prazos usam o caminho das outras CLIs.
- **O bloqueio do só leitura vai em toda mensagem**, junto com as regras de `deny` do `settings.json` do usuário. Se um comando
  ou uma escrita passar mesmo assim, a ponte encerra a sessão e a tarefa falha.
- **Todo pedido do hub tem resposta.** Em `full`, libera; em só leitura, só as ferramentas do agent-vision. O que a ponte
  não conhece para o turno, com o motivo no log.
- **O token do hub** nasce na ponte e vai só pelo ambiente. A saída do hub, que traz um endereço com token, nunca é
  repassada.
- **O modo por turno continua no `stream-json`.** É ele que roda sem o `av` no `PATH`, com `AV_LIVE_SESSIONS=0` ou quando o hub
  não abre; nesse último caso a tarefa diz por quê.

## Alternativas descartadas

- **`agy acp`.** É documentado e não abre porta, mas não bloqueia o só leitura nem mostra os subagents. Ficaríamos com dois
  protocolos vivos para a mesma CLI.
- **Falar com o hub direto do core.** Levaria HTTP para o core e um segundo tipo de sessão viva para o `Manager`.
- **Um hub só para todas as tarefas.** Encerrar uma tarefa deixaria de ser encerrar a árvore de processos dela.

## Consequências

- O protocolo do hub não é documentado e pode mudar, como o de controle do Claude Code (0028). Uma versão que não abra volta
  ao modo por turno. Uma mudança no formato dos estados pede ajuste em `crates/cli/src/agy_hub/translate.rs`.
- Cada tarefa viva tem mais um processo, e o hub ocupou perto de 380 MB nos testes. `AV_LIVE_SESSIONS` limita quantos ficam.
- O uso passa a somar os subagents e a sair por modelo.
- O estado das sessões abertas no terminal continua sem suporte: não passa por aqui.
- Não foi conferido no Windows, nem com erro 5xx ou limite de uso do provedor (só com a conexão cortada).
