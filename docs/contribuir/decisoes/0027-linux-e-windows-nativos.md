# 0027. Linux e Windows nativos; sem macOS

- **Estado:** aceita (substitui [0012](0012-linux-e-windows-pelo-wsl2.md))
- **Data:** 2026-12-05 (branch `feat/windows-nativo`)

## Contexto

Pela [0012](0012-linux-e-windows-pelo-wsl2.md), o daemon e a CLI `av` rodavam só no Linux, e no Windows o
daemon ficava dentro do WSL2, com o app do Windows como interface. Na prática, isso pedia a quem usa
Windows instalar e manter uma distro, refazer dentro dela o login das CLIs dos agents, do `gh` e do `az`, e
deixar os projetos no sistema de arquivos do WSL (em `/mnt/c` o git e os agents ficavam lentos). Os
projetos e as CLIs que essa pessoa já usava no Windows ficavam de fora, e o app dependia de um
encaminhamento de porta e de um `av` achado por um shell de login na distro.

A 0012 deixou o caminho aberto ("o Windows nativo continua possível depois") e listou o custo: Job Objects
no lugar dos grupos de processos, caminhos com `\` e unidade em todo lugar que compara pastas, PowerShell
nos serviços e no statusline, e plugins bloqueados por falta de sandbox. O macOS continua sem quem use e
sem como testar.

## Decisão

- **O daemon, a CLI `av` e o app rodam nativos no Linux e no Windows (x86_64).** O WSL sai: não há modo
  WSL no app, e o daemon do Windows é o mesmo código do Linux. **O macOS continua sem suporte.**
- **Processos por uma abstração só** (`av_core::process`: `spawn`, `spawn_agent`, `Tree`, `stop_trees`):
  - no Unix, o mesmo de antes: grupo de processos próprio, `SIGTERM` ao grupo e `SIGKILL` depois do prazo;
  - no Windows, cada CLI, ferramenta ou serviço abre suspenso, entra num **Job Object** com
    `KILL_ON_JOB_CLOSE` e sem permissão de saída, e só então roda. Encerrar é `TerminateJobObject`, na
    hora: o Windows não tem um aviso gentil que alcance um processo sem console compartilhado. A exceção é
    o PTY dos serviços, que recebe um Ctrl+C pelo ConPTY antes do encerramento à força;
  - toda CLI de agent entra antes no job de nome conhecido `Local\agent-vision-agents`, que todo
    descendente herda. É por ele que o `av mcp` sabe que roda dentro de uma tarefa
    ([0020](0020-delegacao-pelas-sessoes-do-terminal.md)): no Windows não há `/proc` para ler o ambiente dos
    processos acima.
- **Pasta do usuário e caminhos por uma regra só** (`av_core::paths`): `USERPROFILE` no Windows (nunca o
  `HOME` do Git Bash), caminho canônico sem a forma estendida `\\?\`, e "está dentro da pasta" por
  componente, que no Windows aceita `\` e `/` e não diferencia maiúsculas. O app repete a regra em
  `lib/paths.ts`.
- **Shell por uma regra só** (`av_core::shell` e `AV_SHELL`): no Unix, `$SHELL` ou `/bin/sh` com sintaxe
  POSIX; no Windows, `pwsh`, `powershell` ou `cmd`, com a sintaxe saída do programa. Os perfis de serviço
  escrevem na sintaxe do shell do daemon.
- **O app embute o daemon nas duas plataformas** (`av-daemon` passa a ser dependência do crate do app em
  todas elas): usa um daemon que já responda na porta ou roda o `serve` no próprio processo, e o desliga ao
  fechar. Os dados ficam na pasta de dados do sistema (`%APPDATA%\agent-vision` no Windows).
- **Plugins continuam bloqueados no Windows**: o sandbox obrigatório ([0011](0011-plugins-fora-do-processo-e-identidades.md))
  é o bubblewrap, só do Linux, e não existe caminho sem sandbox.

## Consequências

- **O Windows encerra à força.** Cancelar, estourar o tempo máximo ou desligar o daemon mata a CLI na hora,
  sem os 5 s de prazo do Linux. Os serviços recebem o Ctrl+C e, passado `AV_SERVICE_STOP_SECS`, são
  encerrados.
- **No Windows, o fim do turno mata o que a CLI deixou em segundo plano**: o job fecha quando o `Runner`
  larga a árvore. No Linux, um processo que ficou rodando depois do turno continua. Pelo mesmo motivo, no
  Windows uma queda do daemon fecha os jobs, e nada do que ele abriu continua rodando.
- **Quem abre processo usa `av_core::process`**, quem lê a pasta do usuário ou compara caminhos usa
  `av_core::paths`, e quem monta comando para o shell usa `av_core::shell`. Um `Command::spawn` direto no
  daemon deixa o processo fora do job no Windows (e abre uma janela de console).
- **Pendentes no Windows**, cada um marcado `PENDENTE` no código:
  - no terminal de uma tarefa do Codex ou do Oh My Pi, a sessão nova aberta dentro da CLI não é seguida
    (sem `/proc`, não há como saber que arquivo de sessão o processo mantém aberto); o Claude Code segue;
  - os `cwd` gravados pelas CLIs nas formas `/c/...` e `file:///C:/...` não são convertidos, e uma sessão
    assim pode não casar com o projeto;
  - memória e CPU dos processos (`GET /api/usage`) saem vazias: a medição lê o `/proc`;
  - o statusline do Claude Code e os hooks de sessão do Codex não são instalados (o comando deles é de
    shell POSIX); os hooks do Claude Code abrem o `av.exe` pela forma `args`, sem shell;
  - ligar as CLIs e as integrações por `gh`/`az` ainda podem abrir uma janela de console;
  - o terminal de uma tarefa com uma CLI instalada como `.cmd` (o que o `npm` instala) é recusado, porque o
    MCP da tarefa vai em JSON nos argumentos e o `cmd.exe` os interpretaria.
- **Quem usava o modo WSL começa do zero no Windows**: o banco do WSL guarda caminhos do Linux, e o app
  nativo usa outro banco, em `%APPDATA%\agent-vision`. As CLIs dos agents, o `gh` e o `az` precisam de
  instalação e login no Windows.
- **A release** publica o app do Windows já com o daemon e o `av.exe` (`x86_64-pc-windows-msvc`) ao lado do
  `av` do Linux. O CI tem jobs do Rust e do shell do app no Windows.
- Os atalhos continuam mostrando `⌘` num navegador de Mac: a UI no navegador não depende do sistema onde o
  daemon roda.

A instalação e as diferenças de uso estão em [Windows](../../comecar/windows.md).
