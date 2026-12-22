# 0013. Conexões e skills no daemon, para as tarefas e para o terminal

- **Estado:** aceita
- **Data:** 2026-11-28 (branch `conexoes`)

## Contexto

Dar uma ferramenta nova aos agents (um servidor MCP, uma skill) custava caro:

- **N servidores × 3 CLIs.** Cada servidor MCP era configurado no Claude Code (`~/.claude.json`), no
  Codex (`~/.codex/config.toml`) e no Oh My Pi (`~/.omp/agent/mcp.json`), cada um num formato, com o
  token repetido em cada lugar. Skills, a mesma coisa em três pastas.
- **O preset só aceitava servidor HTTP**, com o token numa variável de ambiente *do daemon*: exportar e
  reiniciar o daemon a cada token novo ou renovado. A maioria dos servidores MCP é por comando (stdio).
- **Tarefas só leitura do Claude Code não viam os MCPs do usuário** (modo `plan`, ou
  `--strict-mcp-config` quando recebem o MCP do daemon), e o **Oh My Pi** só recebia a orquestração.
- **Uma ferramenta que ficava de fora sumia em silêncio**: o motivo ia só para o log do daemon.
- Instalar direto nas CLIs resolve as sessões do terminal, mas não as tarefas delegadas, e vice-versa.

O daemon já entrega a toda tarefa um MCP próprio (`agent_vision`, [0007](0007-orquestracao-por-mcp-e-nao-acp.md))
e já repassa ferramentas de fontes de fora (`tool_sources.rs`, [0011](0011-plugins-fora-do-processo-e-identidades.md)).
Faltava ele ser o lugar único de configuração.

## Decisão

**O daemon guarda as conexões (servidores MCP) e as skills do usuário e as entrega pelo próprio MCP: às
tarefas delegadas, pelo `/mcp/{tarefa}`, e às sessões que o usuário abre no terminal, pelo `av mcp`.** O
usuário configura uma vez no agent-vision; as CLIs ficam como estão, cada uma ligada ao agent-vision
uma vez.

### Conexões

- **Registro único** (tabela `connections`): nome (o prefixo das ferramentas, `<nome>__<ferramenta>`),
  descrição, transporte e credencial. Transporte **HTTP** (Streamable HTTP, as mesmas regras de URL de
  antes) ou **stdio** (argv, sem shell, e variáveis de ambiente sem segredo).
- **Só o token mestre** cria, muda, testa e apaga conexões: as rotas ficam fora da tabela de escopos.
  Plugins e tokens com escopo não alcançam, porque uma conexão executa um comando como o usuário.
- **Stdio roda como o usuário, sem sandbox**, a mesma confiança de quando a CLI do agent o roda hoje,
  porque só o usuário o cadastra. Um processo por conexão, compartilhado entre as tarefas, encerrado
  quando fica ocioso e reaberto sob demanda. O que vem de arquivo (importação de bundle) entra
  **desligado**, para o usuário revisar o comando antes.

### Credenciais

O daemon continua sem guardar o valor de um segredo ([0005](0005-core-sem-rede.md)). A credencial de
uma conexão é uma **referência**:

- **variável de ambiente do daemon** (como antes), ou
- **comando** (`gh auth token`, `pass show jira`, `op read ...`, `az account get-access-token ...`),
  argv sem shell, que o daemon roda fora de qualquer sandbox na hora de usar, com prazo, teto de saída
  e cache curto em memória, refeito quando o servidor recusa o token.

O destino é o `Authorization: Bearer`, um cabeçalho com outro nome (HTTP) ou uma variável de ambiente
do processo (stdio). O valor nunca vai para o banco, para o log, para o argv nem para a CLI do agent.

### Quem recebe o quê

- **Camadas:** uma conexão (ou skill) pode valer em **todas as tarefas**, no **projeto**, no **preset**
  e na **tarefa** (o Delegar liga e desliga). No envio, a tarefa copia a **lista de nomes** resolvida
  ([0006](0006-tarefa-copia-preset-no-envio.md)); a definição de cada conexão vem do registro na hora
  da chamada, como a credencial.
- **Ferramentas por conexão:** a conexão pode limitar quais ferramentas oferece e dizer quais só leem.
- **Autonomia:** a tarefa **só leitura** recebe só as ferramentas de leitura de cada conexão: as
  marcadas como leitura na conexão ou, sem marcação, as com `annotations.readOnlyHint: true`. Sem
  nenhuma das duas, a ferramenta conta como escrita. Quem aplica é o daemon.
