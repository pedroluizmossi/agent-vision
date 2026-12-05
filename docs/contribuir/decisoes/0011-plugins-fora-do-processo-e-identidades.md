# 0011. Plugins fora do processo, com sandbox obrigatório, e identidades na API do daemon

- **Estado:** aceita (todas as fases entregues; ver "Fases"); a parte do macOS foi substituída por
  [0012](0012-linux-e-windows-pelo-wsl2.md) (hoje [0027](0027-linux-e-windows-nativos.md): sandbox só no Linux,
  plugins bloqueados no Windows) e a de servidores MCP por preset, por
  [0013](0013-conexoes-e-skills-no-daemon.md)
- **Data:** 2026-11-28 (branch `plugins`, a partir do commit `f56d761`)

## Contexto

As integrações do agent-vision (GitHub, Azure DevOps, webhook, code-index, perfis de linguagem) são
embutidas no binário. Queremos que sistemas de fora estendam o orquestrador, e o plugin que serve de
referência de desenho é um **gerenciador de workflow**: pipelines de tarefas com etapas, regras por
evento ("quando X acontecer, faça Y") e atualização do estado do work item na origem. Ele não é
implementado agora; serve para dizer o que a API precisa oferecer.

Três fatos do sistema de hoje pesam na decisão:

- **A API não distingue quem chama.** O daemon só escuta em `127.0.0.1` e confere `Host` e `Origin`, o que
  barra páginas do navegador, mas qualquer processo local (ou outro usuário da máquina) faz tudo,
  inclusive abrir um shell. O servidor MCP confia no id da tarefa que vem no caminho.
- **Automação externa perde eventos.** O barramento é um `broadcast` em memória, sem cursor; quem
  reconecta não sabe o que aconteceu no intervalo. Não há metadado livre na tarefa nem envio idempotente.
- **O daemon é dono de processos com acesso ao disco** ([0001](0001-daemon-dono-dos-processos.md)). Um
  plugin carregado dentro dele, ou rodando como o usuário sem isolamento, lê o banco, os logins das CLIs
  e a pasta de qualquer projeto. Permissões declaradas num manifesto e não aplicadas por nada dariam uma
  garantia que não existe.

## Decisão

**Plugin é um programa separado, que o daemon abre dentro de um sandbox e com quem conversa por JSON-RPC
na entrada e saída padrão. Sem sandbox disponível, o plugin não abre.** Para isso a API do daemon ganha
identidades com credencial, e passa a ser uma só superfície para o app, a CLI, sistemas externos e
plugins.

### Identidades

| Quem | Credencial | Alcance |
| ---- | ---------- | ------- |
| Usuário (app, CLI `av`) | Token mestre, num arquivo `token` com modo 0600 ao lado do banco; persistente, trocado por `av token rotate` | Tudo |
| Sistema externo | Token com escopo, criado pelo usuário; o daemon guarda só o hash | Só as rotas dos escopos dele |
| Tarefa (a CLI do agent) | Token da tarefa, só em memória, criado quando o turno abre e descartado no estado final | Só `/mcp/{id daquela tarefa}` |
| Plugin | Nenhum segredo: a identidade é o canal stdio que o daemon abriu | Só as rotas dos escopos aprovados ao ligar |

- Toda rota exige credencial, menos `/api/health`. O `Host` e o `Origin` continuam sendo conferidos.
- O token nunca vai em URL nem em argumento de linha de comando quando há alternativa: o navegador o
  manda no `Sec-WebSocket-Protocol` dos WebSockets, e as CLIs dos agents o recebem por variável de
  ambiente (`AV_MCP_TOKEN`; no Claude Code, o `--mcp-config` cita `${AV_MCP_TOKEN}` no cabeçalho, que a
  CLI expande).
- O token **não** protege contra um agent com autonomia de escrita: ele roda como o usuário e lê o
  arquivo. Protege contra outros usuários da máquina, contra um plugin com rede e contra `AV_ADDR` fora
  de loopback.

### API para automação

- **Feed durável** `GET /api/changes?after=<cursor>`: as mudanças de estado das tarefas, gravadas na mesma
  transação que a tarefa, com retenção. É a fonte de eventos de plugins e do webhook.
- **`meta` na tarefa**: mapa pequeno de textos, com um namespace por plugin, filtrável na lista.
- **`client_ref`** no envio: repetir o mesmo envio devolve a mesma tarefa.
- Dependência de várias tarefas (`after` múltiplo) fica de fora: quem coordena é o cliente, pelo feed.

### Plugins

- **Manifesto** `plugin.toml` em `<dados>/plugins/<id>/`: `id`, `version`, `api`, `command`, o que
  contribui (`events`, `tools`, `settings`) e o que pede (`network` ligado ou desligado, escopos da API,
  autonomia máxima das tarefas que cria). Não há lista de domínios de rede: não dá para aplicar.
- **Ligar pede aprovação** das permissões; manifesto alterado pede de novo.
- **O plugin chama a API pelo mesmo canal stdio**: o hospedeiro repassa `{método, caminho, corpo}` ao
  roteador do daemon em processo, com a identidade e os escopos do plugin, negando por padrão toda rota
  fora da tabela de escopos. Uma superfície de API, dois transportes.
