# Diagramas

Diagramas interativos do agent-vision, gerados com o [archify](https://github.com/tt-a1i/archify) a partir do
código. Cada caixa cita os trechos do repositório que a sustentam, com link para o GitHub no commit em que o
diagrama foi feito.

O mapa da central reaproveita os arquivos do app e do daemon. Veja [como editar o mapa](../contribuir/documentacao.md#mapa-de-arquitetura).

O GitHub não mostra HTML na visualização do repositório. Abra [`index.html`](index.html) no navegador, a partir
de um clone, para explorar todos lado a lado. Cada arquivo também abre sozinho.

| Diagrama | Tipo | O que responde | Página relacionada |
| -------- | ---- | -------------- | ------------------ |
| [Daemon](arquitetura-do-daemon.html) | arquitetura | Rotas, Manager, Runner, SQLite, barramento, MCP, PTY e integrações | [Arquitetura](../conceitos/arquitetura.md) |
| [App desktop](arquitetura-do-app.html) | arquitetura | Como o app React/Tauri se organiza e fala com o daemon | [Arquitetura](../conceitos/arquitetura.md) |
| [Turno de uma tarefa](turno-de-uma-tarefa.html) | sequência | Do `POST /api/tasks` à resposta no app, com o `resync` | [Arquitetura](../conceitos/arquitetura.md) |
| [Delegação entre agents](delegacao-entre-agents.html) | sequência | Como uma tarefa delega pelo MCP e recebe o resultado | [Orquestração](../guias/orquestracao.md) |
| [Uso e custo](uso-e-custo.html) | fluxo de dados | De onde vem cada número da tela Uso | [Custos e limites](../conceitos/custos-e-limites.md) |
| [Ciclo da tarefa](ciclo-da-tarefa.html) | estados | Os estados de uma tarefa e o que decide cada transição | [Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md) |
| [Ciclo de um serviço](ciclo-de-um-servico.html) | estados | Os estados de um serviço da janela Serviços | [Serviços](../guias/servicos.md) |

## Como atualizar

A fonte de cada diagrama é um JSON em [`fontes/`](fontes/), com os componentes, as ligações e as fontes no código
(`meta.repository.revision` fixa o commit). Para mudar um diagrama, edite o JSON, atualize a revisão para um commit
que já esteja no GitHub e gere de novo:

```sh
node <pasta-do-archify>/bin/archify.mjs finalize <tipo> docs/diagramas/fontes/<nome>.json \
  docs/diagramas/<nome>.html --repo-root . --quality showcase --out-dir .archify/<nome> --json
```

`<tipo>` é `architecture`, `sequence`, `lifecycle` ou `dataflow`, conforme o `diagram_type` do JSON. O comando confere
o esquema, as fontes citadas e a leitura no navegador, e só grava o HTML se tudo passar. Ele também deixa um recibo
`<nome>.delivery.json` ao lado do HTML; os recibos estão no `.gitignore`.

Os diagramas mostram o código no commit fixado: quando o comportamento mudar, o diagrama fica desatualizado até
ser gerado de novo. As páginas de `docs/` continuam sendo a referência.
