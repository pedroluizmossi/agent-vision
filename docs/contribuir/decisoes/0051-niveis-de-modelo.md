# 0051. Níveis de modelo na delegação

- **Estado:** aceita
- **Data:** 2026-12-22
- **Origem:** a parte de delegação da decisão "Níveis de modelo e workflow escrito pela IA", do fork de Patrick Alves
  ([PR 118](https://github.com/pedroluizmossi/agent-vision/pull/118)). Os workflows não vieram.

## Contexto

Um dos usos da orquestração é gastar menos: um modelo forte analisa e decide, e modelos baratos executam. O agent que
divide o trabalho, porém, não tinha como saber qual era o modelo barato desta máquina. Escolhia um id de cabeça, que
podia não existir, ou delegava tudo no padrão da CLI. Fazer um preset por papel e por modelo resolve, mas multiplica
presets, e trocar o modelo barato pede mexer em todos.

## Decisão

**Nível** é o que o trabalho pede: `light`, `standard` ou `strong`. O usuário diz num lugar só que CLI, modelo e
esforço atendem cada um. O `delegate` aceita `level`, e `list_agents` mostra os três, com quando usar.

- São três, e não uma lista livre: quem escolhe é um modelo, e nomes fixos com significado são mais fáceis de acertar.
  O caso fora disso continua com `agent` e `model`.
- O nível vira CLI e modelo na abertura da tarefa, que guarda os dois. Mudar a configuração vale só para as próximas.
- `level` com `preset` é erro. O preset já tem CLI e modelo, e o nível trocaria os dois sem o usuário perceber.
- `level` com uma `agent` de outra CLI também é erro. O `model` escrito no pedido vale mais que o do nível.
- O padrão são os três tamanhos do Claude Code, para funcionar sem configurar nada.
- A configuração fica no daemon (`settings`, chave `model_levels`) e só o token mestre a muda.

## Alternativas descartadas

- **Escolher o modelo sozinho pelo preço:** preço não diz se o modelo dá conta, e o usuário tem planos e cotas que o
  preço por token não mostra.
- **O nível trocar o modelo de um preset:** dá para pedir `preset` com `model`. O nível traria também outra CLI.

## Consequências

- A instrução das ferramentas de delegação passa a pedir o menor nível que dá conta quando não há preset para o papel.
  Quem delegava sem dizer o modelo pode passar a usar modelos mais baratos.
- Sem o Claude Code instalado e sem nada salvo, os três níveis usam a CLI instalada com o modelo padrão dela
  ([0052](0052-paridade-entre-as-clis.md)): para gastar menos, é preciso escolher os modelos. `list_agents` marca as que faltam.
