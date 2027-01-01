# 0062. Atualização pelo app e pela CLI

- **Estado:** aceita
- **Data:** 2026-12-24

## Contexto

O agent-vision não dizia que havia versão nova: a pessoa precisava olhar a página de releases, baixar e instalar. O app e a CLI
são instalados separados, e reiniciar o daemon encerra as tarefas em andamento. O AV roda comandos com acesso ao disco, então um
atualizador que aceitasse o arquivo errado seria uma porta de entrada.

## Decisão

- **Avisar sozinho, instalar só a pedido.** O daemon consulta o `latest.json` da release quando o app pergunta
  (`GET /api/update`), e a preferência **Procurar versão nova** desliga.
- **O app usa o atualizador oficial do Tauri** (`tauri-plugin-updater`), que já trata Windows, AppImage, `.deb` e `.rpm`. A janela
  não recebe as permissões do plugin: ela só alcança três comandos do shell (`app/src-tauri/src/update.rs`).
- **A CLI tem o `av update`**, com a mesma chave e o mesmo manifesto. O binário novo precisa rodar antes de tomar o lugar do atual.
- **A assinatura cobre o arquivo, o nome dele e a versão** (`requireSignedVersion` e `av_core::update::verify`). O manifesto não é
  assinado, e sem a versão na assinatura ele poderia oferecer um pacote antigo como novo.
- **Só o job final do workflow vê a chave privada**, depois da compilação, para nenhum script de dependência alcançá-la.
- **Quando interromper é escolha da pessoa.** Com o daemon embutido, o app pode esperar as tarefas acabarem. Com o daemon
  separado, o app reabre sem afetar as tarefas, e o daemon só reinicia com `av update --restart`. *Desde a
  [0112](0112-o-app-abre-o-daemon-num-processo-proprio.md), o daemon do app segue rodando e troca de versão sozinho quando não há nada nele.*

## Alternativas descartadas

- **Atualizador próprio no daemon.** Um caminho só para tudo, mas teríamos de manter a troca do arquivo em cada sistema, a senha de
  administrador e a volta em caso de falha.
- **Conferir só o SHA-256 da release.** Ele fica ao lado do arquivo: quem trocasse um trocaria o outro.
- **WinGet, Flathub, AUR e apt.** Um processo por canal, e não cobrem quem baixou do GitHub. Podem vir depois.
- **Instalar sem perguntar.** Encerraria tarefas em andamento.

## Consequências

- **Perder a chave privada impede quem já instalou de atualizar pelo app e pela CLI.** Trocar de chave exige uma versão assinada
  pela antiga que já traga a nova.
- A publicação falha sem o segredo `TAURI_SIGNING_PRIVATE_KEY`.
- O atualizador do Tauri 3 ainda é alfa. Se ele falhar, o diálogo mostra o motivo, e a página da release continua valendo.
- As versões até a 0.27.0 não têm o aviso: a 0.28.0 ainda se instala à mão.
