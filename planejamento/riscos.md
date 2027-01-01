# Riscos que mudam a decisão
Prioridade qualitativa antes de ensaios. Um risco crítico aberto impede liberar o recurso afetado. A coluna de detecção define o que observar durante o piloto.

| Risco | Prioridade | Detecção e resposta |
|---|---|---|
| Credencial de controle exposta | Crítica | Inspecionar logs e armazenamento da UI. Revogar o par, invalidar sessões e suspender acesso. |
| Acesso cruzado entre projetos | Crítica | Testar IDs fora do vínculo em detalhes, eventos e filtros. Fechar a interface se qualquer campo vazar. |
| Execução duplicada | Crítica | Correlacionar pedido, tarefa e árvore de processos. Suspender reatribuição e investigar a intenção persistida. |
| Processo escreve fora da cópia | Crítica | Ensaio em conta de teste. Reforçar isolamento do SO e negar full até validar permissões. |
| Clone ou restauração com identidade repetida | Alta | Comparar registro externo, geração e chaves. Quarentena até novo vínculo e reconciliação. |
| Perda do coordenador | Alta | Observar idade da fila e último contato. Bloquear novos despachos desse plano e recompor o diário. |
| Contratos divergentes | Alta | Verificar SHA e testes de contrato. Invalidar sucessores e abrir nova revisão. |
| Consumo duplicado ou incompleto | Média | Conciliar turnos únicos por conta e origem. Marcar total parcial e desabilitar seleção por cota incerta. |
| Cache global caro | Média | Medir tempo de renderização e tráfego. Reduzir assinaturas, paginar fotografias e limitar origens ativas. |
| Relógio incorreto | Média | Alertar sobre validade do certificado. Ordenar dados por sequência da origem. Corrigir relógio antes de renovar. |

## Validações em aberto
Confirmar onde será guardada a chave em cada plataforma, qual isolamento atende ao uso de full e se o fluxo de Git poderá publicar automaticamente. O padrão do piloto adota projeto de teste, publicação manual e permissão mínima. Para custo financeiro real, conferir o extrato do provedor.
