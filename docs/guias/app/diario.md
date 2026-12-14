---
id: diario
title: Diário
title_en: Journal
category: monitoring
order: 50
icon: NotebookText
---

# Diário: resumos e panoramas

O diário guarda o que dá para entender depois sobre o trabalho dos agents, sem reler o log inteiro
([decisão 0014](../../contribuir/decisoes/0014-diario-falas-gravadas-e-resumos-sob-demanda.md)). Ele tem
três camadas:

| Camada | Quando nasce | Onde aparece |
| --- | --- | --- |
| **Fala** | o narrador do [mural ao vivo](ao-vivo.md) fala sobre um lote de eventos | no mural, que carrega as falas recentes ao abrir |
| **Resumo** | você pede, numa tarefa ou sessão | vista **Resumo** da tarefa e da sessão |
| **Panorama** | você pede, por projeto e período | bloco **Panorama** na [visão do projeto](projeto.md) |

Nada roda sozinho além do narrador, e ele só com o mural aberto. Resumo e panorama só rodam por um clique,
depois da estimativa.

## Resumo de uma tarefa ou sessão

Na tela da tarefa (ou da sessão local), escolha a vista **Resumo** e clique **Resumir**. Antes de rodar, o
app mostra:

- o modelo e quem recebe o conteúdo (o host da API ou a CLI);
- os tokens estimados (a entrada e o teto da saída) e o custo, quando o modelo tem preço conhecido;
- quantos trechos e chamadas vão ser feitos, quando a evidência não cabe numa chamada só;
- um aviso em vermelho quando a evidência vai sair da máquina (API fora do loopback).

O resumo não lê o log bruto. Ele lê uma **evidência compacta**, montada por código: os pedidos e as
respostas finais de cada turno inteiros, uma linha por chamada de ferramenta, os erros completos, os
arquivos criados ou editados (e os do diff da worktree), os testes e builds com o resultado, o fim da
tarefa e as subtarefas (na sessão, a entrega do resultado delas, que não conta como pedido). As falas do narrador entram só como pistas de linha do tempo. Tudo passa por um
filtro que remove os segredos que ele reconhece (tokens com prefixo conhecido, `Bearer ...`, campos como
`password` e `api_key`, chaves privadas).

O resumo tem as seções **Pedido**, **Feito**, **Decisões**, **Pendências**, **Arquivos**, **Testes** e
**Riscos**. Cada item mostra, à direita, as posições da evidência de onde saiu (`#12` é o `seq` do evento
da tarefa, ou a posição na conversa da sessão).

- **Atualizar** lê só o que veio depois do último resumo, mais o resumo anterior, e grava uma versão nova.
- **Gerar de novo** resume desde o começo, também numa versão nova. As anteriores ficam no seletor de
  versão; a lixeira apaga só a versão escolhida.
- **Exportar** copia o resumo em Markdown, como rascunho de descrição de PR (pedido, feito, decisões,
  testes, pendências e riscos) ou como rascunho de mensagem de commit (título curto e o feito em tópicos).

Quando a evidência passa do orçamento por chamada (**Evidência por chamada**, nas configurações), ela é
dividida por turno do usuário: cada trecho vira um resumo parcial, guardado no diário, e um passo final
junta tudo.

