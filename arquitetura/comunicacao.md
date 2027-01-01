# Contrato entre painel e daemon
**Atual.** O barramento /api/ws aceita av.v1. Um token com events:read pode seguir eventos. O feed /api/changes preserva mudanças de estado por até sete dias e até 100 mil linhas, conforme [o guia](https://github.com/pedroluizmossi/agent-vision/blob/0dc2d2dff7495ff8456817e63628ae66fb474f8b/docs/guias/automacao.md#L86). O reenvio do mesmo client_ref retorna 200 em vez de 201 no mesmo banco.

## Proposta de interface privada v1
O listener remoto não encaminha caminhos arbitrários para /api. Aplica uma lista fechada de operações. A identidade vem do canal autenticado. O mesmo protocolo atende o painel e, depois, o coordenador com credencial própria.

| Operação remota | Comportamento |
|---|---|
| GET /fleet/v1/hello | Comparar daemon_id e geração com o cadastro, negociar major e capacidades. Descobrir projetos e agentes autorizados. |
| POST /fleet/v1/tasks | Vincular projeto, agente, instrução, autonomia explícita, base e client_ref. Responder 201 ou 200 com tarefa e revisão. |
| GET /fleet/v1/tasks | Fotografia autorizada do piloto com cursor consistente. Filtro client_ref resolve envio duvidoso. |
| GET /fleet/v1/tasks/{id} | Estado atual e revisão para detalhe e cancelamento. |
| POST /fleet/v1/tasks/{id}/cancel | Exigir revisão vista. Responder 202 quando aceito. Só exibir cancelado após confirmação do proprietário. |
| GET /fleet/v1/changes | Mudanças filtradas, exclusões e novo cursor opaco. Se reset, trocar toda a projeção por uma fotografia consistente. |
| GET /fleet/v1/tasks/{id}/events | Eventos persistidos autorizados, por sequência da tarefa. Omitir dados sensíveis antes da serialização. |
| WSS /fleet/v1/ws | Subprotocolo av.fleet.v1. Indícios de mudança e atividade. O cliente busca a versão durável, inclusive ao recuperar lacunas. |

**Versão.** Major desconhecida bloqueia despacho e exibe instrução de atualização. Um campo opcional novo pode ser ignorado. A falta de uma capacidade obrigatória bloqueia só a respectiva operação. Uma instalação antiga permanece utilizável localmente. Nunca tentar automaticamente a API mestre quando o canal remoto falhar.
