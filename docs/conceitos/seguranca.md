# Segurança

O modelo de ameaça do agent-vision: o que ele protege, de quem e com quais regras. Vale para quem usa
(o que esperar) e para quem contribui (o que não pode ser afrouxado).

## O que se protege

O daemon dispara processos com acesso ao seu disco: os agents, os terminais (inclusive um shell solto)
e os serviços dos projetos. Quem conseguir falar com a API dele consegue rodar comandos como você.
Por isso a proteção principal é **quem alcança o daemon**. As outras regras limitam o estrago de
conteúdo que o daemon lê mas não controla.

| Ativo | Risco |
| ----- | ----- |
| A API do daemon (`127.0.0.1:7317`) | Executar comandos, ler e gravar arquivos, apagar tarefas. |
| Os arquivos dos projetos e das worktrees | Leitura ou escrita fora das pastas que o usuário cadastrou. |
| As pastas das CLIs (`~/.claude*`, `~/.codex`, `~/.omp`) | Corromper o histórico ou a configuração das CLIs. |
| Os logins do `gh`, do `az` e do code-index | Vazamento de token. |

## De quem

- **Outras máquinas da rede**: não devem alcançar a porta.
- **Outros usuários da mesma máquina** e processos que não rodam como você: alcançam `127.0.0.1`, mas
  não leem o arquivo do token.
- **Sites abertos no navegador**: uma página qualquer pode tentar mandar requisições para
  `127.0.0.1` (CSRF) ou apontar um domínio dela para `127.0.0.1` (DNS rebinding).
- **Conteúdo não confiável**: arquivos dos projetos (que agents e terceiros editam), a configuração
  dos repositórios git, a resposta do servidor do code-index e dos servidores MCP dos presets, e caminhos
  vindos do cliente.

O usuário local e os agents que ele mesmo delegou são confiáveis dentro da autonomia escolhida (ver
[Autonomia](../referencia/autonomia.md)); o agent-vision não é uma sandbox contra eles.

## Como

### Quem alcança o daemon

Checagens em `crates/daemon/src/lib.rs` (`guard`), aplicadas a todas as rotas, inclusive WebSockets e
`/mcp/{task}`:

- **Só `127.0.0.1` por padrão.** `AV_ADDR` muda o endereço (ver [Ambiente](../referencia/ambiente.md)).
- **`Host` local**, contra DNS rebinding: só `localhost`, `127.0.0.1` e `::1`; outro `Host` responde
  403. A checagem vale quando o daemon ouve em loopback; com `AV_ADDR` fora de loopback ela é desligada,
  e a porta fica exposta a quem alcançar aquele endereço.
- **`Origin` numa lista permitida**: uma requisição sem `Origin` (a CLI) passa; com `Origin`, só as
  conhecidas (Vite dev em `http://localhost:1420` e `http://127.0.0.1:1420`, e as do Tauri). Outra
  origem responde 403. Para adicionar origens, use `AV_ALLOWED_ORIGINS`.
- **Credencial em toda rota** (ver abaixo), menos `GET /api/health`. Sem ela, `401` com
  `{"error": "...", "code": "unauthorized"}`.

Não afrouxe essas checagens.

### Token da API

Decisão: [ADR 0011](../contribuir/decisoes/0011-plugins-fora-do-processo-e-identidades.md).

- **Token mestre.** O daemon guarda um token no arquivo `token`, ao lado do banco
  (`~/.local/share/agent-vision/token` no Linux, `%APPDATA%\agent-vision\token` no Windows, ou na pasta de
  `AV_DB`), com modo `0600`; o arquivo nasce na primeira subida (`crates/daemon/src/token.rs`) e, se alguém
  afrouxar o modo, volta para `0600` na leitura. No Windows não há modo: o arquivo fica com as permissões da
  pasta do perfil, que só o usuário (e os administradores) leem, e o daemon não as confere. O app desktop (pelo comando `daemon_token` do shell) e a CLI `av` (arquivo ou
  `AV_TOKEN`) mandam o token em `Authorization: Bearer <token>`. Nos WebSockets o navegador não manda
  cabeçalho: o app pede os subprotocolos `av.v1` e `av.token.<token>` (`Sec-WebSocket-Protocol`), e o
  daemon responde com `av.v1`. No `pnpm dev` pelo navegador, o proxy do Vite lê o arquivo e põe o
  cabeçalho, e o token não chega ao JavaScript. A comparação é em tempo constante.
