# Windows (WSL2)

O daemon usa APIs de Unix e não roda no Windows. Ele roda dentro do WSL2, e o app do Windows é a
interface: conecta no daemon pela porta que o WSL encaminha para o `localhost` do Windows. O porquê está
na decisão [0012](../contribuir/decisoes/0012-linux-e-windows-pelo-wsl2.md).

```mermaid
flowchart LR
    app["app do Windows"] -- "127.0.0.1:7317" --> d
    subgraph wsl["WSL2 (Linux)"]
        d["av daemon"] --> agents["claude / codex / omp"]
        d --> db[("SQLite")]
        d --> proj["projetos em ~/..."]
    end
```

## Preparar o WSL

1. Instale o WSL2 com uma distro (no PowerShell: `wsl --install`) e abra a distro.
2. Dentro dela, siga a [Instalação](instalacao.md) como no Linux: instale a CLI `av` e as CLIs dos
   agents (`claude`, `codex` e/ou `omp`), com o login feito **dentro do WSL**. O `gh` e o `az` das
   integrações também ficam ali.
3. Confira que o `av` é achado por um shell de login: `wsl -- sh -lc "av token show"` no PowerShell deve
   imprimir o token. Se o `av` estiver numa pasta que só o `.bashrc` ou o `.zshrc` põe no `PATH`, aponte
   o caminho com `AV_WSL_AV` (abaixo).
4. Deixe os projetos dentro do sistema de arquivos do WSL (`~/projetos/...`). Em `/mnt/c` cada acesso
   a arquivo atravessa a fronteira com o Windows, e o git e os agents ficam bem mais lentos.

## O app

Instale o app do Windows (`.msi` ou `.exe` do [GitHub Release](instalacao.md#binários-prontos-github-release)).
Ao abrir, ele:

1. lê o token do daemon com `av token show` na distro (o comando cria o arquivo `token` se ele ainda não
   existir);
2. tenta conectar em `127.0.0.1:7317`. Se um daemon já responde (um `av daemon` aberto por você no WSL,
   ou um serviço do systemd), só se conecta, e fechar o app não afeta as tarefas;
3. senão, sobe `av daemon --exit-on-eof` pelo `wsl.exe`, sem janela de console. Esse daemon termina com
   o app, como o [daemon embutido](daemon-e-app.md#daemon-embutido-no-app) no Linux: ao fechar, o app
   pergunta se ainda houver tarefas ou serviços nele e, ao sair, para os serviços e as CLIs das tarefas.

No seletor de pasta (adicionar projeto), escolha a pasta pela rede do WSL (`\\wsl.localhost\<distro>\...`);
o app manda ao daemon o caminho do Linux (`/home/...`). Uma pasta de unidade do Windows (`C:\...`) vira
`/mnt/c/...`.

A distro e o comando `av` dentro dela mudam com `AV_WSL_DISTRO` e `AV_WSL_AV`, definidas no Windows
([Ambiente](../referencia/ambiente.md#app-no-windows)). As variáveis do daemon (`AV_DB`,
`AV_SERVICE_STOP_SECS`...) valem dentro do WSL, como no Linux.

## Quando algo não funciona

- **O app abre sem conectar:** o motivo fica em
  `%LOCALAPPDATA%\dev.agentvision.app\logs\daemon-wsl.log` (WSL ausente, `av` não achado, erro do
  daemon). O mesmo arquivo recebe o log do daemon que o app subiu.
- **A porta não chega ao Windows:** o encaminhamento de `localhost` do WSL precisa estar ligado (é o
  padrão; `localhostForwarding=true` no `.wslconfig`, ou o modo de rede `mirrored`).
- **Para manter os agents rodando sem o app**, suba o daemon no WSL por conta própria (`av daemon`, ou um
  serviço do systemd de usuário); o app passa a só se conectar.
