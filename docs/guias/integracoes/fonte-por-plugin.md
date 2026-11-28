# Fonte por plugin

Um [plugin](../plugins.md) pode ser uma fonte de work items, ao lado do GitHub e do Azure DevOps: um Jira,
um quadro interno, uma planilha. Ele aparece na janela **Work items**, no Delegar e no board ao lado do
quadro como mais uma fonte, com o nome que o manifesto dá.

## Como liga

- O manifesto declara `[contributes] work_items = { label = "Jira" }`. O id da fonte é o id do plugin.
- A fonte vale para **todo projeto cadastrado** enquanto o plugin está ligado, aprovado e não bloqueado;
  o plugin decide o que devolver para cada projeto (recebe id, pasta e nome dele em cada pedido).
  Desligado, sem aprovação ou sem sandbox, a fonte some da lista.
- Não há formulário em **Configurações → Integrações**: o que a fonte precisa (servidor, projeto, filtro)
  fica na configuração do próprio plugin, na seção **Plugins**. Credencial não entra ali (a configuração
  não aceita campo secreto); o plugin usa o login de uma CLI, como as integrações embutidas.
- O plugin sobe sob demanda, no primeiro pedido, e para depois de 10 minutos sem uso. Cada pedido tem 30 s.

## O que funciona

Tudo o que as fontes embutidas fazem: listar (até 50 itens, guardados por um minuto), buscar, abrir o
detalhe, delegar a partir do item, comentar o resultado de uma tarefa e
[mudar o estado](github.md#mudar-o-estado-do-item). Os filtros **Atribuídos a mim** e **Sprint atual** são
das embutidas e não chegam ao plugin. O id do item é texto (`PROJ-12`, `org/repo#3`), não só número.

## O que o daemon confere

O que o plugin devolve é conteúdo não confiável (vai para a tela e para o prompt dos agents): só os campos
conhecidos passam, com tamanho limitado, o link só se for `https://`, e um item fora do formato é
descartado com um aviso no log do plugin. Os limites estão em
[Plugins: manifesto e protocolo](../../referencia/plugins.md#fonte-de-work-items).

A contribuição só vale para o daemon perguntar ao plugin. Para ler ou mudar itens de **outras** fontes, o
plugin usa a API com os escopos `work_items:*` que você aprovou, como qualquer rota.
