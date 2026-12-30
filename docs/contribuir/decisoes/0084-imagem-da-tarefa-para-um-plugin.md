# 0084. A ferramenta de um plugin recebe a imagem que o agent escolheu, e não a pasta

- **Estado:** aceita e implementada (completa a [0029](0029-imagens-das-ferramentas.md))
- **Data:** 2026-12-30

## Contexto

O Excalidraw guarda imagens num quadro, mas só o usuário conseguia pôr uma. O plugin roda isolado e não lê a pasta da tarefa. O agent lê,
mas teria de mandar o arquivo inteiro em base64 como argumento, o que custa milhares de tokens e estraga uma imagem grande.

## Decisão

1. **O esquema da ferramenta marca o argumento** com `"x-av-image": true`. O agent manda só o caminho.
2. **O daemon lê o arquivo e entrega o conteúdo** em `context.images`, pelo nome do argumento, junto com o pedido.
3. **Valem as regras das imagens da conversa:** só dentro das pastas da tarefa, sem seguir link nem entrar em `.git`, com o tipo conferido
   pelos bytes. São até 4 imagens por chamada, de 4 MB cada (o teto do próprio Excalidraw).
4. **Não há permissão nova.** O plugin não escolhe nem descobre arquivos: recebe o que o agent quis mandar, como já recebe qualquer texto.

## Consequências

- A mensagem de uma chamada com imagem passa de 1 MiB. Esse teto é o do que o plugin manda ao daemon; no outro sentido os SDKs leem a linha
  inteira.
- Um passo de workflow não tem pasta de tarefa: a chamada segue sem a imagem, e a ferramenta precisa dizer que ela não chegou.
- Um plugin com rede pode enviar a imagem que recebeu. É o mesmo cuidado de qualquer texto que o agent passa a ele.

## Alternativas

- **Um pedido `task/read` do plugin ao daemon.** Quem escolheria o arquivo seria o plugin, e isso pediria uma permissão por pasta.
- **Montar a pasta da tarefa no sandbox, só para leitura.** Daria ao plugin o código inteiro para ele usar uma imagem.
