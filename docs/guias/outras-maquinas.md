---
id: outras-maquinas
title: Outras máquinas
title_en: Other machines
category: automation
order: 60
icon: Network
keywords: [máquina, computador, servidor, rede, remoto, convite, machine, remote, daemon]
---

# Outras máquinas

Ligue outro computador ao agent-vision que você usa, para acompanhar daqui os agents de lá e mandar tarefas para os projetos que ele
liberar. Assim que entra, ele só responde como está: a versão, o sistema, quais CLIs tem e quantas tarefas há em cada estado. O resto depende
do que você [liberar nele](#liberar-um-projeto-na-máquina).

O seu computador, com o app, é o **central**. O outro é a **máquina**, e roda o mesmo `av`, sem tela. É a máquina que liga para o
central: ela não abre porta nenhuma, e o central precisa estar numa rede que ela alcance (a mesma rede local ou uma VPN).

## Ligar uma máquina

1. No central, defina `AV_MACHINES_ADDR` no ambiente do daemon e reinicie-o. `0.0.0.0:7318` ouve em todas as redes do computador; o IP de
   uma delas ouve só nela. Libere a porta no firewall, se houver um.
2. Ainda no central, crie o convite com o endereço pelo qual a máquina chega até ele:

   ```sh
   av machine invite --host 192.168.0.10:7318
   ```

   Sem `--host`, com o daemon ouvindo em todas as redes, o comando sugere os endereços deste computador.
3. Na máquina, com o `av` [instalado](../comecar/instalacao.md), rode o comando que apareceu:

   ```sh
   av machine join avm1.eyJhZGRyIjoi...
   ```

   Para o convite não ficar na lista de processos nem no histórico do shell, mande-o pela entrada padrão: `av machine join -`, cole o
   texto e termine com `Ctrl+D` (no Windows, `Ctrl+Z` e `Enter`).

O `join` responde `central: ligada a ...` e lembra que nenhum projeto está liberado. De volta ao central, `av machine list` mostra a máquina `em contato`, e
`av machine status <nome>` pergunta a ela como está:

```text
servidor (3f2a91c0)
linux x86_64 · av 0.46.0 · no ar há 5 h 12 min
CLIs: Claude Code, Codex
tarefas: 1 rodando, 14 concluídas
```

O convite vale **10 minutos e uma vez só**. Quem o tiver nesse tempo põe um computador no seu central: trate-o como uma senha.

## Liberar um projeto na máquina

Nenhum projeto vem liberado, e só quem está na máquina muda isso. Se ela ainda não tem o projeto, há dois jeitos de
colocá-lo sem abrir o app:

```sh
av clone https://github.com/acme/api --into ~/projetos     # baixa o repositório e o cadastra
av machine share ~/projetos/site                           # a pasta já existe: cadastra e libera
```

`share` aceita o nome do projeto, o id ou o caminho da pasta (no Windows, também `D:\projetos\site`). Se a pasta ainda não é um projeto, ela é cadastrada, e o
comando diz isso. Com um projeto e uma pasta de mesmo nome, vale o projeto; para a pasta, escreva `./site`.

```sh
av machine share api                                  # só leitura: criar, ler, cancelar e apagar
av machine share api --allow talk,review              # mais: conversar e ver o diff
av machine shares                                     # o que está liberado
av machine unshare api                                # tira tudo
```

`.` vale pelo projeto da pasta atual. `unshare` aceita os mesmos nomes e caminhos, e nunca cadastra uma pasta. Rodar `share` de novo troca a liberação inteira: o que você não repetir em `--allow` sai.

| Em `--allow` | O que o central passa a poder fazer nas tarefas que ele pediu |
| --- | --- |
| `talk` | Mandar mensagem e responder às perguntas do agent. |
| `review` | Ver o diff da worktree. |
| `worktree` | Mesclar e descartar a worktree, e apagar uma tarefa que ainda tem a dela aberta. |
| `publish` | Abrir o pull request, com o login do GitHub ou do Azure DevOps que está **na máquina**. |
| `code` | Mandar commits para o projeto e buscar os das tarefas, para os [passos de um workflow](#trocar-commits) que rodam na máquina. |

Antes de liberar, saiba o que sai da máquina:

- **O central só vê as tarefas que ele pediu.** As que você criou na máquina não aparecem para ele. As que uma tarefa dele delegar rodam na
  máquina e também não aparecem.
- **Apagar não leva trabalho junto.** Com uma worktree aberta, da tarefa ou de uma subtarefa dela, o central só apaga com `worktree` liberado.
- **Os caminhos das pastas vão com a tarefa.** O central recebe onde ficam, na máquina, o projeto e a worktree das tarefas que ele pediu.
- **A conversa vai como está**, com os caminhos e as saídas de comando que aparecerem nela. Para escolher como rodar, o central também recebe
  os nomes dos projetos liberados, das CLIs, dos modelos, das contas e dos presets da máquina.
- **Só leitura impede escrever, e não ler.** O agent ainda pode abrir um arquivo fora da pasta do projeto e citá-lo na resposta.

### Acesso total

Sem `--full`, a máquina só aceita tarefas em só leitura. Com ele, o agent edita, roda comandos e usa a rede:

```sh
av machine share api --allow talk,review,worktree --full
```

> **Cuidado:** em acesso total o agent roda **com a conta que abriu o daemon, sem sandbox**. Ele alcança tudo o que ela alcança: os outros
> projetos, as chaves SSH, os logins. Uma worktree separa as mudanças, mas não limita o agent.

Numa máquina usada para isso, crie uma conta do sistema só para o agent-vision, sem administrador, e entre nela com os logins de que as tarefas
precisam: o da CLI do agent e, para publicar, o do provedor. Abra o daemon com essa conta.

### Trocar commits

Um passo de workflow que roda na máquina parte do código dos passos anteriores, e o que ele faz volta para o central. Nada disso passa pelo
GitHub nem pelo Azure DevOps: os commits vão pela própria ligação, e só com `code` liberado.

```sh
av machine share api --allow talk,code --full
```

- **O histórico vai junto.** O central passa a ter os commits do projeto até onde as tarefas dele chegarem. Por isso `code` é à parte de `review`.
- **Nenhuma branch muda**, nem a pasta do projeto, em nenhum dos dois lados. Os commits ficam numa referência própria, em `refs/agent-vision/`, que
  sai 30 dias depois da última entrega.
- **Os dois projetos precisam ser o mesmo repositório**, baixado inteiro. Sem nenhum commit em comum, ou com um clone parcial (`--depth` ou
  `--filter`), a troca é recusada, e o motivo diz o que fazer.
- **O que está solto na worktree da tarefa vira um commit** antes de sair. O que o git ignora, os submódulos e os arquivos do Git LFS não vão.
- **Se a ligação cair**, a troca continua de onde parou quando ela voltar. Reiniciar um dos lados a recomeça.

O maior pacote é de 200 MB. Para mudar, defina [`AV_REMOTE_CODE_MB`](../referencia/ambiente.md#endereço-armazenamento-e-segurança) **nos dois
computadores**: vale o menor. Nenhum arquivo pode passar desse tamanho, e tudo descomprimido não pode passar de quatro vezes ele. Se a troca for
recusada por isso, atualize o projeto na outra máquina: vai só o que falta nela.

### Tirar a liberação

Vale na hora. O central deixa de ler e de mudar as tarefas do projeto, e nada mais delas sai da máquina. A cópia que ele já tem continua lá, parada: a tarefa
aparece como `projeto não liberado`, com a hora da última vez em que a máquina a confirmou, mesmo que ela continue rodando.

- **O turno em andamento termina, e nenhum outro começa.** Para interromper já, cancele a tarefa na máquina, com `av kill`.
- **As mensagens na fila ficam nela**, e a conversa diz por quê. A tarefa que ainda esperava a vez acaba com falha, sem abrir o agent, e a
  mensagem do central que ia abrir o turno volta para a fila.
- **Tirar só `talk`** segura as mensagens do central que estavam na fila. As que você escrever na máquina saem normalmente. Com `talk` de volta, as
  retidas saem na ordem. Na máquina, você também pode tirá-las da fila: a pergunta que uma delas respondia fica aberta de novo.
- **Mesclar, descartar, publicar e apagar conferem a liberação de novo** logo antes de agir. Se ela sair no meio, nada acontece. O que já tinha
  acontecido fica, e o central recebe uma recusa que diz isso.
- **Rodar `share` sem `--full`** faz o mesmo com as tarefas em acesso total. As de só leitura continuam.
- Isso vale também para o que você escrever na conversa dessas tarefas pela máquina. Para continuar o trabalho por lá, reenvie a tarefa: o reenvio é seu, e
  não do central.

Liberado de novo, o central volta a ver as tarefas, também a que constava como recusada por a liberação ter saído antes da resposta. `av machine leave`
e a entrada em outro central tiram todas as liberações. Um central com outro certificado é outro central, mesmo no endereço de antes: ele não vê as tarefas
que o anterior pediu.

### Manter a máquina disponível

O central só fala com uma máquina ligada, acordada e com o daemon no ar:

- **O daemon sem o app:** rode `av daemon autostart enable` para ele [subir com o computador](../comecar/daemon-e-app.md#subir-sozinho-com-o-computador-av-daemon-autostart).
  No Linux, sem ninguém na sessão, também `loginctl enable-linger`. No [Windows](../comecar/windows.md#subir-sozinho-ao-entrar), ele sobe quando o
  usuário entra, e não antes.
- **O computador acordado:** o agent-vision só segura o sono [enquanto um agent trabalha](../referencia/configuracoes-do-app.md#sono-do-computador).
  Parada, a máquina dorme como sempre e fica sem contato. Para ela receber tarefas a qualquer hora, desligue a suspensão por inatividade nas opções de
  energia do sistema.
## Mandar uma tarefa

Os comandos desta parte rodam no central. A máquina só aceita tarefas nos projetos que alguém liberou nela. Veja quais são, com as
CLIs, as contas, os modelos e os presets que ela tem:

```sh
av remote catalog servidor
```

```text
projeto  7c1e02aa site  conversar, ver o diff, só leitura
cli      Codex  modelos: gpt-5.5
```

Mande o pedido com o nome da máquina, o do projeto e o que o agent pode fazer (`read-only` só lê; `full` edita e roda comandos, e o
projeto precisa liberar):

```sh
av remote run servidor site "Explique como o menu é montado" --autonomy read-only --follow
```

O que você não escolher (CLI, conta, modelo, esforço) sai dos padrões **da máquina**. Com `--worktree`, o agent trabalha numa cópia do
projeto, em uma branch própria, sem mexer na pasta de lá.

Essas tarefas ficam à parte das suas: não aparecem em `av ps`, não ocupam a fila nem os limites deste computador e não entram nos custos
daqui.

## Acompanhar e continuar a conversa

| Comando | O que faz |
| --- | --- |
| `av remote ls` | Lista o que você mandou, com a máquina, o projeto e o estado, e diz quando há uma pergunta aberta. |
| `av remote show <id>` | Mostra a resposta, o motivo de uma recusa, as perguntas abertas e o que ainda espera a máquina. |
| `av remote logs <id> -f` | Mostra a conversa e acompanha o que chega. Continua se a máquina cair e voltar. |
| `av remote send <id> "..."` | Manda outra mensagem. Com o agent trabalhando, ela entra na fila da tarefa. |
| `av remote answer <id> ...` | Responde a uma pergunta do agent. Sem resposta, mostra as que estão abertas. |
| `av remote cancel <id>` | Cancela. |
| `av remote diff <id>` | Mostra o que mudou na worktree. |
| `av remote merge`, `discard`, `publish` | Mesclam ou descartam a worktree, ou publicam o pull request com o login que está na máquina. |
| `av remote rm <id>` | Apaga a tarefa na máquina e, com a confirmação dela, a cópia daqui. |

Conversar, ver o diff, mexer na worktree e publicar dependem do que o projeto liberou. O que a máquina recusa aparece com o motivo dela. Uma
mensagem que chegou no meio de um turno aparece em `show` e em `logs` como `na fila de <máquina>`, até o agent a ler. Uma mensagem
recusada fica em `av remote show` até você a dispensar com `av remote dismiss`.

## Com a máquina fora do ar

Nada vira erro só porque a máquina está desligada:

- **O pedido espera.** Ele aparece como `aguardando a máquina` e sai sozinho, uma vez só, quando ela voltar. Reiniciar o central não o perde.
  Cancelado antes disso, ele nunca sai.
- **Mensagem, resposta, cancelamento e exclusão também esperam**, na ordem em que você os fez.
- **Diff, mesclar, descartar e publicar pedem a máquina ligada**, porque dependem do que está lá agora.
- **A conversa continua legível.** O central guarda uma cópia do estado, da conversa e da resposta final. O estado mostrado é o último que a
  máquina contou, e `confirmado` em `av remote show` diz de quando ele é.

Se a ligação cair bem na hora do envio, o central repete o pedido com a mesma referência, e a máquina reconhece que já o recebeu: a tarefa não
roda duas vezes. Só quando a máquina já não é a mesma (foi removida, entrou com outro convite ou voltou de um backup) é que não dá para saber.
A tarefa fica `sem resposta`, e quem decide é você:

```sh
av remote resolve <id> --resend   # manda de novo, como outra tarefa; se a primeira chegou, são duas
av remote resolve <id> --close    # encerra sem mandar
```

A cópia fica até você apagar a tarefa. Para limitar o espaço dela, defina
[`AV_REMOTE_CACHE_MB`](../referencia/ambiente.md#endereço-armazenamento-e-segurança) no central: o começo das conversas mais antigas, só de tarefas
acabadas, sai primeiro, e a resposta final fica. Apagar uma tarefa na máquina apaga também a cópia.

## Quando a ligação cai

Nada acontece com as tarefas: a máquina termina o que está fazendo e guarda o resultado até o central voltar a pedir. O central passa a mostrar `sem contato desde`, e a máquina tenta de
novo sozinha, com esperas de 1 a 30 segundos, também depois de reiniciar. Rode `av machine status` nela para ver o motivo.

| O que aparece na máquina | O que fazer |
| --- | --- |
| `não deu para alcançar` ou `não respondeu a tempo` | Confira se o central está ligado, o endereço, a porta e o firewall. |
| `não tem o certificado do convite` | Outro programa atende naquele endereço, ou o central criou um certificado novo. Nada foi enviado. Se foi o central, rode `av machine leave` e entre com um convite novo. |
| `peça um convite novo` | A máquina foi removida do central, ou a pasta de dados dela foi copiada de outro lugar. Ela não insiste mais: rode o `join` com um convite novo. |
| `atualize o av do lado mais antigo` | As versões não se entendem. Depois da atualização, a ligação volta sozinha. |
| `está no chaveiro do sistema, que esta sessão não alcança` | O daemon foi aberto de um jeito (SSH, sem sessão gráfica) e o token foi guardado de outro. Se ele [subiu com o computador](../comecar/daemon-e-app.md#subir-sozinho-com-o-computador-av-daemon-autostart) antes do chaveiro, espere: ele tenta de novo a cada 5 minutos. Senão, abra-o pela sua sessão normal, ou rode `av machine leave` e entre com um convite novo. |

## Remover

`av machine remove <nome>` no central tira a máquina: o token dela para de valer e a ligação cai na hora. `av machine leave` na máquina faz
o contrário, e ela continua na lista do central até você a remover lá. Com o chaveiro trancado, o `leave` falha e a ligação continua como
estava: destranque-o e rode de novo.

As tarefas que você mandou a uma máquina removida continuam aqui, só para ler. Os pedidos que ainda não tinham saído são cancelados, e os que
saíram sem resposta ficam à espera da sua decisão. Se ela entrar de novo e ainda reconhecer as tarefas, as cópias voltam a andar.

## Backup, cópia e mudança de pasta

Cada daemon tem uma identidade própria, que o central usa para não confundir duas máquinas.

- **Reiniciar ou atualizar** não muda nada.
- **Restaurar o banco de um backup** mantém a ligação, mas o central sabe que é um estado anterior. Se o restaurado for o **central**,
  confira `av machine list`: uma máquina que você removeu depois do backup volta a valer.
- **Copiar a pasta de dados** para outro computador, ou **mudá-la de lugar**, cria outra identidade. A cópia fica desligada até um convite
  novo, e a original continua como estava. Num central copiado, todas as máquinas precisam de convite.

Há cópias que o daemon não percebe: a pasta inteira restaurada no mesmo lugar, e um container cuja imagem não tem `/etc/machine-id`
(ou tem o mesmo em todos), copiado para o mesmo caminho. Nesses casos, rode `av machine leave` na cópia e entre com um convite novo.

Num **container**, o `/etc/machine-id` costuma vir da imagem. Se ele muda quando você a atualiza, o daemon acha que a pasta foi copiada e pede um
convite novo a cada troca. Para evitar isso, mantenha o mesmo `/etc/machine-id` entre as imagens, com um volume, por exemplo, e um diferente em
cada container.

## Onde ficam os segredos

No chaveiro do sistema. Sem um (Linux sem sessão gráfica, container ou Windows por SSH), ficam num arquivo ao lado do banco, com o nome dele, que
só o seu usuário lê, e `av machine status` avisa. As regras estão em [Segurança](../conceitos/seguranca.md#outras-máquinas); a decisão, em
[ADR 0129](../contribuir/decisoes/0129-a-maquina-liga-para-o-daemon-central.md).
