# 0060. Os limites de subtarefas mudam pelo app, e o ambiente vale mais

- **Estado:** aceita e implementada (`crates/core/src/manager/subtask_limits.rs`)
- **Data:** 2026-12-23

## Contexto

Os limites da orquestração só vinham de variáveis de ambiente, lidas na subida do daemon. Para rodar mais subtarefas ao
mesmo tempo era preciso reiniciar o daemon, o que interrompe as tarefas em andamento.

## Decisão

**Subtarefas simultâneas, níveis e subtarefas por árvore são salvos no banco e valem na hora. A ordem é ambiente, banco e
padrão.** O ambiente vale mais porque é a escolha de quem opera o daemon. Uma variável com valor inválido conta como
ausente, como antes.

- Com a variável definida, a API recusa a mudança em vez de salvar algo sem efeito. O valor já salvo não é apagado.
- Só o token mestre muda os limites, para um agent não subir o próprio teto.
- O padrão de subtarefas simultâneas passa de 4 para 10.

## Consequências

- Quem confere um limite chama `Manager::limits` naquele momento e não guarda cópia. Quem espera vaga relê o limite a cada
  volta, e a mudança é gravada antes de acordar a fila.
- Baixar um limite não encerra nada. A árvore fica acima do teto até as subtarefas em andamento terminarem.
- A CLI de uma sessão viva pode manter a lista de ferramentas que leu ao abrir. O daemon confere o nível em cada chamada.
  Fechar o processo só para atualizar a lista foi descartado.
- A aprovação de um plano do assistente continua valendo só para o limite de simultâneas que a prévia mostrou. Se ele mudou,
  a aprovação falha com o motivo.
- Os outros limites continuam só no ambiente. Se um deles virar editável, segue a mesma ordem.
