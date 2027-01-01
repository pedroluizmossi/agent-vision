# Como ler as especificações
O contrato cobre as fases 1 e 2. Operações de plano, entrega, telemetria e consumo são opcionais nas fases 3 e 4, marcadas com x-phase e x-capability. A interface usa URLs .invalid de propósito. Identificadores, datas e commits nos exemplos são sintéticos. O SQL inclui o coordenador.

| Arquivo | Conteúdo |
|---|---|
| [openapi.yaml](openapi.yaml) | OpenAPI 3.1. Adesão temporária, apresentação de identidade, tarefas, mudanças, eventos e extensões. |
| [eventos.json](eventos.json) | JSON Schema 2020-12 com exemplos dos quatro tipos de aviso WSS. |
| [exemplos.json](exemplos.json) | Pedido, retorno de criação e pedido de cancelamento compatíveis com os schemas. |
| [schema.sql](schema.sql) | Modelo SQLite executável em memória. Tabelas agrupadas por papel. Não é uma migração do Agent Vision. |

## Sequência mínima
1. Adesão em /bootstrap/v1/enroll com TLS de servidor fixado, convite e CSR. A política vem da confirmação local. O listener temporário fecha no consumo ou vencimento. Depois, usar /fleet/v1 com mTLS.
2. Consultar hello. Conferir o destino, a geração e as ações disponíveis. Buscar a fotografia sem filtro. O piloto aceita no máximo 500 tarefas visíveis. Se exceder, reduzir o escopo antes de continuar ou implementar paginação por fotografia.
3. No destino, converter (peer_id, client_ref) em referência interna reservada, por exemplo um prefixo fleet. seguido pelo hash hexadecimal da tupla canônica. Impedir uso desse prefixo por outras entradas. Não confiar em meta enviado pelo agente para autorização.
4. Validar o JSON sem campos extras, usar representação canônica RFC 8785 e SHA-256 para comparar a intenção. Em uma transação, verificar concessão, inserir pedido e tarefa ou recuperar o registro existente. Enfileirar só depois do commit. Reconciliar tarefas já gravadas após reinício.
5. Projetar o estado local para a enumeração remota. Um estado não mapeado vira unknown e impede avanço automático. A resposta filtrada informa a referência externa sem expor o identificador interno de outra credencial.

## Avisos
task.changed pede releitura, task.activity sinaliza que há novos eventos, resync força reconciliação e heartbeat mede presença. O cursor do feed e a sequência de uma conversa são independentes. O servidor não repassa o barramento inteiro. Usar polling como alternativa ao WebSocket. A prova de implantação deve verificar a remoção de segredos em cada tipo de evento.
