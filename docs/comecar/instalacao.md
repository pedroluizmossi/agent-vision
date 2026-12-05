# Instalação

O agent-vision é um orquestrador local de agents de IA: delega tarefas para as CLIs que você já usa
(**Claude Code**, **Codex** e **Oh My Pi**) e acompanha tudo ao vivo pela CLI `av`, pela API ou pelo app
desktop. Esta página lista o que precisa estar instalado e como compilar e instalar a CLI e o app.

## Requisitos

| O quê | Para quê |
| ----- | -------- |
| Rust (stable) | compilar o daemon, a CLI e o shell do app |
| Node + pnpm | compilar o frontend do app |
| `claude`, `codex` e/ou `omp` no `PATH`, com login feito | os agents que recebem as tarefas; basta uma das três |
| `webkit2gtk-4.1` (só Linux) | o app desktop (Arch/Manjaro: `sudo pacman -S webkit2gtk-4.1`) |
| Visual Studio Build Tools com C++ (só Windows) | compilar no Windows (o libgit2 e o SQLite são compilados junto); o app usa o WebView2, que já vem no Windows 10 e 11 |
| `gh` logado (opcional) | integração com o GitHub |
| `az` com a extensão `azure-devops`, logado (opcional) | integração com o Azure DevOps |

Se uma CLI não estiver no `PATH`, aponte o binário com `AV_CLAUDE_BIN`, `AV_CODEX_BIN` ou `AV_OMP_BIN`
(veja [Ambiente](../referencia/ambiente.md)). `av agents` mostra quais CLIs o daemon encontrou.

As integrações estão em [GitHub](../guias/integracoes/github.md) e
[Azure DevOps](../guias/integracoes/azure-devops.md).

## CLIs dos agents

Basta uma das três, instalada e com login. O assistente de configuração do app mostra o que o daemon
encontra e o login de cada uma (ver [App desktop](../guias/app/README.md#primeiros-passos)).

| CLI | Instalar | Entrar | Como o app confere o login |
| --- | -------- | ------ | -------------------------- |
| Claude Code (`claude`) | `npm install -g @anthropic-ai/claude-code` | `claude auth login` | `claude auth status --json`, em cada conta |
| Codex (`codex`) | `npm install -g @openai/codex` | `codex login` | `codex login status` |
| Oh My Pi (`omp`) | pelas instruções do projeto Oh My Pi | `omp login` | não confere: a CLI não tem comando de status de login |

O daemon roda esses comandos de status só quando o assistente pede, guarda só se há login e de que tipo
(assinatura ou chave de API) e nunca lê os arquivos de credencial das CLIs.

O daemon, a CLI e o app rodam no Linux e no Windows, nativos nos dois; o que muda no Windows está em
[Windows](windows.md). O macOS não é suportado.

## CLI `av`

Da raiz do repositório:

```sh
cargo install --path crates/cli     # instala o binário `av` em ~/.cargo/bin
```

O binário `av` traz o daemon junto: `av daemon` sobe o servidor, e não há outro executável para
instalar. Para só compilar, sem instalar:

```sh
cargo build --release -p av         # gera target/release/av
```

`cargo build` na raiz compila só `av-core`, `av-daemon` e `av` (`default-members` do `Cargo.toml`) e
ignora o crate do app, que no Linux precisa do webkit2gtk.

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

Para compilar só o binário do app pelo Cargo:

```sh
cargo build -p agent-vision-app
```

O app usa um daemon que já esteja rodando ou sobe um embutido, que termina quando o app fecha. A
diferença está em [Daemon e app](daemon-e-app.md).

## Binários prontos (GitHub Release)

Cada tag `vX.Y.Z` gera um GitHub Release com:

| Plataforma | App desktop | CLI `av` |
| ---------- | ----------- | -------- |
| Linux x86_64 (`x86_64-unknown-linux-gnu`) | `.deb`, `.rpm` e AppImage | `av-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` |
| Windows x86_64 (`x86_64-pc-windows-msvc`) | `.msi` e `.exe` (NSIS) | `av-vX.Y.Z-x86_64-pc-windows-msvc.zip` |

- O pacote da CLI tem o binário (`av` ou `av.exe`) e o `README.md`, e vem com um `.sha256` ao lado para
  conferir o download: `sha256sum -c av-...tar.gz.sha256` no Linux; no Windows, compare o valor do arquivo
  com `(Get-FileHash av-...zip -Algorithm SHA256).Hash` no PowerShell.
- Os pacotes de Linux são compilados no Ubuntu 22.04, com uma glibc mais antiga, para rodar em mais
  distribuições.
- O app traz o daemon nas duas plataformas ([Daemon e app](daemon-e-app.md)); a CLI é separada. O workflow
  não assina o instalador nem o `av.exe`, então o Windows pode mostrar o aviso do SmartScreen.

Como publicar uma versão: [Release](../contribuir/release.md).

## Onde ficam os dados

O daemon guarda tarefas, eventos, projetos e configurações num SQLite em
`<pasta de dados>/agent-vision/agent-vision.db`:

| Sistema | Caminho padrão |
| ------- | -------------- |
| Linux | `~/.local/share/agent-vision/agent-vision.db` (ou `$XDG_DATA_HOME/agent-vision/...`) |
| Windows | `%APPDATA%\agent-vision\agent-vision.db` |

`AV_DB` troca o caminho (veja [Ambiente](../referencia/ambiente.md)). Quando a CLI sobe o daemon
sozinha, o log vai para `<pasta de dados>/agent-vision/daemon.log`, mesmo com `AV_DB` apontando para
outro lugar. O que cada tabela guarda está em
[Armazenamento](../conceitos/armazenamento.md).
