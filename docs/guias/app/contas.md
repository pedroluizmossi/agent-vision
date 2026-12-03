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
