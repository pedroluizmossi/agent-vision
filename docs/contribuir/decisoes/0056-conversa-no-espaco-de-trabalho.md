# 0056. Conversa no espaço de trabalho

- **Estado:** aceita
- **Data:** 2026-12-22
- Complementa a [0055](0055-espaco-divide-pastas.md): é a mesma exceção à [0025](0025-workspaces-agrupam-projetos.md),
  escolhida numa conversa em vez de no cadastro do espaço.

## Contexto

O usuário abre uma conversa a partir de um projeto e o agent só conhece aquela pasta. Para perguntar algo sobre o
espaço inteiro ("onde o front chama esta rota do back?"), ele precisa saber quais projetos existem, onde estão, em
que branch cada um está, e conseguir ler as pastas. A 0055 resolve o acesso para todas as tarefas do espaço, mas
vem desligada e é uma escolha que vale para sempre.

## Decisão

A lateral ganha um **+** no cabeçalho do espaço ativo, que abre uma conversa no espaço
(`POST /api/workspaces/{id}/chats`, `Manager::open_workspace_chat`).

- A conversa roda na pasta de um projeto do espaço: o pedido só escolhe qual (o app sugere o que herda do
  espaço, senão o primeiro por nome). Pasta fora do espaço é recusada.
- As pastas dos outros projetos entram em `TaskSpec.shared_dirs`, **tiradas do cadastro pelo daemon**, como na 0055.
  Entram **mesmo com `shared_folders` desligado**: abrir a conversa no espaço é a escolha explícita do usuário,
  só para aquela conversa. A autonomia escolhida vale em todas as pastas. Só entram os membros do espaço escolhido.
- O agent recebe nas instruções um bloco montado por código (`workspace_map`): o nome do espaço e, para cada
  projeto, nome, pasta e branch atual (lido com `git2`), e as instruções do espaço quando elas ainda não vieram
  pelo projeto (o que herda do espaço já as recebe por `effective_project`).
- A conversa é um chat comum (`chat: true`, `meta` `workspace.id`): aparece em **Conversas** do projeto em que
  roda e na lista de chats, sem lista nova.
- A rota fica sem linha em `scopes.rs`: a conversa alcança várias pastas, então só o token mestre (o app) a abre.

## Consequências

- Como na 0055, o que o agent mudar nas outras pastas vai direto para elas, fora da revisão da tarefa. O formulário
  avisa ao lado do campo.
- A lista de pastas e o mapa são os do envio. Projeto que entrar no espaço depois só vale para conversas novas.

## Alternativas descartadas

- **Só o mapa, sem acesso quando `shared_folders` estiver desligado:** o agent saberia o que existe e não poderia
  ler; o pedido do usuário era justamente ler as pastas.
- **Uma pasta neutra (a mãe dos projetos) como pasta da conversa:** daria ao agent tudo o que está ao lado dos
  projetos, inclusive o que não é do espaço.
- **Lista própria de conversas do espaço:** duplicaria a lista de chats; a `meta` basta para achar depois.
