# Daemon e app

Quem roda os agents é o daemon, não a CLI nem a janela do app. Esta página explica as três formas de
ter um daemon (separado, subido pela CLI, embutido no app) e como usar só a UI no navegador.

## O daemon é o dono dos processos

O daemon (`av-daemon`) expõe a API REST e o WebSocket em `127.0.0.1:7317` e é quem executa as tarefas,
os terminais e os serviços. A CLI `av` e o app são clientes: fechar a CLI ou a UI não interrompe os
agents. A exceção é o daemon embutido do app, descrito abaixo.

```mermaid
flowchart LR
    cli["av (CLI)"] --> d["daemon<br/>127.0.0.1:7317"]
    app["app Tauri"] --> d
    web["navegador<br/>(pnpm dev, :1420)"] --> d
    d --> agents["claude / codex / omp"]
    d --> db[("SQLite")]
```

Enquanto um agent trabalha, o daemon não deixa o computador dormir por inatividade
([Sono do computador](../referencia/configuracoes-do-app.md#sono-do-computador)).

O endereço padrão vale para todos os lados e muda com `AV_ADDR` (ou `--addr` na CLI); veja
[Ambiente](../referencia/ambiente.md). A visão geral dos componentes está em
[Arquitetura](../conceitos/arquitetura.md).

## Daemon separado: `av daemon`

```sh
av daemon
```

Sobe o daemon em primeiro plano, com o [log](#logs) no terminal e em `daemon.log`, e para
com `Ctrl+C`, `SIGTERM` (systemd, `kill`) ou `SIGHUP` (o terminal fechou); no Windows, só com `Ctrl+C`.
Com `--exit-on-eof`, também para quando a entrada padrão fecha (para quem sobe o daemon e quer que ele
termine junto). Em todos ele para antes os serviços e as CLIs das tarefas em andamento, pela árvore de
processos (o grupo no Linux, o Job Object no Windows), para nada do que abriu continuar rodando sem ele; as
tarefas ficam como [interrompidas](../conceitos/ciclo-da-tarefa.md#interrompidas-na-subida-do-daemon) na
próxima subida. Um `kill -9` não dá essa chance: no Linux, a subida seguinte encerra as CLIs que sobraram; no
Windows, os jobs fecham com o daemon e levam tudo junto ([Windows](windows.md#o-que-muda-em-relação-ao-linux)). É a forma de manter os agents vivos
independentemente do app: com um daemon já rodando, o app só se conecta a ele.

## Parar, ver e reiniciar: `av daemon stop`, `status` e `restart`

```sh
av daemon status    # no ar? versão, há quanto tempo, tarefas, terminais e serviços
av daemon stop      # para e espera ele sair
av daemon restart   # para, se estiver no ar, e sobe outro em segundo plano
```

- `stop` pede ao daemon para parar (`POST /api/shutdown`). Ele segue o mesmo caminho do `SIGTERM`, que
  para serviços, plugins e CLIs das tarefas antes de sair, e a CLI espera até ele fechar a porta. Vale
  para o daemon de `av daemon` e para o que a CLI sobe em segundo plano. O daemon que tem dono recusa:
  o [embutido no app](#daemon-embutido-no-app) termina quando o app fecha.
- `status` sai com código 1 se o daemon estiver parado; com `--json`, imprime `{running, addr,
  cli_version, health}`.
- `restart` sobe o daemon novo como a CLI faz quando ele não está no ar (veja abaixo).
- `logs` mostra o fim do [log](#logs), também com o daemon parado.

### Versão da CLI e do daemon

Toda resposta do daemon traz a versão dele (cabeçalho `x-av-version`). Quando ela difere da versão da
CLI, o que acontece depois de atualizar o `av` com um daemon antigo no ar, a CLI avisa uma vez por
comando:

```text
aviso: o daemon está na versão 0.4.0 e a CLI na 0.4.1; rode `av daemon restart` (se o daemon for o do app, reabra o app)
```

Um daemon anterior à 0.4.1 não manda o cabeçalho e aparece como "numa versão anterior".

## A CLI sobe o daemon se preciso

`av run` confere se o daemon responde em `GET /api/health`. Se não responder:

1. sobe `av --addr <endereço> daemon` em segundo plano, num grupo de processos próprio (um `Ctrl+C`
   no terminal não o derruba; no Windows, também sem console, então fechar o terminal não o derruba);
2. avisa `daemon iniciado em segundo plano (log: ...)`, com o caminho do [`daemon.log`](#logs);
3. espera até 12 s pela resposta (depois de uma queda, a subida leva uns segundos encerrando as CLIs que
   sobraram). Se o daemon anterior ainda está soltando o banco, sobe o novo de novo, até cinco
   vezes. Se ele não subir, sai com erro, com o motivo que ele deu e o caminho do log.

Os outros comandos não sobem o daemon: sem ele, saem com
`não foi possível falar com o daemon em 127.0.0.1:7317 (rode `av daemon`)`.

O daemon subido assim continua rodando depois que a CLI sai. Para pará-lo, use `av daemon stop`.

## Daemon embutido no app

Ao abrir, o app tenta conectar no endereço do daemon (por 300 ms):

- **Daemon já rodando** (de `av daemon` ou subido pela CLI): o app só se conecta a ele. Fechar o app
  não afeta as tarefas.
- **Nenhum daemon:** o app sobe um embutido, no mesmo processo, que vive enquanto o app estiver aberto.
  Vale igual no Linux e no Windows: o app do Windows traz o daemon e guarda os dados em
  `%APPDATA%\agent-vision` ([Windows](windows.md)).

O daemon embutido usa o mesmo banco e o mesmo token de um `av daemon` rodado pelo mesmo usuário (a pasta de
dados do sistema, ou `AV_DB`), então dá para alternar entre os dois sem perder nada. O log do embutido vai
para o [`app.log`](#logs), também o motivo de um daemon que não subiu.

O daemon embutido termina quando o app fecha, e as tarefas em andamento nele param junto. Por isso, ao
fechar a janela, o app pede confirmação se houver tarefas rodando ou serviços com processo no daemon
embutido (ou rascunhos que só estão na memória). Para que os agents sobrevivam ao app, rode `av daemon` separadamente antes de
abri-lo.

O app também avisa antes da hora de fechar: com o daemon embutido, o rodapé do
[Delegar](../guias/app/delegar.md#avisos-antes-de-enviar) lembra que as tarefas param com o app, e a aba
**Sistema** das configurações mostra o **Ciclo de vida** do daemon (subido pelo app ou separado). O app
sabe disso pelo shell (comando `daemon_embedded` do Tauri); no navegador não há aviso, porque a UI sempre
fala com um daemon de fora.

Ao sair, o app desliga o daemon embutido pelo caminho normal: os [serviços](../guias/servicos.md) param
pelo grupo de processos (`SIGTERM`, e `SIGKILL` depois de `AV_SERVICE_STOP_SECS`) e as CLIs das tarefas
também (`SIGTERM`, e `SIGKILL` depois de 5 s), para não ficarem processos órfãos. No Windows, as CLIs são
encerradas na hora pelo Job Object, e os serviços recebem um Ctrl+C antes
([Windows](windows.md#o-que-muda-em-relação-ao-linux)). O app espera no máximo o prazo dos serviços mais
8 s e fecha assim mesmo.

Se o app cair sem passar por esse desligamento, no Linux as CLIs das tarefas seguem trabalhando sozinhas até o fim
do turno. O próximo daemon que subir encerra as que ainda rodarem
[antes de continuar qualquer tarefa](../conceitos/ciclo-da-tarefa.md#interrompidas-na-subida-do-daemon).

### Fechar para a bandeja

Com **Fechar para a bandeja** ligado em [Configurações → Geral](../referencia/configuracoes-do-app.md#geral), fechar a janela só a
esconde. O app, o daemon embutido e as tarefas continuam, e a janela reabre na hora, sem carregar de novo. Vem desligado porque o
app segue ocupando memória.

- **Para reabrir**, clique no ícone da bandeja, escolha **Abrir o agent-vision** no menu dele ou abra o app outra vez.
- **Para encerrar**, use **Sair** no menu do ícone. O app ainda pede confirmação se houver tarefas ou serviços rodando.
- No Linux o ícone usa o StatusNotifierItem. **Sem uma bandeja na sessão** (o GNOME precisa de uma extensão), a janela fecha como
  sempre, e o app avisa quando você liga a opção.

### O que acontece ao abrir

A janela aparece quando a página já tem as cores do seu tema, ou no máximo 1,5 s depois de criada. Enquanto o código da interface
carrega, as linhas do cabeçalho, das faixas e dos painéis se desenham onde eles estavam (paradas, com **Reduzir animações**). Nesse
meio tempo o app já pede ao daemon os projetos e as tarefas, e mostra a tela inicial com eles. Se o daemon demora, entram as linhas
de carregamento.

Na primeira abertura depois de atualizar, o daemon embutido [copia o banco](../conceitos/armazenamento.md#cópia-antes-de-trocar-de-versão)
antes de atender. Com um banco grande isso leva alguns segundos, e o app mostra **Preparando a atualização**.

## Logs

O app e o daemon gravam o que deu errado e o que é útil para achar um problema em `<pasta de dados>/agent-vision/logs`
(no Linux, `~/.local/share/agent-vision/logs`; com `AV_DB`, ao lado do banco):

| Arquivo | Quem escreve | O que tem |
| --- | --- | --- |
| `app.log` | o app desktop | O app, a interface e o daemon embutido, quando é ele que está no ar. |
| `daemon.log` | o `av daemon` | O daemon separado, também o que a CLI sobe em segundo plano. |
| `cef.log` | o Chromium do app | Os avisos do próprio Chromium, em inglês. |
| `daemon-stderr.log` | o daemon que a CLI sobe | O que derruba o processo sem passar pelo log, como um estouro de pilha. |

O `app.log` e o `daemon.log` trocam de arquivo ao chegar a 5 MB, mesmo com o programa aberto, e guardam os dois anteriores
(`app.log.1`, `app.log.2`). Esses dois não levam mensagem da conversa, conteúdo de arquivo nem o texto de uma busca, e os formatos
conhecidos de senha e token saem como `[segredo removido]`. O motivo de uma falha é o que a CLI ou o sistema informou, e pode citar pastas.
O `cef.log` é escrito direto pelo Chromium, sem esse cuidado, e pode citar endereços abertos no Navegador. Ele só troca quando o app abre.

### Ver os logs

- **No app:** **Configurações → Sistema → Logs** mostra os últimos registros do app e do daemon juntos, pela hora, com filtro por nível e
  busca. **Abrir pasta dos logs** funciona também com o daemon parado, e aparece no aviso de que ele não respondeu.
- **No terminal:** [`av daemon logs`](../referencia/cli.md#av-daemon-logs) lê os arquivos direto, com o daemon no ar ou não. Com `-f`, ele
  acompanha o que chega, e com `--file` mostra só um deles.
- **Para mandar a alguém:** o [Diagnóstico](../referencia/configuracoes-do-app.md#sistema) leva os últimos erros e avisos, e você lê tudo
  antes de copiar.

```sh
av daemon logs --level warn        # só erros e avisos
av daemon logs --search 57b64806   # uma tarefa, pelo começo do id
av daemon logs -f                  # acompanha
```

### O que é registrado

- **Tarefa que falhou**, com o agent, o tipo da falha e as linhas de erro da CLI. Se o único motivo é o texto da resposta, ele não entra: o
  log diz que está na conversa. O andamento inteiro continua lá e no `av logs`.
- **Tarefa interrompida** porque o daemon parou com ela em andamento.
- **Pedido recusado, que falhou ou que passou de 3 segundos**, com a rota, o status e o começo do motivo. O resto da frase pode repetir o
  que veio no pedido e não entra. A mesma recusa sai uma vez por minuto, com a conta das repetidas.
- **Erro e travada da interface** (mais de 1 segundo sem responder), com a tela e o script que pesou. Se ela não volta, não há como
  contar: o consumo daquele minuto é a pista.
- **Queda de uma página ou do processo de GPU.** A da GPU só é notada no Linux.
- **Memória e CPU de cada processo do app**, a cada minuto. A CPU é em porcentagem de um núcleo. Muda com `AV_LOG_USAGE_SECS`.
- **Pânico do app ou do daemon**, com o rastro.

Apagar a pasta com o app ou o daemon abertos não atrapalha: um arquivo novo começa no próximo registro.

`AV_LOG=debug` detalha o que o agent-vision faz, e `AV_LOG_MB` muda o tamanho máximo ([Ambiente](../referencia/ambiente.md)). Um
`daemon.log` direto na pasta de dados é de uma versão anterior e pode ser apagado.

## O app não abre no Linux

O app desktop só roda em X11, também numa sessão Wayland, onde depende do **XWayland** (o motivo está em
[Wayland e NVIDIA](../guias/app/README.md#wayland-e-nvidia)). Antes de abrir a janela, ele confere se o display da
variável `DISPLAY` responde, por até 10 s. Se não responder, mostra a notificação **O agent-vision não abriu**, com o
`DISPLAY` que falhou, repete o motivo na saída de erro e sai com código 1:

```text
erro: o agent-vision não abriu. Não deu para conectar ao display X11 (DISPLAY=:1). O app precisa do X11 ou, numa sessão Wayland, do XWayland.
```

A notificação vai pelo D-Bus. Sem um serviço de notificações, o motivo está no [`app.log`](#logs). Depois, confira:

| O que conferir | Como | Se falhar |
| --- | --- | --- |
| O `DISPLAY` está definido | `echo $DISPLAY` mostra algo como `:1` | Instale o XWayland (Arch/Manjaro: `xorg-xwayland`; Ubuntu: `xwayland`), ligue-o no compositor e entre de novo na sessão. |
| O XWayland está rodando | `pgrep -a Xwayland` | Alguns compositores só o sobem quando um app conecta. Se ele não subir, entre de novo na sessão. |
| O socket existe | `ls -l /tmp/.X11-unix/` tem o `X1` do `DISPLAY=:1` | Alguém apagou o arquivo com o XWayland no ar. Veja [O socket X11 sumiu](#o-socket-x11-sumiu). |
| O servidor aceita a conexão | Abra o app por um terminal: antes do erro aparece a mensagem da libX11, como `Authorization required` | O `XAUTHORITY` aponta para um arquivo de outra sessão, ou o app roda como outro usuário. Abra-o pela sessão atual, com o mesmo usuário dela. |

Outras falhas na abertura, como um `AV_ADDR` inválido, mostram o mesmo aviso, com o caminho do log onde está o
detalhe. Abrir o app com ele já aberto não é uma falha: a segunda execução termina sem aviso.

O daemon não depende do display: com o app fechado, `av daemon` e a CLI continuam funcionando.

### O socket X11 sumiu

O XWayland continua rodando, mas nenhum app X11 novo conecta. Uma causa conhecida é um `Xvfb` que escolheu sozinho o
display da sessão, como faz o `xvfb-run -d`: ele troca o socket pelo dele e o apaga ao sair. Acontece no Hyprland, que
por padrão não cria o socket abstrato do XWayland. Gerar o AppImage fazia isso, e ainda faz num checkout antigo; hoje
o [`pnpm tauri build`](instalacao.md#app-desktop) usa outro display.

Para recuperar a sessão sem sair dela, se o `X1_` ainda existir (troque o `1` pelo número do seu `DISPLAY`):

```sh
ln /tmp/.X11-unix/X1_ /tmp/.X11-unix/X1
```

Sem o `X1_`, entre de novo na sessão. Para evitar que outro programa cause o mesmo, ligue o socket abstrato no
Hyprland (`xwayland:create_abstract_socket = true`) e entre de novo na sessão.

## Só a UI no navegador

Para desenvolver o frontend sem o Tauri, rode o daemon e o servidor do Vite:

```sh
av daemon &
cd app && pnpm dev        # http://localhost:1420
```

Abra `http://localhost:1420` no navegador. No navegador a UI fala com o daemon pelo proxy do Vite
(caminhos `/api` relativos), que repassa para `127.0.0.1:7317` (`VITE_AV_ADDR` troca esse endereço) e
põe em cada pedido o token mestre, lido do arquivo `token` ao lado do banco (se o daemon usa outro
banco, passe o mesmo `AV_DB` ao `pnpm dev`). O token não chega ao JavaScript da página; por isso, no
navegador, a UI só funciona servida pelo `pnpm dev`. O app desktop fala direto com o daemon e recebe o
token do shell (comando `daemon_token`). No app desktop, a
CSP do Tauri (`app/src-tauri/tauri.conf.json`) só libera conexões com `127.0.0.1:7317`, então outro
endereço vale só para a UI no navegador.

O daemon só aceita pedidos de navegador vindos de origens permitidas. As padrão são o Vite
(`http://localhost:1420` e `http://127.0.0.1:1420`) e o webview do Tauri (`tauri://localhost`,
`http://tauri.localhost`, `https://tauri.localhost`). Para servir a UI de outra origem, acrescente-a com
`AV_ALLOWED_ORIGINS`. As outras checagens (só `127.0.0.1`, `Host` local, token) estão em
[Segurança](../conceitos/seguranca.md).

## Token da API

Toda rota do daemon, menos `GET /api/health`, pede o token mestre. Ele fica no arquivo `token`, ao lado
do banco, com modo `0600`, e nasce na primeira subida do daemon. A CLI `av` e o app o leem sozinhos;
para um script, use `av token show`:

```sh
curl -H "Authorization: Bearer $(av token show)" http://127.0.0.1:7317/api/tasks
```

Para trocar o token, pare o daemon (e o app) e rode `av token rotate`; o daemon só lê o arquivo ao
subir. Detalhes em [Segurança](../conceitos/seguranca.md#token-da-api).

No navegador não há o seletor de pastas do Tauri: em **Adicionar projeto**, **Escolher pasta…** abre
um navegador das pastas da máquina do daemon. Se uma pasta não abrir, use **Voltar à pasta anterior**
para retomar a navegação. O caminho também pode ser digitado; espaços fazem parte do nome da pasta.