- **Diagnóstico:** o daemon guarda por que cada fonte ou ferramenta ficou de fora de uma tarefa e mostra
  na tarefa (`GET /api/tasks/{id}/tools`) e no terminal (`av mcp status`). Cada chamada de ferramenta
  vira uma linha de uso (`tool_calls`, com retenção), para ver o que é usado e o que falha.

### Skills

- **Biblioteca** na pasta de dados do daemon (`skills/<nome>/SKILL.md` e os arquivos dela), importável
  das pastas de skills das três CLIs, de `~/.agents/skills` (lida pelo Codex e pelo Oh My Pi), das pastas
  dos plugins do Claude Code e das `.claude/skills` e `.agents/skills` dos projetos cadastrados (cópia, só
  leitura nelas). A importação guarda de onde veio cada skill e o hash do conteúdo (`settings`, chave
  `skill_sources`), para mostrar se ela já está na biblioteca vinda de outro provider, se foi editada e
  se a origem tem versão nova.
- **Entregues pelo MCP**, igual nos três agents: as instruções listam nome e descrição das skills da
  tarefa, `skill_get` devolve o `SKILL.md` e a lista de arquivos, e `skill_file` lê um arquivo dela. No
  terminal, as skills também saem como *prompts* MCP. Mesmas camadas das conexões.

### Terminal

- **`av mcp`** é um servidor MCP por stdio que a CLI do usuário abre: repassa cada mensagem ao
  daemon (`POST /api/hub/mcp`, token mestre, que o `av` lê do arquivo como sempre), sobe o daemon se
  preciso e manda a pasta da sessão, para o daemon escolher o projeto.
- O terminal recebe as conexões e skills marcadas **para o terminal** mais as do projeto da pasta. Não
  recebe a orquestração (mudou na [0020](0020-delegacao-pelas-sessoes-do-terminal.md)) e não passa pelo filtro de autonomia: na sessão do usuário, quem
  aprova cada ferramenta é a própria CLI.
- **Ligar as CLIs ao agent-vision** (`av mcp install`, ou o botão no app) só acontece a pedido do
  usuário: roda o `mcp add` da própria CLI (Claude Code e Codex) e, no Oh My Pi, que não tem esse
  comando, acrescenta a entrada ao `mcp.json` dele com backup. É a segunda exceção à regra de não
  escrever nas pastas das CLIs ([0008](0008-sessoes-locais-somente-leitura.md)), nos mesmos termos do
  statusline.
- **Importar das CLIs** lê, sem gravar, as configurações MCP (`~/.claude.json`, `.mcp.json` dos projetos
  cadastrados, `~/.codex/config.toml`, `~/.omp/agent/mcp.json`) e as pastas de skills. Segredo literal
  encontrado lá não é copiado: a conexão entra sem credencial, com o aviso.

### Oh My Pi

A extensão do Oh My Pi ganha duas ferramentas genéricas, `av_tools` (lista o catálogo da tarefa) e
`av_call` (chama uma ferramenta dele), além das de orquestração. Assim o Oh My Pi alcança conexões,
skills, code-index, ai-memory e plugins sem conhecer o catálogo ao carregar. A tarefa só leitura do
Oh My Pi continuava sem extensões até a [0052](0052-paridade-entre-as-clis.md).

### Legado

`Preset.mcp_servers` vira conexões ao abrir o banco (o preset passa a citá-las pelo nome). `TaskSpec.mcp_servers`
continua valendo para as tarefas que já existem e para quem envia pela API.

## Consequências

- **O daemon executa comandos configurados pelo usuário** (credencial e stdio). Só o token mestre os
  configura, e o token mestre já abre shell pelos terminais: nenhuma identidade ganha poder novo. Um
  bundle de outra pessoa nunca liga sozinho um comando.
- **Credenciais de terceiros chegam a processos locais pelo daemon** (o servidor stdio, o `av mcp`).
  Quem tem o token mestre já podia ler as mesmas credenciais no `HOME`.
- Um servidor stdio fora do ar, uma credencial que falha ou um catálogo lento deixam só aquela fonte de
  fora, com o motivo visível, e as outras seguem (como em 0011).
- Os nomes `agent_vision`, `agent-vision`, `av`, `code_index`, `code-index`, `orchestration`, `skill`,
  `skills` e `memory` ficam reservados para conexões.
- O code-index e o ai-memory continuam embutidos (a integração deles faz mais que repassar ferramentas).
- **Fica para depois:** OAuth de servidores remotos (pediria guardar token, contra a 0005), sandbox para
  servidores stdio, e ferramentas para a tarefa só leitura do Oh My Pi.
