---
id: tarefas
title: Busca de tarefas
title_en: Task search
category: tutorial
order: 70
icon: Search
routes: ["/tasks", "/search", "/compare"]
---

# Todas as tarefas, Busca e Comparar

Se lembra de uma frase da conversa, procure-a em [Busca](#busca) (`#/search`), que também consulta
as sessões locais. Se lembra da data ou do agent, abra [Todas as tarefas](#todas-as-tarefas) (`#/tasks`).
Para conferir dois resultados lado a lado, use [Comparar](#comparar) (`#/compare`).

## Todas as tarefas

**Todas as tarefas** (`#/tasks`, pela paleta de comandos) é uma tabela com data, estado, agent, tempo e
custo. Os [chats](chat.md) entram nela com uma marca
([como tirar](quadro.md#chats)).

- Ordenável por coluna (a ordem fica em `av.taskTable`), com as subtarefas opcionais e "carregar mais"
  para as antigas.
- A barra de filtros recorta por estado e agent (vários de cada), modelo, projeto (ou fora de
  projetos), **Quem pediu**, etiqueta, período (hoje, ontem, 7 dias, 30 dias, tudo) e texto do título, do prompt, função, etiqueta ou id (todas
  as palavras, sem diferenciar maiúsculas nem acentos), mostrando "N de M tarefas" e, ao lado, o custo e o tempo somados
  delas. O filtro vale para as tarefas já carregadas.
- Os filtros ficam na URL, então o link pode ser compartilhado e o histórico volta ao recorte anterior:

```text
#/tasks?status=failed,running&agent=codex&period=week&q=login
```

  Também valem `model`, `project`, `label` e `origin`. **Limpar filtros** zera tudo.
- A causa provável de cada falha aparece na tabela (ver [Tela da tarefa](tarefa.md#falhas)).
- **Exportar CSV** baixa só as linhas filtradas, na ordem da tabela, com as colunas visíveis (tempo em
  segundos, custo em dólar), no formato RFC 4180 com BOM: `;` e vírgula decimal em português, `,` e
  ponto em inglês.

## Busca

A **Busca** (`#/search?q=`, ou digitar na paleta de comandos e escolher **Buscar "…" em tarefas e
conversas**) procura nos prompts, funções, resultados e no que você e os agents escreveram, inclusive
nomes e argumentos de ferramentas, sem diferenciar acentos. Todas as palavras precisam aparecer; entre aspas
(`"erro de login"`), as palavras aparecem juntas e nessa ordem, também nas sessões locais.

- Cada resultado mostra o nome da tarefa (o título que você deu ou, sem ele, o do item vinculado ou a primeira linha do
  pedido) e até três trechos com o termo destacado, e abre a tarefa.
- **Quem pediu** mostra só o que foi pedido por você, por agents, workflows, automações, plugins ou pelo agent-vision. **Não se sabe** reúne o que
  não guardou essa informação. O filtro fica na URL (`origin`), e as sessões locais saem da tela enquanto ele está ligado.
- O trecho com **citou** foi achado pelo nome ou pelo endereço de uma referência da mensagem. O conteúdo da referência e o
  [resultado dos comandos](terminais.md#o-agent-recebe-o-resultado) ficam fora da busca.
- Na CLI: `av search <texto>` (ou `--json`).
- O índice (tabela `search`, FTS5) é mantido por triggers e preenchido sozinho na primeira abertura de
  um banco antigo (ver [Armazenamento](../../conceitos/armazenamento.md)).

### Sessões locais

Abaixo das tarefas, a seção **Sessões locais** procura também nas conversas que você teve com o Claude
Code, o Codex e o Oh My Pi fora do app, nos projetos cadastrados: títulos, o que você e o agent
escreveram e os nomes das ferramentas, sem diferenciar maiúsculas nem acentos (todas as palavras
precisam aparecer).

- Cada sessão mostra a CLI, o projeto, a data e até três trechos, e abre a conversa.
- Para não travar em históricos grandes, a busca lê só as 400 sessões mais recentes, os primeiros
  16 MiB de cada arquivo e para depois de 4 s.
- O histórico das CLIs continua só lido.

## Comparar

**Comparar** aparece na tela de uma tarefa que tem um reenvio ou outra tarefa com o mesmo prompt e abre
a comparação:

```text
#/compare?ids=<id>,<id>,…
```

- Até quatro tarefas. Links antigos `?a=&b=` continuam valendo.
- Depois de mandar o mesmo pedido para várias CLIs (**Mandar também para**, no
  [Delegar](delegar.md#mandar-também-para-comparar-agents)), a comparação abre com todas.
- Cada tarefa vira uma coluna com agent, modelo, estado, tempo, custo, mensagens e resultado. Dá para
  trocar a tarefa de uma coluna, remover colunas e **Adicionar tarefa**.
- Se rodaram em worktrees, a tabela de arquivos mostra o +/− de cada uma, e os destaques dizem qual
  custou menos, qual levou menos tempo e qual mudou menos linhas.
- **Mesclar esta** (numa tarefa concluída com worktree aberta) pede confirmação e mescla a escolhida.
  Em seguida, **Descartar as outras** apaga as worktrees das tentativas que sobraram.
