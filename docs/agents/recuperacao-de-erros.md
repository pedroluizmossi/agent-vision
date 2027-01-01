---
id: diagnostico
title: Diagnóstico e recuperação
title_en: Troubleshooting
category: operations
order: 505
icon: Wrench
keywords: [diagnóstico, erros, falhas, travou, problemas, recuperação, troubleshooting, errors]
---

# Diagnóstico e recuperação de erros

Procure o sintoma, confira a causa e só então aja. A página serve para pessoas e para agents. Nos exemplos, `1f81` é o
começo do ID da tarefa.

**Agents:** confira o escopo autorizado antes de fazer commit, guardar alterações com stash, cancelar, descartar,
mesclar, antecipar uma tarefa ou parar o daemon.
Dentro de uma tarefa (`AV_TASK` no ambiente), use as ferramentas MCP e relate ao usuário o que depende da CLI ou do app.

## Primeiros comandos

```sh
av daemon status               # o daemon responde? a versão bate com a da CLI?
av doctor                      # CLIs, logins, plugins e falhas, com o que resolve
av show 1f81                   # estado e motivo
av logs 1f81 -n 30             # fim da conversa
av daemon logs --level warn    # avisos e erros, também com o daemon parado
```

| Sintoma | Vá para |
| --- | --- |
| `não foi possível falar com o daemon` | [Daemon fora do ar](#daemon-fora-do-ar) |
| CLI e daemon em versões diferentes | [Versões diferentes](#versões-diferentes) |
| A tarefa não começa | [Parada na fila](#tarefa-parada-na-fila) |
| A tarefa roda, mas não avança | [Rodando sem avançar](#tarefa-rodando-sem-avançar) |
| A tarefa falhou ou foi interrompida | [Tarefa falhou](#tarefa-falhou) |
| `blocked` ou **Entrega retida** | [Entrega retida](#entrega-retida) |
| Falta `delegate`, ou ele é recusado | [Delegação](#delegação-indisponível-ou-recusada) |
| `nenhuma subtarefa sua com id` | [Subtarefa não encontrada](#subtarefa-não-encontrada) |
| Falta um arquivo na subtarefa | [Isolamento](#a-subtarefa-não-vê-um-arquivo) |
| O merge não entra | [Merge recusado](#merge-recusado) |
| As ferramentas MCP não aparecem | [MCP no terminal](#mcp-não-aparece-no-terminal) ou [na tarefa](#ferramenta-mcp-falta-numa-tarefa) |

## Daemon

### Daemon fora do ar

- **Causa:** ele foi parado, caiu, não conseguiu subir ou atende em outro endereço.
- **Confira:** `av daemon status` e `av daemon logs --level warn`. Veja se `AV_ADDR` é o mesmo para a CLI e o daemon.
- **Aja:** abra o app ou rode `av daemon`, que ocupa o terminal. Se o log diz que o banco `já está em uso por outro daemon`,
  outro processo usa esse banco: ache-o em vez de apagar o arquivo `.lock`.
- **Confirme:** `av daemon status` sai com `0`. As tarefas que rodavam podem estar [interrompidas](#tarefa-falhou).

Se só a janela não abre no Linux, veja [O app não abre](../comecar/daemon-e-app.md#o-app-não-abre-no-linux).

### Versões diferentes

- **Causa:** o `av` ou o app foi atualizado com um daemon antigo ainda no ar.
- **Confira:** `av daemon status` mostra as duas versões.
- **Aja:** espere as tarefas acabarem e rode `av daemon restart`, que **interrompe o que estiver rodando**. No app, use
  **Trocar agora**. O daemon embutido só troca ao reabrir o app.
- **Confirme:** o aviso some em `av daemon status`.

## Tarefas

### Tarefa parada na fila

- **Confira:** a linha **esperando** de `av show 1f81`.

| Espera | O que fazer |
| --- | --- |
| Horário | Aguarde a hora marcada |
| Outra tarefa | Veja a anterior. Se ela falhar ou for cancelada, esta é cancelada |
| Projeto pausado | `av projects` confirma; `av resume <projeto>` retoma |
| Vaga ou fila de subtarefas | Aguarde uma terminar, ou mude os [limites](../referencia/ambiente.md#limites-de-subtarefas) |

- **Aja agora:** `av start 1f81` pula essas esperas. Uma tarefa planejada continua esperando o aceite das dependências dela.
- **Confirme:** `av show 1f81` mostra a tarefa rodando.

### Tarefa rodando sem avançar

- **Confira:** a linha **esperando** de `av show 1f81` e o último evento de `av logs 1f81 -f`.

| Causa | O que fazer |
| --- | --- |
| O agent perguntou e espera | Responda na conversa, no app |
| Comando em segundo plano | Aguarde, ou pare o comando na conversa |
| Comando longo em primeiro plano | **Mandar para o segundo plano**, ao lado do comando (menos no Antigravity) |
| O provedor não responde | A CLI tenta de novo sozinha; a conversa mostra a tentativa |
| Aguarda subtarefas (`waiting`) | Ache a que falta com `av tree 1f81` |

- **Aja por último:** `av kill 1f81` cancela a tarefa e as subtarefas. Depois, `av send 1f81 "Continue de onde parou"` retoma.
- **Confirme:** aparecem eventos novos, ou o estado muda.

Para um servidor que precisa ficar de pé, use os [Serviços](../guias/servicos.md). Assim ele não segura a tarefa.

### Tarefa falhou

- **Confira:** `av show 1f81` e `av logs 1f81 --only error,result`.

| Causa | O que fazer |
| --- | --- |
| Limite de uso | Espere renovar, ou continue com outro agent no app |
| Login | Entre na CLI com a mesma conta da tarefa (**Fazer login**, no app) e reenvie |
| Rede | Confira a conexão e reenvie |
| Contexto esgotado | **Nova tarefa com resumo**, no app |
| Tempo máximo | Divida o pedido ou aumente o prazo. Reenviar igual repete o limite |
| Interrompida pelo reinício do daemon | `av send 1f81 "Continue de onde parou"` |

- **Aja:** `av retry 1f81` reenvia como tarefa nova. Antes, leia `av diff 1f81`: o trabalho parcial pode estar na worktree antiga,
  e a tarefa nova não o recebe.
- **Confirme:** `av wait <id da tarefa nova>` sai com `0`.

Veja também [Falhas](../guias/app/tarefa.md#falhas).

### Entrega retida

- **Causa:** o resultado de uma subtarefa não pôde voltar a quem delegou. Falta a sessão, a worktree foi encerrada ou a CLI não está instalada.
- **Confira:** o motivo no aviso da conversa de quem delegou.
- **Aja:** corrija o motivo e use **Tentar de novo** no aviso. Sem sessão ou worktree, leia o resultado com
  `av show <id da subtarefa>` e siga numa tarefa nova.
- **Confirme:** a tarefa sai de `blocked`. Veja [Entregas de subtarefas](../conceitos/ciclo-da-tarefa.md#entregas-de-subtarefas).

## Delegação

### Delegação indisponível ou recusada

Sem `delegate` na lista, a tarefa é só leitura, é uma revisão, usa um preset com **Pode delegar para** vazio, está no último nível
ou ainda espera a aprovação do plano. Numa sessão do terminal, veja [MCP no terminal](#mcp-não-aparece-no-terminal).

Se a ferramenta existe e recusa, a mensagem diz a causa:

| Mensagem | O que fazer |
| --- | --- |
| `limite de N níveis de subtarefas atingido` | Faça o trabalho na tarefa atual |
| `preset ... não existe ou não está liberado` | Escolha um dos que `list_agents` mostra |
| `esta tarefa só delega para os presets` | Passe um desses em `preset` |
| `a CLI do ... não está instalada` | Use outro agent, ou instale a CLI |
| `use preset ou level, não os dois` | Mande só um |

- **Confirme:** `delegate` devolve um ID. Ficar na fila é normal: a subtarefa abre quando houver vaga.

As regras estão em [Quem recebe as ferramentas](../guias/orquestracao.md#quem-recebe-as-ferramentas).

### Subtarefa não encontrada

- **Causa:** cada tarefa só alcança as subtarefas que ela criou. No terminal, a CLI reaberta é outra sessão, também com `--resume`.
- **Confira:** `av show 1f81`, fora de uma tarefa. Se a mensagem diz que o ID é ambíguo, use mais caracteres.
- **Aja:** siga pelo app ou com `av diff 1f81` e `av send 1f81 "..."`. Não delegue o mesmo trabalho de novo.
- **Confirme:** `av show 1f81` traz a tarefa certa.

## Worktrees e merge

### A subtarefa não vê um arquivo

- **Causa:** a worktree parte do último commit. Mudanças sem commit e arquivos ignorados, como `.env` e `node_modules`, não vão junto.
- **Confira na pasta de origem:** `git status --short` e `git check-ignore -v <arquivo>`.
- **Aja:** descreva a mudança no pedido. Se a subtarefa precisar dos arquivos, faça commit apenas das suas mudanças,
  se autorizado, e delegue de novo. Para um arquivo ignorado sem segredos, confira o
  [`.worktreeinclude`](../conceitos/worktrees.md#arquivos-que-o-git-ignora). Instale as dependências dentro da worktree.
- **Confirme:** peça à tarefa nova para ler o arquivo. Um commit feito depois não entra numa worktree já aberta.

### Mudança apareceu na pasta errada

- **Causa:** a tarefa não rodou isolada. Um preset sem worktree e uma pasta fora do Git usam a pasta de origem.
- **Confira:** `av show 1f81` mostra a pasta e, se houver, a worktree e a branch.
- **Aja:** separe as mudanças com `git diff` antes de desfazer qualquer coisa, porque pode haver trabalho de outra pessoa.
  Na próxima, use `av run -w` ou `isolated: true`.
- **Confirme:** `av show` da tarefa nova mostra uma branch `av/<id>`.

### Merge recusado

Uma recusa não altera o projeto. A worktree continua aberta.

| Mensagem | O que fazer |
| --- | --- |
| `conflito ao mesclar em ...` | Peça à mesma tarefa para atualizar a branch e resolver os arquivos listados |
| `o projeto tem mudanças locais em arquivos que a tarefa alterou` | Preserve as alterações alheias. Só faça commit ou guarde as suas com autorização |
| `um revisor ainda roda nesta worktree` | Espere a revisão terminar |
| `há conflitos não resolvidos na worktree` | Peça à tarefa para terminar a resolução |
| `uma worktree criada a partir desta` | Mescle ou descarte antes a da subtarefa citada |
| `o projeto está com o HEAD destacado` | Abra uma branch na pasta do projeto |
| `a tarefa não alterou nenhum arquivo` | Não há o que mesclar. Leia a resposta; se ela basta, descarte a worktree |

- **Confira:** `av diff 1f81 --stat` e, na pasta do projeto, `git status --short`.
- **Aja:** por exemplo, `av send 1f81 "Atualize a branch com a do projeto, resolva os conflitos e rode os testes" -f`.
- **Confirme:** depois de `av merge 1f81`, a tarefa fica `completed`. Rode os testes na pasta do projeto.

Não use `av discard` para sair de um conflito: ele apaga o trabalho. Os outros casos estão em
[Revisar, mesclar e descartar](../conceitos/worktrees.md#revisar-mesclar-e-descartar).

## MCP

### MCP não aparece no terminal

- **Confira na pasta do projeto:**

  ```sh
  av mcp clis      # a CLI está ligada? a skill está em dia?
  av mcp status    # o que esta pasta recebe e o que ficou de fora
  ```

| Causa | O que fazer |
| --- | --- |
| A CLI não está ligada | `av mcp install codex` (ou `claude_code`, `omp`, `agy`) |
| `delegação pelo terminal: desligada` | O usuário liga em **Visão do projeto → Delegação pelo terminal** |
| A pasta não é de um projeto | Cadastre o projeto no app |
| `av` e daemon em versões diferentes | Veja [Versões diferentes](#versões-diferentes) |

- **Confirme:** reconecte o MCP na CLI e chame `list_agents`.

Dentro de uma tarefa, o servidor `agent-vision` do terminal responde vazio de propósito. Use o `agent_vision`, que o daemon entrega.

### Ferramenta MCP falta numa tarefa

- **Causa:** a conexão está desligada, fora do ar ou com a credencial recusada, ou a ferramenta escreve e a tarefa é só leitura.
- **Confira:** a seção **Ferramentas** da tarefa, no app, lista o que ficou de fora e por quê. Teste com
  `av connections test <nome>`. No Oh My Pi, procure com `av_tools`.
- **Aja:** corrija a [conexão](../guias/conexoes.md#o-que-a-tarefa-recebeu) e abra uma conversa nova. Uma já aberta pode manter a lista antiga.
- **Confirme:** a ferramenta aparece na seção **Ferramentas**.

### MCP responde 401

- **Causa:** o token da tarefa não vale mais, ou a chamada usou outro. Cada tarefa tem o seu, e o token mestre não serve.
- **Confira:** se o erro cita o nome de uma conexão, é o servidor dela que recusou a credencial.
- **Aja:** para a conexão, corrija a [credencial](../guias/conexoes.md#credencial). Para a tarefa, envie uma mensagem num turno novo.
  Não copie um token de outro processo.
- **Confirme:** chame de novo uma ferramenta de leitura que a tarefa tenha, como `list_agents`.

## Ainda sem causa

Junte o sintoma, o ID e a hora, sem tokens nem conteúdo privado:

```sh
av daemon logs --search 1f81
av diagnostics export -o diagnostico.json
```

Leia o arquivo antes de enviá-lo. Onde cada log fica está em [Logs](../comecar/daemon-e-app.md#logs).
