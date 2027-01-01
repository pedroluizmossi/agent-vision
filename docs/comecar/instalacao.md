---
id: instalacao
title: Instalação
title_en: Installation
category: start
order: 10
icon: Download
keywords: [instalar, linux, install]
---

# Instalação

O agent-vision é um orquestrador local de agents de IA: delega tarefas para as CLIs que você já usa
(**Claude Code**, **Codex**, **Oh My Pi** e **Antigravity**) e acompanha tudo ao vivo pela CLI `av`, pela API ou pelo app
desktop. Esta página lista o que precisa estar instalado e como compilar e instalar a CLI e o app.

## Requisitos

| O quê | Para quê |
| ----- | -------- |
| Rust (stable, >= 1.95) | compilar o daemon, a CLI e o shell do app (Tauri 3) |
| Node + pnpm | compilar o frontend do app |
| `claude`, `codex`, `omp` e/ou `agy` no `PATH`, com login feito | os agents que recebem as tarefas; basta uma delas |
| `gtk4` >= 4.14 (só Linux) | o app desktop (Tauri 3 + CEF; Arch/Manjaro: `sudo pacman -S gtk4`, Ubuntu 24.04+: `sudo apt install libgtk-4-dev libx11-dev`) |
| XWayland (só Linux com Wayland) | o app desktop, que roda em X11 ([O app não abre no Linux](daemon-e-app.md#o-app-não-abre-no-linux)) |
| Visual Studio Build Tools com C++ + CMake e Ninja (só Windows) | compilar no Windows (o libgit2, o SQLite e o wrapper do CEF são compilados junto) |
| `gh` logado (opcional) | integração com o GitHub |
| `az` logado (opcional) | integração com o Azure DevOps |

Se uma CLI não estiver no `PATH`, aponte o binário com `AV_CLAUDE_BIN`, `AV_CODEX_BIN`, `AV_OMP_BIN` ou `AV_AGY_BIN`
(veja [Ambiente](../referencia/ambiente.md)). `av agents` mostra quais CLIs o daemon encontrou, e `av doctor` diz o que falta, como um login.

As integrações estão em [GitHub](../guias/integracoes/github.md) e
[Azure DevOps](../guias/integracoes/azure-devops.md).

## CLIs dos agents

Basta uma delas, instalada e com login. O assistente de configuração do app mostra o que o daemon
encontra e o login de cada uma (ver [App desktop](../guias/app/README.md#primeiros-passos)).

| CLI | Instalar | Entrar | Como o app confere o login |
| --- | -------- | ------ | -------------------------- |
| Claude Code (`claude`) | `npm install -g @anthropic-ai/claude-code` ou, no Windows, `winget install --id Anthropic.ClaudeCode -e` | `claude auth login` | `claude auth status --json`, em cada conta |
| Codex (`codex`) | `npm install -g @openai/codex` ou, no Windows, `winget install --id OpenAI.Codex -e` | `codex login` | `codex login status` |
| Oh My Pi (`omp`) | pelas instruções do projeto Oh My Pi | `omp login` | não confere: a CLI não tem comando de status de login |
| Antigravity (`agy`, a partir da 1.5.30) | pelas instruções do Google Antigravity | `agy login` | `agy login --status` (sai com 0 com login) |

As versões com que cada uma foi conferida e o que funciona nela estão em
[Compatibilidade entre as CLIs](../referencia/paridade-entre-clis.md).

O Antigravity recebe as ferramentas do agent-vision por uma ponte stdio (`av mcp task`), e o daemon precisa achar o `av`
([Onde o daemon acha o `av`](#onde-o-daemon-acha-o-av)). Sem ele, as tarefas do `agy` rodam sem delegar nem
alcançar conexões e skills, e no modo por turno: **Enviar agora** espera o fim do turno.

O daemon roda esses comandos de status só quando você abre a configuração inicial, a aba **Sistema** ou o painel do
[Assistente](../guias/app/assistente.md#ao-lado-de-qualquer-tela), ou roda `av doctor`. Ele guarda só se há login e de que tipo
(assinatura ou chave de API) e nunca lê os arquivos de credencial das CLIs.

O daemon, a CLI e o app rodam no Linux e no Windows, nativos nos dois; o que muda no Windows está em
[Windows](windows.md). O macOS não é suportado.

## CLI `av`

Quem instala o app já tem o `av` que as CLIs ligadas usam. Instale a CLI à parte para usar o `av` no terminal ou rodar o
daemon sem o app: pelos [binários prontos](#binários-prontos-github-release) ou, da raiz do repositório:

```sh
cargo install --path crates/cli     # instala o binário `av` em ~/.cargo/bin
```

O binário `av` traz o daemon junto: `av daemon` sobe o servidor, e não há outro executável para
instalar. Para só compilar, sem instalar:

```sh
cargo build --release -p av         # gera target/release/av
```

`cargo build` na raiz compila só `av-core`, `av-daemon` e `av` (`default-members` do `Cargo.toml`) e
ignora o crate do app, que no Linux usa GTK4 + CEF (e no primeiro build baixa os binários do CEF).

### Onde o daemon acha o `av`

As CLIs ligadas ao agent-vision e o Antigravity abrem o `av`. O daemon usa o primeiro que achar:

1. o próprio executável, quando ele roda por `av daemon`;
2. a cópia do `av` que veio com o app, em `<pasta de dados>/agent-vision/bin`. O daemon do app a mantém na versão dele;
3. o `av` do `PATH` do daemon;
4. `~/.local/bin`, para onde vai o que o botão **Instalar o av** do app baixa.

Próximo passo: [a primeira tarefa](primeira-tarefa.md). A lista de comandos está no
[guia da CLI](../guias/cli.md).

## App desktop

O app é um shell Tauri em `app/src-tauri` com o frontend React em `app/`.

Em desenvolvimento, com recarga do frontend:

```sh
cd app
pnpm install
pnpm tauri dev
```

Para gerar os instaladores:

```sh
cd app
pnpm install
pnpm tauri build                    # roda `pnpm build` antes e gera os pacotes
```

No Linux, gere o AppImage sempre por `pnpm tauri build` ou `pnpm tauri bundle`. O empacotador abre o app por alguns
segundos num servidor X virtual (`xvfb-run`, se instalado) para achar as bibliotecas que ele carrega, e o
`pnpm tauri` garante que esse servidor use um display livre a partir do `:99`. Com `pnpm exec tauri` ou
`cargo tauri`, o servidor virtual pode tomar o display da sessão e apagar o socket dele ao terminar. O sintoma e o
conserto estão em [O socket X11 sumiu](daemon-e-app.md#o-socket-x11-sumiu).

Para compilar só o binário do app pelo Cargo:

```sh
cargo build -p agent-vision-app
```

O app usa um daemon que já esteja rodando ou abre o dele, que pode continuar com a janela fechada
([O daemon do app](daemon-e-app.md#o-daemon-do-app)).

## Binários prontos (GitHub Release)

Cada tag `vX.Y.Z` gera um GitHub Release com:

| Plataforma | App desktop | CLI `av` |
| ---------- | ----------- | -------- |
| Linux x86_64 (`x86_64-unknown-linux-gnu`) | `.deb`, `.rpm` e AppImage | `av-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` |
| Windows x86_64 (`x86_64-pc-windows-msvc`) | `-setup.exe` (o mais simples) e `.msi` | `av-vX.Y.Z-x86_64-pc-windows-msvc.zip` |

- O pacote da CLI tem o binário (`av` ou `av.exe`) e o `README.md`, e vem com um `.sha256` ao lado para
  conferir o download: `sha256sum -c av-...tar.gz.sha256` no Linux; no Windows, compare o valor do arquivo
  com `(Get-FileHash av-...zip -Algorithm SHA256).Hash` no PowerShell.
- Os pacotes de Linux são compilados no Ubuntu 22.04, com uma glibc mais antiga, para rodar em mais
  distribuições.
- O app traz o daemon e o `av` nas duas plataformas ([Daemon e app](daemon-e-app.md)). O pacote da CLI é para usar o `av` no terminal; no
  Linux, o `.deb` e o `.rpm` já põem o `av` em `/usr/bin`, e no Windows o `-setup.exe` o põe no `PATH` do seu usuário. O workflow
  não assina o instalador nem o `av.exe`, então o Windows pode mostrar o aviso do SmartScreen.

Como publicar uma versão: [Release](../contribuir/release.md).

## Máquina sem tela

Num servidor ou num computador que fica ligado só para os agents, basta a CLI: o `av` já traz o daemon. No Linux, entre por
SSH com o usuário que vai rodar os agents e siga os passos. No Windows, os passos 1 a 3 estão em [Windows](windows.md#instalar).

1. Baixe o pacote da [versão](#binários-prontos-github-release) e ponha o `av` numa pasta do `PATH`:

   ```sh
   tar xzf av-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz
   mkdir -p ~/.local/bin
   install av-vX.Y.Z-x86_64-unknown-linux-gnu/av ~/.local/bin/
   av --version
   ```

   Se o `av` não for encontrado, `~/.local/bin` não está no `PATH`: saia e entre de novo, ou acrescente a pasta no arquivo de
   início do seu shell.
2. Instale o `git` e [as CLIs dos agents](#clis-dos-agents), e faça o login de cada uma com esse mesmo usuário. Não use o `root`:
   o Claude Code recusa a autonomia `full` nele.
3. Deixe o daemon subindo sozinho e confira:

   ```sh
   av daemon autostart enable
   loginctl enable-linger      # sobe com o computador, sem ninguém entrar; pode pedir sudo
   av daemon autostart status
   av agents                   # as CLIs que o daemon encontrou
   ```

4. Reinicie a máquina quando puder, entre de novo e rode `av daemon status`: ele já deve estar no ar.

O que o comando grava, e como mudar, está em
[Subir sozinho com o computador](daemon-e-app.md#subir-sozinho-com-o-computador-av-daemon-autostart).

### Um usuário só para os agents

Com a autonomia `full`, um agent roda qualquer comando com as permissões do usuário do daemon. Um usuário separado no sistema,
sem `sudo`, limita isso: o agent não muda os seus arquivos nem usa os seus logins. No Linux:

```sh
sudo useradd --create-home --shell /bin/bash agents
sudo chmod 700 /home/agents
sudo loginctl enable-linger agents
```

Entre como ele por SSH ou com `sudo machinectl shell agents@` e faça os passos acima. Com `su` ou `sudo -u` o
`av daemon autostart` recusa, porque esses não abrem uma sessão do systemd. Os projetos, o login do git e os das CLIs passam a ser os
desse usuário. Confira também se a sua pasta pessoal não pode ser lida pelos outros (`chmod 700 ~`). No Windows, crie uma conta
comum e faça a instalação dentro dela.

## Onde ficam os dados

O daemon guarda tarefas, eventos, projetos e configurações num SQLite em
`<pasta de dados>/agent-vision/agent-vision.db`:

| Sistema | Caminho padrão |
| ------- | -------------- |
| Linux | `~/.local/share/agent-vision/agent-vision.db` (ou `$XDG_DATA_HOME/agent-vision/...`) |
| Windows | `%APPDATA%\agent-vision\agent-vision.db` |

`AV_DB` troca o caminho (veja [Ambiente](../referencia/ambiente.md)). Os [logs](daemon-e-app.md#logs) ficam
na pasta `logs`, ao lado do banco. O que cada tabela guarda está em
[Armazenamento](../conceitos/armazenamento.md).
