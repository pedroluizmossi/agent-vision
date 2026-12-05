# 0012. Linux e Windows pelo WSL2; sem macOS

- **Estado:** substituída por [0027](0027-linux-e-windows-nativos.md) (o Windows passou a ser nativo, sem
  WSL; o macOS continua de fora). Substituía a parte do macOS de
  [0011](0011-plugins-fora-do-processo-e-identidades.md).
- **Data:** 2026-11-28 (branch `0.4.1`)

## Contexto

O daemon usa APIs de Unix: grupos de processos e sinais para encerrar as CLIs e os serviços
([0001](0001-daemon-dono-dos-processos.md)), PTY, `fcntl` na trava do banco, permissões `0600`/`0700`
e `sh` nos serviços. Até a 0.4.0 o projeto rodava no Linux e no macOS, e o Windows ficava de fora.

O macOS custava mais do que entregava: o sandbox dos plugins tinha uma implementação própria
(`sandbox-exec`, interface que a Apple marca como obsoleta) que só podia ser testada no CI, porque as
máquinas de desenvolvimento são Linux, e a release compilava duas vezes para ele. Ao mesmo tempo, há
mais gente para usar o app no Windows do que no macOS.

Portar o daemon para o Windows nativo dá umas quatro semanas: Job Objects no lugar dos grupos de
processos, caminhos com `\` e unidade em todo lugar que compara pastas, PowerShell nos serviços e no
statusline, uma CLI falsa portável para os testes, e plugins bloqueados por falta de sandbox. O WSL2 roda
o daemon do Linux sem mudança.

## Decisão

- **O daemon e a CLI `av` rodam só no Linux.** O sandbox do macOS, a medição pelo `ps` e o job de CI do
  macOS saem. O código continua compilando em outros Unix, mas sem garantia: lá não há sandbox (os
  plugins ficam bloqueados) e o uso de recursos sai vazio.
- **No Windows, o daemon roda dentro do WSL2**, e o app do Windows é só a interface. Ele não embute o
  daemon (`av-daemon` é dependência só de `cfg(unix)` do crate do app) e fala com ele pela porta que o
  WSL encaminha para o `localhost` do Windows (`app/src-tauri/src/wsl.rs`):
  - o token vem de `av token show` rodado na distro (ou de `AV_TOKEN`);
  - se a porta não responde, o app sobe `av daemon --exit-on-eof` pelo `wsl.exe` e segura a entrada
    padrão; ao sair, fecha a entrada e o daemon termina pelo caminho normal, como o embutido do Linux;
  - a pasta escolhida no seletor do Windows é traduzida para o caminho do Linux
    (`\\wsl.localhost\<distro>\...` → `/...`, `C:\...` → `/mnt/c/...`).
- O Windows nativo continua possível depois, a começar pelos Job Objects e pelos caminhos, que não
  dependem de nada desta decisão.

## Consequências

- **Plugins no Windows funcionam**, porque rodam no Linux do WSL2, com o bubblewrap.
- Os projetos devem ficar dentro do sistema de arquivos do WSL: em `/mnt/c` o acesso a arquivo é lento.
  As CLIs dos agents (`claude`, `codex`, `omp`), o `gh` e o `az` são instalados e logados dentro do WSL.
- Um banco do daemon no WSL não serve para um daemon nativo futuro: os caminhos gravados são do Linux.
- A release gera o app do Linux e do Windows (sem daemon) e o `av` só para Linux, que é o mesmo binário
  usado dentro do WSL.
- O CI troca o job de sandbox do macOS por um job do shell do app no Windows.
- Os atalhos do app continuam mostrando `⌘` num navegador de Mac: a UI no navegador não depende do
  sistema onde o daemon roda.
