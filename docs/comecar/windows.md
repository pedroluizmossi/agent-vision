# Windows

O daemon, a CLI `av` e o app rodam nativos no Windows (x86_64), como no Linux: as CLIs dos agents, os
projetos e os logins são os do próprio Windows. O porquê está na decisão
[0027](../contribuir/decisoes/0027-linux-e-windows-nativos.md). Esta página reúne o que muda em relação ao
Linux; o resto da documentação vale igual.

## Instalar

1. Instale e faça o login das CLIs dos agents no Windows (`claude`, `codex`, `omp` e/ou `agy`; ver
   [CLIs dos agents](instalacao.md#clis-dos-agents)), e do `gh` e do `az`, se for usar as integrações.
2. Instale o app (`.msi` ou `.exe` do [GitHub Release](instalacao.md#binários-prontos-github-release)). Ele
   traz o daemon: ao abrir, usa um daemon que já responda em `127.0.0.1:7317` ou sobe o embutido, que termina
   com o app ([Daemon embutido no app](daemon-e-app.md#daemon-embutido-no-app)).
3. Para usar a CLI, rodar o daemon separado do app ou ligar as CLIs ao agent-vision
   ([Terminal](../guias/conexoes.md#terminal)), instale também o `av.exe`: extraia o
   `av-vX.Y.Z-x86_64-pc-windows-msvc.zip` do mesmo release numa pasta que esteja no `PATH`, ou compile com
   `cargo install --path crates/cli` ([CLI `av`](instalacao.md#cli-av)). Compilar no Windows pede o Rust com
   o alvo MSVC e o Visual Studio Build Tools com o C++ (o libgit2 e o SQLite são compilados junto).
4. Confira com `av agents`, que mostra as CLIs que o daemon encontrou.

Os dados (banco, `token`, `daemon.log`) ficam em `%APPDATA%\agent-vision`
([Onde ficam os dados](instalacao.md#onde-ficam-os-dados)). No seletor de pasta do app, escolha a pasta do
projeto no disco do Windows (`C:\...`).

## O que muda em relação ao Linux

- **Shell.** Os terminais soltos e os comandos dos serviços usam o `pwsh` (PowerShell 7), se estiver no
  `PATH`, senão o `powershell` (5.1), senão o `cmd`; `AV_SHELL` escolhe outro. Os comandos dos serviços são
  escritos para esse shell ([O shell que roda o comando](../guias/servicos.md#o-shell-que-roda-o-comando)).
- **Encerrar é à força.** Cada CLI, ferramenta e serviço roda num Job Object, e encerrar mata a árvore
  inteira na hora, sem o prazo do `SIGTERM` do Linux: cancelar uma tarefa, o tempo máximo e o desligamento
  do daemon ([Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md#execução-e-fim-do-turno)). Um serviço recebe
  antes um Ctrl+C e tem `AV_SERVICE_STOP_SECS` para sair ([Parar](../guias/servicos.md#parar)).
- **O fim do turno encerra o que a CLI deixou rodando.** Um servidor ou um processo que o agent largou em
  segundo plano morre quando o turno acaba. Para manter um processo de pé, use a janela
  [Serviços](../guias/servicos.md).
- **O daemon leva tudo junto.** Se o daemon cair (ou o app com o embutido), os jobs fecham e nada do que ele
  abriu continua rodando; as tarefas ficam [interrompidas](../conceitos/ciclo-da-tarefa.md#interrompidas-na-subida-do-daemon)
  na próxima subida, como no Linux.
- **`av daemon` para com `Ctrl+C`** ou `av daemon stop`; não há `SIGTERM` nem `SIGHUP`. O daemon que a CLI
  sobe em segundo plano roda sem console, e fechar o terminal não o derruba
  ([A CLI sobe o daemon se preciso](daemon-e-app.md#a-cli-sobe-o-daemon-se-preciso)).
- **Token.** O arquivo `token` não tem o modo `0600` do Linux: fica protegido pelas permissões da pasta do
  perfil (`%APPDATA%`), que só o seu usuário e os administradores leem
  ([Token da API](../conceitos/seguranca.md#token-da-api)).
- **CLIs instaladas pelo npm.** O AV reconhece os atalhos padrão do npm para scripts Node e executáveis,
  tanto globais quanto em `node_modules/.bin`. Abre o destino diretamente, inclusive nos terminais com MCP.
  Se o atalho tiver outro formato, use o executável da CLI para argumentos complexos.
- **Pastas sem diferença de maiúsculas.** `C:\Users\Eu\proj` e `c:\users\eu\proj` são a mesma pasta, e `\`
  e `/` valem iguais, ao casar sessões e tarefas com os projetos.
- **Plugins ficam bloqueados.** O sandbox obrigatório é o bubblewrap, só do Linux, e a seção **Plugins**
  mostra o motivo ([Sandbox dos plugins](../conceitos/seguranca.md#sandbox-dos-plugins)).

Ao ler o histórico das CLIs, o AV também reconhece pastas do Git Bash (`/c/Meu projeto`) e URIs
locais (`file:///C:/Meu%20projeto`).

Se uma CLI não aparecer, reinicie o AV para que ele receba o PATH atualizado. Sem uma localização
explícita em `AV_*_BIN`, o AV procura primeiro no PATH e depois em pastas do usuário, incluindo
`.local/bin`, instalações do Codex, links do WinGet e `%APPDATA%\npm`. Confira o caminho com `av agents`.

- Os [eventos de sessão](../guias/app/ao-vivo.md#estado-das-sessões-do-terminal) do Codex e a
  [linha de status do Claude Code](../guias/statusline.md) usam o Windows PowerShell.
- [Memória e CPU](../referencia/consumo-de-recursos.md) incluem os descendentes ativos dos serviços.
- No terminal de uma tarefa, o AV procura a nova sessão de Codex e Oh My Pi entre os arquivos recentes
  e consulta o Restart Manager do Windows. A troca só acontece se a CLI ou um descendente mantiver o
  arquivo aberto e a conversa tiver começado depois da abertura do terminal. Se não puder confirmar,
  o AV mantém a sessão atual. O Claude Code informa a sessão pelo PID.

## Pendentes conhecidos

- O **Antigravity** (`agy`) não foi conferido no Windows: invocação, ponte do MCP (`av mcp task`), sessões
  locais e login seguem o que vale no Linux, sem teste ali. O terminal de uma tarefa dele também não segue uma
  conversa nova aberta dentro da CLI.

## Quem usava o modo WSL

O app não conversa mais com um daemon dentro do WSL, e não há migração do banco: o do WSL guarda caminhos do
Linux. No Windows nativo começa um banco novo, em `%APPDATA%\agent-vision`.

1. Pare o daemon do WSL (`av daemon stop` na distro, e desligue o serviço do systemd, se houver). Com ele
   respondendo em `127.0.0.1:7317`, o app nativo se conectaria a ele com o token do Windows, e o daemon
   recusaria os pedidos.
2. Instale e faça o login das CLIs dos agents, do `gh` e do `az` no Windows (passo 1 acima).
3. Cadastre de novo os projetos, com um clone no disco do Windows: as CLIs e o git passam a rodar no Windows,
   e uma pasta `\\wsl.localhost\...` atravessa a rede do WSL a cada acesso.
4. Presets, modelos de tarefa, conexões e skills podem vir pela exportação de configuração: `av config export`
   na distro e `av config import` no Windows ([Exportar e importar](../guias/presets-e-modelos.md#exportar-e-importar)).
   Revise as conexões stdio e os comandos de credencial, escritos para o shell do Linux.

`AV_WSL_DISTRO` e `AV_WSL_AV` não existem mais.
