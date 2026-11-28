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
- Uma sessão do Claude Code abre com a conta dela (ver [Contas do Claude Code](contas.md)).

O terminal é renderizado com [xterm.js](https://xtermjs.org) e o addon WebGL.

## Aparência

O terminal fica numa caixa com os cantos do tema. **Configurações → Aparência → Terminal ocupa a área
inteira** tira a margem e os cantos. O tamanho da fonte é **Fonte do código e do terminal** (11 a 16 px;
padrão 13).

### Efeitos do terminal

Em **Configurações → Aparência → Efeitos do terminal** dá para pôr shaders por cima do terminal:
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

O **Terminal** do [painel inferior](painel-inferior.md) abre o seu `$SHELL` (shell de login) num PTY do
daemon, na pasta da tarefa aberta ou de um projeto. Por segurança, o daemon só abre o shell em pastas de
projetos cadastrados ou de worktrees de tarefas (ver [Segurança](../../conceitos/seguranca.md)).
