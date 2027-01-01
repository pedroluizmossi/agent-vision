# 0119. O app traz o `av`, e o daemon mantém uma cópia dele

- **Status:** aceita
- **Data:** 2027-01-01

Substitui a alternativa "levar o `av` no pacote do app", descartada na [ADR 0112](0112-o-app-abre-o-daemon-num-processo-proprio.md). O resto dela continua valendo.

## Contexto

Ligar uma CLI registra nela o comando `av mcp`, mas o app não trazia o `av`. Quem só instalava o app chegava ao passo **Ligações** com todos os botões
desligados e a instrução de rodar `cargo install`, num computador sem Rust, sem Git e sem o repositório. O Antigravity também ficava sem as ferramentas de
orquestração, que chegam pela ponte `av mcp task`.

A ADR 0112 descartou pôr o `av` no pacote porque seria mais um executável para assinar e porque ele poderia ficar numa versão diferente da do app.

## Decisão

1. **Os pacotes do app levam o `av`**, ao lado do executável. O `pnpm tauri build` o compila do mesmo commit (`app/scripts/sidecar.mjs`).
2. **Ninguém o abre dali.** Na subida, o daemon do app o copia para `<dados>/bin`, e é essa cópia que as CLIs registram. No Windows, um `av mcp` aberto travaria
   o arquivo que o instalador precisa trocar. No AppImage, a pasta do app muda a cada abertura.
3. **A cópia segue a versão do daemon.** Ela é refeita quando o `av` do pacote muda, e só entra depois de rodar e dizer a versão certa. O caminho não muda, então
   atualizar o app não pede para ligar as CLIs de novo.
4. **Ela vem antes do `av` do PATH** para as ligações novas. As que já existem ficam como estão.
5. **Sem o `av` do pacote, um clique baixa o da mesma versão** para `~/.local/bin`, com a assinatura conferida ([ADR 0062](0062-atualizacao-pelo-app-e-pela-cli.md)).

As duas objeções da 0112 ficam respondidas: a versão é a mesma por construção e é conferida a cada cópia, e a assinatura do pacote cobre tudo o que vai dentro
dele.

## Alternativas descartadas

- **O próprio executável do app atender o `av mcp`:** no Windows ele não tem console, carrega o Chromium ao lado e travaria a atualização do mesmo jeito.
- **Registrar o `av` da pasta do app:** quebra a atualização no Windows e não funciona no AppImage.
- **Uma cópia por versão:** o caminho registrado nas CLIs mudaria a cada atualização.
- **Só o botão de baixar:** pede rede e um clique para algo que o instalador pode trazer pronto.

## Consequências

- Os instaladores crescem mais ou menos o tamanho do pacote da CLI (uns 25 MB comprimidos), e a cópia ocupa o espaço do `av` outra vez na pasta de dados.
- O `.deb` e o `.rpm` instalam também o `/usr/bin/av`. No Windows, o `-setup.exe` põe no `PATH` do usuário a pasta da cópia
  (`%APPDATA%\agent-vision\bin`), no fim, para um `av` instalado à parte continuar valendo; desinstalar a tira. Na primeira versão desta
  decisão ele ficava fora do `PATH`, e os agents não o achavam. O `.msi` e o AppImage não mexem no `PATH`.
- No Windows, a versão antiga que ainda está aberta vira `av.exe.old` e sai na troca seguinte.
- Desinstalar o app não apaga a pasta de dados, nem a cópia.
