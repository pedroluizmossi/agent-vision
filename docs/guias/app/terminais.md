---
id: terminais
title_en: Terminals
category: conversations
order: 30
icon: SquareTerminal
routes: ["/terminals/$terminalId"]
---

# Terminais

O app abre terminais num PTY do daemon: a TUI interativa de um agent, retomando uma conversa, ou o seu
shell numa pasta de projeto. Esta página cobre como eles funcionam e os efeitos visuais; as abas de
terminal do painel de baixo estão em [Painel inferior](painel-inferior.md).

## Abrir no terminal

**Abrir no terminal**, numa tarefa encerrada ou numa sessão local, abre a TUI interativa do agent no
mesmo diretório, retomando a conversa:

| CLI | Comando |
| --- | --- |
| Claude Code | `claude --resume <id>` |
| Codex | `codex resume <id>` |
| Oh My Pi | `omp --resume <id>` |

- O PTY é do daemon: sair da tela não encerra o processo, e voltar reconecta com o scrollback.
- Clicar de novo na mesma sessão reaproveita o terminal aberto.
- **Fechar terminal** encerra o processo.
- A CLI abre direto, sem shell, pelo caminho achado no PATH. No Windows, uma CLI instalada como script
  `.cmd` (o que o `npm` instala) só abre com argumentos simples: o `cmd.exe` leria aspas, `&` e `%` como
  comandos. O terminal de uma tarefa passa o MCP dela em JSON, então pede o executável (`.exe`) da CLI.
- Uma sessão do Claude Code abre com a conta dela (ver [Contas do Claude Code](contas.md)); a conta
  padrão (`~/.claude`) abre sem `CLAUDE_CONFIG_DIR`, para a CLI achar os servidores MCP do `~/.claude.json`.

- Uma sessão do Claude Code em Code Mode (`CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=1`, experimental) reabre com o
  modo ligado, porque a CLI recusa retomá-la sem ele; continuar a sessão como tarefa faz o mesmo. As demais
  tarefas rodam com o modo desligado, seja qual for a configuração do usuário. As chamadas feitas dentro de
  um script só aparecem quando ele termina, que é quando a CLI as grava.

### Terminal de uma tarefa

O terminal de uma tarefa roda como um **turno** dela
([ADR 0019](../../contribuir/decisoes/0019-terminal-da-tarefa-abre-um-turno.md)):

- A CLI recebe o mesmo MCP do chat: delegar, `wait`, `send`, `merge`, o backlog, as conexões, as skills e o
  code-index, além dos servidores MCP do seu usuário. O token da tarefa vai só pela variável `AV_MCP_TOKEN`.
- Enquanto o terminal está aberto, a tarefa aparece como **rodando**. A conversa no app mostra o aviso e põe
  as mensagens na fila, que sai quando o terminal fecha; **Abrir no terminal** volta para ele.
- A conversa do app acompanha o terminal: o que foi escrito lá aparece entre os divisores **Continuado no
  terminal** e **De volta à conversa do app**, com uma linha na lateral. O custo e o resultado acompanham
  (custo estimado pelos preços do catálogo). Comandos locais como `/mcp` não entram.
- Depois de um `/clear`, o chat continua na sessão nova.
- Fechar o terminal fecha o turno: a declaração do item planejado vale e as entregas de subtarefas acordam
  a tarefa pela conversa. No terminal, use `wait`, porque o aviso não chega a uma sessão interativa.
- Cancelar a tarefa fecha o terminal.
- Tarefa cuja worktree foi encerrada abre só a sessão, sem turno.

O terminal é renderizado com [xterm.js](https://xtermjs.org) e o addon WebGL.

## Aparência

O terminal fica numa caixa com os cantos do tema. **Configurações → Terminal → Terminal ocupa a área
inteira** tira a margem e os cantos. O tamanho da fonte é **Tamanho da letra no código e no terminal** (11 a 16 px;
padrão 13).

### Efeitos do terminal

Em **Configurações → Terminal → Efeitos do terminal** dá para pôr shaders por cima do terminal:
**CRT**, **Brilho**, **Fósforo**, **Chuva**, **Estado** e um shader seu (**Personalizado**).

- O shader próprio usa o formato do Shadertoy, o mesmo dos shaders do Ghostty:
  `mainImage(out vec4 fragColor, in vec2 fragCoord)`, com a imagem em `iChannel0` e `iResolution`,
  `iTime`, `iTimeDelta`, `iFrame` e `iDate` disponíveis. **Começar pelo exemplo CRT** preenche um
  exemplo. O código tem até 20.000 caracteres.
- Vários efeitos ao mesmo tempo formam uma cadeia, na ordem da lista: cada um recebe a imagem do
  anterior.
- **Estado** acende a borda: azul pulsando enquanto chega saída, âmbar quando ela para (a vez de quem
  usa), verde ou vermelha quando o processo termina. O eco do que se digita e o scrollback reenviado ao
  reconectar não contam.
- Precisa de WebGL2. Efeitos com `iTime` ficam parados quando as animações estão reduzidas
  (**Reduzir animações**).

## Shell solto

O **Terminal** do [painel inferior](painel-inferior.md) abre o shell do daemon num PTY do
daemon, na pasta da tarefa aberta ou de um projeto: `AV_SHELL` ou, sem ela, no Linux o seu `$SHELL` (shell de login,
`-l`) e no Windows o `pwsh`, o `powershell` (com `-NoLogo`) ou o `cmd` (ver
[Ambiente](../../referencia/ambiente.md#serviços)). Por segurança, o daemon só abre o shell em pastas de
projetos cadastrados ou de worktrees de tarefas (ver [Segurança](../../conceitos/seguranca.md)).
