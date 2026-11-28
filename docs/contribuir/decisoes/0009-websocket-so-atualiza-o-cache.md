# 0009. No app, o WebSocket só atualiza o cache do TanStack Query

- **Estado:** aceita
- **Data:** 2026-11-24 (commit `1c1dae9`, migração para o TanStack)

## Contexto

O app mostra dados que mudam o tempo todo (tarefas rodando, eventos, limites, sessões) e recebe as
mudanças pelo WebSocket do daemon. Guardar o que chega pelo WebSocket num estado paralelo ao das
consultas HTTP cria duas fontes para a mesma informação, que divergem depois de uma reconexão ou de uma
mensagem perdida.

## Decisão

Os dados do app vêm das consultas do TanStack Query (`app/src/lib/daemon.ts`). O WebSocket do daemon
**só atualiza o cache** do Query: insere ou troca a entrada (`upsertTask`, eventos novos, limites) ou
invalida a consulta para ela ser relida.

## Consequências

- Não crie estado paralelo (store, contexto) com dados do daemon.
- Ao (re)conectar, o app invalida tudo e relê da API.
- Um cliente que fica para trás recebe `{"kind":"resync"}` com o último evento de cada tarefa ativa e
  busca só o que falta (`events?after=`).
- Nunca há tarefas, projetos ou histórico no `localStorage`
  ([Armazenamento](../../conceitos/armazenamento.md#o-que-o-app-guarda)).
- Ver [Arquitetura](../../conceitos/arquitetura.md#o-websocket-só-atualiza-o-cache).