O resumo roda em segundo plano, como um job: a vista mostra o passo, o custo até agora e **Cancelar**, e
dá para sair da tela ou fechar o app enquanto ele roda (com o
[daemon embutido](../../comecar/daemon-e-app.md#daemon-embutido-no-app), fechar o app o interrompe). O andamento de todos os resumos e panoramas fica
na janela [Atividade](atividade.md). Se o último resumo falhou, a vista mostra o motivo.

## Panorama do projeto

O panorama exclui tarefas e sessões de projetos cadastrados dentro da pasta, mesmo que compartilhem um espaço.

Na visão do projeto, o bloco **Panorama** junta os resumos das tarefas e sessões de um período (últimas
24 horas, 7 ou 30 dias) num texto só, em um destes formatos:

- **Standup**: feito, em andamento e bloqueios.
- **Changelog**: adicionado, alterado e corrigido.
- **Relatório**: uma visão geral e seções por assunto.

A confirmação diz quantas tarefas e sessões há no período e quantas não têm resumo. Com **Resumir antes o
que não tem resumo**, o app gera esses resumos primeiro (até 30, já somados na estimativa); sem ele, elas
entram pela evidência encurtada. Se o resumo de uma delas falhar (o modelo devolveu uma resposta vazia ou cortada,
por exemplo), ela também entra pela evidência encurtada e o panorama segue; o resultado lista essas
origens com o motivo. As sessões que são de tarefas do app entram pela tarefa.

### Recusar provedor externo

A chave **Este projeto recusa provedor externo nos resumos e panoramas** faz o daemon recusar API fora
do loopback para as tarefas, sessões e panoramas do projeto: ficam o modelo local e a CLI. A estimativa
mostra o motivo e o botão de rodar fica desligado. Só o token mestre muda essa chave. Ela não vale para o
narrador: com ele numa API externa, os eventos do lote já saem da máquina (ver [Ao vivo](ao-vivo.md#provedor-do-modelo)).

## Modelo de resumo

Em **Configurações → Diário e resumos → Modelo de resumo**, separado do narrador:

| Provedor | O que precisa | Observação |
| --- | --- | --- |
| **CLI** (padrão: Claude Code) | a CLI instalada e com login | roda pelo adapter da CLI, só leitura, sem as ferramentas do agent-vision, numa pasta de dados do daemon (`journal-cli`, fora dos projetos), para a sessão que ela grava não aparecer como sessão de um projeto. Não vira tarefa no quadro. |
| **API compatível com OpenAI** | endereço, modelo e, se precisar, chave | as mesmas regras de endereço do narrador: `http://` só nesta máquina, senão `https://`. Atalhos **Local (llama-swap)** e **OpenCode Go**; **Listar modelos** lê `<endereço>/models`. |
| **API da Anthropic** | modelo e chave | a evidência vai para `api.anthropic.com`. |

A chave é uma referência (variável do daemon ou comando, como nas [conexões](../conexoes.md#credencial))
ou a **chave salva**, num arquivo próprio (`secrets/summary.key`, separado da chave do narrador), presa ao
host em que foi salva. Sem chave própria para o host, vale a chave salva do narrador, se for do mesmo host:
com o narrador já no OpenCode Go, basta escolher **Chave salva** no resumo, sem colar a chave de novo. O
valor nunca vai para o banco, o log, o argv ou uma resposta da API.

**Esforço** é o esforço de raciocínio do modelo: na API compatível com OpenAI vai em `reasoning_effort`
(`none` a `high`; em **Padrão**, o llama-swap responde sem raciocinar), na API da Anthropic em
`output_config.effort` (`low` a `max`) e na CLI como o esforço de uma tarefa. **Padrão** deixa com o modelo.

Os outros campos: **Limite da resposta** (tokens por chamada), **Tempo limite** (segundos por chamada) e
**Evidência por chamada** (tokens; acima disso, trechos). O modelo em uso aparece na aba **Sistema**.

Num modelo que raciocina, os tokens de raciocínio contam dentro do **Limite da resposta**. Com muita
evidência por chamada, ele pode gastar o limite inteiro pensando e devolver o resumo vazio ou pela metade;
o resumo falha com "a resposta parou no limite de N tokens", e a chamada é cobrada mesmo assim. Aumente o
limite (16 000 ou mais com esforço médio), baixe o **Esforço** ou diminua a **Evidência por chamada**.

## Gasto do diário

Cada entrada guarda o que custou: os tokens de entrada e de saída que a API ou a CLI informou, e o custo
informado pela CLI ou calculado pelo preço do modelo (marcado como estimado), quando ele é conhecido. O
resumo soma os trechos dele; o panorama, só a chamada dele, porque os resumos que gerou antes são entradas
próprias. Uma fala soma também as chamadas do narrador que não viraram fala desde a anterior na mesma janela
do mural.

Esse gasto aparece na tela [Uso](uso.md#origem-dos-dados), na origem **Diário** (e em **Tudo**), e entra nos
tetos diários: o global (`AV_MAX_DAILY_COST`) e o do projeto
([Custos e limites](../../conceitos/custos-e-limites.md#teto-diário)). Os trechos não entram, para não contar
o mesmo gasto duas vezes.

## Falas gravadas

Cada fala do narrador vira uma entrada do diário, com o modelo e o host que a geraram. O mural carrega as
recentes ao abrir e deixa de perder o histórico ao recarregar. As falas ficam `AV_JOURNAL_SPEECH_DAYS`
dias (padrão 30; `0` guarda para sempre, ver [Variáveis de ambiente](../../referencia/ambiente.md)).
Resumos e panoramas ficam até você apagar.

O diário fica na tabela `journal` do banco do daemon ([Armazenamento](../../conceitos/armazenamento.md)),
com o texto na busca FTS5. A API está em [API REST](../../referencia/api-rest.md#diário).
