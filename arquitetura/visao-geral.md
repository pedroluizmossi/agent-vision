# Quem controla o quê
**Proposta · MVP 1.** O PC 1 acumula dois papéis. Hospeda o painel e também executa tarefas locais. O PC 2 aceita tarefas somente em projetos que seu operador liberou. O desenho mostra a relação de controle. O código viaja pelo Git.

![Painel conectado a dois daemons, cada um com sua CLI e banco, integrados pelo Git](../diagramas/arquitetura-geral.svg)

## Um pedido, um responsável
O painel grava a intenção de enviar antes de abrir a conexão. O daemon escolhido valida a identidade, resolve a pasta local e enfileira a tarefa. Só ele inicia a CLI, persiste eventos e decide quando o trabalho terminou. O painel mostra a última confirmação de cada origem.

| O que ocorreu | Consequência |
|---|---|
| Fechar o painel | Tarefas aceitas continuam se o daemon permanecer ativo. Novas etapas coordenadas apenas pelo painel aguardam sua volta. |
| Desligar o PC 1 | O trabalho local pode ser interrompido. O PC 2 continua o que já aceitou. Etapas que dependem do PC 1 ficam bloqueadas. |
| Perder o Git remoto | O trabalho possível na cópia local continua. Publicar, buscar uma entrega ou integrar fica pendente. |
| Abrir dois painéis | Cada painel tem sua identidade. Ambos consultam a fonte. Ações concorrentes passam pelo controle de versão do proprietário. |

**Limite de autonomia.** A partir do MVP 3, o daemon escolhido como coordenador pode avançar um plano sem a janela. Os demais continuam donos das suas execuções. A perda do coordenador interrompe novos despachos desse plano.
