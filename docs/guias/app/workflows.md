---
id: workflows
title_en: Workflows
category: automation
order: 15
icon: Workflow
routes: ["/workflows", "/workflows/$name"]
keywords: ["workflow", "fluxo", "processo", "passos", "automação", "confirmação", "steps", "pipeline"]
---

# Workflows

Abra **Workflows → Novo workflow** para montar uma sequência que você pretende repetir.
Por exemplo, um agent propõe uma mudança, você aprova e outro agent aplica a mudança numa cópia
isolada. Um passo também pode chamar uma ferramenta de plugin.

Use um workflow quando os passos são sempre os mesmos. Quando o caminho depende do pedido, a
[orquestração](../orquestracao.md) deixa um agent planejar e dividir o trabalho.

## Criar

Em **Workflows**, no cabeçalho, clique em **Novo workflow** e escolha por onde começar:

| Modelo | O que faz |
| --- | --- |
| **Novo workflow** | um passo que só lê o projeto, para você completar |
| **Propor, confirmar e aplicar** | um agent propõe, você confirma e outro passo aplica numa cópia isolada |
| **Implementar, revisar e corrigir** | um agent implementa, outro revisa o diff e um último corrige, só se houver problema |
| **Orquestração rápida**, **padrão** e **rigorosa** | um modelo forte divide o trabalho, você confere, cada parte vai para o modelo que dá conta e um passo junta tudo; mudam as revisões. São as [receitas do Orquestrar](assistente.md#seguir-uma-receita) |
| **Duas leituras em paralelo** | dois modelos analisam a mesma questão sem ver um ao outro, e um terceiro junta |
| **Revisar as mudanças** | um agent lê o que ainda não foi commitado e aponta problemas |

O modelo vira um arquivo seu. Mudar um não muda o outro.

## Editar

O editor tem duas visões do mesmo texto: **Desenho**, com um cartão por passo, e **YAML**. Clique num passo para mudar os
campos dele; clique no fundo para mudar o que vale para o workflow inteiro (nome, prazo e entradas).

- **Quem faz:** um [nível de modelo](../niveis-de-modelo.md) (Leve, Médio ou Forte), uma CLI com modelo e esforço, ou um
  [preset](../presets-e-modelos.md).
- **Acesso:** **Somente leitura** ou **Acesso total**, os dois níveis de [autonomia](../../referencia/autonomia.md).
- **Onde trabalha:** seguir o passo anterior, uma nova cópia isolada ou a pasta do projeto. Veja como o trabalho passa de
  um passo ao outro em [Worktrees](../../conceitos/worktrees.md#passos-de-workflow).
- **O que fazer:** o pedido. **Inserir** põe no cursor uma entrada ou a resposta de um passo anterior.
- **Roda depois de:** sem mudar nada, cada passo espera o anterior. Passos que não esperam um pelo outro rodam ao mesmo
  tempo.
- **Quem revisa:** ninguém, só você, ou outro agent. Com outro agent, os problemas voltam a quem fez até a revisão aprovar;
  se não se resolver, a decisão é sua. **Se aprovar** diz se o passo segue sozinho ou espera você.
- **Condições e mais:** rodar só se algo for verdade, repetir para cada item de uma lista e o que fazer se falhar. No laço, cada
  item pode ter um nome e [esperar outros](../../referencia/workflows.md#itens-que-esperam-outros).

As **entradas** são o que o workflow pergunta ao rodar. Os problemas aparecem embaixo enquanto você edita, com a linha e
como consertar. Dá para salvar um workflow com erro, mas ele só roda sem nenhum. `Ctrl+S` salva.

O que não tem campo no desenho, como o formato exato de um JSON, se escreve no YAML:
[formato dos workflows](../../referencia/workflows.md).

## Rodar e acompanhar

**Rodar** pede o projeto e as entradas e abre a execução. Com **Anexar arquivos**, um print ou documento vai com o pedido de cada
passo de agent. A aba **Execuções** mostra cada passo ao vivo, com o estado, o tempo, o gasto, a resposta e o link da tarefa. O gasto
soma quem fez, quem revisou e as novas tentativas. No alto fica o total da execução. Cada passo de agent é uma tarefa comum: aparece no quadro e no uso, e a tarefa tem um
selo que volta para a execução.

Quando chega numa **confirmação**, a execução para e o workflow entra no **Aguardando você**, no cabeçalho. Leia a
resposta que o passo revisa e escolha:

- **Aprovar:** segue para o próximo passo.
- **Refazer:** escreva o que mudar. O agent recebe a resposta anterior e o seu comentário, e a pergunta volta depois.
- **Rejeitar e parar:** a execução termina ali.

Quando a resposta é uma divisão do trabalho, como nas receitas, ela aparece em cartões, um por parte: o que fazer, o nível do modelo
e de quem a parte depende. **Mudar** edita uma parte e a lixeira a tira. Quem esperava pela parte tirada deixa de esperar.
**Aprovar com as minhas mudanças** segue com a sua versão, sem gastar outra rodada do agent.

Um passo com revisão pode perguntar do mesmo jeito, também para um item só de um laço. Aí **Refazer** manda o seu comentário à
mesma conversa de quem fez, e os outros itens seguem enquanto você decide. **Abrir a revisão** leva à conversa de quem revisou.
O que você escrever direto na conversa de quem fez também chega a quem revisa.

Se um agent terminar com uma pergunta, a execução mostra **Espera você**, e **Responder** leva à conversa dele.

O tempo parado não conta no prazo. Se os passos trabalharam numa cópia isolada, a execução termina com **Revisar e
mesclar**: o projeto só muda depois disso.

**Cancelar execução** para os passos em andamento. **Retomar** começa uma execução nova, que aproveita os passos (e, num laço,
os itens) que terminaram bem. Também serve para a que chegou ao fim sem uma parte: só ela roda de novo, em cima do trabalho que
já estava junto.

**Rodar de novo** começa do zero, com o texto atual do workflow. O formulário já vem com o projeto, as entradas, as referências do
`@` e os arquivos da execução anterior.

Na lateral, as tarefas de uma execução ficam numa linha só, com o começo do pedido. Clicar nela abre a execução, e a linha de
baixo mostra as tarefas.

No terminal, `av workflow run revisar alvo=main -w` roda e acompanha, e `av workflow show <id>` mostra os passos
([CLI](../cli.md#workflows)). O [Assistente](assistente.md#serviços-workflows-e-agendamentos) também roda um workflow a pedido.

## Rodar sozinho

- **Numa hora marcada:** crie um [agendamento](agendamentos.md) com **Um workflow** e preencha as entradas.
- **Quando algo acontece:** num [bot](bots.md#eventos), o gatilho pode **Rodar um workflow** no lugar de pedir ao bot.

Se um passo pedir a sua aprovação, a execução espera no **Aguardando você**. A execução diz quem a abriu.

## Rodar de uma conversa

Com `command:` no YAML, o workflow vira um [comando da conversa](chat.md#comandos-do-agent-vision), como `/av:traduzir`. Ele recebe o que você escrever
depois do comando e, se pedir, o fim da conversa. Veja o [campo `command`](../../referencia/workflows.md#comando-da-conversa).

## Usar um plugin num passo

Acrescente um passo **Ferramenta de plugin** e escolha a ferramenta. O editor mostra um campo para cada argumento que ela
descreve. As dos [plugins que vêm com o app](../plugins.md#os-que-já-vêm-com-o-app) já estão liberadas: `github__comment` comenta numa
issue do projeto, por exemplo, sem gastar um agent. A de um plugin de fora só aparece se ele estiver ligado e puder ser usado sem
preset ([extensões](../../referencia/extensoes.md)); se não puder, o editor diz o motivo.

Um plugin também pode rodar e acompanhar workflows pela API, com os escopos `workflows:read` e `workflows:run`. Ele não
grava um workflow nem responde uma confirmação.

## Por dentro

**O que acontece se eu editar um workflow que está rodando?** Nada com a execução: ela guarda uma cópia do texto que
rodou, e a retomada usa a mesma cópia. A próxima execução já usa o texto novo.

**E se eu editar o arquivo por fora?** Os arquivos ficam na pasta `workflows`, ao lado do
[banco](../../conceitos/armazenamento.md). Se ele mudar com o editor aberto, salvar avisa antes de gravar por cima.

**Um workflow dentro do repositório roda?** Não. Só roda o que está na sua biblioteca, porque um agent pode escrever no
repositório.
