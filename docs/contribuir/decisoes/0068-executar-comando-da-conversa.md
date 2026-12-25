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
