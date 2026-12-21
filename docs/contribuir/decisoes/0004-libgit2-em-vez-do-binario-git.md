# 0004. libgit2 vendorizada em vez do binário `git`

- **Estado:** aceita, com uma exceção: o espelho dos projetos clonados ([0047](0047-clonar-projetos-do-git.md))
- **Data:** 2026-11-24 (commit `8e754a4`)

## Contexto

O daemon lê o estado do git dos projetos (branch, último commit, mudanças, distância do upstream) e cria,
compara, mescla e remove as worktrees das tarefas isoladas. Essas pastas são editadas pelos agents. O
binário `git` executa comandos vindos da configuração do repositório: `git status` roda o
`core.fsmonitor`, filtros e hooks. Um agent que mude o `.git/config` faria o daemon executar o que ele
quisesse na próxima leitura do estado.

## Decisão

Todo acesso ao git passa pela libgit2, pelo crate `git2` com a feature `vendored-libgit2` (a libgit2 é
compilada junto, sem depender da do sistema). O daemon não chama o binário `git`.

## Consequências

- A libgit2 só lê e escreve os dados do repositório; não executa nada da configuração.
- Não troque chamadas da `git2` por chamadas ao binário, nem para "só um comando".
- A libgit2 é síncrona: as operações rodam por `spawn_blocking` para não segurar o runtime.
- Operações que o binário faz de graça (merge com checagem de mudanças locais, diff com arquivos novos)
  são montadas à mão em `crates/core/src/git.rs`.
- Ver [Worktrees](../../conceitos/worktrees.md).
