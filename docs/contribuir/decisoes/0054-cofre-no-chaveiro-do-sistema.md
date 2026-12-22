# 0054. Cofre no chaveiro do sistema

- **Estado:** aceita
- **Data:** 2026-12-22

## Contexto

As conexões exigiam exportar uma variável ou instalar um gerenciador com CLI. Os benchmarks guardavam
uma chave em arquivo ao lado do banco. A proposta de Patrick no [PR 118](https://github.com/pedroluizmossi/agent-vision/pull/118)
centraliza a guarda no chaveiro e mantém referências no SQLite.

## Decisão

O daemon usa Secret Service no Linux e Credential Manager no Windows, com serviço separado pelo caminho
canônico do banco. O core só conhece nomes e metadados. O painel consulta usos nas configurações dos
consumidores. As rotas do cofre exigem o token mestre. Isso revisa a regra de guarda de credenciais
da decisão 0005 e amplia as origens da 0013. O core continua sem rede.

Uma falha no chaveiro não pode mudar a credencial usada. Escolher variável ou comando continua sendo
uma ação explícita. A chave dos benchmarks exige recadastro e tem entrada privativa do host, fora da
gramática de nomes reutilizáveis. Um pacote importado não autoriza um servidor a receber um segredo local.

## Consequências

Mover o banco ou trocar a conta pode exigir recadastrar valores. Banco e chaveiro não têm transação
conjunta. A interface distingue ausência e falha de acesso. Um consumidor autorizado recebe o valor e
precisa ser confiável. Consulte os [limites de segurança](../../conceitos/seguranca.md#cofre).
