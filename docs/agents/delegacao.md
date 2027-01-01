---
id: delegacao-agents
title: Delegação para agents
title_en: Delegation for agents
category: operations
order: 503
icon: Network
keywords: [delegar, subtarefas, prompt, merge, worktree, delegation]
---

# Delegação para agents

Delegue quando outro agent, um modelo mais barato ou o paralelismo trouxer um ganho claro. Uma mudança pequena
sai mais barata se você mesmo a fizer. Os parâmetros de cada ferramenta estão em [MCP](../referencia/mcp.md).

No Oh My Pi, as ferramentas de delegação levam o prefixo `av_`, como `av_delegate`.

## O ciclo

1. `list_agents`: veja os presets e os [níveis de modelo](../guias/niveis-de-modelo.md).
2. `delegate`: crie a subtarefa e guarde o ID. Mande juntas as que não dependem uma da outra.
3. Siga com outro trabalho. Sem nada a fazer, encerre o turno: o resultado abre outro.
4. `result` com `diff: true`: leia a resposta e a mudança.
5. `send`: peça o ajuste na mesma subtarefa.
6. Se a subtarefa rodou isolada, use `merge` para integrar a entrega aprovada. Use `discard` só com autorização para excluir a worktree e a branch.
7. Rode a [validação](validacao.md) na sua pasta, com tudo integrado.

**Numa sessão do terminal o resultado não chega sozinho.** Chame `wait` até `done`; cada chamada espera no máximo 50 s.

## Onde a subtarefa roda

| Pedido | Pasta | Vê o que você não commitou? |
| --- | --- | --- |
| Pode escrever, num repositório Git | Worktree própria, a partir do último commit | Não |
| Só leitura, ou preset sem worktree | A sua | Sim |
| `review` com o ID de outra subtarefa | A worktree da subtarefa revisada | Não vê a sua pasta |
| Pode escrever, fora de um repositório Git | A sua | Sim |

`isolated` muda a escolha padrão. Se a subtarefa precisa de algo que você ainda não commitou, há três saídas: fazer o commit
se você tiver autorização, descrever a mudança no prompt ou deixar essa parte com você. Duas subtarefas na mesma
pasta podem se sobrescrever: dê arquivos diferentes a cada uma.

## Escrever o prompt

A subtarefa não vê a sua conversa. Inclua o objetivo, o contexto, os limites, a verificação e o que responder.

```json
{
  "level": "standard",
  "role": "Implementador",
  "isolated": true,
  "prompt": "Objetivo: recusar e-mail vazio no cadastro.\nContexto: a validação fica em src/signup.ts; mantenha o formato de erro atual.\nLimites: edite só src/signup.ts e src/signup.test.ts. Não faça push.\nVerificação: crie um teste que falhe sem a correção e rode só esse arquivo.\nResposta: arquivos mudados, comando rodado, resultado e o que ficou sem conferir."
}
```

Os caminhos são fictícios. Com um preset adequado, use `preset` no lugar de `level`: os dois juntos são recusados.

## Revisar sem colar o diff

Depois que a subtarefa parar, delegue a um preset de revisão com o ID dela:

```json
{
  "preset": "Revisor",
  "review": "1f81",
  "prompt": "O pedido era recusar e-mail vazio no cadastro. Confira o caso vazio, o só com espaços e o formato do erro. Rode o teste do cadastro."
}
```

O revisor lê a mudança com `changes`. Mande cada conserto com `send` à subtarefa **revisada**, e não ao revisor.
Espere o revisor terminar antes de chamar `merge` ou `discard`. Enquanto a revisão roda, essas ações são recusadas.

## Se você é a subtarefa

- **Dúvida que bloqueia:** encerre o turno com a pergunta, começando por `Pergunta:`.
- **Algo que afeta quem delegou:** `notify_parent`, e continue.
- **Problema confirmado numa revisão:** `report_finding`, um por vez.
- **Mudança de que outra subtarefa depende:** `list_siblings` e `notify_sibling`.
- **Fim:** diga o que mudou, o que rodou e o que falta conferir. Não deixe um servidor nem uma vigia de CI rodando,
  porque o comando segura a entrega.

## Esperar o que você não delegou

Use `watch` com o ID da tarefa, do workflow ou com o endereço do pull request, e encerre o turno. Só a conversa que
fala com o usuário recebe essa ferramenta. Veja [as regras da espera](../guias/orquestracao.md#esperar-algo-que-não-foi-delegado).

## Deu errado?

Veja [delegação indisponível ou recusada](recuperacao-de-erros.md#delegação-indisponível-ou-recusada),
[isolamento](recuperacao-de-erros.md#a-subtarefa-não-vê-um-arquivo) e [merge](recuperacao-de-erros.md#merge-recusado).
