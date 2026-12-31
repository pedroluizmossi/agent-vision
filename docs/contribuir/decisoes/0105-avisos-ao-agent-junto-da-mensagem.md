# 0105. O que mudou em volta da conversa vai junto da mensagem do usuário

- **Status:** aceita
- **Data:** 2026-12-31

## Contexto

Entre uma mensagem e outra, o mundo em volta da conversa muda e o agent não fica sabendo. O usuário mescla o pull request, e o agent continua
fazendo commits numa branch que não vai a lugar nenhum. Alguém troca a branch da pasta, e ele edita com base no que leu antes. Outra tarefa
trabalha na mesma pasta, e ele desfaz mudanças que não reconhece. O daemon cai, e o servidor que ele tinha subido segue de pé, ocupando a
porta. Um servidor MCP não abre, e ele procura uma ferramenta que não existe.

O daemon já sabe de tudo isso, ou pode saber sem perguntar a ninguém.

## Decisão

- **O aviso vai com a próxima mensagem do usuário, depois do texto dele, e nunca abre um turno.** Um turno custa, e nenhum desses fatos pede ação
  antes de o usuário voltar.
- **Só numa mensagem que abre uma resposta.** A que entra no meio do turno, o comando de barra (que tomaria o texto como argumento) e o turno
  que o próprio daemon abre ficam sem avisos.
- **Cada fato é dito uma vez.** A tarefa guarda o que já foi avisado (`Task.marks`), e o aviso só volta se a situação mudar de novo. Voltar a
  conversa a uma mensagem anterior apaga essa lista, porque o aviso saiu do contexto do agent.
- **Dito é o que chegou.** Se a CLI não abre ou a mensagem é cancelada antes, o aviso vai na seguinte. Num turno sem avisos, a troca de branch
  que o usuário fez antes dele continua por contar; a que o agent fez durante o turno, não.
- **O usuário vê o que o agent recebeu.** O evento `turn_notes` guarda os fatos, não o texto. O app os mostra numa linha discreta, no idioma
  dele, e a mensagem do usuário aparece como ele a escreveu.
- **O daemon só lê.** A branch sai do git local. O estado do pull request sai do que a vigia dos vínculos já gravou
  ([0069](0069-prs-e-issues-da-conversa.md)), sem outra consulta ao provedor na hora da mensagem.
- **O texto conta o fato e o cuidado, sem mandar fazer.** Nenhum aviso manda abrir pull request, trocar de branch ou encerrar um processo. Nomes
  de branch, de tarefa e de servidor vêm de fora e entram como dado: numa linha só, sem crase e com tamanho limitado.
- **Uma opção só para todos**, ligada por padrão, em **Configurações → Conversa**.

## Alternativas

- **Abrir um turno na hora do fato**, como fazem as esperas ([0079](0079-esperas-por-tarefas-de-fora.md)). Ali o agent pediu para ser avisado.
  Aqui, gastaria o plano do usuário sem ninguém pedir.
- **Pôr os fatos no texto de sistema.** Ele é lido ao abrir o processo, e a [sessão viva](0028-sessao-viva-do-claude-code.md) fica aberta entre
  os turnos. Mudá-lo também perderia o cache da conversa.
- **Uma opção por aviso.** Cinco chaves para decidir algo que quase ninguém quer separar.

## Consequências

- Um aviso novo é um caso a mais em `TurnNote`, com o texto do agent no core e o do usuário no app.
- O aviso de MCP depende de a CLI dizer o estado dos servidores, o que o Oh My Pi não faz
  ([matriz](../../referencia/paridade-entre-clis.md)). Um servidor que só pede login não conta como falha.
- Uma tarefa aberta no terminal não recebe avisos: quem manda a mensagem ali é a CLI.
- O aviso de comandos depois de uma queda diz que eles **podem** seguir vivos. O daemon não confere, porque perdeu a ligação com eles.
