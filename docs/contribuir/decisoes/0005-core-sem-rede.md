# 0005. O core não tem rede; integrações pelas CLIs `gh`/`az`, sem guardar tokens

- **Estado:** aceita
- **Data:** 2026-11-24 (commits `1c5b1a6`, integrações, e `1b42060`, webhook)

## Contexto

O `av-core` tem o domínio, os adapters, o `Manager` e o banco, e é testado com uma CLI falsa e banco em
memória. Algumas funcionalidades precisam sair da máquina: o webhook de fim de tarefa, o GitHub e o
Azure DevOps, o code-index. Guardar tokens desses serviços no banco do daemon criaria mais um lugar com
credenciais para proteger.

## Decisão

O core não faz requisições de rede. O que precisa de rede fica no daemon (o webhook usa o `reqwest`, a
integração com o code-index fala com o servidor dele) ou é delegado às CLIs que já têm o login do usuário:
`gh` para o GitHub e `az` (com a extensão `azure-devops`) para o Azure DevOps. O daemon não guarda tokens.

## Consequências

- O core segue testável sem rede e sem credenciais.
- As integrações dependem de `gh`/`az` instalados e logados; a aba **Sistema** roda as CLIs para mostrar
  versão e conta.
- O token do code-index vem do `code-index login` (ou das variáveis de ambiente), é lido na hora e nunca
  chega às CLIs dos agents: o daemon repassa as chamadas MCP.
- Quando o core precisa de algo que exigiria rede, ele deixa o dado pronto e o daemon faz a chamada (por
  exemplo, a URL de saúde de um serviço é validada no core e consultada pelo daemon).
- Ver [Segurança](../../conceitos/seguranca.md) e os guias de [integrações](../../guias/integracoes/github.md).
