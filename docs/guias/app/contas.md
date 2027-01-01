---
id: contas
title: Contas
title_en: Accounts
category: settings
order: 10
icon: UserRound
---

# Contas do Claude Code

Abra **Configurações → CLIs → Claude Code** para separar, por exemplo, a conta pessoal da
conta de trabalho. Cada uma usa uma pasta própria (`CLAUDE_CONFIG_DIR`) com login, histórico
e limites do plano independentes. Confira [qual conta executa a tarefa](#com-que-conta-uma-tarefa-roda).

## Várias contas

Uma pasta de configuração por conta, como:

```sh
CLAUDE_CONFIG_DIR=~/.claude-work claude
```

- O daemon lê as sessões de todas as contas.
- Na [visão geral](visao-geral.md#limites-do-plano) e no [Uso](uso.md), cada conta tem o próprio cartão
  de **Limites do plano**, com o nome da pasta ou o apelido.
- Continuar uma sessão (ou abrir no terminal) usa a conta dela.

## Com que conta uma tarefa roda

Com mais de uma conta, o [novo chat](chat.md#onde-começa) e o [Delegar](delegar.md#modelo-e-esforço) mostram o seletor
**Conta do Claude Code**, já na conta que seria usada. A primeira resposta desta lista vale:

1. a conta que você escolheu naquele envio (na CLI, `av run --account claude-work`; na API, `account`);
2. a conta da tarefa que abriu esta, numa subtarefa ou revisão;
3. a conta do projeto, em [Padrões ao delegar](projeto.md#padrões-ao-delegar), ou a do espaço de que ele herda;
4. a **Conta das tarefas novas**, em **Configurações → CLIs → Claude Code** ou no passo CLIs do
   [assistente de configuração](README.md#primeiros-passos);
5. a conta principal.

A regra é a mesma para chats, bots, agendamentos, workflows e o `av run`. Por exemplo: com a conta `work` nos padrões do
projeto da empresa, tudo o que rodar ali usa a `work`, sem escolher a cada vez.

A tarefa guarda a conta do envio, e os detalhes dela mostram qual é e de onde saiu. Mudar um padrão vale só para as
próximas. Se a conta de uma tarefa sair da lista, a mensagem seguinte falha e diz o motivo, em vez de gastar da principal:
ponha a pasta de volta em **Configurações → CLIs → Claude Code** ou mande um pedido novo com outra conta.

Cada conta pode ter os próprios modelos: a lista do seletor de modelo é a da conta escolhida.

## Configurações → CLIs → Claude Code

- Por padrão, o daemon acha sozinho `~/.claude` e as `~/.claude-*` que têm conversas (**Achar as pastas
  sozinho**). A conta da pasta do próprio daemon aparece como **principal**.
- Desligando a busca automática, dá para escolher outras pastas (**Pasta de configuração**,
  **Acrescentar** ou **Escolher pasta**), tirar contas (**Tirar**) e dar apelidos (**Apelido**).
- **Salvar contas** aparece quando você muda algo e grava a lista no banco (`GET`/`PUT /api/accounts/claude`), e as conversas são lidas
  de novo.
- Ao tirar uma conta, as conversas e os limites dela deixam de contar.
- Cada conta tem também o botão **Mostrar o uso desta conta**, que traz a porcentagem do plano pelo
  statusline (ver [Statusline](../statusline.md)).

As pastas em uso aparecem na mesma página, em **Instalação**.

## Prazo do cache de prompt

O Claude Code guarda o começo de cada conversa num cache do servidor, e a resposta seguinte lê dali em vez de
reprocessar tudo. O cache vence depois de um tempo sem uso: por padrão, **1 hora** numa assinatura dentro do uso do
plano e **5 minutos** com chave de API (ou com a assinatura gastando créditos). Passado o prazo, a mensagem seguinte
relê a conversa inteira.

Cada conta pode escolher o prazo em **Configurações → CLIs → Claude Code**, em **Prazo do cache de prompt**: **Padrão**, o do
Claude Code (a escolha inicial, que mostra entre parênteses o prazo em vigor), **5 minutos** ou **1 hora**. A troca vale na
hora, sem **Salvar contas**. Pela API: `PUT /api/accounts/claude/{account}/cache-ttl` com `5m`, `1h` ou `null` (o
padrão). Com um prazo escolhido, o daemon abre a CLI das tarefas da conta com
`CLAUDE_CODE_PROMPT_CACHE_TTL`; a tarefa sem conta usa a escolha da conta principal. A gravação de uma hora custa mais
que a de cinco minutos, mas sobrevive a pausas maiores (esperar uma aprovação, uma subtarefa). A troca vale do
próximo turno em diante: o processo vivo da tarefa reabre retomando a sessão.

`GET /api/accounts/claude` traz o prazo de cada conta em `cache_ttl` (o escolhido) e `cache_ttl_effective` (o que
vale). Trocar de modelo no meio da conversa relê a conversa sem cache, porque cada modelo tem o seu; o app avisa
antes quando a última atividade da tarefa ainda está dentro desse prazo (ver
[Tela da tarefa](tarefa.md#campo-da-conversa)).
