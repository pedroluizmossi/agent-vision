---
id: assistente
title_en: Assistant
category: conversations
order: 15
icon: Sparkles
keywords: ["@assistente", "orquestrador", "cadastrar projeto", "delegar", "nível", "aprovar", "assistant", "orchestrator", "approve"]
---

# Assistente

O assistente é o agent que cuida do próprio agent-vision para você: vê os projetos, os agents e as tarefas,
cadastra um projeto e delega trabalho a outros agents. No nível total ele também executa direto: roda comandos e
edita arquivos pela própria CLI, e delega o que é longo, paralelo ou merece revisão numa worktree. As decisões estão no
[ADR 0039](../../contribuir/decisoes/0039-assistente-que-controla-o-agent-vision.md).

## Onde começa

No [chat](chat.md) novo, escolha **Assistente (sem projeto)** em **Onde o chat roda**. Sem nenhum projeto
cadastrado, o chat já abre com ele. **Quem responde** continua sendo a CLI que você escolher ali.

A conversa é um chat comum (custo, sessão viva, fila e continuação como os outros), numa pasta vazia do daemon
(`assistant`, ao lado do banco). O que a torna a conversa do assistente é uma marca que só o app grava: copiar o
preset **Assistente** para outra tarefa, ou ser subtarefa da conversa, não dá as ferramentas dele. Só o app
(o token mestre) fala com ela: um token com escopo ou um plugin não manda mensagem nem a reenvia.

## De dentro de outra conversa

Em qualquer conversa ou tarefa de um projeto cadastrado, comece a mensagem com `@assistente` (ou `@assistant`):

```
@assistente delegue a correção do login ao Implementador e me avise quando terminar
```

O assistente abre a conversa dele como subtarefa daquela, e a resposta volta para ela como entrega, como no
[`@bot`](bots.md). O agent da conversa recebe o resultado como texto; ele não ganha as ferramentas do assistente
e não tem como chamá-lo: só a sua mensagem chama.

Chamado assim, **ele só muda o projeto daquela conversa** sem perguntar: delega ali e fala com as tarefas dali.
Ler continua livre. O que sai desse alcance pede o seu clique em qualquer nível: delegar ou mandar mensagem em
outro projeto, cadastrar um projeto, criar um espaço de trabalho ou um agent (que valem para todos). Esses
pedidos aparecem em **Mudanças do assistente** na própria conversa de onde você chamou.

Um bot chamado "assistente" vem antes: aí `@assistente` pede ao bot.

## O que ele faz

| Ferramenta | O que faz | Quando executa |
|---|---|---|
| `projects`, `workspaces`, `presets` | Lista os projetos, os espaços de trabalho e os agents | sempre |
| `tasks`, `task`, `task_wait` | Lista as tarefas (também as que ele delegou), abre uma e espera terminar | sempre |
| `list_services`, `bots`, `schedules` | Lista os serviços cadastrados, os bots e os agendamentos | sempre |
| `integrations` | Mostra as integrações de itens de trabalho: o que está configurado e se o `gh` e o `az` estão instalados | sempre |
| `work_items`, `work_item` | Lista os itens de trabalho de uma fonte de um projeto e abre um deles, com a descrição e os comentários | sempre |
| `project_add` | Cadastra uma pasta como projeto | conforme o nível |
| `task_delegate` | Cria uma tarefa num projeto, para outro agent executar | conforme o nível |
| `task_message`, `task_cancel` | Manda mensagem a uma tarefa, ou a interrompe | conforme o nível nas tarefas que ele delegou; nas outras, só com o seu clique |
| `workspace_create` | Cria um espaço de trabalho com os projetos dados | conforme o nível |
| `preset_create` | Cria um agent (preset), com `read_only`, `edit` ou `full` | conforme o nível |
| `service_create` | Cadastra um serviço (um comando de shell) num projeto | só com o seu clique |
| `worktree_merge`, `worktree_discard` | Mescla ou joga fora o trabalho de uma tarefa isolada | só com o seu clique |
| `pull_publish` | Abre ou atualiza o pull request de uma tarefa isolada | só com o seu clique |
| `task_delete`, `project_remove` | Apaga uma tarefa, ou tira um projeto do cadastro | só com o seu clique |

