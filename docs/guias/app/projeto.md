---
id: projeto
title: Projetos
title_en: Projects
category: tutorial
order: 30
icon: FolderTree
keywords: ["clonar", "clone", "git", "repositório", "repository", "fetch"]
routes: ["/projects/$projectId"]
panels: ["projects"]
---

# Visão do projeto

Abra o menu `…` do projeto na lateral ou procure o projeto na paleta de comandos.
Na **visão do projeto** (`#/projects/<id>`), confira a branch, as tarefas ativas e os custos.
Antes de delegar, você pode ajustar os [padrões do projeto](#padrões-ao-delegar).

## O que a tela mostra

- O estado do git, quantas tarefas rodam, aguardam revisão e falharam, e o custo dos últimos 30 dias. Um número que ainda não chegou
  aparece como —.
- As tarefas e os chats ativos, os terminados há pouco e as sessões locais do
  projeto, com atalhos para o quadro e para delegar ali.
- **Commits recentes**: o histórico da branch atual, marcando os commits que vieram de tarefas
  mescladas, com link para cada tarefa.
- O resumo do repositório (CI, PRs e issues), quando o provedor do remote o oferece, como o
  [GitHub](../integracoes/github.md), e a seção do índice de código, quando algum plugin oferece a capacidade `code_insights`.
- **Arquivos**: abre o [Explorador de arquivos](../arquivos-da-tarefa.md#explorador-de-arquivos). Sem ele ligado, abre os plugins da [Loja](loja.md#plugins).

## Clonar do Git

Em **Adicionar projeto**, escolha **Git**, cole o endereço e use **Clonar**. O projeto aparece na lista quando o
clone termina. O andamento fica no diálogo e na [Atividade](atividade.md), então você pode fechar a janela.

| Campo | Como preencher |
| --- | --- |
| **Endereço do repositório** | `https://` ou SSH (`git@servidor:dono/repo.git`), sem senha dentro. |
| **Nome** | Opcional. Nome da pasta e do projeto. |
| **Branch** | Opcional. A branch em que a pasta começa. |
| **Criar em** | Opcional. Uma pasta que já existe. Sem ela, vale a de [`AV_PROJECTS`](../../referencia/ambiente.md). |
| **Só o histórico recente** | Baixa os últimos 50 commits de cada branch. Ajuda em repositórios grandes. |

O clone usa o login do Git da máquina onde o daemon roda: `gh auth login` no GitHub, o credential helper ou a chave
SSH. Sem acesso por `https`, o erro diz o comando de login
quando o provedor do endereço tem um. Se o servidor SSH ainda não for conhecido, conecte a ele uma vez pelo terminal. Submódulos e arquivos do Git LFS
não são baixados. Rode `git submodule update --init` ou `git lfs pull` na pasta se precisar deles.

**Buscar do remoto**, no menu do projeto, traz as novidades. A branch atual só avança se não houver mudanças locais,
commits por enviar ou uma tarefa trabalhando na pasta. Nos outros casos, o aviso diz o motivo e as novidades ficam em
`origin/<branch>`. A opção só aparece em projetos clonados pelo agent-vision.

Ao **remover** um projeto clonado, dá para apagar também a pasta. A pasta fica se tiver mudanças, stash ou commits que o
remoto não tem, ou worktrees de tarefas abertas. Apagar não tem volta, e arquivos ignorados pelo Git, como o `.env`,
vão junto.

Pelo terminal, use `av clone <endereço>` e `av fetch <projeto>` ([CLI](../../referencia/cli.md)). A decisão está na
[ADR 0047](../../contribuir/decisoes/0047-clonar-projetos-do-git.md).

## Conversa do projeto

**Conversa do projeto** (no topo da visão do projeto, no menu do projeto na lateral, ou **Abrir a conversa do
projeto** na paleta, com um projeto aberto) abre `#/projects/<id>/conversation`: uma conversa com um coordenador que divide o trabalho e o
delega a outros agents, como num projeto do Claude Projects.

- **A conversa é uma tarefa comum** na pasta do projeto (sem worktree), com o preset de **Configurações →
  Trabalho → Planejamento e quadro → Preset que executa features** (padrão: Tech lead) e a autonomia dele (a total vira edição; dá
  para trocar na linha embaixo do campo). Sem esse preset, vai com a CLI padrão, que também delega. O app a
  reconhece pela chave `av.conversation = project` de `meta`, gravada no envio: ela aparece também na
  lateral e no quadro, como qualquer tarefa.
- **Sem conversa**, a tela começa com o campo: a primeira mensagem abre a tarefa. Com mais de uma aberta,
  mostra a mais recente e deixa escolher outra; **Nova conversa** começa mais uma. Uma conversa que você deu
  por encerrada ([Tela da tarefa](tarefa.md)) sai da escolha.
- **Subtarefas**, à direita, lista o que o coordenador delegou (filhas e netas), pelo que esperam:

  | Grupo | O que entra |
  | --- | --- |
  | **Sua vez** | pergunta aberta no fim do turno, aprovação de ferramenta pendente, entrega retida ou falha |
  | **Em revisão** | terminou bem com a worktree aberta, para mesclar ou descartar |
  | **Rodando** | na fila, rodando ou esperando as próprias subtarefas |
  | **Ociosa** | concluiu sem ser encerrada |
  | **Encerrada** | cancelada, encerrada por você ou com a worktree mesclada ou descartada |

  Cada linha abre a tela da subtarefa, que tem a própria caixa de mensagem. O resultado de cada uma chega ao
  coordenador sozinho (ver [Orquestração](../orquestracao.md#o-resultado-chega-sozinho)).

## Entregas planejadas

A tabela mostra os últimos 30 dias por agent e modelo. Ela reúne as tarefas entregues, aceitas,
aceitas na primeira tentativa e devolvidas, além dos resultados da suíte e da revisão e do custo por
entrega aceita. A CLI consulta os mesmos dados com `av deliveries`.

Escolha a [suíte que confere cada entrega](backlog.md#verificação-da-entrega) nessa seção.

## Padrões ao delegar

**Padrões ao delegar** guarda o preset, o agent, a autonomia e se isola em worktree para aquele
projeto. O [Delegar tarefa](delegar.md) preenche isso ao escolher o projeto (por cima das preferências
do app), e ainda dá para mudar antes de enviar.

Com mais de uma conta do Claude Code, há também a **Conta do Claude Code**: tudo o que roda no projeto gasta dela, também
os chats, os bots e os agendamentos (ver [Com que conta uma tarefa roda](contas.md#com-que-conta-uma-tarefa-roda)). Ela é
desta máquina, e não vai na exportação das configurações.

## Instruções do projeto

**Instruções do projeto** guarda um contexto fixo (como um `AGENTS.md` do app: ferramentas, comandos de
teste, convenções) que o daemon acrescenta às instruções de sistema de toda tarefa nova daquele
projeto, junto com as do preset. Como as do preset, elas são copiadas no envio: editar não muda as
tarefas que já existem. O que vale para qualquer projeto fica nas [preferências para os agents](delegar.md#preferências-para-os-agents).

## Pausar, Parar tudo e outras ações

- **Pausar** segura as tarefas daquele projeto que ainda não começaram na fila (o cartão diz "o projeto está pausado")
  até você **Retomar**. As que já rodam seguem até o fim, e subtarefas delegadas por agents não param.
  **Começar agora**, na tela de uma tarefa pausada, roda-a mesmo assim (ver
  [Tela da tarefa](tarefa.md#começar-agora)).
- **Parar tudo** cancela de uma vez as tarefas rodando ou na fila daquele projeto (com as subtarefas), e as
  tentativas automáticas que ainda iam sair e as voltas marcadas para quando o limite do plano renovar.
  Na paleta de comandos, **Parar todas as tarefas** faz o mesmo para todos os projetos. Os dois pedem
  confirmação, e as worktrees ficam para revisar.
- **Exportar tarefas (CSV)** baixa as tarefas e os chats do projeto numa planilha (id, data, estado, agent,
  modelo, função, prompt, custo, duração, branch, etiquetas); em português, com `;` e vírgula decimal.
- **Abrir no editor** abre a pasta do projeto no seu editor (ver
  [Tela da tarefa](tarefa.md#abrir-no-editor)).

## Fila por projeto

Com `AV_MAX_RUNNING=N`, cada projeto (ou pasta fora de projetos) roda no máximo N tarefas do usuário ao
mesmo tempo; as outras ficam em **Na fila** até uma vaga abrir, na ordem de envio, e podem ser
canceladas enquanto esperam. Subtarefas delegadas por agents não entram na fila (elas seguem os limites
de orquestração). O valor em uso aparece em **Configurações → Sistema**. A ordem das esperas está em
[Ciclo da tarefa](../../conceitos/ciclo-da-tarefa.md#esperas-antes-de-abrir-a-cli).
