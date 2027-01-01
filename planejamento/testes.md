# Matriz de testes do produto proposto
**Plano futuro.** Usar duas instâncias com bancos descartáveis, av-fake-cli e repositório Git temporário. Introduzir falhas no transporte de teste em pontos determinísticos. Verificar a contagem de tarefas e processos no destino, além da tela.

| ID | Ensaio | Evidência esperada |
|---|---|---|
| T01 | Recurso desligado e instalação antiga | Só loopback, sem listener novo, mesmas consultas locais. |
| T02 | Convite expirado, repetido ou certificado incorreto | Acesso negado e decisão auditada. |
| T03 | Revogar par com stream aberto | Stream fecha, reconexão negada, pedidos locais preservados. |
| T04 | Projeto não concedido em lista, evento e cancelamento | Nenhum detalhe exposto nem efeito local. |
| T05 | Duas origens com mesmo ID de tarefa | Duas linhas. Invalidar uma não altera a outra. |
| T06 | Interromper resposta de criação e repetir em paralelo | Uma criação, mesma tarefa. Corpo divergente com mesma referência recebe 409. |
| T07 | Apagar tarefa e repetir intenção | Marcador impede recriação. Operador recebe 410. |
| T08 | Pular mensagens e expirar cursor | Fotografia consistente, sem duplicar histórico. Conversa retomada pelo último seq. |
| T09 | Cancelar em dois painéis com mesma revisão | Uma operação aceita, concorrente recebe conflito e recarrega. |
| T10 | Desligar coordenador entre reserva e aceite | Mesma referência ao recuperar. Sem novo despacho enquanto indisponível. |
| T11 | Trocar geração ou restaurar backup | Envio suspenso. Cursor antigo descartado e vínculo revisado. |
| T12 | Base ausente, conflito Git e teste reprovado | Informação específica e integração bloqueada. |
| T13 | Perfil compartilhado, métrica vencida e vaga tomada | Sem somar cotas. Recusa explícita sem criar processo. |
| T14 | Linux e Windows com caminhos distintos | Raiz resolvida no destino, desvio de raiz recusado. |
| T15 | 10 PCs, dois painéis, 50 tarefas sintéticas | Medir p95 em LAN, meta de aviso em até 2 s, recuperação em até 30 s após retorno estável e nenhuma duplicação. |

No futuro, executar cargo test, cargo clippy --all-targets, testes de documentação do daemon, pnpm test e pnpm typecheck no app. Registrar latência e uso de memória com e sem o recurso. As metas de carga não são resultados medidos.
