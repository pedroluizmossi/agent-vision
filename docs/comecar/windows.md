---
id: windows
title: Windows
title_en: Windows
category: start
order: 40
icon: Monitor
---

# Windows

O daemon, a CLI `av` e o app rodam nativos no Windows (x86_64), como no Linux: as CLIs dos agents, os
projetos e os logins são os do próprio Windows. O porquê está na decisão
[0027](../contribuir/decisoes/0027-linux-e-windows-nativos.md). Esta página reúne o que muda em relação ao
Linux; o resto da documentação vale igual.

## Instalar

1. Instale e faça o login das CLIs dos agents no Windows (`claude`, `codex`, `omp` e/ou `agy`; ver
   [CLIs dos agents](instalacao.md#clis-dos-agents)), e do `gh` e do `az`, se for usar as integrações.
2. Baixe o `-setup.exe` do [GitHub Release](instalacao.md#binários-prontos-github-release), abra e clique em **Instalar**. Ele
   instala só no seu perfil, sem senha de administrador, e abre o app no fim. Em **Opções** você troca a pasta
   (`%LOCALAPPDATA%\agent-vision`) e decide se quer o atalho. Se já houver uma versão, o botão vira **Atualizar** e seus dados ficam.
   O `.msi` serve para quem distribui o app em várias máquinas. O app traz o daemon: ao abrir, usa um que já responda em `127.0.0.1:7317` ou abre o dele, que pode continuar
   com a janela fechada ([O daemon do app](daemon-e-app.md#o-daemon-do-app)).

   ![O instalador do agent-vision, com o botão Instalar e as opções](../imagens/comecar/instalador-windows.png)

3. O app já traz o `av.exe` que as CLIs ligadas usam ([Terminal](../guias/conexoes.md#terminal)), e o `-setup.exe` o põe no `PATH` do seu
   usuário: abra um PowerShell novo e use `av`. Desinstalar o app o tira de lá. Quem instalou pelo `.msi`, ou quer rodar o daemon
   separado do app, instala também a CLI: extraia o
   `av-vX.Y.Z-x86_64-pc-windows-msvc.zip` do mesmo release numa pasta que esteja no `PATH`, ou compile com
   `cargo install --path crates/cli` ([CLI `av`](instalacao.md#cli-av)). Compilar no Windows pede o Rust com
   o alvo MSVC e o Visual Studio Build Tools com o C++ (o libgit2 e o SQLite são compilados junto).
4. Confira com `av agents`, que mostra as CLIs que o daemon encontrou.

Os dados (banco, `token`, `logs`) ficam em `%APPDATA%\agent-vision`
([Onde ficam os dados](instalacao.md#onde-ficam-os-dados)). No seletor de pasta do app, escolha a pasta do
projeto no disco do Windows (`C:\...`).

## Subir sozinho ao entrar

```powershell
av daemon autostart enable
```

Cria uma tarefa agendada só do seu usuário, sem pedir administrador. Quando você entra no Windows, ela abre o daemon em segundo plano,
sem janela, e termina: o daemon segue sozinho, e a tarefa aparece como concluída no Agendador. `av daemon autostart status`
mostra se está ligado e com qual executável, e `disable` apaga a tarefa. O resto vale como em
[Subir sozinho com o computador](daemon-e-app.md#subir-sozinho-com-o-computador-av-daemon-autostart).

- **Antes do login, não.** Subir com o computador, sem ninguém entrar, pede um administrador, e o comando não faz isso. Numa máquina
  sem ninguém, um administrador pode criar no Agendador uma tarefa que roda com o usuário conectado ou não.
- **Se o daemon cair**, a tarefa não o abre de novo até a próxima entrada. `av daemon restart` o traz de volta antes.
- **Por SSH também serve.** O daemon que a tarefa abre roda na sua sessão do Windows, com o [cofre](../conceitos/seguranca.md#cofre) disponível. O
  que o `av run` abre dentro de uma sessão SSH não alcança o cofre, que responde que está bloqueado.
- **Um daemon só por vez.** Dois daemons abertos na mesma conta, com portas e bancos diferentes, disputam o grupo de processos das tarefas,
  e as de um deles podem falhar com "Acesso negado". Com o daemon do app no ar, não abra outro ao lado.
- **Outras variáveis `AV_*`** valem se forem variáveis de ambiente do seu usuário no Windows.
- **Antivírus de empresa.** Para não mostrar uma janela, a tarefa roda o `av.exe` pelo `conhost.exe --headless`, do próprio Windows. Alguns
  produtos de segurança tratam esse uso como suspeito.

## O que muda em relação ao Linux

- **Shell.** Os terminais soltos e os comandos dos serviços usam o `pwsh` (PowerShell 7), se estiver no
  `PATH`, senão o `powershell` (5.1), senão o `cmd`; `AV_SHELL` escolhe outro. Os comandos dos serviços são
  escritos para esse shell ([O shell que roda o comando](../guias/servicos.md#o-shell-que-roda-o-comando)).
- **Executar um comando da conversa.** O [comando](../guias/app/terminais.md#executar-um-comando-da-conversa) usa um terminal novo a
  cada clique: no Windows o daemon ainda não sabe dizer se um terminal aberto está livre, nem se o comando espera uma senha, e por
  isso o painel não abre sozinho para ela. No PowerShell, o comando roda sem aparecer antes da saída. O `cmd` só recebe um comando de
  uma linha e sem tabs, e com ele o terminal sempre aparece.
- **Saída do comando ao vivo.** A [última linha de um comando demorado](../guias/app/tarefa.md#campo-da-conversa) do Claude Code não foi conferida no
  Windows: se a CLI gravar a saída em outra pasta, a linha só não aparece.
- **Encerrar é à força.** Cada CLI, ferramenta e serviço roda num Job Object, e encerrar mata a árvore
  inteira na hora, sem o prazo do `SIGTERM` do Linux: cancelar uma tarefa, o tempo máximo e o desligamento
  do daemon ([Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md#execução-e-fim-do-turno)). Um serviço recebe
  antes um Ctrl+C e tem `AV_SERVICE_STOP_SECS` para sair ([Parar](../guias/servicos.md#parar)).
- **O fim do turno encerra o que a CLI deixou rodando.** Um servidor ou um processo que o agent largou em
  segundo plano morre quando o turno acaba. Para manter um processo de pé, use a janela
  [Serviços](../guias/servicos.md).
- **O daemon leva tudo junto.** Se o daemon cair, os jobs fecham e nada do que ele
  abriu continua rodando; as tarefas ficam [interrompidas](../conceitos/ciclo-da-tarefa.md#interrompidas-na-subida-do-daemon)
  na próxima subida, como no Linux.
- **Só a janela reabre o daemon do app.** Sem systemd, o daemon que cai com a janela fechada volta quando você abre o app
  ([Se o daemon cair](daemon-e-app.md#se-o-daemon-cair)).
- **Atualizar o app para o daemon dele.** O instalador troca o executável que o daemon usa
  ([O que acontece com as tarefas](../guias/app/atualizar.md#o-que-acontece-com-as-tarefas)).
- **`av daemon` para com `Ctrl+C`** ou `av daemon stop`; não há `SIGTERM` nem `SIGHUP`. O daemon que a CLI
  sobe em segundo plano roda sem console, e fechar o terminal ou a sessão SSH não o derruba
  ([A CLI sobe o daemon se preciso](daemon-e-app.md#a-cli-sobe-o-daemon-se-preciso)).
- **Token.** O arquivo `token` não tem o modo `0600` do Linux: fica protegido pelas permissões da pasta do
  perfil (`%APPDATA%`), que só o seu usuário e os administradores leem
  ([Token da API](../conceitos/seguranca.md#token-da-api)).
- **CLIs instaladas pelo npm.** O AV reconhece os atalhos padrão do npm para scripts Node e Bun e executáveis,
  tanto globais quanto em `node_modules/.bin`. Abre o destino diretamente, inclusive nos terminais com MCP.
  O Bun precisa de um `bun.exe` ao lado do atalho ou no PATH. Se o atalho tiver outro formato, use o
  executável da CLI para argumentos complexos.
- **Pastas sem diferença de maiúsculas.** `C:\Users\Eu\proj` e `c:\users\eu\proj` são a mesma pasta, e `\`
  e `/` valem iguais, ao casar sessões e tarefas com os projetos.
- **Plugins de confiança.** Por padrão, o Windows bloqueia a execução. Em **Configurações → Plugins**,
  abra **Ligar**, confira o código e marque a confirmação apenas se confiar nessa versão. Ela poderá
  acessar seus arquivos, credenciais e rede. Veja [como funciona a aprovação](../guias/plugins.md#aprovação).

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

## Conferir uma compilação local

Na raiz do repositório, com Python 3 e Node.js 22.18 ou superior, rode `cargo build --locked -p av`
e `python scripts/windows-e2e.py`. O teste usa um daemon e um perfil temporários. Ele executa uma
cópia do Todo do repositório sem sandbox, verifica a aprovação da versão, edita e conclui uma tarefa
e confere se ela continua concluída após reiniciar o plugin. Rode apenas em um checkout de confiança.

Com `gh auth status` autenticado, acrescente `--github` ao comando Python para consultar o estado de
`pedroluizmossi/agent-vision` pelo AV. A CI dispensa essa consulta. Para verificar se cancelar processos
encerra também os descendentes, rode `cargo test --locked -p av-core --test process_tree`.

## Pendentes conhecidos

- No [Navegador](../guias/integracoes/navegador.md#acompanhar-o-agent), não foi conferido se o clique de um agent tira o foco do campo em que você está.
- O [resultado que o agent recebe](../guias/app/terminais.md#o-agent-recebe-o-resultado) de um comando da conversa não foi conferido no
  Windows com o PowerShell. No `cmd` ele não existe: o comando aparece sempre como **rodando**, sem código nem saída.
- O **Antigravity** (`agy`) não foi conferido no Windows: invocação, sessão viva (`av agy-hub`), hooks de sessão, ponte do MCP (`av mcp task`), sessões
  locais e login seguem o que vale no Linux, sem teste ali. O terminal de uma tarefa dele também não segue uma
  conversa nova aberta dentro da CLI.
