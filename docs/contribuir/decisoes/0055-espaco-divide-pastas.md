# 0055. O espaço de trabalho pode dividir as pastas dos projetos

- **Estado:** aceita
- **Data:** 2026-12-22
- Abre uma exceção, por escolha do usuário, à regra da [0025](0025-workspaces-agrupam-projetos.md) de que
  agrupar projetos não concede acesso a arquivos de outras pastas.

## Contexto

Uma mudança de contrato costuma pegar o frontend e o backend, que são dois projetos. Citar um arquivo pelo
`@` ([0036](0036-projetos-em-varios-workspaces.md)) só leva um trecho, e o agent não consegue editar o outro
lado. O usuário quer o que tem no workspace do VS Code: ler e editar os dois na mesma tarefa.

## Decisão

O espaço ganha `shared_folders`, desligado por padrão e mudado só com o token mestre. Com ele ligado, o envio
copia para `TaskSpec.shared_dirs` as pastas dos outros projetos do espaço. A lista sai sempre do cadastro: o
que vier no pedido é descartado, para uma tarefa ou um token com escopo não escolher pastas do disco.

Claude Code, Oh My Pi e Antigravity recebem as pastas por `--add-dir`. O Codex recebe a lista nas instruções
e mantém o modo de execução da tarefa. A autonomia vale em todas as pastas. A lista indica o contexto da
tarefa e não constitui uma barreira de acesso ao sistema de arquivos.

## Consequências

- A worktree de uma tarefa isolada cobre só o projeto dela. O que o agent mudar nas outras pastas vai direto
  para elas, fora do diff, da revisão e do descarte. A tela avisa isso ao lado da opção.
- Duas tarefas podem editar a mesma pasta ao mesmo tempo, como já acontece sem isolamento.
- A tarefa guarda a lista do envio. Mudar o espaço depois só vale para tarefas novas.

## Alternativas descartadas

- **Só leitura nas outras pastas:** não resolve a mudança que pega os dois lados.
- **Uma worktree por projeto:** daria revisão completa, mas muda o ciclo da tarefa, o merge e o pull request,
  que hoje são de um repositório só. Pode vir depois, sem mudar a opção do espaço.