- **`GET /api/health` é livre**: sem o token, só responde `ok` e a versão; com ele, o resto.
- **Token por tarefa no MCP.** `/mcp/{task}` só aceita o token daquela tarefa, criado quando o turno
  abre e descartado quando ele acaba (e no desligamento), só em memória. A tarefa aberta no terminal
  também abre um turno: o token vale enquanto o processo do terminal estiver vivo e cai quando ele sai
  ([ADR 0019](../contribuir/decisoes/0019-terminal-da-tarefa-abre-um-turno.md)). O mestre é recusado ali, e o
  token de uma tarefa não abre o MCP de outra nem o resto da API. As CLIs recebem o token pela
  variável `AV_MCP_TOKEN`, nunca no argv (que qualquer usuário vê no `ps`): o Claude Code expande
  `${AV_MCP_TOKEN}` no cabeçalho do `--mcp-config`, o Codex lê pela chave `bearer_token_env_var` e a
  extensão do Oh My Pi lê a variável.
- **Tokens com escopo** (sistemas externos). O usuário cria pelo mestre (`av token create <nome> --scope
  ...` ou `POST /api/tokens`) um token `avt_<64 hex>`, que só alcança as rotas dos escopos dele. O valor
  aparece uma única vez, na criação: o banco guarda só o SHA-256 (tabela `api_tokens`), e o daemon acha
  o token pelo hash do que o pedido apresenta. `av token revoke` (ou `DELETE /api/tokens/{id}`) apaga a
  linha, e o token para de valer no pedido seguinte. No máximo 50 tokens. Os escopos e as rotas de
  cada um estão em [API REST](../referencia/api-rest.md#escopos-dos-tokens).
- **Troca:** `av token rotate` grava um token novo; o daemon só lê o arquivo ao subir, então o comando
  recusa com o daemon no ar. Pare o daemon (e o app), troque e suba de novo.
- **`GET /api/system` não mostra o token.**

### Identidades e o que cada uma alcança

O `guard` resolve quem chama num `Caller` (`crates/daemon/src/scopes.rs`) e põe nas extensões do
pedido; uma camada por rota (`scopes::enforce`, um `route_layer` que roda depois do roteamento, com o
padrão da rota) confere o escopo. Para tokens com escopo e plugins vale **negar por padrão**: rota fora
da tabela de escopos responde `403` com `code: "forbidden"`, e um teste percorre todas as rotas do
daemon para garantir isso.

| Quem | Credencial | Alcance |
| ---- | ---------- | ------- |
| Usuário (app, CLI `av`) | Token mestre | Tudo. |
| Sistema externo | Token com escopo (`avt_...`) | Só as rotas dos escopos dele e `GET /api/health` (que, sem o mestre, mostra só `ok` e a versão). |
| Tarefa (a CLI do agent) | Token da tarefa | Só `/mcp/{id daquela tarefa}`. |
| Plugin | Nenhum segredo: o hospedeiro de plugins chama o roteador dentro do processo | Só as rotas dos escopos aprovados ao ligar, com teto de autonomia nas tarefas (ver [abaixo](#o-que-um-plugin-alcança)). |

- **Fora de qualquer escopo** (só o mestre): tudo o que abre shell, lê ou grava arquivos (terminais,
  arquivos da tarefa e do projeto, diff da worktree e do projeto, `@arquivo`), serviços, abrir no
  editor, configurações do daemon (integrações, webhook, code-index, contas, favoritos, regras de
  etiqueta, exportar e importar), os próprios tokens, o sistema (`/api/system`, `/api/usage`, versões,
  modelos e login das CLIs, que abrem processos), as pastas sugeridas pelas sessões, a reindexação das sessões e tudo das
  [conexões e skills](#conexões-e-skills): cadastro, teste, importação, ligar as CLIs e o MCP do terminal
  (`/api/hub/mcp`). Só `GET /api/tasks/{id}/tools` tem escopo (`tasks:read`).
- **Escolher conexões e skills também é só do mestre**: o escopo de tarefas, projetos ou presets não serve de
  atalho. Com outro token, `POST /api/tasks` com `connections` ou `skills`, `PUT /api/projects/{id}` com
  essas listas, e criar ou mudar um preset trocando essas listas (ou mandando `mcp_servers`, que vira
  conexão) respondem `403` com `code: "forbidden"`. Sem lista, a tarefa recebe as camadas que o usuário
  configurou.
- **`tasks:write` executa código**: a tarefa criada roda a CLI do agent com a autonomia pedida, fora de
  qualquer sandbox. Um token externo é do usuário e segue as regras normais do envio, sem teto próprio de
  autonomia.
- **Aprovar uma ferramenta é só do mestre** (`POST /api/tasks/{id}/permissions/{request_id}`, tarefas
  [`ask`](../referencia/autonomia.md#ask-perguntar)): a rota não tem linha na tabela de escopos, e um token com
  todos os escopos ou um plugin recebem `403`. Quem aprova é você, pelo app ou pela CLI com o token mestre.
- **`meta`**: um token externo grava em qualquer namespace, menos no de um plugin instalado (o namespace
  de um plugin é o id dele, e vale para todo plugin na pasta, ligado ou não); um plugin só grava no
  próprio, menos a marca de origem `<id>.by`, que só o daemon grava.
- **Identidade de plugin dentro do processo**: o `guard` aceita um `Caller::Plugin` que já chega nas
  extensões do pedido, porque extensões não vêm da rede (o servidor HTTP monta cada pedido com as
  extensões vazias, e nenhum cabeçalho vira extensão). Qualquer outra identidade já presente é
  descartada, e a credencial é conferida como sempre.

O que o token protege: outros usuários da máquina, processos sem acesso ao seu `HOME` (um plugin num
sandbox, por exemplo) e um daemon com `AV_ADDR` fora de loopback, que sem token ficaria aberto a quem
alcançasse a porta. O que ele **não** protege: um agent com autonomia de escrita, ou qualquer processo
que roda como você, lê o arquivo `token` e fala com a API como você. Os agents que você delega
continuam confiáveis dentro da autonomia escolhida.

### Só pastas que o daemon conhece

- **Abrir no editor** (`crates/daemon/src/editor.rs`) só abre pastas de tarefas e projetos que o
  daemon conhece, pelo id, nunca um caminho vindo do cliente.
- O **terminal** com shell solto só abre em pastas de projetos cadastrados ou de worktrees de tarefas
  (`known_dir` em `routes/terminals.rs`; outra pasta responde 403).
- Os **arquivos da tarefa e do projeto** (`crates/daemon/src/files.rs`) só leem e gravam dentro da
  pasta, sem seguir links simbólicos, com tamanho e quantidade de entradas limitados (ver
  [Arquivos da tarefa](../guias/arquivos-da-tarefa.md)). `resolve-source` confere o caminho com as
  mesmas regras.
- Um **serviço** só roda com a pasta e o `env_file` dentro do projeto.

### Conteúdo não confiável

- **Projetos**: o conteúdo de um projeto não é confiável. As sugestões de serviço leem arquivos com
  leitura limitada (`ProjectFiles`) e o comando é sempre montado pelo perfil de linguagem, nunca
  copiado do projeto (ver [Adicionar perfil de serviço](../contribuir/adicionar-perfil-de-servico.md)).
- **Git com `git2`**: o daemon usa a libgit2 (vendorizada), nunca o binário `git`. O `git status`
  do binário executa comandos da configuração do repositório (`core.fsmonitor`, filtros), e os agents
  editam essas pastas.
- **code-index**: a resposta do índice não é confiável. O daemon só aceita campos conhecidos, com
  tamanho limitado.
- **Ferramentas MCP de fora** (code-index, ai-memory, conexões e plugins, `crates/daemon/src/tool_sources.rs`):
  descrição, instruções e resultado vão para um agent e não são confiáveis. Só passam `name`, `title`,
  `description` e `inputSchema`; o nome final só `[A-Za-z0-9_-]{1,64}`; descrição até 4.000 caracteres,
  instruções até 8.000 (marcadas como texto do servidor), `inputSchema` até 32 KiB (acima, a ferramenta
  sai), até 64 ferramentas por servidor. Nome que colide com o de outra fonte perde (a orquestração vem
  primeiro). O `tools/call` só atende nome do catálogo daquela tarefa, e o resultado passa de 512 KiB vira
  erro de ferramenta. Cada resposta HTTP tem teto de 4 MiB, inclusive no SSE. O ai-memory vem da CLI
  dele (`ai-memory call`, `crates/daemon/src/ai_memory.rs`), com uma lista fixa de ferramentas, o projeto
  fixado no da tarefa e as que gravam só para quem não é só leitura.
- **Work items de uma fonte de plugin** (`crates/daemon/src/plugins/work_items.rs`, regras em
  `av_core::integrations::untrusted`): o que o plugin devolve vai para a tela e para o prompt. Só os campos
  conhecidos de um item passam, sem caracteres de controle e com tetos (título 300 caracteres, descrição
  20.000, comentários os 10 últimos com 4.000 cada, até 50 itens por página, 20 rótulos, 50 filhos); o
  provedor é sempre o id do plugin, o link só `https://` (o resto vira vazio), as datas são conferidas, e um
  item fora do formato é descartado com aviso no log do plugin. O id do item é `[A-Za-z0-9._:#/-]{1,128}`.
  Cada pedido tem 30 s.
- **Imagens** (`crates/core/src/images.rs`): o tipo sai dos bytes, nunca da extensão ou do que a origem diz.
  PNG, JPEG, GIF, WebP e AVIF valem em todo lugar. SVG é texto que pode levar script e buscar recurso de fora,
  então só vale para o que nasce na máquina (imagens das ferramentas, anexos, arquivos da tarefa, sessões locais),
  até 5 MiB, com o elemento raiz `<svg` no namespace do SVG e sem DOCTYPE com entidades; HTML com nome de SVG não
  passa. Imagem baixada da internet, anexo de work item e avatar recusam SVG. O SVG aceito não é limpo: o app só o
  mostra num `<img>` com URL `blob:` (onde o navegador não roda script nem busca nada) e nunca o abre numa aba, e
  toda resposta do daemon que serve imagem ou anexo vai com `x-content-type-options: nosniff` e
  `Content-Security-Policy: sandbox; default-src 'none'`, para quem abrir a URL direto.
- **URL de saúde dos serviços**: só host local, conferido de novo antes de cada consulta, sem
  redirecionamento nem proxy.
- **Links no app desktop**: o comando `open_url` (`app/src-tauri/src/links.rs`) só abre `https://` e,
  para a porta de um serviço, `http://` em host local.

### Saídas de rede

O `av-core` não faz rede. O daemon faz requisições HTTP em só cinco lugares:

- **Webhook** (`crates/daemon/src/webhook.rs`): o POST de fim de tarefa, para a URL que o usuário
  configurou ([Webhook](../guias/integracoes/webhook.md)).
- **code-index** (`crates/daemon/src/code_index.rs`): o servidor configurado, com o login do
  `code-index login`, que o daemon lê e não guarda.
- **Conexões HTTP** (e os servidores MCP antigos dos presets, `crates/daemon/src/mcp_client.rs`): só
  quando uma tarefa que as tem abre o MCP do daemon, ou uma sessão do terminal o `av mcp`. URL
  `https://`, ou `http://` só em loopback (o token não trafega sem TLS fora da máquina); redirecionamento
  só para o mesmo esquema, host e porta; servidor em loopback não passa pelo proxy do ambiente. A
  credencial é a referência da conexão ([abaixo](#conexões-e-skills)), e só o token mestre cadastra uma
  conexão: quem pode criar tarefas escolhe conexões pelo nome, mas não qual credencial vai para qual URL.
- **Saúde dos serviços** (`crates/daemon/src/service.rs`): só host local, como descrito acima.
- **Narrador do mural** (`crates/daemon/src/live_narration.rs`): só com o mural aberto, para a API
  configurada: `http://` só em loopback (sem proxy) ou `https://`, sem redirecionamento. Só o token
  mestre muda a configuração, porque os eventos do lote saem da máquina quando a API é externa. A chave
  é uma referência, como nas conexões, ou a chave colada no app: esta é a exceção à regra de só guardar
  referência, gravada como o arquivo `token` (0600, em `secrets/` 0700 ao lado do banco, fora do banco e
  dos bundles), presa ao host em que foi salva e nunca devolvida pela API.
- **Modelo de resumo do diário** (`crates/daemon/src/journal.rs`, decisão 0014): só por pedido do
  usuário, depois da estimativa. Usa as mesmas regras de endereço do narrador; a chave salva fica num
  arquivo próprio (`secrets/summary.key`) e, sem ela, vale a chave salva do narrador, só para o mesmo host. A evidência passa por um filtro de segredos antes de ir a
  qualquer modelo, e um projeto pode recusar provedor externo (`local_summaries`), que só o token mestre
  muda. O provedor CLI roda a CLI pelo adapter dela, só leitura e sem as ferramentas de orquestração, numa
  pasta de dados fora dos projetos. Todas as rotas `/api/journal*` são só do token mestre.

GitHub e Azure DevOps passam pelas CLIs `gh` e `az`, que já têm o login; o daemon roda essas CLIs e
não guarda tokens. As CLIs dos agents falam com os provedores por conta própria.

### Pastas das CLIs e segredos

- **Sessões das CLIs são somente leitura.** O daemon lê as sessões do Claude Code, do Codex e do Oh My
  Pi só dentro dos projetos cadastrados e nunca escreve nessas pastas. As exceções são o statusline do
  Claude Code (ver [Statusline](../guias/statusline.md)) e ligar as CLIs ao agent-vision (ver
  [Terminal](../guias/conexoes.md#terminal)), e só quando o usuário pede. Importar conexões e skills só lê
  as configurações delas. Para sugerir projetos no assistente de configuração, `GET /api/sessions/folders`
  olha as sessões fora dos projetos, mas só atrás da pasta e da data: devolve o caminho, as CLIs e a data da
  última sessão, nunca título ou conteúdo, e é só do token mestre.
- **Login das CLIs só pelo comando de status delas.** `GET /api/agents/{kind}/login` roda
  `claude auth status --json` ou `codex login status` a pedido do assistente, com argv fixo, sem shell,
  prazo e saída cortada, e guarda só o estado e o tipo do login (e-mail, organização e chave ficam de fora).
  O daemon não lê arquivo de credencial; o Oh My Pi, sem comando de status, não é conferido. Só o token
  mestre.
- **O daemon não guarda tokens de terceiros.** O único segredo que ele guarda é o próprio token
  mestre (arquivo `0600`, acima). GitHub e Azure DevOps passam pelas CLIs `gh` e `az`, que já têm o
  login. O token do code-index vem do ambiente ou do arquivo do `code-index login`, nunca é salvo no
  banco, não sai nas respostas da API e não chega à CLI do agent: o daemon repassa as chamadas MCP com
  o token. As conexões guardam só a **referência** da credencial: o nome de uma variável de ambiente do
  daemon ou o comando que a imprime.

### Conexões e skills

[Conexões e skills](../guias/conexoes.md) (decisão 0013) fazem o daemon executar o que o usuário
configurou:

- **Comando da credencial e servidor stdio rodam como você, sem sandbox**, com a mesma confiança de quando
  a CLI do agent os roda. Só o token mestre cadastra, muda, testa ou importa uma conexão; o token mestre já
  abre shell pelos terminais, então nenhuma identidade ganha poder novo. Plugins e tokens com escopo não
  alcançam essas rotas.
- **O valor da credencial nunca é guardado**: fica em memória por `AV_CREDENTIAL_TTL_SECS`, não vai para o
  banco, o log, o argv nem a CLI do agent, e a mensagem de um comando que falha leva só a primeira linha da
  saída de erro. No stdio, vai na variável de ambiente que a conexão escolher.
- **O que vem de um arquivo não liga sozinho**: uma conexão importada de um kit entra desligada (senão um
  arquivo de outra pessoa rodaria um comando ou mandaria uma variável do daemon para uma URL dela), e uma
  skill importada não vale em lugar nenhum. Da configuração de uma CLI, um segredo escrito no arquivo não é
  copiado.
- **Tarefa só leitura** recebe só as ferramentas de leitura de cada conexão, pela lista da conexão ou pela
  marcação do servidor; sem nenhuma das duas, a ferramenta conta como escrita.
- **Delegar do terminal** vale em todo projeto cadastrado, por padrão até `full`. A autonomia máxima de cada projeto é aplicada no
  daemon e mudada ou desligada só com o token mestre. Evita acidente, mas não isola uma CLI com shell, que lê o token mestre
  ([0020](../contribuir/decisoes/0020-delegacao-pelas-sessoes-do-terminal.md)).
- **`/api/hub/mcp`** entrega ferramentas com as credenciais do usuário: só o token mestre, que o `av mcp`
  lê do arquivo como o resto da CLI. **Dentro de uma tarefa**, o `av mcp` que a CLI dela carregar responde
  vazio (reconhece o `AV_TASK` ou o `AV_MCP_TOKEN` no ambiente dele ou no de qualquer processo acima), para as ferramentas da tarefa virem só
  pelo `agent_vision`, com o filtro de autonomia. No Windows nativo, em vez dos processos acima, vale o job
  das tarefas: o daemon abre toda CLI de agent num Job Object de nome conhecido, do qual nenhum descendente
  sai, e o `av mcp` pergunta se está nele. Na dúvida, fica vazio.
- **Skills** são instruções para os agents: só as da tarefa são alcançáveis, e `skill_file` só lê arquivo
  de texto dentro da pasta da skill, sem seguir link para fora. As pastas de onde elas são importadas (das
  CLIs, dos plugins do Claude Code e dos projetos cadastrados) só são lidas; uma skill de projeto é
  conteúdo do repositório, então importar é sempre escolha do usuário e ela entra sem valer em lugar
  nenhum.

### Sandbox dos plugins

Decisão: [ADR 0011](../contribuir/decisoes/0011-plugins-fora-do-processo-e-identidades.md). Código em
`crates/daemon/src/sandbox/`: bubblewrap (`bwrap`), só no Linux. No Windows e em outro sistema não há
sandbox e os plugins ficam bloqueados
([ADR 0027](../contribuir/decisoes/0027-linux-e-windows-nativos.md)). Todo processo de plugin abre por `sandbox::command`, que recusa quando o
sandbox não está disponível: **sem a ferramenta, ou se o teste real dela falhar, o plugin fica
bloqueado**, com o motivo. Não há variável nem opção para desligar. O daemon testa uma vez, na
primeira vez que precisa (`AV_BWRAP_BIN` troca o bwrap; ver [Ambiente](../referencia/ambiente.md)); a aba
**Sistema** e a seção **Plugins** mostram a ferramenta e a versão, ou o motivo. Não existe o caminho contrário, de rodar sem
sandbox. O `av plugin check --run` também abre o plugin por `sandbox::command`, numa cópia temporária da
pasta e sem daemon (a ponte `api` responde erro).

O que o sandbox garante:

- **Arquivos:** a pasta do plugin só para leitura e a pasta `data` dele para leitura e escrita, a
  única gravável além de um temporário privado (`/tmp` em memória). Nada do seu `HOME`, da pasta de dados do daemon (banco, token) nem dos projetos. O
  diretório de trabalho e o `HOME` do plugin são a pasta `data`.
- **Ambiente:** o plugin recebe só as variáveis que o daemon escolhe, mais `PATH`, `HOME` e
  `TMPDIR`; nenhuma variável do daemon passa (nem tokens que estejam no ambiente dele).
- **Rede:** sem a permissão de rede, nenhuma conexão sai, nem para `127.0.0.1` (no Linux, o plugin
  fica num namespace de rede vazio). Assim ele não alcança a API do
  daemon nem os serviços locais.
- **Interpretador:** o executável tem de ser do sistema ou da pasta do plugin; um `node` em `~/.nvm` é recusado com o motivo.
- **Processos:** namespaces de usuário, PID, IPC, UTS e cgroup, sem capabilities
  (`--cap-drop ALL`), sessão própria e `--die-with-parent`. Encerrar o plugin derruba todos os
  processos dele, inclusive os que rodam em segundo plano ou em outra sessão, e ele morre junto se
  o daemon morrer. No bwrap 0.8 ou mais novo, o plugin também não cria user namespaces aninhados.

O que ele **não** garante:

- **Sem filtro de syscalls** (seccomp): o plugin fala com o kernel inteiro. Uma falha do kernel ou do
  bwrap é uma fuga.
- **Sem cotas agregadas.** Os [limites opcionais](../referencia/extensoes.md#limites-e-https) cobrem CPU e espaço virtual por processo e tamanho por arquivo. Vários processos ou arquivos ainda podem esgotar recursos.
- **Rede direta** permite alcançar a internet, a rede local e serviços em `127.0.0.1`. Uma lista não vazia em `limits.https_hosts` desliga a rede direta e permite GET pela ponte HTTPS nos domínios especificados.
- **O sistema fica legível**: `/usr` inteiro e, de `/etc`, o `ld.so.cache`, o `localtime` e o
  `alternatives` (com rede, também a configuração de DNS e os certificados públicos). `passwd` e
  `group` ficam de fora.
- **O que o plugin faz pela API** não passa pelo sandbox: tarefas que ele cria rodam agents fora do
  sandbox, dentro da autonomia aprovada no plugin.

### O que um plugin alcança

O sandbox limita o **processo** do plugin; o que ele faz **pela API** segue outras regras
(`crates/daemon/src/plugins/`; protocolo em [Plugins: manifesto e protocolo](../referencia/plugins.md)):

- **Escopos aprovados, negar por padrão.** O plugin chama a API pelo próprio canal stdio (a ponte repassa
  ao roteador do daemon com a identidade dele), e só alcança as rotas dos escopos que você aprovou ao
  ligar. Terminais, arquivos, serviços, configurações, tokens, plugins e sistema ficam de fora para
  qualquer plugin. Ele não chama `/mcp/` nem abre WebSocket.
- **Concessões adicionais.** O token mestre pode liberar arquivos individuais por `project/read` e entregar credenciais ao processo. Os comandos de credencial são do usuário e rodam fora do sandbox. Nunca copie comandos de uma fonte que não conferiu.
- **Criar tarefas é executar código fora do sandbox.** Com `tasks:write`, o agent que o plugin dispara
  roda como você, com a autonomia pedida. Por isso o plugin tem um **teto de autonomia**
  (`max_autonomy`, aprovado junto) que vale no envio, no reenvio, na mensagem que continua uma tarefa, no
  modelo e na sessão continuada, inclusive para tarefas acima do teto que não são dele; e só cria ou
  continua tarefas **dentro de projetos cadastrados**. Com `full`, o agent roda sem sandbox nem
  aprovações: aprovar `full` num plugin é dar a ele o que um agent `full` faz.
- **Age sobre qualquer tarefa do escopo.** Não há posse: com `tasks:write` ele cancela ou anota qualquer
  tarefa, com `tasks:delete` apaga qualquer uma. As tarefas que ele cria ou reenvia levam `meta`
  `<id>.by = "plugin"`, para você saber a origem.
- **Ferramentas para agents** exigem um preset que liste o plugin ou concessão explícita para tarefas sem preset. O resultado é
  conteúdo não confiável (acima).
- **Fonte de work items** (`contributes.work_items`): o daemon pergunta ao plugin, e a resposta é conteúdo
  não confiável (acima). A contribuição não dá acesso a outras fontes: para ler ou mudar itens do GitHub,
  do Azure DevOps ou de outro plugin, ele precisa dos escopos `work_items:*` na ponte, como qualquer rota.
- **Mudou o manifesto, para.** Um manifesto que passa a pedir outra coisa (`command`, rede, escopos,
  autonomia) volta a pedir aprovação, e o processo é encerrado na hora.
- **Origem.** Com rede, escopos ou extensões, o daemon exige o SHA-256 aprovado antes de reutilizar privilégios. Resumo ausente, inclusive em uma aprovação antiga, ou diferente bloqueia o processo até novo aceite. O resumo não autentica o autor nem cobre `data/`, o interpretador do sistema ou alterações feitas após a conferência. Não instale código de origem desconhecida. Desligar ou aprovar novamente limpa as extensões, mas preserva arquivos em `data/`.
- **Log fora do alcance dele.** O log do plugin fica em `plugin-logs/` ao lado do banco, fora da pasta
  `data`: ele não apaga nem reescreve o que registrou.

### Entre agents

Uma tarefa só alcança as próprias subtarefas, e a autonomia de uma subtarefa nunca passa da do pai.
Uma tarefa que só lê não recebe as ferramentas de delegação nem consegue chamá-las pelo nome. Ver
[Orquestração](../guias/orquestracao.md) e [MCP](../referencia/mcp.md).

### Aprovação de ferramentas

Numa tarefa `ask` ([ADR 0028](../contribuir/decisoes/0028-sessao-viva-do-claude-code.md#aprovação-de-ferramentas)),
o Claude Code pergunta antes de cada ferramenta, e só o token mestre responde (acima). O que protege:

- **"Permitir sempre" vale só na sessão do processo.** A CLI sugere gravar a regra em `.claude/settings.local.json`
  da pasta da tarefa (`destination: "localSettings"`); o daemon reescreve o destino de toda sugestão para `session`
  antes de devolvê-la e só oferece trocar o modo para `default` ou `acceptEdits`. Nada é gravado na pasta, que os
  agents editam, e a regra some quando o processo fecha.
- **Ninguém aprova por uma subtarefa.** `ask` só vale na tarefa do usuário sem pai; o que chega a uma subtarefa ou
  a um terminal vira `edit`, e no teto dos terminais `ask` conta como `full`.
- **Todo pedido tem fim**: a resposta, o prazo (`AV_PERMISSION_TIMEOUT_SECS`, negado), o cancelamento da CLI ou a
  queda do processo, cada um com um evento no log. Os pedidos abertos ficam só em memória.
- **Pedido que o daemon não mostra é negado na hora**, com o motivo: o de um processo que não é de uma tarefa
  `ask` (inclusive `full`, que ainda pede a remoção de um caminho crítico) e o que chega sem turno para mostrá-lo.
- As ferramentas de orquestração não passam por pergunta: continuam liberadas por `--allowedTools`.
