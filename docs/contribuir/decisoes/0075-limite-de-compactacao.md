# 0075. Limite de compactação herdado da CLI, com um só lugar para mudar

- **Estado:** aceita
- **Data:** 2026-12-27

## Contexto

Cada CLI resume a conversa sozinha quando o contexto chega a um limite, e cada uma tem o próprio jeito de mudar esse limite. O
agent-vision não passava nenhum, não mostrava qual valia, e o anel da conversa contava até a janela inteira: numa janela de
um milhão com limite de 600 mil, ele marcava 60% quando a CLI já ia compactar.

## O que foi conferido

No Linux, em 2026-12-27:

| CLI | Como o limite chega | O que se viu |
| --- | --- | --- |
| Claude Code 2.1.358 | `CLAUDE_CODE_AUTO_COMPACT_WINDOW` | o `/context` passou a usar o valor, também por cima do `autoCompactWindow` por modelo do `settings.json`. Menos de 100 mil é recusado pela flag equivalente; acima da janela, vale a janela. Nenhuma conversa foi enchida até compactar |
| Codex 0.179.0 | `-c model_auto_compact_token_limit=N` | a compactação começou no segundo turno com um limite baixo, e não começou sem ele. O login estava vencido: o fim da compactação não foi visto |
| Oh My Pi 19.8.14 | `--config=<arquivo>` com `compaction.thresholdTokens` | compactou no limite. Um limite por modelo do usuário venceria este: o arquivo os desliga |
| Antigravity 1.6.4, por turno | `AGY_CLI_AUTO_COMPACT_OVERRIDE` | compactou no limite |
| Antigravity 1.6.4, hub | `checkpointConfig.maxTokenLimit` em cada mensagem | compactou no limite. **O hub ignora a variável**, e o `tokenThreshold` do mesmo grupo não teve efeito. Um limite menor que o contexto inicial faz toda mensagem falhar |

## Decisão

- **Duas camadas, só.** O valor do agent-vision para a CLI ou, sem ele, o que a CLI tem configurado. O padrão é herdar: quem já
  ajustou a CLI não configura nada de novo.
- **Sem valor por projeto, preset, bot, tarefa ou conversa.** Um limite espalhado é um que ninguém lembra onde mudou.
- **Um valor por CLI, em tokens.** As janelas são diferentes, e tokens é a unidade que as quatro aceitam. O mínimo é 100 mil.
- **Herdar é não mexer na invocação.** A exceção é o Antigravity na sessão viva: o daemon lê a variável e a passa pela ponte.
- **Vale do próximo turno em diante, também na conversa aberta.** O limite faz parte da invocação, e a sessão viva reabre o
  processo quando ela muda. A tarefa não guarda cópia.
- **O app mostra o que está em uso e de onde veio**, e a porcentagem do contexto conta até o limite.

## Alternativas descartadas

- **Um número para todas as CLIs.** 600 mil serve para uma janela de um milhão e não para uma de 272 mil.
- **Limite no preset ou na tarefa.** Seria mais flexível, e o usuário teria de procurar em qual camada mudou.
- **Gravar na configuração da CLI.** Mudaria também as sessões do terminal, e o agent-vision não escreve nessas pastas.

## Consequências

- No Claude Code, um valor aqui passa por cima dos limites por modelo que o usuário tem lá; a tela avisa.
- O daemon lê só a configuração do usuário: um limite no arquivo do projeto vale na CLI e não aparece no app. O padrão de fábrica
  da CLI também não, porque ela não o informa.
- Uma porcentagem em `AGY_CLI_AUTO_COMPACT_OVERRIDE` não vale na sessão viva: o hub só diz a janela depois de a conversa
  começar.