- **Tarefas criadas por plugin** não passam da autonomia aprovada e só rodam em pasta de projeto
  cadastrado. O plugin escolhe se a tarefa roda isolada em worktree. Na tela, o escopo de criar tarefas
  aparece como "pode executar código", porque o agent que ele dispara roda fora do sandbox.
- **Fonte de work items** (`contributes.work_items`, fase F): o plugin responde `work_items/*` e aparece como
  mais uma fonte para todo projeto cadastrado; o que ele devolve é conteúdo não confiável (campos conhecidos,
  com tetos). O core só conhece uma trait (`ExternalSources`); quem fala com o plugin é o daemon.
- **Ferramentas para agents** chegam pelo servidor MCP do daemon, como as do code-index, com prefixo por
  origem, nome conferido e tamanho limitado: descrição e resultado são conteúdo não confiável.
- **Configuração do plugin** fica em `settings` (`plugin:<id>`) e não aceita campo secreto. Estado e
  arquivos do plugin ficam em `<dados>/plugins/<id>/data`, a única pasta gravável dele.
- **Sem interface própria** nesta versão: o app tem a seção Plugins nas Configurações (lista, ligar e
  desligar, permissões, estado e logs).

### Sandbox

- **Linux:** bubblewrap, com namespaces de usuário, PID, IPC e rede (rede só se o manifesto pedir), sem
  variáveis de ambiente do daemon, com a pasta do plugin só para leitura, `data` gravável e nada do
  `HOME`. O interpretador tem de ser um binário do sistema ou da pasta do plugin.
- **macOS:** `sandbox-exec` com perfil gerado (`deny default`).
- **Sem a ferramenta, o plugin fica bloqueado**, com o motivo na tela. No macOS os plugins ficam
  bloqueados até o job de CI do sandbox passar, porque o perfil não pode ser testado nas máquinas de
  desenvolvimento. (O job passou em 2026-11-28 e os plugins foram liberados no macOS; se ele deixar de
  passar, a constante `MACOS_SANDBOX_VERIFIED` volta a bloquear.)
- O sandbox não filtra syscalls, não limita CPU nem memória e, com rede ligada, não separa o plugin dos
  outros serviços locais. Isso fica escrito em [Segurança](../../conceitos/seguranca.md).

### Servidores MCP por preset

> Substituída por [0013](0013-conexoes-e-skills-no-daemon.md): os servidores MCP viraram conexões, com
> transporte HTTP ou stdio, e os `mcp_servers` dos presets são convertidos em conexões ao abrir o banco.

O preset pode listar servidores MCP **HTTP**, que o daemon repassa aos agents pelo mesmo caminho das
outras ferramentas. O segredo de um servidor é o **nome de uma variável de ambiente** do daemon, nunca o
valor. Servidor por comando (stdio) seria um processo de terceiro sem sandbox: entra como plugin.

## Consequências

- **Sobre o [0001](0001-daemon-dono-dos-processos.md):** o daemon também é dono dos processos de plugin;
  o desligamento os encerra junto com serviços e tarefas.
- **Sobre o [0005](0005-core-sem-rede.md):** continua valendo que o daemon não guarda segredo de
  terceiros. Ele passa a guardar o próprio token mestre (arquivo 0600) e o **hash** dos tokens que ele
  mesmo emite. Hospedeiro de plugins, cliente MCP e tokens ficam no `av-daemon`; o core segue sem rede.
- **Mudança incompatível:** quem chama a API sem credencial passa a receber `401`. O app, a CLI e os
  agents são atualizados junto; scripts de terceiros precisam de um token.
- Rota nova precisa de uma linha na tabela de escopos, senão plugins e tokens externos não a alcançam (um
  teste garante que rota fora da tabela responde `403` para eles).
- Quem grava em `tasks` passa por `upsert_task`, que alimenta o feed; gravar por fora perde eventos.
- Dependências novas: `sha2` (hash dos tokens) e `toml` (manifesto).
- O CI ganha bubblewrap no job do Linux e um job de macOS para os testes do sandbox.
- **Fica para depois:** interface própria de plugin (webview), servidor MCP por comando (feito na
  [0013](0013-conexoes-e-skills-no-daemon.md), como conexão stdio), limites de CPU e memória por plugin, loja ou instalação por repositório git, agents como plugin (`AgentKind` atravessa
  todas as camadas).

## Fases

| Fase | Entrega |
| ---- | ------- |
| A | Token na API: arquivo 0600, `guard`, clientes (CLI, app, Tauri, agents) e `av token` |
| B | API para automação: `meta`, `client_ref`, feed `GET /api/changes`, tokens com escopo, webhook pelo feed |
| C | Servidores MCP HTTP por preset, com cliente MCP genérico e fontes de ferramentas |
| D1 | Manifesto, registro e seção Plugins nas Configurações, sem executar nada |
| E | Sandbox no Linux e no macOS, com os jobs de CI |
| D2 | Execução do plugin, JSON-RPC, ponte para a API, eventos e ferramentas (entregue; o seletor de plugins no diálogo de presets do app chegou na fase F) |
| F | Fontes de work items por registro (o provedor vira id de texto, `ProviderId`, com o mesmo JSON de antes; as fontes de fora do core entram pelo ponto de extensão `ExternalSources`), mudança de estado do item (GitHub e Azure DevOps pelas CLIs, rotas `.../states` e `.../state`, `av source-state`) e ponto de contribuição `work_items` (entregue) |

A fase E termina antes da D2: não existe commit em que um plugin rode sem sandbox.
