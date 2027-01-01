# Do computador único à equipe
Cada cenário tem um resultado observável. As fases posteriores pressupõem a validação das anteriores. Os valores de carga são metas de ensaio.

| Caso | Configuração | Resultado esperado |
|---|---|---|
| A | 1 PC e Claude | Rede desativada. Mesma abertura, conversa e histórico da versão local. |
| B | 1 PC e dois perfis | Escolha de execução local respeitada. Consumo separado por perfil com agrupamento confirmado de assinatura. |
| C | 2 PCs e dois Claudes | PC 1 edita API e PC 2 edita tela. Fechar e reabrir a janela preserva as tarefas em daemons ativos. |
| D | Claude e Codex | Selecionar Codex exclui máquina sem o agente. A revisão recebe só o SHA aprovado. |
| E | 3 PCs no mesmo projeto | Grafo de autenticação com sete etapas. A integração espera testes e aprovação dos resultados vigentes. |
| F | Windows e Linux | Mesmo ID de projeto em duas raízes diferentes. Executar testes de caminhos, permissões, final de linha e ferramentas. |
| G | Redes distintas | DNS privado e túnel autorizado. Perder a rota mostra status desconhecido e mantém o destino. |
| H | Notebook remoto | Suspender e voltar após expirar o cursor. A fotografia recompõe a lista sem repetir tarefas. |
| I | Servidor em nuvem | Serviço com conta restrita e disco persistente. Reiniciar sem janela pede reconciliação de processos interrompidos. |
| J | 10 PCs | Dez conexões simultâneas e tarefas sintéticas. Medir carga de ressincronização, filas e latência de eventos. |
| K | 2 painéis | Identidades distintas leem o mesmo estado. Ações com revisão vencida falham. Dois envios independentes podem criar tarefas distintas. |
| L | PC principal desligado | PC 2 continua localmente. Se PC 1 coordenava, nenhum sucessor é enviado até sua volta. |

**Piloto sugerido.** Executar A e C primeiro. Interromper a rede logo após o PC 2 aceitar a tarefa. Conferir no próprio PC 2 que existe só uma criação. Depois testar K e L antes de permitir dependências automáticas.
