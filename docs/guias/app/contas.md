---
id: contas
title: Contas
title_en: Accounts
category: automation
order: 60
icon: UserRound
---

# Contas do Claude Code

Como usar mais de uma conta do Claude Code com o av: cada conta é uma pasta de configuração
(`CLAUDE_CONFIG_DIR`), com login, histórico e limites do plano próprios. As pastas ficam em
**Configurações → Contas**.

## Várias contas

Uma pasta de configuração por conta, como:

```sh
CLAUDE_CONFIG_DIR=~/.claude-work claude
```

- O daemon lê as sessões de todas as contas.
- Na [visão geral](visao-geral.md#limites-do-plano) e no [Uso](uso.md), cada conta tem o próprio cartão
  de **Limites do plano**, com o nome da pasta ou o apelido.
- Continuar uma sessão (ou abrir no terminal) usa a conta dela.
- A API aceita `account` no envio de uma tarefa do Claude Code. Com mais de uma conta, o
  [Delegar](delegar.md#modelo-e-esforço) mostra o seletor **Conta do Claude Code** (`GET /api/agents`
  traz as contas em `accounts`). Ele começa pela **Conta com que o Delegar começa**, escolhida em
  **Configurações → Contas** ou no passo Agents do [assistente de configuração](README.md#primeiros-passos)
  (preferência do app; o padrão é a conta do daemon).

## Configurações → Contas

- Por padrão, o daemon acha sozinho `~/.claude` e as `~/.claude-*` que têm conversas (**Achar as pastas
  sozinho**). A conta da pasta do próprio daemon aparece como **principal**.
- Desligando a busca automática, dá para escolher outras pastas (**Pasta de configuração**,
  **Acrescentar** ou **Escolher pasta**), tirar contas (**Tirar**) e dar apelidos (**Apelido**).
- **Salvar contas** grava a lista no banco (`GET`/`PUT /api/accounts/claude`), e as conversas são lidas
  de novo.
- Ao tirar uma conta, as conversas e os limites dela deixam de contar.
- Cada conta tem também o botão **Mostrar o uso desta conta**, que traz a porcentagem do plano pelo
  statusline (ver [Statusline](../statusline.md)).

As pastas em uso aparecem em **Configurações → Sistema**.

## Prazo do cache de prompt

O Claude Code guarda o começo de cada conversa num cache do servidor, e a resposta seguinte lê dali em vez de
reprocessar tudo. O cache vence depois de um tempo sem uso: por padrão, **1 hora** numa assinatura dentro do uso do
plano e **5 minutos** com chave de API (ou com a assinatura gastando créditos). Passado o prazo, a mensagem seguinte
relê a conversa inteira.

Cada conta pode escolher o prazo em **Configurações → Contas**, em **Prazo do cache de prompt**: **Padrão do Claude
Code** (a escolha inicial, que mostra entre parênteses o prazo em vigor), **5 minutos** ou **1 hora**. A troca vale na
hora, sem **Salvar contas**. Pela API: `PUT /api/accounts/claude/{account}/cache-ttl` com `5m`, `1h` ou `null` (o
padrão). Com um prazo escolhido, o daemon abre a CLI das tarefas da conta com
`CLAUDE_CODE_PROMPT_CACHE_TTL`; a tarefa sem conta usa a escolha da conta principal. A gravação de uma hora custa mais
que a de cinco minutos, mas sobrevive a pausas maiores (esperar uma aprovação, uma subtarefa). A troca vale do
próximo turno em diante: o processo vivo da tarefa reabre retomando a sessão.

`GET /api/accounts/claude` traz o prazo de cada conta em `cache_ttl` (o escolhido) e `cache_ttl_effective` (o que
vale). Trocar de modelo no meio da conversa relê a conversa sem cache, porque cada modelo tem o seu; o app avisa
antes quando a última atividade da tarefa ainda está dentro desse prazo (ver
[Tela da tarefa](tarefa.md#campo-da-conversa)).
