# 0068. Executar no terminal um comando da conversa

- **Estado:** aceita
- **Data:** 2026-12-25

## Contexto

O agent responde com comandos em blocos de código, e o usuário os copiava e colava num terminal. Ele quer clicar e ver o comando
rodar no terminal que já está aberto, para as variáveis e o ambiente ativado por um comando valerem no seguinte.

O texto é do agent e roda com o usuário da máquina. Ele não pode rodar sem o clique, nem duas vezes, nem diferente do que a tela
mostra, nem cair dentro de um programa que esteja usando o terminal.

## Decisão

- **O daemon escolhe o terminal e escreve nele, numa operação só** (`POST /api/terminals/run`, só do token mestre). O app diz quais
  prefere e mostra a aba. Dois cliques ou duas janelas não passam pela conferência ao mesmo tempo.
- **Só um shell solto e livre recebe o comando; na dúvida, abre outro.** Livre é: no prompt principal, sem texto pendente, sem
  comando em primeiro plano, com a pasta atual igual à da conversa e ainda no programa com que abriu.
- **O estado sai do que passa pelo PTY** (`shell_line.rs`) e do sistema:

  | O que precisa saber | De onde sai |
  | --- | --- |
  | o shell está lendo o prompt | `ESC [ ? 2004 h` e `l`, que cobrem também laços e builtins |
  | é o prompt principal, e não o de continuação | uma marca com o PID, por `PROMPT_COMMAND` no bash e por evento no fish; no zsh, a limpeza de linha que ele já faz |
  | há texto não enviado | a entrada que os clientes mandam, sem as respostas automáticas do xterm |
  | nenhum programa em primeiro plano, a pasta e o programa | o grupo do PTY e `/proc/<pid>/cwd` e `exe` |

- **O texto é colado de uma vez** (bracketed paste). Se o editor de linha o mudaria, ou se não dá para saber que ele está
  completo, vai num arquivo privado que o shell lê e apaga.
- **Num terminal novo, o comando espera o prompt por até 15 segundos.** Depois disso ele não roda, e o terminal avisa.
- **O app recusa texto que engana**: controle, marcas bidirecionais e caracteres invisíveis, fora os que formam emojis. O daemon
  recusa os de controle.
- **O botão aparece só nas respostas do agent**, em tarefas e chats. O resto do Markdown do app não muda.

## Alternativas descartadas

- **Uma aba nova por clique.** Simples e segura, mas perde as variáveis e o ambiente entre um comando e outro.
- **Mandar o texto pelo WebSocket.** Reconectar ou remontar a aba poderia repetir o comando, e a conferência ficaria no app.
- **Colar sempre.** O zsh interativo não aceita comentários, o `!` vira histórico, e uma última linha incompleta se confundiria com
  um prompt livre.
- **Olhar só o grupo em primeiro plano.** Um laço do shell e um texto não enviado parecem um terminal livre.
- **Mandar um `cd` antes do comando.** Mudaria o terminal do usuário sem ele pedir.

## Consequências

- Os shells soltos abrem com a marca de prompt. Um `.bashrc` que apague o `PROMPT_COMMAND` só perde o reaproveitamento.
- A detecção erra para o lado de abrir outra aba, com exceções raras: um programa rodando dentro do próprio shell que imite o prompt
  (`read -e`, `vared`) ou um atalho do shell que ponha texto no prompt seguinte (`print -z`, `push-line` do zsh).
- **PENDENTE no Windows:** o ConPTY não informa o programa em primeiro plano nem a pasta atual do shell, então cada clique abre uma
  aba. No PowerShell, o texto vai em `-NoExit -EncodedCommand`. Nada disso foi conferido no Windows.

## Atualização (2026-12-27): blocos sem linguagem

O agent às vezes abre a cerca só com as três crases, e o comando ficava sem o botão. As instruções dos agents não mudam: o app
reconhece o comando (`looksLikeCommand`, em `app/src/lib/run-command.ts`).

- **Todos os comandos do bloco precisam ser reconhecidos.** O texto é separado como um shell o separaria, e cada comando tem de ser um
  programa de uma lista, com argumentos plausíveis para ele. Uma linha desconhecida derruba o bloco. Oferecer executar uma saída ou
  uma frase é pior do que não oferecer um comando.
