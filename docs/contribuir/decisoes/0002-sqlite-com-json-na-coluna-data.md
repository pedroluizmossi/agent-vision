# 0002. SQLite com o objeto inteiro em JSON na coluna `data`

- **Estado:** aceita
- **Data:** 2026-11-23 (commit `ea1c1b6`, primeira versão)

## Contexto

O daemon precisa guardar tarefas, eventos, projetos, presets e configurações num lugar local, sem
servidor de banco. Os tipos do domínio (`Task`, `TaskSpec`, `Preset`...) ganham campos com frequência,
quase todos opcionais, e cada campo novo como coluna exigiria uma migração. Ao mesmo tempo, listas e
filtros precisam ser rápidos.

## Decisão

SQLite (`rusqlite`, com o SQLite embutido, em modo WAL). Cada tabela principal guarda o objeto inteiro
serializado em JSON numa coluna `data`; as outras colunas existem só para chave, índice e ordenação
(`tasks(id, status, created_at, data)`, `events(task_id, seq, data)`...). Filtros sobre campos do JSON usam
`json_extract`, com índices sobre as mesmas expressões.

## Consequências

- Um campo novo num tipo não precisa de migração: basta `#[serde(default)]` para os registros antigos
  continuarem abrindo.
- Mudanças de esquema que precisem de tabela ou índice usam `CREATE ... IF NOT EXISTS` no `open`, e um
  banco existente precisa continuar abrindo. Não há sistema de migrações.
- Um filtro só usa o índice se a expressão for idêntica à do índice (`json_extract(data, '$.cwd')`);
  por isso o filtro de pasta usa um intervalo em vez de `LIKE`.
- Gravar uma tarefa reescreve o JSON inteiro. Os campos que o usuário muda enquanto a tarefa roda
  (`pinned`, `notes`, `labels`, `chat`, `meta`) são gravados só por `Store::update_task`; quem grava o
  andamento (o `Runner`, as worktrees) usa `Store::save_task_state`, que mantém os valores desses campos que
  estão no banco, na mesma transação. Um campo novo desse tipo entra em `UserFields` (`store/tasks.rs`), e uma
  tarefa que já existe nunca é gravada com `Store::save_task`.
- Os eventos são só de inserção, numerados por `seq`, e lidos de forma incremental.
- Detalhes em [Armazenamento](../../conceitos/armazenamento.md).
