# Dados locais e identidade global
![Modelo lógico com pareamento, projetos, envio, tarefa e dependências](../diagramas/banco-de-dados.svg)

## Identidades
O daemon mantém um UUID persistente e uma geração do banco. Uma restauração ou clonagem exige detectar a troca pela identidade guardada fora do SQLite e renovar a geração antes de habilitar a rede. Um clone recebe nova identidade e novo pareamento. Se houver dúvida, bloquear o envio até reconciliação.

| Registro | Dono e ciclo de vida |
|---|---|
| peer e binding | Destino associa identidade autenticada, projeto lógico e pasta cadastrada. O painel recebe o ID opaco do vínculo. |
| request e task_ref | Destino mantém unicidade por par e client_ref, hash da intenção e referência local. Após apagar a tarefa, reter um marcador durante toda a validade do par. |
| outbox e checkpoint | Cada painel grava intenção, destino fixo e cursor por geração e concessão. O corpo pendente fica cifrado. Descartar após confirmação. |
| plan, step e dependency | Só o coordenador escreve o plano. Uma referência remota aponta para uma tarefa em outro banco, sem chave estrangeira entre máquinas. |

**Consistência.** A autoridade é local. O histórico consolidado pode estar atrasado e mostra a hora de cada leitura. Usar revisões e sequências para ordenar dentro da origem. Horários UTC servem para exibição. A revogação impede novas leituras e elimina as cópias transitórias do painel quando ele recebe a mudança.
