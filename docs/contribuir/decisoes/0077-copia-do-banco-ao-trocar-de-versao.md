# 0077. Cópia do banco antes de abri-lo em outra versão

- **Estado:** aceita
- **Data:** 2026-12-28

## Contexto

As migrações rodam ao abrir o banco, várias não têm volta e nem todas ficam numa transação só. Uma versão com defeito, ou uma de
teste, podia estragar o único lugar onde as conversas e tarefas existem.

## Decisão

- **Copiar quando a versão muda**, para cima ou para baixo. A última que abriu o banco fica em `settings`, gravada só depois das
  migrações.
- **Sem cópia, sem migração.** Se ela falha, o daemon não sobe e o banco não muda. Seguir em silêncio deixaria a pessoa sem volta
  sem saber disso. Quem aceita o risco usa `AV_DB_BACKUP=0`. O app notifica quando o daemon embutido não sobe, porque aberto pelo
  menu ele não tem terminal.
- **API de backup do SQLite**, na mesma conexão que vai migrar, já com a trava de um processo por banco.
- **Três cópias**, na pasta `<banco>.copies`. Só os nomes no formato daqui são apagados.

## Alternativas descartadas

- **Copiar o arquivo.** O banco usa WAL: o que ainda não foi para o arquivo principal ficaria de fora.
- **`VACUUM INTO`.** Pode renumerar o `rowid`, e há consultas ordenadas por ele.
- **Avisar no log e migrar assim mesmo.** O caso mais provável de falha é o disco cheio, em que migrar também é mais arriscado.
- **Desfazer migrações.** Cada uma precisaria do caminho de volta, escrito e testado.

## Consequências

- A primeira partida depois de atualizar lê e grava o banco inteiro uma vez, e as três cópias ocupam até três vezes o tamanho dele.
- Restaurar é manual, com o daemon parado, e perde o que foi feito depois da cópia.