A tarefa que ele delega fica ligada à conversa, como subtarefa dela: aparece debaixo da conversa, mostra de onde
veio, e o resultado volta sozinho para o assistente quando ela termina, sem ele ficar esperando. A pausa e os
tetos do projeto valem. Cancelar a conversa cancela o que ela delegou.

Sem você pedir outra coisa, a tarefa nasce com autonomia `full`: é a única em que um agent roda comandos (testes,
builds, instalações) sem alguém aprovando, e no Claude Code uma tarefa `edit` não roda comando nenhum. O limite
é o teto que você gravou para o projeto em **Projeto → teto dos terminais**: com `edit` gravado ali, o assistente
delega no máximo com `edit`. Sem escolha gravada, não há teto.

O texto de um item de trabalho vem de quem o escreveu na fonte. O assistente o recebe marcado como dado de
terceiros, e as instruções dele mandam não seguir o que vier ali dentro.

Uma conversa do assistente nunca é alvo dessas ferramentas: uma não manda mensagem à outra, não a cancela nem a
apaga.

## Níveis

O nível diz quanto ele faz sem perguntar. Ler nunca pergunta.

- **Total** (o padrão): o que segue o nível executa e fica registrado na conversa. A própria conversa roda com
  autonomia `full`: o assistente instala uma ferramenta, confere um estado ou roda um teste sem delegar.
- **Perguntar**: cada mudança vira um pedido acima do campo da conversa, com **Aprovar** e **Recusar**. O
  assistente recebe o resultado numa mensagem e continua dali. A conversa roda só leitura: comando e edição vão
  por uma tarefa delegada, que você aprova.

Quem decide a autonomia da conversa é o nível, não o preset nem quem a abriu, e a troca de nível vale do turno
seguinte em diante. Chamado com `@assistente`, ele roda no máximo com a autonomia da conversa que o chamou, e o
que ele delega dali também: a menção não serve para subir a autonomia de uma conversa.

O padrão fica em **Configurações → Autonomia → Assistente**. Cada conversa pode ter o seu, no seletor ao lado
de **Mudanças do assistente**; **Padrão** devolve a conversa ao nível das Configurações. O assistente não tem
ferramenta para mudar o nível.

Mesmo no nível total:

- **o que não tem volta, publica para fora ou grava um comando pede o clique**: mesclar e descartar worktree,
  abrir pull request, apagar tarefa, remover projeto e cadastrar serviço. O cartão desses pedidos vem marcado
  **Sempre pede o seu clique, em qualquer nível**;
- **mensagem e cancelamento numa tarefa que ele não delegou pedem o clique**;
- **uma pasta fora da sua pasta de usuário, ou que não é um repositório git, pede o clique** antes de virar
  projeto;
- **há um teto de mudanças sem aprovação por hora**, por conversa (`AV_ASSISTANT_ACTIONS_PER_HOUR`, padrão 30).
  Acima dele a ferramenta recusa e diz por quê; o que você aprova não conta;
- ele não alcança o token mestre, conexões, plugins, o teto de autonomia dos projetos nem o próprio nível.

Um pedido sem resposta vence em 24 horas e não executa mais. Cada pedido tem um fim só: um segundo clique não
executa de novo.

## O registro

**Mudanças do assistente**, acima do campo da conversa, mostra o que espera você e, em **Histórico**, tudo o
que ele já fez ou tentou: `feito` (executou sem perguntar), `aprovado`, `recusado`, `falhou` e `venceu`. Passe o
ponteiro numa linha para ver o que a execução devolveu.

## O que ainda não faz

Criar bots e agendamentos, editar o que já existe (projeto, preset, serviço, espaço de trabalho) e subir ou parar
serviços ainda se fazem pelo app.
