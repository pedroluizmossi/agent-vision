# 0071. Integrações como provedores: o core define a capacidade, o plugin atende

- **Estado:** aceita (altera a [0011](0011-plugins-fora-do-processo-e-identidades.md) para os plugins que vêm com o app e a
  [0038](0038-pull-request-da-tarefa.md) e a [0069](0069-prs-e-issues-da-conversa.md) no que era só do GitHub)
- **Data:** 2026-12-25. A [0081](0081-avisos-modelos-e-eventos-em-plugins.md) acrescenta a capacidade `models`, e o Azure DevOps passa a atender
  `pulls`, `links` e `repo_status`

## Contexto

GitHub e Azure DevOps eram embutidos no core: um `enum` com os dois, a chamada de `gh` e `az` em quatro módulos e o nome deles nas
rotas, no banco e nas telas. O plugin só podia ser uma fonte de itens, e com menos do que as embutidas: sem colunas, sem imagens,
sem filtros e fora da vigia. Pull request, CI, estado do repositório, vínculos e login do clone só existiam para o GitHub.

Ligar e desligar cada integração com um pacote que só serve de chave (a proposta do #118) não resolveria: o serviço continuaria
escrito no core, e um GitLab ou um Jira não teria onde entrar.

## Decisão

1. **O core define capacidades** (`work_items`, `pulls`, `repo_status`, `links`, `git_auth`, `account`) e fica com as regras, o
   banco, os avisos e as confirmações. **Quem fala com o serviço é um plugin**, o provedor, pelo
   [contrato](../../referencia/provedores.md). O core tem uma porta só (`providers::ProviderHost`), que o daemon atende.
2. **Telas, rotas e vigias perguntam pela capacidade**, nunca pelo nome do serviço. Cada projeto pode ter o código num provedor e
   os itens em outro.
3. **O endereço é declarado, não programado.** O manifesto traz as regras que reconhecem um remote do git, o link de um pull request
   e o lugar de um item. Elas valem com o plugin desligado: o que já foi vinculado continua sendo do mesmo lugar.
4. **O plugin não recebe o login.** Ele pede a requisição HTTPS e o daemon põe a credencial, só nos domínios liberados. O conteúdo dos
   arquivos de um pull request vai por referência e também não passa por ele.
5. **GitHub e Azure DevOps são plugins compilados com o app** (`crates/official-plugins`), que falam o mesmo protocolo por um canal em
   memória. O crate não depende do core nem do daemon: o compilador garante que eles só usam o que qualquer plugin tem.
6. **O que vem com o app é confiável e já vem ligado.** Não pede aprovação, sandbox, Python nem Node. O sandbox existe para código de
   fora; estes plugins têm a mesma origem do daemon.

## Alternativas

- **Pacote em Python, como o ai-memory.** Quem usa Windows ou Linux sem bubblewrap perderia o GitHub ao atualizar, e o app passaria a
  depender do Python da máquina.
- **Um executável por plugin, ao lado do app.** Mudaria o empacotamento em três formatos e a atualização, para isolar código do
  próprio app.
- **O daemon rodar `gh` e `az` a pedido do plugin.** Os dois abrem extensões, apelidos e arquivos locais: liberar a CLI a um plugin de
  fora seria sair do sandbox.
- **Entregar o token ao plugin.** Já dá para fazer com `credentials`, mas o token do `az` vence em uma hora, e um plugin de fora
  poderia guardá-lo.

## Consequências

- Um provedor novo não muda o core: um manifesto com `[provides]` e os métodos das capacidades dele.
- O `gh` e o `az` são só a fonte do login. A extensão `azure-devops` do `az` não é mais usada, e o token pessoal que o
  `az devops login` guarda no chaveiro não é lido: use `az login` ou a variável `AZURE_DEVOPS_EXT_PAT`.
- O login de um oficial tem mais de uma fonte (o token pessoal, o tenant padrão do `az` e os outros tenants). O daemon tenta a
  seguinte quando o serviço recusa uma, e lembra a que serviu para cada organização.
- A configuração antiga (`integrations`) passa para a dos plugins na primeira subida. `/api/integrations` deixa de existir.
- A aparência de uma fonte de itens também é declarada (`[provides.work_items.appearance]`): ícone e cor saem de conjuntos fechados, para
  o contraste valer em todos os temas, e os textos vêm em inglês e português. O app não tem lista de fontes por nome.
- Capacidade nova entra em `providers::Capability`, no contrato e na tela que a usa.
