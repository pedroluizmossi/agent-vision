---
id: validacao-agents
title: Validação para agents
title_en: Validation for agents
category: operations
order: 504
icon: ListChecks
keywords: [testes, verificação, revisão, evidência, CI, validation]
---

# Validação para agents

Valide o comportamento pedido com a menor verificação que detectaria o erro. A resposta "terminei" e o estado
`completed` só dizem que o turno acabou bem.

## Roteiro

1. **Confira o escopo:** rode `git status --short` e `git diff --check`, e leia o diff. Arquivos novos só aparecem no `status`.
2. **Reproduza:** numa correção, veja o teste falhar sem a mudança e passar com ela.
3. **Rode os testes relacionados**, com a tabela abaixo.
4. **Use o resultado:** se a mudança é visível, abra a tela ou rode o comando de verdade.
5. **Repita depois do merge:** o teste na worktree não cobre a combinação com outros trabalhos.

## O que rodar neste repositório

Execute a partir da raiz. Troque os textos entre `<>`.

| Mudou | Comando |
| --- | --- |
| Core | `cargo test -p av-core <filtro>` |
| Daemon | `cargo test -p av-daemon <filtro>` |
| CLI | `cargo test -p av <filtro>` |
| App | `cd app && pnpm typecheck && pnpm vitest run src/<arquivo>.agent.test.tsx` |
| Documentação | `cd app && pnpm vitest run src/documentation.test.ts` |
| Site ou links de `docs/` | `cd site && pnpm build` |
| Rotas ou variáveis documentadas | `cargo test -p av-daemon --test docs` |
| Tipo Rust com `ts-rs` | `cargo bindings`, e confira `app/src/bindings/core.ts` |

Num filtro do Cargo, confira a contagem: `0 passed` com tudo em `filtered out` sai com sucesso e **não testou nada**.
Rode a suíte inteira só se o usuário pedir. O CI roda tudo. Os detalhes estão em [Testes](../contribuir/testes.md).

Referências de CLI, MCP, atalhos e compatibilidade são geradas. Use os comandos do
[`AGENTS.md`](../../AGENTS.md#convenções) em vez de editar esses arquivos.

## Validar o trabalho de uma subtarefa

Por MCP, leia `result` com `diff: true`. Um diff cortado não basta para aprovar: peça um revisor com `review`, que pode
ler arquivo por arquivo. Fora de uma tarefa, a CLI mostra o mesmo trabalho:

```sh
av diff 1f81 --stat
av diff 1f81
av logs 1f81 --only tool,error
```

Procure no log o comando que a resposta diz ter rodado e o resultado dele. Confira também os arquivos fora do escopo.

## Relatar

Separe o que passou, o que falhou e o que não foi conferido:

```text
Mudou: src/signup.ts recusa e-mail vazio.
Passou: pnpm vitest run src/signup.test.ts (4 testes). O caso novo falhava antes da correção.
Não conferi: a tela no Windows.
```

O exemplo é fictício. Não copie resultados que você não viu, e não escreva que o CI passou antes de ele terminar.
Se um teste falhar por um motivo que já existia, mostre como você confirmou isso.
