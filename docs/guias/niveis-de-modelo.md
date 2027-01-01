---
id: niveis-de-modelo
title_en: Model levels
category: settings
order: 20
icon: SlidersHorizontal
keywords: [níveis, modelos, leve, médio, forte, economizar, levels, models, light, standard, strong]
---

# Níveis de modelo

Associe um modelo a cada nível de trabalho. Por exemplo, reserve o nível forte para investigar
uma falha e o médio para implementar a correção planejada. Ao delegar, o agent pede um nível
e o app usa a configuração correspondente.

| Nível | No `delegate` | Para que serve | Padrão |
| --- | --- | --- | --- |
| Leve | `light` | Escrever Markdown, resumir, extrair dados, mudança pequena já descrita em detalhe | Claude Code, `haiku` |
| Médio | `standard` | Implementar um plano pronto, escrever testes, revisão comum | Claude Code, `sonnet` |
| Forte | `strong` | Achar a causa, planejar, dividir o trabalho, revisar o que é arriscado | Claude Code, `opus` |

## Configurar

Em **Configurações → CLIs → Níveis de modelo**, clique no seletor de cada um e escolha a CLI, o modelo e o
esforço, como no chat. A escolha é gravada na hora. Para usar modelos do OpenCode no nível leve, por exemplo, escolha **Oh My Pi** e um modelo dele. A
mudança vale para o que ainda não começou.

Se a CLI de um nível não está instalada, a tela avisa, e as tarefas desse nível são recusadas.

## Como o nível é usado

Um agent que divide o trabalho vê os níveis em `list_agents`, com quem atende cada um, e passa `level` ao `delegate`
([orquestração](orquestracao.md)). Vale também para as sessões do terminal. Você pode pedir no prompt, por exemplo:

> Divida esta migração em tarefas. Decida você o que mudar em cada arquivo e delegue as edições no nível leve.

- **Preset ou nível, não os dois.** O preset já diz a CLI e o modelo; o pedido com os dois é recusado.
- **O modelo escrito no pedido vale mais** que o do nível. Uma CLI diferente da do nível é recusada.
- Um [modelo bloqueado](../referencia/api-rest.md#modelos-bloqueados) continua bloqueado, também dentro de um nível.

## O que ajuda a economizar

- Um pedido claro deixa a execução barata: peça ao modelo forte que decida tudo e descreva o que fazer em cada arquivo.
- Se o leve erra com frequência num tipo de tarefa, suba só aquele tipo.

O custo de cada subtarefa aparece na tarefa dela e em [Uso](app/uso.md).
