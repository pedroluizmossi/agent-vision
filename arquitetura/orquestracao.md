# Como dividir uma solicitação
![Grafo da autenticação com planejamento, três entregas, testes, revisão e integração](../diagramas/fluxo-tarefas.svg)

**Exemplo do MVP 3.** Um plano de autenticação usa o PC 1 como coordenador. O plano persiste um grafo sem ciclos. Cada etapa tem proprietário, versão, tentativa e critérios de aceite. Um agente pode sugerir o plano. O operador autoriza destinos e operações antes do despacho.

| Etapa | Entrega verificável | Condição de avanço |
|---|---|---|
| 1 · Claude A | Contrato de login e casos de erro | SHA do contrato publicado |
| 2 · Claude A | API e testes unitários | 1 e contrato validado |
| 3 · Claude B | Tela e estados de erro | 1, usando respostas simuladas |
| 4 · Codex | Migração e reversão | 1 e esquema aceito |
| 5 · Claude B | Teste da interface | 3 e ambiente preparado |
| 6 · Codex | Revisão isolada dos três SHAs | 2, 3 e 4 entregues |
| 7 · Claude A | Resultado do teste integrado e PR | 5 e 6 aprovadas, sem conflitos |

A revisão começa em cópia limpa. Como o autor da migração também atua na etapa 6, outra pessoa deve aprovar essa parte. O merge final depende de revisão humana. O exemplo de duas máquinas pode atribuir banco e revisão a pessoas diferentes ou colocar ambas as etapas em fila no PC 1.
