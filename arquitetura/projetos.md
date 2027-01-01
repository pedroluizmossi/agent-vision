# Um repositório, duas cópias locais
![Contrato em commit comum, branches separadas, revisão e integração](../diagramas/fluxo-git.svg)

## Preparação
O operador escolhe um identificador lógico, como loja, e vincula cada clone local ao mesmo repositório aprovado. Exemplo de mapeamento no PC 1 em C:\Dev\loja e no PC 2 em /home/ana/loja. Comparar a identidade do remoto normalizado sem credenciais, o identificador do provedor quando disponível e o commit base. Um fork requer autorização explícita.

1. Confirmar que a raiz real pertence ao cadastro. Bloquear redirecionamento por symlink ou junction. Validar a origem e localizar o SHA completo. Se faltar, buscar apenas no remoto autorizado ou devolver BASE_MISSING.
2. Criar worktree e branch exclusiva por plano, etapa e tentativa. Uma tarefa edita a API e a outra edita a interface. Ambas leem o mesmo contrato versionado. Reservar arquivos comuns, como lockfiles e migrações, a um responsável.
3. Registrar resultado local, testes, SHA e resumo. Uma operação separada, autorizada pelo usuário, publica a branch. Usar a capacidade de integração disponível ou publicação manual. Não embutir credenciais na mensagem entre agentes.
4. O integrador busca os dois SHAs em uma branch temporária, testa a combinação e abre revisão. Se o contrato mudou, invalidar os testes dependentes. Conflitos vão ao responsável pelo arquivo. Só remover worktrees após confirmação e verificação de alterações pendentes.

O Git é dispensável para tarefas locais independentes. A entrega entre máquinas precisa de um meio autorizado de transportar o resultado. O MVP usa Git e não sincroniza diretórios de trabalho continuamente.