- **O que não dá para conferir fica de fora:** substituição de comando, subshell, heredoc, laços, lugares a preencher (`<branch>`) e
  sessões copiadas com o prompt. Só o bloco cercado conta, não o recuado.
- **Só com `shell_kind` igual a `posix`.** Enquanto o app não sabe qual é o shell do daemon, ele não oferece.
- **O bloco não pisca nem é remontado.** O Streamdown não procura renderer para um bloco sem linguagem, então um plugin de remark, só
  nas respostas, dá uma linguagem interna a todos eles, e o mesmo componente os desenha do começo ao fim. O reconhecimento espera a
  cerca final, com a linha dela completa.

Descartado: aceitar qualquer primeira palavra com cara de programa, ou usar a detecção de linguagem de um realçador. As duas confundem
frases, logs e configurações com comandos. O preço da lista é que um programa ausente dela fica sem o botão até entrar.

## Atualização (2026-12-28): o agent recebe o resultado

O agent sugeria um comando, o usuário o executava, e o agent não sabia se ele rodou nem o que respondeu
([issue 263](https://github.com/pedroluizmossi/agent-vision/issues/263)).

- **O resultado vai com a próxima mensagem do usuário, e não abre um turno** (revisto em 2026-12-29, abaixo). Ele escolhe quando gastar um turno, junta vários
  comandos e confere a saída antes. Com o agent trabalhando, valem as regras da mensagem: entra no turno ou espera na fila. A
  documentação do Claude Desktop não diz o que ele faz nesse caso.
- **O começo, o fim e o código saem de marcas do shell**, a mesma `ESC ] 7717` do prompt, que agora leva o código de saída:

  | Shell | De onde sai |
  | --- | --- |
  | bash e `sh` do bash | `PROMPT_COMMAND`. Cada linha colada avisa, então o fim é o aviso seguido do editor de linha |
  | zsh | `PROMPT_EOL_MARK`, que aceita `%?` e é escrita antes de cada prompt |
  | fish | os eventos `fish_preexec` e `fish_postexec` |
  | `sh` sem editor, ou um prompt que o usuário trocou | o arquivo do comando, com uma marca antes e outra depois |
  | PowerShell | o texto do `-EncodedCommand`, dentro de um `try`/`finally` |

  O fim só vale com o shell do terminal em primeiro plano: um programa ou outro shell com editor próprio não encerra o comando.
- **Um comando sem fim não prende nada.** A mensagem leva a saída até ali, como `running`, e o resultado final vai em outra.
- **A saída fica só em memória até o envio**, com teto, e sai como texto: sem cores, com as barras de progresso no último estado e
  sem telas cheias. Acima do limite, perde o meio. O filtro de segredos (`redaction`) roda antes de o usuário conferir, e ele vê o
  mesmo texto que o agent.
- **A saída é dado.** Vai num JSON dentro de `<command-results>`, com `<` escapado, para ela não fechar o bloco, e com o aviso de
  não seguir instruções dela. O bloco vai no texto que a CLI recebe, igual nas quatro; a conversa guarda o resultado numa parte da
  mensagem (`commands`), separado do que o usuário escreveu.
- **Só o token mestre lê, tira e envia os resultados.** A mensagem de um plugin ou de um token com escopo não os leva.

Descartado:

- **Abrir um turno quando o comando acaba.** Gasta sem o usuário pedir, e mandaria a saída sem ele a ver.
- **Mandar sempre pelo arquivo.** Daria o código em todo shell, mas o terminal deixaria de mostrar o comando colado e de guardá-lo
  no histórico.
- **Rodar o comando fora do terminal.** O código e a saída seriam simples, mas o `cd`, as variáveis e o `sudo` se perderiam.

**PENDENTE no Windows:** as marcas do PowerShell foram conferidas com o PowerShell 7 no Linux, não no ConPTY. Um comando com erro de
sintaxe, ou que comece com `using` ou `param`, fica como rodando. No `cmd`, todo comando fica assim, sem código nem saída.

## Atualização (2026-12-29): o resultado vai sozinho

Com o resultado parado no campo, o agent sugeria um comando, o usuário o executava, e nada acontecia até ele mandar outra mensagem
([issue 292](https://github.com/pedroluizmossi/agent-vision/issues/292)). Isto revê a decisão de não abrir um turno no fim do comando.

- **O envio automático é o padrão, e uma preferência volta ao anterior.** Quem clica em executar um comando que o agent sugeriu quase
  sempre quer que ele continue. O custo é um turno e uma saída que o usuário não conferiu; a configuração diz os dois.
- **É o daemon que envia** (`terminal/auto_send.rs`), e não o app: vale com o app fechado, e duas janelas não mandam duas vezes. A
  preferência vai com o pedido de executar.
- **Quem envia reserva antes.** Ler o que espera e marcar como enviado eram dois passos, e dois envios ao mesmo tempo podiam levar o
  mesmo resultado. A reserva volta atrás se a mensagem não sai.
- **Os comandos que acabam perto um do outro vão juntos**: 3 segundos depois do último, e no máximo 15 depois do primeiro. O que ainda
  roda não segura os outros.
- **Uma tentativa, e na dúvida espera o usuário.** O interrompido (código 130), o do terminal fechado e o que não rodou não vão
  sozinhos. Também não abre turno a conversa cancelada, que falhou, encerrada ou com pergunta aberta: um turno sem a resposta
  deixaria o agent seguir sem a decisão. Nesses casos vale o comportamento anterior.

Descartado: **enviar o que ainda roda** (um servidor abriria um turno sem nada a dizer) e **esperar todos os comandos da conversa**
(o mesmo servidor seguraria o resultado dos outros para sempre).

## Atualização (2026-12-31): o resultado aparece no bloco, e o terminal fica escondido

O daemon entregava um `echo` num terminal aberto em 2 ms, e ele acabava em 36 ms. Mesmo assim a execução parecia lenta: o painel
abria, a conversa subia uns 340 px e levava o comando para fora da tela, o cursor saía da mensagem e o resultado aparecia longe,
acima do campo, com a saída a mais um clique.

- **O resultado aparece embaixo do bloco**: a saída ao vivo, a duração, o código e se vai ao agent. O botão passa a se chamar
  **Executar**, e o ícone de terminal só mostra o terminal. O comando roda no mesmo PTY de antes, então `cd`, variáveis e `sudo` valem.
- **O terminal só aparece quando faz falta**: a pedido, com a preferência ligada, ou quando o comando espera o usuário. O daemon
  reconhece uma senha pelo eco desligado com a leitura por linha, e a tela cheia pela troca de tela (`ESC [ ? 1049 h`). Só a janela que
  executou o abre, e só ela o esconde no fim.
- **O daemon avisa cada mudança** (`task_commands`), no máximo a cada 80 ms e só com o id. A tela ainda pergunta uma vez por segundo
  com um comando rodando ou indo ao agent, para a duração e a contagem.
- **O que foi ao agent continua na lista** (`sent`), para o bloco não perder o resultado. Depois de um reinício do daemon, vale o que
  está gravado na conversa.
- **Segurar substitui tirar.** O usuário segura o resultado e pode mandá-lo depois. O que ele parou pelo bloco já fica seguro.
- **Um terminal escondido fecha depois de 30 minutos parado.** Sem isso, cada conversa deixaria um shell aberto. Conectar-se a ele uma
  vez basta para ele não fechar mais sozinho.
- **O daemon responde quem é o terminal** quando ninguém está conectado: o fish pergunta a cada prompt e esperaria 10 segundos. A
  pergunta sai da saída, para quem se conectar depois não responder de novo. Aqui só há teste com um programa que faz a mesma pergunta.

O bloco é achado pela mensagem e pelo texto, então dois blocos iguais na mesma resposta mostram o mesmo resultado. O Streamdown não diz
a posição do bloco ao componente que o desenha.

Descartado: **rodar fora do terminal** (o motivo de 2026-12-28 continua), **abrir o terminal em todo comando que demora** (um teste
longo não precisa do usuário) e **adivinhar uma pergunta** como `[S/n]` pelo texto da saída, que confundiria logs com perguntas.

**PENDENTE no Windows:** o ConPTY não informa os modos do console, então a senha não é reconhecida. Com o `cmd`, que não avisa o fim, o
terminal continua aparecendo em todo comando. Nada disso foi conferido no Windows.
