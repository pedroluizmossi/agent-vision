# 0065. O daemon decide com que CLI, conta, modelo e esforço a tarefa roda

- **Estado:** aceita
- **Data:** 2026-12-25

## Contexto

Cada tela montava sozinha a escolha de CLI, conta, modelo e esforço, e os padrões ficavam no `localStorage` do app. O que
uma tela esquecia de mandar se perdia em silêncio:

- o novo chat, a pergunta rápida e o assistente de planejamento não mandavam a conta do Claude Code, e gastavam sempre
  da principal, mesmo com outra escolhida como padrão;
- bots, agendamentos, workflows e o `av run` não tinham como ler os padrões, e ignoravam a conta e o modelo;
- "sem conta" podia ser "quero a principal" ou "a tela esqueceu", e o daemon não distinguia;
- a tarefa cuja conta saía da lista passava a rodar na principal, sem aviso.

## Decisão

Uma regra só, pura, em `crates/core/src/run_choice.rs`, aplicada em todo envio (`Manager::settle_choice`). O que não foi
pedido sai da primeira camada que tiver uma resposta:

| Camada | CLI | Conta | Modelo e esforço |
| --- | --- | --- | --- |
| Pedido | sim | sim | sim |
| Tarefa de origem | não | sim | não |
| Preset | sim | não | sim, só na CLI dele |
| Projeto (ou o espaço de que ele herda) | sim | sim | não |
| Padrões do usuário | sim | sim | só o modelo, um por CLI |
| CLI | a primeira instalada | a principal | os dela |

- **Ausente é "não informei"; texto vazio é "quero o padrão da CLI"**, em `model` e `effort`. Sem a diferença, limpar o
  modelo no Delegar voltaria ao modelo padrão do usuário.
- **O preset fecha modelo e esforço.** Preset sem modelo é o padrão da CLI, como ele já dizia, e não o do usuário. O mesmo
  vale para um [nível de modelo](0051-niveis-de-modelo.md) e para um modelo de tarefa.
- **A tarefa guarda o resultado**, com o nome da conta (também a principal) e a origem de cada escolha (`chosen_by`). Mudar
  um padrão não muda tarefa que já existe, e o reenvio repete a escolha em vez de refazê-la.
- **Conta fora da lista é erro**, no envio e em cada turno. Cair na principal gastaria do plano errado.
- **Os padrões do usuário moram no daemon** (`settings`, chave `run_defaults`). O app manda uma vez os que tinha no
  navegador, e eles só valem se o daemon ainda não tiver nenhum.
- **O app pergunta em vez de repetir a regra:** `GET /api/run-choice` diz com o que uma tarefa rodaria e de onde sai cada
  escolha. As telas mostram essa resposta e mandam só o que o usuário mudou.
- **O catálogo de modelos é por conta:** planos diferentes podem oferecer modelos diferentes.

## Alternativas descartadas

- **Pôr o seletor de conta em cada tela que faltava:** a próxima tela esqueceria de novo, e os bots continuariam sem ver
  os padrões.
- **Conta no preset:** o preset descreve um papel e vai na exportação; a conta é de uma máquina. Pelo mesmo motivo, a
  conta do projeto não sai na exportação.
- **Modelo no projeto:** já existe o preset do projeto, que traz modelo e esforço juntos.
- **Lembrar no navegador o último agent usado no chat:** seria mais uma camada, invisível para o daemon, por cima do
  padrão do projeto.

## Consequências

- Bots, agendamentos, workflows, o `delegate` e o `av run` passam a usar o modelo e a conta padrão. Quem tinha um padrão só
  para o Delegar pode ver o consumo mudar de conta ou de modelo.
- Quem chama a API e omite `model` recebe o modelo padrão do usuário. Para o da CLI, mande texto vazio.
- Com `preset_id` e sem `model`, a tarefa passa a receber o modelo e o esforço do preset, que antes o cliente copiava.
- O novo chat começa pelo agent do projeto ou pelo padrão, e não pelo último usado.
- Tarefa antiga sem conta gravada continua na principal.
