---
id: seguranca
title: Segurança
title_en: Security
category: concepts
order: 50
icon: Shield
keywords: [segurança, token]
---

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

- **Outras máquinas da rede**: não devem alcançar a porta da API. A que recebe [outras máquinas](#outras-máquinas) é separada e vem desligada.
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
- **Acesso da janela ao daemon**: o Chromium do app pergunta antes de uma página falar com outros programas
  do computador, e o daemon é um deles. O app libera esse acesso para si ao abrir, sem mostrar o pedido. A rede
  local e as outras permissões continuam perguntando, e a CSP limita a janela ao endereço do daemon.
- **Credencial em toda rota** (ver abaixo), menos `GET /api/health`, `GET /api/preview-frame` e `GET /api/mcp-app-frame`. Sem ela, `401` com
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
- **`GET /api/preview-frame` é livre**: devolve sempre a mesma página, sem dado nenhum. É nela que roda a prévia de HTML de um
  [painel](../referencia/paineis.md), com o script do agent isolado: sem rede, sem armazenamento e sem acesso ao app.
  **Limite conhecido:** se o script tenta abrir um site, o Chrome conecta ao servidor antes de barrar. Nenhum dado vai no pedido,
  mas o nome do servidor pode aparecer numa consulta de DNS.
- **`GET /api/mcp-app-frame` é livre**, pelo mesmo motivo: é a casca fixa em que a interface de um plugin ou servidor MCP
  (`ui://`) roda, sem rede, sem armazenamento e sem o token. A interface só chama ferramentas da fonte que a serviu, e só as que a
  fonte não reservou ao modelo. Um link ou uma mensagem que ela proponha espera o seu clique.
- **`GET /api/health` é livre**: sem o token, só responde `ok`, a versão e, enquanto o daemon para, `stopping`; com ele, o resto.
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
| Sistema externo | Token com escopo (`avt_...`) | Só as rotas dos escopos dele e `GET /api/health` (que, sem o mestre, mostra só o básico). |
| Tarefa (a CLI do agent) | Token da tarefa | Só `/mcp/{id daquela tarefa}`. |
| Plugin | Nenhum segredo: o hospedeiro de plugins chama o roteador dentro do processo | Só as rotas dos escopos aprovados ao ligar, com teto de autonomia nas tarefas (ver [abaixo](#o-que-um-plugin-alcança)). |

- **Fora de qualquer escopo** (só o mestre): tudo o que abre shell, lê ou grava o conteúdo de arquivos (terminais,
  arquivos da tarefa e do projeto, diff do projeto, `@arquivo`), cadastrar serviços e ver o comando, as variáveis e o log deles, abrir no
  editor, configurações do daemon (plugins, contas, favoritos, regras de
  etiqueta, exportar e importar), os próprios tokens, o sistema (`/api/system`, `/api/usage`, versões,
  modelos e login das CLIs, que abrem processos), as pastas sugeridas pelas sessões, a reindexação das sessões e tudo das
  [conexões e skills](#conexões-e-skills): cadastro, teste, importação, ligar as CLIs e o MCP do terminal
  (`/api/hub/mcp`). Só `GET /api/tasks/{id}/tools` tem escopo (`tasks:read`).
- **Nomes de arquivos não são o conteúdo.** `files:read` lista pastas, nomes e o estado no git; `files:write` cria um arquivo vazio
  ou uma pasta, renomeia, move e manda para a lixeira. Nenhum dos dois lê ou grava texto, segue links, sai da pasta do projeto,
  toca no `.git` ou troca o que já existe ([ADR 0095](../contribuir/decisoes/0095-explorador-de-arquivos-por-plugin.md)).
- **A pesquisa é a exceção que alcança o conteúdo.** `files:search` devolve as linhas encontradas nos arquivos de um projeto, e uma expressão
  ampla encontra todas: aprove como quem deixa ler o código. `files:replace` troca o texto de uma pesquisa. Os dois ignoram o que o git
  ignora, como um `.env` no `.gitignore`, e um segredo commitado continua ao alcance deles. Quem pesquisa também não muda o que o git
  ignora: a troca recusa o `.gitignore`, e com `files:search` a identidade não renomeia, move nem exclui, mesmo com `files:write`
  ([ADR 0097](../contribuir/decisoes/0097-pesquisa-por-plugin-e-edicao-de-arquivos.md)).
- **Escolher conexões e skills também é só do mestre**: o escopo de tarefas, projetos ou presets não serve de
  atalho. Com outro token, `POST /api/tasks` com `connections` ou `skills`, `PUT /api/projects/{id}` com
  essas listas, e criar ou mudar um preset trocando essas listas (ou mandando `mcp_servers`, que vira
  conexão) respondem `403` com `code: "forbidden"`. Sem lista, a tarefa recebe as camadas que o usuário
  configurou.
- **`tasks:write` executa código**: a tarefa criada roda a CLI do agent com a autonomia pedida, fora de
  qualquer sandbox. Um token externo é do usuário e segue as regras normais do envio, sem teto próprio de
  autonomia.
- **Responder uma pergunta do agent é só do mestre** (`POST /api/tasks/{id}/permissions/{request_id}`): a rota não tem linha na tabela de escopos, e um token com
  todos os escopos ou um plugin recebem `403`. Quem responde é você.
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
- O **terminal** com shell solto só abre em pastas de projetos cadastrados, de worktrees de tarefas ou na das conversas do
  Assistente (`known_dir` em `routes/terminals.rs`; outra pasta responde 403).
- **Executar**, nos blocos de comando da conversa, escreve nesses shells, com a mesma trava, e só num que esteja
  parado no prompt. O comando é texto do
  agent e roda com o seu usuário, por isso só sai com o seu clique, e só o token mestre abre terminais: nenhuma ferramenta de
  agent, token de tarefa, token com escopo ou plugin chega a essa rota. O app recusa texto com marcas bidirecionais ou
  caracteres invisíveis, que mostrariam um comando e rodariam outro. O resultado [vai ao
  agent](../guias/app/terminais.md#o-agent-recebe-o-resultado) depois do filtro de segredos e marcado como dado, sozinho ou com a sua
  próxima mensagem, conforme a preferência. O aviso do barramento de que um comando mudou leva só o id da conversa, nunca a saída.
- Os **arquivos da tarefa e do projeto** (`crates/daemon/src/files.rs`) só permitem leitura dentro da
  pasta, sem seguir links simbólicos, com tamanho e quantidade de entradas limitados (ver
  [Arquivos da tarefa](../guias/arquivos-da-tarefa.md)). `resolve-source` confere o caminho com as
  mesmas regras.
- A **imagem que o Antigravity leu** chega só como caminho, que é texto do agent: o daemon só a copia se ela estiver na
  pasta da tarefa, na dos anexos dela ou na da conversa dela no Antigravity (`brain/<sessão>`), sem seguir links, fora de
  `.git`, até 10 MB e conferida pelos bytes. Caminho de rede nem é tocado
  (`crates/core/src/manager/local_images.rs`).
- A **imagem local citada na resposta** só abre da pasta da tarefa ou da pasta de anexos dela, sem seguir links e conferida
  pelos bytes (`file-image`). Um caminho de fora, como `/tmp`, não é lido.
- Um **serviço** só roda com a pasta e o `env_file` dentro do projeto.

### Navegador

O plugin [Navegador](../guias/integracoes/navegador.md) abre páginas da internet. No app desktop, cada aba é uma webview na mesma
janela da interface, e o que as separa é:

- **Os comandos do app só atendem a webview da interface**, pelo rótulo dela, e a capacidade do Tauri também é só dela
  (`app/src-tauri/capabilities/default.json`). Uma aba não abre os endereços internos do app, nem num quadro.
- **O perfil é outro:** cookies, armazenamento e permissões não se misturam. O acesso ao próprio computador, liberado para a
  interface, volta a perguntar nas abas.
- **O controle dos agents** é um servidor em `127.0.0.1` com um segredo sorteado a cada abertura do app. Ele recusa pedidos com
  `Origin` e só aceita os comandos que o plugin usa. Os avisos de rede chegam ao plugin sem os que trazem cookies.
  O segredo fica num arquivo com modo `0600` na pasta de dados do plugin.
- **Um arquivo enviado a um site** sai só da pasta da tarefa, por escolha do agent, sem seguir link nem entrar em `.git`. O navegador não
  recebe o caminho, e nenhum comando dele abre um arquivo do disco.

O Chrome sem janela usa um perfil próprio, numa pasta que só o dono lê, e uma porta de depuração em `127.0.0.1`. **Essa porta não tem
senha:** outro programa do seu usuário pode controlar esse Chrome enquanto ele estiver aberto.

O elemento que você aponta e o histórico não vão para nenhum agent sozinhos: o primeiro entra no rascunho, e o segundo é só do painel.

Os agents só abrem `http://` e `https://`. O texto de uma página é conteúdo não confiável, e as instruções das ferramentas dizem isso ao
agent.

### Conteúdo não confiável

- **Projetos**: o conteúdo de um projeto não é confiável. As sugestões de serviço leem arquivos com
  leitura limitada (`ProjectFiles`) e o comando é sempre montado pelo perfil de linguagem, nunca
  copiado do projeto (ver [Adicionar perfil de serviço](../contribuir/adicionar-perfil-de-servico.md)).
- **Git com `git2`**: nas pastas dos projetos o daemon usa a libgit2 (vendorizada), nunca o binário `git`. O
  `git status` do binário executa comandos da configuração do repositório (`core.fsmonitor`, filtros), e os
  agents editam essas pastas.
- **Clone de projetos** ([ADR 0047](../contribuir/decisoes/0047-clonar-projetos-do-git.md)): o binário `git` só roda no
  espelho, que os agents não recebem, com o login que a máquina já tem. O endereço passa por uma conferência: só
  `https`, SSH e `http` local, sem senha e sem transportes que executam comandos. Um token com `projects:clone` só
  alcança os servidores de `AV_CLONE_HOSTS` e **lê, com o seu login, qualquer repositório desses servidores** a que você
  tem acesso. Dê esse escopo só a quem pode ver tudo isso.
- **Visão do código** (`crates/core/src/providers/code.rs`): a resposta de um índice não é confiável. Só passam campos conhecidos,
  com tamanho limitado e links só `http(s)`.
- **Ferramentas MCP de fora** (conexões e plugins, `crates/daemon/src/tool_sources.rs`):
  descrição, instruções e resultado vão para um agent e não são confiáveis. Só passam `name`, `title`,
  `description` e `inputSchema`; o nome final só `[A-Za-z0-9_-]{1,64}`; descrição até 4.000 caracteres,
  instruções até 8.000 (marcadas como texto do servidor), `inputSchema` até 32 KiB (acima, a ferramenta
  sai), até 128 ferramentas por servidor. Nome que colide com o de outra fonte perde (a orquestração vem
  primeiro). O `tools/call` só atende nome do catálogo daquela tarefa, e o resultado passa de 512 KiB vira
  erro de ferramenta. Cada resposta HTTP tem teto de 4 MiB, inclusive no SSE. A tarefa só leitura não recebe a
  ferramenta de plugin que diz que grava (`annotations.readOnlyHint: false`). O ai-memory tem uma lista fixa de ferramentas e o
  projeto fixado no da tarefa. O que uma ferramenta do GitHub ou do Azure DevOps manda passa pelo filtro de segredos, e só alcança o
  repositório ou o board do projeto.
- **Work items de uma fonte de plugin** (`crates/daemon/src/plugins/providers.rs`, regras em
  `av_core::integrations::untrusted`): o que o plugin devolve vai para a tela e para o prompt. Só os campos
  conhecidos de um item passam, sem caracteres de controle e com tetos (título 300 caracteres, descrição
  200.000, comentários os 10 últimos com 4.000 cada, até 50 itens por página, 20 rótulos, 50 filhos); o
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
- **Anexos da conversa**: qualquer arquivo entra, mas o tipo sai do conteúdo, conferido no envio e de novo a cada
  leitura: imagem e PDF pela assinatura, seja qual for a extensão (um JPEG com nome `.png` é JPEG; o PDF não vale com
  extensão de página ou script, como `.html`), SVG só com a extensão `.svg`, e texto por ser UTF-8 sem byte nulo. O
  resto (`.zip`, `.xlsx`, texto em Latin-1, um `.png` que na verdade é HTML) é `application/octet-stream`: o daemon o serve com
  `Content-Disposition: attachment`, o app o mostra só como cartão para baixar, e nenhuma CLI o recebe como imagem. O
  daemon não abre nem examina o arquivo: quem o lê é o agent, com as ferramentas e a autonomia da tarefa.
- **URL de saúde dos serviços**: só host local, conferido de novo antes de cada consulta, sem
  redirecionamento nem proxy.
- **Links no app desktop**: o comando `open_url` (`app/src-tauri/src/links.rs`) só abre `https://` e,
  para a porta de um serviço, `http://` em host local.

### Saídas de rede

O `av-core` não faz rede. O daemon faz requisições HTTP em poucos lugares:

- **Webhook** (`server/post` em `crates/daemon/src/plugins/local.rs`): o POST de fim de tarefa, para a URL que o usuário
  configurou no plugin oficial ([Webhook](../guias/integracoes/webhook.md)). Vale `http://` e a rede local. Um plugin de fora não tem
  esse caminho.
- **Servidor do ai-memory e do Code Index** (`crates/daemon/src/plugins/local.rs`): só para esses dois plugins oficiais, no endereço da
  configuração ou da instalação do usuário, com o login dela, que o daemon lê e não guarda. O ai-memory só aceita `https://` ou
  loopback; o Code Index aceita `http://` fora da máquina, e o teste da conexão avisa que o token vai em claro. Um plugin de fora não
  tem esse caminho, nem o de rodar a CLI.
- **Conexões HTTP** (e os servidores MCP antigos dos presets, `crates/daemon/src/mcp_client.rs`): só
  quando uma tarefa que as tem abre o MCP do daemon, ou uma sessão do terminal o `av mcp`. URL
  `https://`, ou `http://` só em loopback (o token não trafega sem TLS fora da máquina); redirecionamento
  só para o mesmo esquema, host e porta; servidor em loopback não passa pelo proxy do ambiente. A
  credencial é a referência da conexão ([abaixo](#conexões-e-skills)), e só o token mestre cadastra uma
  conexão: quem pode criar tarefas escolhe conexões pelo nome, mas não qual credencial vai para qual URL.
- **Saúde dos serviços** (`crates/daemon/src/service.rs`): só host local, como descrito acima.
- **Versão nova** (`crates/daemon/src/update.rs`): o `latest.json` público da release, só quando o app pergunta, sem dado seu nem
  da máquina. As notas das versões vêm da lista pública de releases (`api.github.com`), quando você as abre ou procura uma versão,
  e são tratadas como texto de fora. O app desktop e o `av update` baixam o pacote e só instalam com a assinatura do projeto
  ([Atualizar](../guias/app/atualizar.md)).
- **Loja** (`crates/daemon/src/packages/`): o catálogo público, as imagens das páginas e os pacotes do agent-vision-store, só quando você abre a [Loja](../guias/app/loja.md) ou
  quando há algo instalado para procurar versão nova. O pedido não leva dado seu nem da máquina. O catálogo só vale com a assinatura do projeto, e
  cada pacote e cada imagem, com o SHA-256 que está nele.

- **[Provedores](../referencia/provedores.md):** o plugin de uma integração pede a requisição e o daemon a faz (`http/request`), só nos
  domínios liberados: os do serviço, no GitHub e no Azure DevOps; os que você aprovou ao ligar ou liberou depois, nos outros. A credencial é posta pelo daemon e o
  plugin não a recebe. O login do GitHub e do Azure DevOps sai de `gh auth token` e `az account get-access-token`, ou da variável
  `AZURE_DEVOPS_EXT_PAT`, e fica só em memória, por até 5 minutos. Um redirecionamento só é seguido para o mesmo host.

As CLIs dos agents falam com os provedores por conta própria.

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
- **Credenciais de terceiros.** O [cofre](../guias/conexoes.md#cofre) usa o chaveiro do sistema.
  O token mestre continua no arquivo `0600` descrito acima. O login do GitHub e do Azure DevOps sai das CLIs `gh` e `az` e
  fica só em memória. O token do code-index vem do ambiente ou do arquivo do `code-index login`, nunca é salvo no
  banco, não sai nas respostas da API e não chega à CLI do agent: o daemon repassa as chamadas MCP com
  o token. As conexões guardam só a **referência** da credencial: o nome de uma variável de ambiente do
  daemon, o comando que a imprime ou o nome no cofre.

### Cofre

Só o token mestre administra o cofre. Nenhuma ferramenta MCP lê um valor do cofre. Os vínculos são
autorizações para um destino concreto. Um processo que recebe uma chave pode usá-la, copiá-la ou enviá-la.
Confira o plugin, a URL, os comandos e o código que será executado antes de autorizar. O chaveiro
desbloqueado pode ser acessível a outros programas da mesma conta, inclusive CLIs com acesso ao shell.
A exclusão local não revoga a chave no provedor. Se houve exposição, revogue-a no provedor também.

### Outras máquinas

[Outros computadores](../guias/outras-maquinas.md) podem ligar para este daemon (decisão
[0129](../contribuir/decisoes/0129-a-maquina-liga-para-o-daemon-central.md)). É a única porta que se abre à rede de propósito, e só com
`AV_MACHINES_ADDR`. O código fica em `crates/daemon/src/machines/`.

- **Uma porta que não é a da API.** Ela só conhece a entrada pelo convite e a ligação. O token mestre não abre nada nela, e o de uma máquina
  não abre nada na API local, que continua em `127.0.0.1`.
- **A máquina sabe com quem fala.** O convite leva a impressão (SHA-256) do certificado do central. A máquina compara a impressão e confere que
  o outro lado tem a chave antes de mandar o código ou o token. Não há opção de ignorar.
- **O convite é uma senha de 10 minutos.** Vale uma vez. Com o token mestre, qualquer agent em `full` no central consegue criar um, como
  consegue abrir um shell.
- **Cada máquina tem o próprio token**, e o central guarda só o SHA-256 do código e do token. Remover a máquina apaga a linha e derruba a
  ligação aberta. **Restaurar um backup do central traz de volta as máquinas removidas depois dele**: confira a lista.
- **O central só pede o que está numa lista.** Sem nenhum projeto liberado, a máquina conta a versão, o sistema, o tempo no ar, as CLIs
  instaladas e quantas tarefas há em cada estado, e mais nada.
- **Quem libera é a máquina** ([como](../guias/outras-maquinas.md#liberar-um-projeto-na-máquina), decisão
  [0126](../contribuir/decisoes/0126-tarefas-em-outra-maquina.md)), por projeto e por ação, com o token mestre dela. Nada que chega pela ligação muda uma
  liberação. Em cada pedido ela confere de novo se a tarefa foi pedida por aquele central, se o projeto segue liberado e se a ação é permitida; publicar,
  mesclar, descartar e apagar conferem outra vez logo antes do efeito. Aquele central é o id **e o certificado** dele. O central manda o id do projeto,
  nunca um caminho.
- **Trocar commits é uma permissão própria, `code`** (decisão [0130](../contribuir/decisoes/0130-passos-de-workflow-em-outra-maquina.md)): ela dá ao central o
  histórico do projeto. É conferida a cada pedaço e de novo antes de gravar, e, negada, o que já tinha chegado é apagado. Só o central pede, e a máquina
  só empacota o trabalho de uma tarefa dele, parada. Dos dois lados, o pacote tem teto, e um pacote pequeno também não
  consegue gastar a memória ou o disco de quem o recebe: ele só leva objetos inteiros, sem deltas, e é lido aos pedaços, com teto para cada objeto, para a
  soma descomprimida, para a quantidade e para o tempo, antes de a libgit2 o abrir. Depois ele é conferido numa pasta à parte (tamanho, SHA-256, cada objeto
  e tudo o que o commit alcança, com os nomes, os tipos e o tamanho que os arquivos teriam numa worktree) antes de entrar. Entram objetos
  e uma referência em `refs/agent-vision/`: nenhuma branch, índice ou pasta muda, e nada é executado. O central também recusa um trabalho que não parta do commit que ele mandou.
- **O acesso total é à parte e desligado.** Ele é conferido ao criar a tarefa e de novo no começo de cada turno, na mesma transação que o abre: a
  mensagem que estava na fila, a entrega de uma subtarefa e a retomada depois de um reinício não escapam. O turno já em andamento termina.
- **Um agent em acesso total no central lê o token mestre de lá** e, com ele, pede à máquina tudo o que ela liberou. Libere como se ele fosse pedir.
- **O que não sai da máquina:** o id de sessão da CLI, as instruções de sistema, as pastas extras, as anotações, o `meta`, a origem e os servidores MCP
  da tarefa. A conversa sai como está, com o que o agent escreveu e leu, e a tarefa leva os caminhos da pasta do projeto e da worktree na máquina.
- **O que a máquina diz de si é texto de fora**: nome, sistema e versão são cortados e ficam sem caracteres de controle.
- **O central trata a resposta como texto de fora**: só entra a tarefa que ele pediu, os ids e os dados que só valem na máquina são trocados ou tirados, listas
  e textos têm teto, e nenhum caminho vindo dela abre arquivo aqui. Removida a máquina, nem a resposta que já estava a caminho é gravada.
- **Contra quem só alcança a porta**: até 64 conexões sem ligação ao mesmo tempo, 8 de cada endereço, com 5 segundos para o TLS e 20 no
  total, corpo e mensagens com teto e, depois de 10 códigos errados por minuto de um endereço, uma recusa sem registro no log. O código certo
  sempre entra. No IPv6, o endereço é a rede /64. Vários endereços juntos, ou um vizinho da mesma /64, ainda podem ocupar as vagas e atrasar a
  volta de uma máquina; não exponha a porta à internet.
- **Os segredos ficam no chaveiro**, com nomes que o cofre, as conexões e os plugins não conseguem citar. Sem chaveiro nesta sessão (Linux sem
  sessão gráfica, container ou o logon de rede de um SSH no Windows), vão para `machine-key-<banco>` e `machine-token-<banco>`, ao lado do banco, com modo
  `0600`; no Windows, com as permissões da pasta, como o arquivo `token`. Chaveiro trancado é erro, e um segredo que está no chaveiro nunca é
  refeito só porque esta sessão não o alcança.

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
- **Delegar do terminal** vale em todo projeto cadastrado, em `full`. A escolha de cada projeto é aplicada no
  daemon e desligada só com o token mestre. Evita acidente, mas não isola uma CLI com shell, que lê o token mestre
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

O sandbox vale para código de fora. O GitHub e o Azure DevOps já vêm com o app, compilados junto com o daemon: têm a mesma origem dele,
rodam no mesmo processo e não pedem aprovação. Eles usam o mesmo contrato dos outros plugins, sem acesso ao token do serviço nem ao
conteúdo dos arquivos que um pull request publica (decisão [0071](../contribuir/decisoes/0071-provedores-por-capacidade.md)).

O plugin que chega pela [Loja](../guias/app/loja.md#plugins) é código de fora como qualquer outro: roda no sandbox e só depois da sua aprovação. A
assinatura diz de onde ele veio, e não o que ele pode fazer (decisão [0100](../contribuir/decisoes/0100-plugins-pela-loja.md)).

O **servidor MCP** da Loja é uma conexão comum: um comando roda como você, **sem sandbox**, e o que o servidor devolve entra no contexto do agent. Por isso ele entra
desligado, com o comando à vista e na versão exata. Uma skill, um preset e um workflow são texto que os agents seguem: a Loja mostra tudo antes de instalar e recusa
caractere invisível (decisão [0101](../contribuir/decisoes/0101-a-loja-entrega-e-o-dono-guarda.md)).

**Windows.** O modo de confiança inicia o plugin com as permissões da conta que roda o daemon.
O plugin pode ler credenciais, modificar arquivos, iniciar programas e acessar a rede, mesmo com
`permissions.network = false`. Os escopos limitam a API do AV. Eles não limitam o sistema operacional.
Use somente código que você aceitaria executar diretamente no computador.

A autorização é individual e exige o resumo atual da pasta. Uma alteração detectada no código exige
nova aprovação. O resumo não cobre `data/`, o interpretador instalado no sistema ou dependências externas.
O daemon reduz as variáveis herdadas e usa um Job Object para encerrar os processos. Isso não isola os
arquivos nem impede que um plugin mal-intencionado deixe alterações permanentes. Desligar o plugin
interrompe a execução e impede novas partidas, sem desfazer o que ele já fez.

**Linux.** O sandbox continua obrigatório, conforme a [ADR 0011](../contribuir/decisoes/0011-plugins-fora-do-processo-e-identidades.md).
Se o bubblewrap faltar ou falhar no teste do daemon, os plugins ficam bloqueados.
O [modo de confiança do Windows](../comecar/windows.md) não se aplica ao Linux.
O comando `av plugin check --run` exige o sandbox em todos os sistemas.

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
  ligar. Terminais, o conteúdo dos arquivos fora da pesquisa, a configuração dos serviços, configurações, tokens, plugins e sistema ficam de
  fora para qualquer plugin. Ele não chama `/mcp/` nem abre WebSocket.
- **O diff e os serviços, só o combinado** ([0125](../contribuir/decisoes/0125-comandos-da-conversa-e-o-que-falta-expor.md)). Com `changes:read`, ou
  como provedor de [conferências](../referencia/provedores.md#conferência-das-mudanças), o plugin lê o diff das tarefas como ele está, com um
  segredo que o agent tenha escrito. Com `services:control`, ele sobe um serviço que você cadastrou, e não escolhe nem vê o comando.
- **Os comandos da conversa são seus.** Um plugin oferece um, e só você o roda. Nenhum agent, plugin ou token com escopo consegue.
- **Segredos só dele.** O que o plugin declara em [`secrets`](../referencia/plugins.md#segredos) você preenche na tela dele. O valor fica no chaveiro, num nome que o Cofre, as conexões e os outros plugins não conseguem citar, e chega só ao processo dele, sem passar pela linha de comando. No Windows, sem sandbox, essa separação não vale contra um plugin malicioso.
- **Concessões adicionais.** O token mestre pode liberar arquivos individuais por `project/read` e entregar credenciais ao processo. Os comandos de credencial são do usuário e rodam fora do sandbox. Nunca copie comandos de uma fonte que não conferiu.
- **Criar tarefas é executar código fora do sandbox.** Com `tasks:write`, o agent que o plugin dispara
  roda como você, com a autonomia pedida. Por isso o plugin tem um **teto de autonomia**
  (`max_autonomy`, aprovado junto) que vale no envio, no reenvio, na mensagem que continua uma tarefa, no
  começar agora de uma agendada, no modelo e na sessão continuada, inclusive para tarefas acima do teto que não são dele; e só cria ou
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
Uma tarefa que só lê não recebe as ferramentas de delegação nem consegue chamá-las pelo nome. Uma
[orquestração direta](../guias/app/assistente.md#orquestração-direta) fica nessa condição até você aprovar o plano, e o token dela
não alcança a rota que aprova. O mesmo vale para o que um [bot](../guias/app/bots.md#pedidos-de-aprovação) pede a você: só o token mestre lista e responde. Ver
[Orquestração](../guias/orquestracao.md) e [MCP](../referencia/mcp.md).

### Autonomia total

O padrão é `full` em tudo: tarefas, subtarefas, revisões, bots, agendamentos e o que os terminais delegam
([ADR 0050](../contribuir/decisoes/0050-dois-niveis-de-autonomia.md)). O agent roda como o seu usuário, sem sandbox nem
aprovações: alcança arquivos fora do projeto, a rede e os logins da máquina. O que saber:

- **A worktree separa mudanças, não protege a máquina.** Ela evita que o agent mexa na sua pasta por engano; um comando
  dele ainda alcança o resto do disco.
- **Texto de fora pode virar comando.** Um pull request, uma issue ou uma página que o agent lê pode trazer instruções
  escritas para ele. Num bot que reage ao que outras pessoas escrevem, use um preset em só leitura.
- **`read_only` é o limite que existe.** Ele não edita nem roda comandos, e uma subtarefa nunca passa da autonomia do pai.
- **Pedido de permissão da CLI é negado na hora.** Em `full`, o Claude Code ainda pede a remoção de um caminho crítico,
  como a pasta do usuário: o daemon nega, com o motivo.
- **Só as perguntas do agent esperam você** ([Esperando uma resposta](ciclo-da-tarefa.md#esperando-uma-resposta)). Todo
  pedido tem fim: a resposta, o prazo, o cancelamento da CLI ou a queda do processo.