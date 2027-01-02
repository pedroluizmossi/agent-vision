# 0128. O `@` cita issues, pull requests e itens de plugins

- **Estado:** proposta, com a implementação na mesma mudança
- **Data:** 2027-01-02

## Contexto

O `@` do campo da conversa já cita arquivos, o estado do Git, tarefas e conversas ([0035](0035-seletor-de-contexto.md)). O que mais se cola à mão numa
conversa mora fora do app: a issue, o pull request com o CI que falhou, a página de decisão. Os plugins do GitHub e do Azure DevOps já sabem ler os
dois primeiros, e as telas de Work Items e de entrega já os usam.

## Decisão

1. **`@` dá contexto, e `/` faz algo.** Citar uma issue junta o texto dela à mensagem. Nada é mudado no serviço, e nenhuma tarefa é ligada a ela.
2. **Issues e pull requests saem das capacidades que existem** (`work_items` e `pulls`), sem `if` por serviço. O número inteiro acha também o que já
   fechou, que a lista não traz.
3. **Um plugin acrescenta itens com a capacidade `context_items`:** `context/list` para a busca e `context/get` para o texto. Cada plugin tem o
   próprio grupo no menu.
4. **O texto é lido no envio**, como o das outras referências, e a prévia mostra o mesmo texto. Vai como dado, sem segredos, com até 8.000
   caracteres.
5. **Uma fonte fora do ar não atrapalha as outras** no menu. No envio, a referência que não pôde ser lida impede a mensagem de sair, e o texto fica
   no campo: mandar sem ela mudaria o pedido sem avisar.
6. **Só o token mestre** alcança as rotas: a leitura usa o login do usuário no serviço.

## Alternativas descartadas

- **Mandar só o endereço:** o agent nem sempre tem rede ou login, e em somente leitura não roda a CLI do serviço.
- **Ligar a issue à tarefa ao citá-la:** a ligação muda o quadro e o texto do pull request. Quem quer isso delega a partir da issue.
- **Os itens de plugin como ferramentas MCP:** a ferramenta é do agent, que decide se a chama. Aqui quem escolhe é a pessoa.

## Consequências

- Abrir o menu consulta os serviços. As respostas valem por um minuto, e a busca espera o usuário parar de digitar.
- O plugin com `context_items` recebe o que se digita no `@` e o caminho do projeto.
- O manifesto recusa uma capacidade desconhecida: um plugin com `context_items` não abre numa versão anterior.
