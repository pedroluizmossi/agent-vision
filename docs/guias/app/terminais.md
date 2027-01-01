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

- O PTY é do daemon: sair da tela não encerra o processo, e voltar reconecta com o scrollback. As perguntas que o
  programa já fez ao terminal (posição do cursor, cor do fundo) não vão de novo, para a resposta não entrar como digitação.
- Clicar de novo na mesma sessão reaproveita o terminal aberto.
- **Fechar terminal** encerra o processo.
- A CLI abre direto, sem shell, pelo caminho achado no PATH. No Windows, os [atalhos padrão do npm](../../comecar/windows.md)
  aceitam o JSON do MCP da tarefa. Se o AV não reconhecer o atalho, use o executável da CLI. Outros scripts
  em lote só aceitam argumentos simples para evitar que o interpretador execute partes do pedido como comandos.
- Uma sessão do Claude Code abre com a conta dela (ver [Contas do Claude Code](contas.md)); a conta
  padrão (`~/.claude`) abre sem `CLAUDE_CONFIG_DIR`, para a CLI achar os servidores MCP do `~/.claude.json`.
- Uma sessão do Claude Code em [Code Mode](#code-mode-do-claude-code) reabre com o modo ligado.

## Code Mode do Claude Code

No Code Mode, experimental, o Claude Code escreve scripts que chamam as ferramentas por dentro, em vez de chamar uma por
vez. Para usá-lo, ligue **Abrir conversas novas em Code Mode** em **Configurações → CLIs → Claude Code**. A opção nasce desligada e fica no daemon.

| Sessão | Modo |
| --- | --- |
| Nova, de tarefa, chat, subtarefa, agendamento, bot ou assistente | o da opção, na hora em que a sessão abre |
| Retomada, bifurcada ou aberta no terminal | o modo em que ela nasceu, seja qual for a opção |
| Terminal avulso novo | o do `settings.json` do Claude Code, sem o agent-vision |

- Mudar a opção não interrompe um turno nem troca o modo de uma conversa que já existe.
- **O `settings.json` do Claude Code pode vetar a opção.** Com `CLAUDE_CODE_EXPERIMENTAL_CODE_MODE` em `"0"` no `env` do arquivo da
  conta, a CLI abre sem o modo, e uma sessão em Code Mode retomada ali passa a rodar sem ele. O painel mostra qual arquivo o
  desliga. Tire a variável dele para usar o modo.
- Em só leitura, o script só alcança as ferramentas de leitura e as do agent-vision.
- Na conversa, cada script é um passo do [bloco de ferramentas](tarefa.md#conversa-linha-do-tempo-e-comunicação), com a
  descrição que o Claude deu a ele e a quantidade de chamadas. Um bloco com um script só leva a descrição na própria linha. Sem
  descrição, o passo resume o que as chamadas fizeram. As conversas de tarefa e chat de antes da versão 0.36 mostram
  as chamadas sem os passos.
- Numa tarefa ou num chat, as chamadas do script aparecem enquanto ele roda. Numa sessão local ou no terminal, só aparecem quando ele
  termina, que é quando a CLI as grava.
- O Claude Code decide para quais contas e versões o modo existe. Quando ele não está disponível, a conversa roda sem ele.

### Terminal de uma tarefa

O terminal de uma tarefa roda como um **turno** dela
([ADR 0019](../../contribuir/decisoes/0019-terminal-da-tarefa-abre-um-turno.md)):

- A CLI recebe o mesmo MCP do chat: delegar, `wait`, `send`, `merge`, o backlog, as conexões, as skills e as
  ferramentas de plugins, além dos servidores MCP do seu usuário. O token da tarefa vai só pela variável `AV_MCP_TOKEN`.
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

## Atalhos no terminal

- **Copiar seleção:** `Ctrl+Shift+C`, `Ctrl+Insert`, ou `Ctrl+C` quando há texto selecionado (que copia e limpa a seleção; sem seleção, `Ctrl+C` envia `SIGINT` normalmente).
- **Copiar toda a saída:** no menu de clique direito. Leva também o que já rolou para fora da tela.
- **Colar:** `Ctrl+Shift+V`, `Shift+Insert` ou `Ctrl+V` (também disponível no menu de clique direito).
- **Quebrar a linha sem enviar:** `Shift+Enter`, no terminal de um agent. Num shell, inclusive com a CLI de um agent aberta à mão
  nele, `Shift+Enter` continua sendo `Enter`.
- **Buscar:** `Ctrl+Shift+F`, ou **Buscar no terminal** no menu de clique direito. `Enter` vai à próxima ocorrência, `Shift+Enter`
  à anterior e `Esc` fecha. O `Ctrl+F` continua indo para o programa.
- **Limpar:** `Ctrl+Shift+K`, num shell. Apaga o que está na tela do app, não o histórico do daemon, que volta ao reconectar. No
  terminal de um agent ou com um programa de tela cheia aberto (`vim`, `less`), a tecla não faz nada e o item do menu fica desativado, para não estragar o desenho.

Buscar e limpar podem mudar de tecla em **Configurações → Atalhos**; as outras são fixas.

## Aparência

O terminal fica numa caixa com os cantos do tema. **Configurações → Terminal → Terminal ocupa a área
inteira** tira a margem e os cantos. O tamanho da fonte é **Tamanho da letra no código e no terminal** (11 a 16 px;
padrão 13). Trocar o tema ou a letra vale na hora nos terminais já abertos, sem reconectar.

## Shell solto

O **Terminal** do [painel inferior](painel-inferior.md) abre o shell do daemon num PTY do
daemon, na pasta da tarefa aberta ou de um projeto: `AV_SHELL` ou, sem ela, no Linux o seu `$SHELL` (shell de login,
`-l`) e no Windows o `pwsh`, o `powershell` (com `-NoLogo`) ou o `cmd` (ver
[Ambiente](../../referencia/ambiente.md#serviços)). Por segurança, o daemon só abre o shell em pastas de
projetos cadastrados ou de worktrees de tarefas (ver [Segurança](../../conceitos/seguranca.md)).

## Executar um comando da conversa

Quando o agent responde com um bloco de comando, o botão **Executar** (▷), ao lado de copiar, roda o comando sem você copiar e
colar. Por exemplo, numa resposta com dois blocos:

```bash
export PORTA=3000
```

```bash
pnpm dev --port $PORTA
```

O primeiro clique roda o `export` num terminal escondido, e embaixo do bloco aparece **Sem saída**. O segundo usa o **mesmo
terminal**, por isso a variável ainda existe, e a saída do servidor aparece ali, ao vivo. A conversa não sai do lugar, e o cursor
continua no campo da mensagem.

- **O que aparece embaixo do bloco:** as últimas linhas da saída, quanto levou e como acabou (**Terminou**, **Falhou com código 1**,
  **Interrompido**). **Mostrar tudo** abre a saída inteira. O quadrado (**Parar o comando**) manda um Ctrl+C.
- **Mostrar no terminal** (`>_`) abre o terminal do comando no [painel inferior](painel-inferior.md). Dali em diante ele é seu:
  digite o próximo comando nele, se quiser.
- **O terminal abre sozinho** quando o comando pede uma senha, como o `sudo`, ou ocupa a tela toda, como o `vim`. No fim, o painel se
  esconde e o cursor volta para onde estava. Se o painel já estava aberto, ele continua. Uma pergunta comum, como `[S/n]`, não o abre:
  ela aparece na saída, e você responde por **Mostrar no terminal**.
- **Para ver o terminal em todo comando**, ligue **Configurações → Terminal → Abrir o terminal ao executar um comando**.
- **Em que terminal roda:** no da aba ativa do painel; se ela não servir, no último que esta conversa usou; depois, em outro já
  aberto na mesma pasta. Se nenhum estiver livre, abre um novo.
- **Um terminal que você não abriu fecha sozinho** depois de 30 minutos sem comando nenhum. As variáveis dele se perdem, e o próximo
  comando abre outro. Com um comando rodando ele não fecha.
- **O que é um terminal livre:** um shell parado no prompt, sem nada digitado e na pasta em que o agent trabalha (a worktree,
  quando a tarefa tem uma; a dica do botão mostra o caminho). Com um comando rodando, um editor aberto, um texto que você não
  enviou ou depois de um `cd` para outra pasta, ele não recebe nada. A TUI de um agent nunca recebe.
- **O que roda:** o texto do bloco, sem mudar nada. Um `$ ` no começo da linha, por exemplo, vai junto e dá erro.
- **Dois blocos iguais na mesma resposta** mostram o mesmo resultado.
- **Quando roda:** só no clique. Reabrir ou duplicar a aba abre um shell vazio, e recarregar o app não repete o comando.
- **Quais blocos:** os marcados como `bash`, `sh`, `zsh`, `shell` ou `shellscript`. No Windows, também `powershell`, `pwsh` e
  `ps1`, ou `cmd` e `bat`, conforme o shell do daemon. O botão espera o bloco chegar inteiro.
- **E sem linguagem?** Um bloco que o agent abriu só com as três crases ganha o botão quando todas as linhas são claramente
  comandos: programas conhecidos, como `cd`, `git pull` ou `cargo run`, com os argumentos que eles costumam receber, ou um script,
  como `./instalar.sh`. Comentários, variáveis antes do comando, `sudo`, `&&`, pipes e `\` no fim da linha também valem. Na dúvida, o
  bloco fica só com baixar e copiar: é o caso de saídas, listas de caminhos, linhas com `$ ` na frente, `$(...)`, heredocs e
  programas que o app não conhece. Isso só vale com um shell POSIX no daemon, não com o PowerShell ou o `cmd`.
- **Se não rodar:** o app recusa um texto com caracteres que não aparecem na tela e diz qual é o caractere. Se a pasta não
  existe mais (a worktree foi encerrada, por exemplo), aparece **Não deu para abrir o terminal**. Se um shell novo não chegar ao
  prompt em 15 segundos, embaixo do bloco aparece **Não rodou**.

### O agent recebe o resultado

O agent recebe o resultado assim que o comando termina, sem você mandar outra mensagem. Por exemplo, ele sugere `cargo test`, você
executa, e o comando falha:

1. Embaixo do bloco aparece **Falhou com código 101** e **vai ao agent em 3 s**. **Não enviar** segura o resultado, e **Enviar ao
   agent** o manda depois, se você mudar de ideia.
2. Passados os 3 segundos, o agent recebe o comando, a pasta, o código de saída e a saída, e continua. Outros comandos que
   terminarem nesse meio tempo vão juntos.
3. O bloco diz **enviado ao agent**, e a conversa mostra o que ele recebeu: clique no comando para abrir. O índice, a linha do tempo
   e o mural mostram os comandos.

- **O agent parado começa um turno, o que gasta tokens.** Trabalhando, ele recebe o resultado como receberia uma mensagem sua: no
  turno em andamento ou na fila, sem interromper.
- **O que você parou pelo botão da conversa não vai**, nem com a próxima mensagem, até você pedir.
- **Não vai sozinho** o comando que você interrompeu com Ctrl+C no terminal, o do terminal que você fechou e o que não chegou a rodar. O mesmo
  vale se a tarefa foi cancelada, falhou ou foi encerrada, ou se há uma pergunta do agent aberta. O resultado fica acima do campo e vai com a
  sua próxima mensagem ou resposta.
- **Para conferir antes de mandar**, mude **Configurações → Terminal → Quando mandar o resultado** para **Com a próxima mensagem**.
  O resultado então espera acima do campo, e você manda a mensagem com texto ou sem.
- **Só o comando que você clicou.** O que você digita antes ou depois no mesmo terminal não vai. O que você responder a ele
  enquanto roda aparece na saída, menos senhas que o terminal não mostra.
- **Sem fim, não prende a conversa.** Um servidor não vai sozinho. Se você mandar uma mensagem, ele vai junto como **rodando**, com a
  saída até ali, e o resultado final vai quando ele acabar. No `cmd` do Windows, o app não sabe quando o comando acaba, então ele só
  vai com a mensagem.
- **Tirar a mensagem da fila** (editar, remover ou parar o turno) devolve o resultado à lista acima do campo, para a próxima mensagem. Se o daemon
  reiniciou depois do envio, ele não volta: execute o comando de novo.
- **Depois de reiniciar o daemon**, o bloco mostra só o que o agent chegou a receber.
- **Várias linhas:** o código é o do último comando, como no shell.
- **Saída longa:** ficam o começo e o fim, até 16 mil caracteres. Mude o tamanho, ou desligue, em **Configurações → Terminal →
  Contar ao agent o resultado dos comandos**. Desligado, o resultado aparece só para você, com **Enviar ao agent** embaixo do bloco.
- **Segredos:** o que parece token, senha ou chave privada vira `[segredo removido]`. O filtro não reconhece tudo, e no envio
  automático a saída vai sem você a conferir. Antes do envio ela fica só na memória do daemon; depois, faz parte da conversa gravada.
- **Quem não recebe:** uma sessão local que ainda não virou tarefa, um comando da CLI (`/compact`), a resposta de um painel e um
  pedido a um bot ou ao assistente. O resultado espera a próxima mensagem comum.

Um `exit` no bloco, ou um `set -e` seguido de um erro, encerra o shell, como se você tivesse digitado. A saída continua na aba.

### Quando abre outro terminal sem parecer preciso

O daemon só reaproveita um terminal quando tem certeza de que ele está livre. Ele abre outro, por exemplo:

- depois que você apaga à mão um texto digitado no prompt, até o próximo Enter ou Ctrl+C (no fish, só o Enter);
- depois que você cola e envia várias linhas, até o próximo comando de uma linha;
- com `sh` sem editor de linha (o do Debian), bash anterior ao 5.1, zsh com `PROMPT_SP` desligado, ou um `.bashrc` que apaga o
  `PROMPT_COMMAND` que recebeu;
- no Windows, sempre (ver [Windows](../../comecar/windows.md#o-que-muda-em-relação-ao-linux)).

### Por dentro

O comando aparece no prompt como se você o tivesse colado. Quando o shell mudaria o texto colado (um comentário no zsh, um `!`, um
heredoc, aspas que continuam na linha seguinte), o terminal mostra uma linha como `. /tmp/av-6vdYf1/roteiro` e, embaixo dela, o
comando. É um arquivo só seu, que o shell lê e apaga antes de rodar. O motivo está na
[ADR 0068](../../contribuir/decisoes/0068-executar-comando-da-conversa.md). Funciona com bash, zsh, fish e sh; com outro shell
em `AV_SHELL`, o app avisa que não sabe entregar o comando.
