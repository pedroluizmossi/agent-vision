# 0130. A mensagem guarda o que foi escrito e o que foi junto em partes, com quem pediu

- **Status:** aceita
- **Data:** 2027-01-02
- **Complementa:** [0035](0035-seletor-de-contexto.md), [0068](0068-executar-comando-da-conversa.md) e [0128](0128-o-arroba-cita-issues-prs-e-itens-de-plugin.md)

## Contexto

A mensagem era um texto só. As referências do `@`, o resultado dos comandos, a tela aberta, as regras do planejamento e a pergunta respondida
entravam coladas nele, cada uma com a própria marca. Isso causava quatro problemas:

- cada tela reconhecia as marcas por conta própria, e a que não reconhecia mostrava JSON e etiquetas ao usuário;
- a busca achava texto que ninguém escreveu, e o título de uma conversa podia ser uma marca;
- o texto do agent-vision, de um agent e de um agendamento aparecia como se o usuário o tivesse escrito;
- não dava para saber quanto do uso veio do usuário e quanto veio do trabalho entre agents.

## Decisão

1. **`text` é só o que foi escrito.** O que foi junto fica em `parts`, e quem pediu, em `origin`. Valem para o pedido da tarefa, a fila e o log
   ([formato](../../referencia/websocket.md#partes-da-mensagem)).
2. **Só o core monta o texto que a CLI recebe** (`model::compose`), na hora do envio. O resultado é idêntico ao de antes, conferido por testes
   com os textos por extenso. Só num
   workflow a posição muda: a execução guarda o texto e as partes separados, e o passo que cita a entrada do pedido recebe as partes no fim do pedido dele, e
   não no lugar da citação. Assim elas também viram cartões na conversa do passo, e a busca indexa só o nome.
3. **`Caller` decide quem manda o quê.** O token mestre manda as partes que o usuário anexa. Um plugin manda só a parte `plugin`, e o
   daemon grava o id e o nome do manifesto, não o que veio no corpo. Os outros tokens não mandam partes. Avisos, mensagens de agents e blocos da CLI só o
   agent-vision escreve.
4. **A origem vem de quem chama, nunca do texto.** Sem como saber, ela fica ausente, e a tela diz isso em vez de supor que foi o usuário.
5. **O que já existia é convertido uma vez**, ao abrir o banco, numa transação e depois de uma cópia dele. Uma marca que o conversor não reconhece
   inteira continua como texto: ele prefere deixar a marca a perder conteúdo.
6. **As sessões das CLIs são traduzidas na leitura** (`sessions/said.rs`), porque os arquivos não são nossos. O `origin.kind` do Claude Code e a
   `attribution` do Oh My Pi dizem a origem. O Codex e o Antigravity não a gravam.
7. **O uso guarda a origem de quem abriu o turno.** A hora de sessão com pedidos de mais de uma origem guarda as partes dentro da mesma linha. Assim os
   totais não dependem da divisão ([Uso por origem](../../conceitos/custos-e-limites.md#uso-por-origem)).

## Alternativas descartadas

- **Manter as marcas e ter um leitor comum no app:** a busca, a exportação, a `av` e as notificações continuariam lendo o texto colado.
- **Ler os dois formatos para sempre:** cada tela nova teria de conhecer os dois. A conversão única tira o formato antigo do código das telas.
- **Uma linha de uso por origem:** mudaria a contagem de observações e a duração, e refazer o histórico poderia dobrar uso.
- **Gravar a origem `user` quando ela falta:** o número pareceria certo e estaria errado.

## Consequências

- Voltar a uma versão anterior pede [restaurar a cópia](../release.md#restaurar-o-banco): ela mostraria só o texto escrito, sem as referências.
- A primeira abertura depois da atualização demora mais. Num banco de 1,3 GB, foram 7 segundos, sem contar a cópia.
- O histórico de uso ganha a origem em segundo plano, com o daemon já atendendo. O que não fecha com o que foi gravado fica sem origem.
- O aviso de retomada gravado antes desta versão é lido como do agent-vision, mesmo se foi o usuário que clicou: o banco não distinguia os dois.
- Uma parte nova entra em `MessagePart`, em `compose` e no catálogo do app. Um cliente antigo ignora o tipo que não conhece.
