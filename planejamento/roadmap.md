# Ordem de implementação
**Proposta de sequência.** As entregas são cumulativas. Manter cada recurso atrás de uma configuração desativada por padrão. Um piloto bem-sucedido com dois computadores já atende ao cenário inicial.

| Fase | Onde trabalhar | Condição de saída |
|---|---|---|
| 0 · Prova local | crates/fake-cli, crates/daemon/src/tests, app/src/lib/daemon/cache.ts | Dois bancos de teste, IDs iguais e origens distintas. Validar escopo, transporte e cofre nos dois sistemas. |
| 1 · Piloto | crates/daemon/src/fleet/{listener,auth,tasks}.rs, app/src-tauri/src/fleet/, app/src/api.ts e nova tela de máquinas | Parear, selecionar projeto previamente cadastrado, enviar, consultar e cancelar em dois PCs. Repetição segura e isolamento verificados. |
| 2 · Visibilidade | crates/core/src/store/, routes/ws.rs como referência, app/src/lib/daemon/{cache,realtime}.ts | Filtro de eventos no servidor, histórico, reconexão e restauração de fotografia com corte consistente. |
| 3 · Plano | Novos módulos de plano no core e despachante em daemon/src/fleet/. Integração por capacidade de provedor | Executar as sete etapas, invalidar entrega vencida e provar que o fechamento da UI não para o plano. |
| 4 · Alocação | Novos módulos de telemetria, política e reserva. Adaptar hooks de custos e limites | Decisão explicável, recusa por lotação, janela compartilhada e distinção entre uso e estimativa. |
| 5 · Recuperação | Diário de intenções, conflitos de revisão e console de reconciliação | Ensaios de falha durante cada transição. Sem transferência automática de trabalho incerto. |
| 6 · Operação | Descoberta opcional, renovação, distribuição e diagnóstico | Ensaio com dez PCs, rotação de identidades e atualização gradual. |

## Primeira revisão de código
Separar quatro mudanças pequenas. Primeiro, chaves de cache por origem com regressão local. Depois, identidade e leitura autorizada. Em seguida, criação idempotente e cancelamento. Por fim, escolha da máquina e teste ponta a ponta. Toda nova rota precisa de decisão explícita de autorização, testes e documentação. Os caminhos sugeridos para fleet são novos.
