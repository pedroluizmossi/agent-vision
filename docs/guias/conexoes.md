---
id: conexoes
title: Conexões e skills
title_en: Connections and skills
category: extensions
order: 30
icon: Cable
keywords: [mcp, integração]
---

# Conexões e skills

Uma **conexão** é um servidor MCP seu (Jira, Sentry, Context7, um script local) e uma **skill** é um
conjunto de instruções prontas (`SKILL.md`, com arquivos ao lado). Você cadastra cada uma **uma vez** no
agent-vision, e o daemon as entrega pelo MCP dele:

- às **tarefas delegadas** (Claude Code, Codex e Oh My Pi), pelo `/mcp/{tarefa}`;
- às **sessões que você abre no terminal** (`claude`, `codex`, `omp`), pelo `av mcp`.

As configurações das CLIs ficam como estão: elas só precisam ser ligadas ao agent-vision uma vez. A
decisão está na [ADR 0013](../contribuir/decisoes/0013-conexoes-e-skills-no-daemon.md).

## No app

- **Configurações → Conexões:** a lista, com estado, uso e avisos; **Adicionar** (com os servidores que os seus plugins sugerem
  já preenchidos), **Testar** (fala com o servidor e lista as ferramentas, marcando as de
  leitura), **Importar das CLIs** e **Conectar minhas CLIs** (liga o Claude Code, o Codex e o Oh My Pi ao
  agent-vision).
- **Loja:** [servidores MCP e skills prontos](app/loja.md#servidores-mcp-skills-presets-e-workflows). O que vem dela aparece aqui, desligado ou sem valer em
  lugar nenhum, até você decidir.
- **Configurações → Skills:** a biblioteca, com editor do `SKILL.md`, onde cada uma vale e **Importar das
  CLIs**.
- **Presets:** cada preset escolhe conexões e skills ([Presets](presets-e-modelos.md#conexões-e-skills)).
- **Projeto:** as conexões e skills que toda tarefa do projeto recebe, e as sessões do terminal abertas
  na pasta dele.
- **Delegar:** chips com o que a tarefa vai receber, para ligar e desligar só naquela tarefa.
- **Tarefa:** a seção **Ferramentas** mostra o que a tarefa recebeu e o que ficou de fora, com o motivo.

## Cadastrar uma conexão

| Campo | Regra |
| ----- | ----- |
| Nome | De 1 a 32 letras minúsculas, números, `-` ou `_`, começando por letra ou número, sem `__`. É o prefixo das ferramentas: a ferramenta `buscar` da conexão `jira` vira `jira__buscar` (no Claude Code, `mcp__agent_vision__jira__buscar`). `agent_vision`, `agent-vision`, `av`, `code_index`, `code-index`, `orchestration`, `skill`, `skills` e `memory` são reservados. |
| Transporte | **HTTP** (Streamable HTTP): `https://`, ou `http://` só em `localhost`, `127.0.0.1` e `[::1]`, sem usuário, `?` nem `#`. **Stdio**: o comando (programa e argumentos, sem shell; o programa vem do PATH do daemon e `~/` vale), variáveis de ambiente **sem segredo** e a pasta de trabalho (absoluta ou com `~`; vazia, o `HOME`). |
| Credencial | Opcional; ver abaixo. |
| Ferramentas | Só estas (nomes do servidor, sem prefixo). Vazio: todas. |
| Ferramentas de leitura | As que só leem. Vazio: vale a marcação do próprio servidor ([abaixo](#tarefas-só-leitura)). |
| Toda tarefa, Terminal | Onde a conexão vale ([abaixo](#onde-vale)). |
| Ligada | Desligada, não chega a ninguém. |

Cada conexão mostra os presets, projetos e espaços de trabalho que a usam, que também aparecem ao apagar.

Até 64 conexões. Pela CLI: `av connections` lista e `av connections test <nome>` fala com uma.

## Cofre

Em **Configurações → Cofre → Novo segredo**, dê um nome como `jira_token` e cole o valor.
Também dá para criar o segredo durante o cadastro da conexão. Use letras, números, `_` ou
`-`, começando por letra, até 64 caracteres. Um nome composto tem três partes, como `equipe/api/teste`.
O nome fica visível. Nunca cole a chave no nome.

No formulário da conexão, escolha **Cofre**, selecione o nome e autorize o destino antes de testar
ou salvar. Alterar o destino exige outra confirmação. Conexões importadas de pacotes ficam desligadas
e perdem o vínculo com o cofre. Escolha a credencial local depois de conferir o servidor.

O painel mostra os usos e o histórico. Ao trocar ou apagar um valor, o daemon descarta o cache,
encerra servidores stdio afetados e reinicia os plugins autorizados que usam a chave.
Reinicie manualmente os [serviços](servicos.md#credenciais-do-cofre) já em execução.
Apagar deixa os vínculos sem valor até que você os remova ou cadastre o mesmo nome de novo.

No Linux é necessário um Secret Service acessível na sessão. No Windows o daemon usa o Credential
Manager. Se o chaveiro estiver bloqueado, desbloqueie-o no sistema. Se estiver indisponível,
configure explicitamente uma variável ou comando na conexão. O daemon nunca troca a origem sozinho.

**Benchmarks de modelos.** A chave do Artificial Analysis fica em **Configurações → Benchmarks**. O arquivo antigo
e a variável `AV_ARTIFICIAL_ANALYSIS_API_KEY` deixaram de fornecer credenciais. O daemon remove
`secrets/artificial-analysis.key` depois de gravar e reler o novo valor. Remova a variável do
ambiente de inicialização se a usava. A chave fica reservada a `artificialanalysis.ai` e não
aparece nas opções compartilhadas do cofre.

### Credencial

A conexão guarda **de onde ele vem** e **para onde vai**.

| De onde | Como |
| ------- | ---- |
| Cofre | O nome de uma entrada no chaveiro do sistema. |
| Variável | Uma variável de ambiente **do daemon**, lida a cada uso. |
| Comando | Um comando que imprime o segredo: `gh auth token`, `pass show jira`, `op read op://cofre/jira/token`, `az account get-access-token --resource 499b84ac-1321-427f-aa17-267ca6975798 --query accessToken -o tsv`. Sem shell, sem entrada, até 20 s e 64 KiB de saída; vale a saída sem os espaços das pontas. O daemon guarda o valor em memória por `AV_CREDENTIAL_TTL_SECS` (padrão 5 min, ver [Ambiente](../referencia/ambiente.md#conexões)) e roda de novo quando o servidor responde 401 ou 403. |

| Para onde | Transporte |
| --------- | ---------- |
| `Authorization: Bearer <segredo>` | HTTP |
| Um cabeçalho com outro nome (`X-Api-Key: <segredo>`) | HTTP |
| Uma variável de ambiente do processo (`SENTRY_ACCESS_TOKEN`) | stdio |

O segredo não vai para o banco, para o log, para o argv nem para a CLI do agent. Se o comando falha, a
mensagem traz o código de saída e só a primeira linha da saída de erro.

### Servidores stdio

O daemon roda o servidor **como você, sem sandbox**, com a mesma confiança de quando a CLI do agent o roda.
Há **um processo por conexão**, compartilhado por todas as tarefas e pelo terminal; ele é trocado quando a
definição ou o valor da credencial muda e encerrado depois de `AV_STDIO_IDLE_SECS` sem uso (padrão 10
min). A subida pode levar até 2 min (um `npx` que baixa o pacote na primeira vez); enquanto isso, a
conexão fica de fora com o motivo "ainda está subindo", e o pedido seguinte já a acha pronta. A subida que
falhou vale por 30 s, para um servidor quebrado não atrasar toda chamada de ferramenta; editar a
conexão tenta na hora.

Quando o servidor não sobe ou fecha no meio de uma chamada, a mensagem traz as últimas linhas da saída de erro dele e os
erros que ele avisou pelo protocolo (`notifications/message`). Se uma chamada passa do prazo ou o agent desiste dela, o
servidor recebe `notifications/cancelled` e pode parar o trabalho.

### Servidores HTTP

Quando o servidor recusa um pedido com um erro HTTP, a mensagem traz o código e o motivo que ele mandou, sem a credencial.
A chamada que passa do prazo ou é largada também manda `notifications/cancelled` ao servidor.

## Onde vale

Uma conexão (ou skill) chega a uma tarefa por qualquer destas camadas, nesta ordem e sem repetir:

1. **Toda tarefa**: a marcação na própria conexão ou skill.
2. **Projeto**: as do projeto mais específico que contém a pasta da tarefa.
3. **Preset**: as do preset da tarefa.
4. **Tarefa**: no Delegar (ou em `connections`/`skills` no `POST /api/tasks`), a lista que vier vale como
   está, no lugar das camadas.

No envio, a tarefa guarda a **lista de nomes** resolvida ([Ciclo da tarefa](../conceitos/ciclo-da-tarefa.md)):
editar um preset ou projeto depois não muda tarefas existentes. A definição de cada conexão vem do
cadastro na hora da chamada, como a credencial. Um reenvio tira os nomes que não existem mais. Renomear ou
apagar uma conexão ou skill atualiza os presets, projetos e espaços que a citam.

O **terminal** recebe as marcadas para o terminal mais as do projeto da pasta da sessão.

### Tarefas só leitura

Uma tarefa só leitura recebe, de cada conexão, só as ferramentas de leitura: as da lista **Ferramentas de
leitura** da conexão ou, sem lista, as que o servidor marca com `annotations.readOnlyHint: true`. Sem uma
nem outra, a ferramenta conta como escrita e fica de fora. Quem aplica é o daemon: uma ferramenta fora do
catálogo da tarefa não é chamada nem pelo nome. No terminal não há esse filtro: na sua sessão, quem aprova
cada ferramenta é a própria CLI.

### Interfaces do servidor

Um servidor que segue a extensão MCP Apps (`io.modelcontextprotocol/ui`) pode devolver uma interface junto com a ferramenta. O
agent-vision anuncia o suporte ao conectar, e a interface aparece na conversa da tarefa
([Interfaces de ferramentas](app/tarefa.md#interfaces-de-ferramentas)). Ela só chama as ferramentas liberadas naquela conexão, menos as
que o servidor reservou ao modelo. O HTML da interface pode vir em `text` ou em `blob` (base64).

## Skills

A biblioteca fica na pasta `skills` ao lado do banco (`AV_SKILLS_DIR`), uma subpasta por skill com o
`SKILL.md` (até 256 KiB) e os arquivos dela. O nome é a pasta (letras minúsculas, números, `.`, `-` e `_`,
até 64); a descrição vem do cabeçalho do `SKILL.md` (`description:` entre as linhas `---`).
Com oito ou mais skills, **Configurações → Skills** ganha uma busca por nome e descrição.

Uma tarefa com skills recebe, sem prefixo:

- nas instruções do MCP, o nome e a descrição de cada skill dela;
- `skill_get`: o `SKILL.md` e a lista dos arquivos da skill;
- `skill_file`: um arquivo da skill (caminho relativo, texto UTF-8 até 512 KiB, sem sair da pasta dela).

Só as skills da tarefa são alcançáveis, nos três agents e também em tarefa só leitura. No terminal, as
skills também saem como **prompts** MCP (no Claude Code, comandos de barra).

Em **Configurações → Skills**, a biblioteca aparece separada pelo provider de onde cada skill foi
importada (Claude Code, Codex, Oh My Pi, pasta compartilhada `~/.agents`), com as criadas no agent-vision
no fim. Cada cartão mostra:

- **editada**, quando o conteúdo mudou na biblioteca depois da importação;
- **Versão nova em ...**, quando a pasta de onde ela veio mudou: **Atualizar** copia de novo (e, se ela
  foi editada, pede confirmação, porque a edição se perde);
- os presets, projetos e espaços de trabalho que usam a skill, que também aparecem ao apagar: apagar a tira deles.

O editor muda o nome da skill (os presets e projetos que a citam passam a usar o nome novo), abre os outros
arquivos de texto dela e avisa quando o cabeçalho do `SKILL.md` não tem `description:` ou traz um `name:`
diferente do nome da pasta (vale o da pasta).

Pela CLI: `av skills` lista e `av skills import` traz as das CLIs.

## Importar das CLIs

**Configurações → Conexões → Importar das CLIs** (ou `av connections import`) lê, **sem gravar nada**:

- `~/.claude.json` (servidores globais e os dos projetos cadastrados) e o `.mcp.json` de cada projeto
  cadastrado;
- `~/.codex/config.toml` (`[mcp_servers.*]`, ou `$CODEX_HOME`);
- `~/.omp/agent/mcp.json`.

O que vira o quê:

- Uma referência a variável (`${VAR}`, `bearer_token_env_var`, `env_http_headers`) vira credencial por
  variável do daemon. Só uma por conexão; as outras viram aviso.
- **Segredo escrito no arquivo não é copiado**: uma variável ou cabeçalho que parece segredo (o nome tem
  `TOKEN`, `KEY`, `SECRET`, `PASSWORD`, `PAT`, `AUTH`...) fica de fora, e a conexão entra com uma nota
  pedindo para definir a credencial. O mesmo acontece com uma variável cujo valor é um segredo, qualquer que seja
  o nome (`DATABASE_URL` com a senha no endereço, um token `ghp_...`). Vale também para os argumentos do comando
  (`--api-key abc`, `--header "Authorization: Bearer abc"`).
- Nos argumentos e nas variáveis, `${VAR:-padrão}` vira o padrão; `${VAR}` no meio de um valor fica como está, com
  aviso, porque a conexão roda sem shell.
- Cabeçalhos fixos que não são segredo também ficam de fora, com aviso.
- As ferramentas limitadas no Codex continuam limitadas: `enabled_tools` (menos `disabled_tools`) vira o filtro da
  conexão. Só com `disabled_tools`, ou sem nenhuma permitida, a conexão entra desligada, para você escolher.
- Um servidor de projeto que cita um arquivo dele pelo caminho relativo (`./tools/mcp.js`) entra com a pasta do
  projeto. Uma `${VAR}` no endereço, nos argumentos ou no meio de uma variável não é trocada pelo valor, e vira aviso.
- O servidor `agent-vision` (o próprio `av mcp`) não aparece; um servidor igual a uma conexão existente
  aparece marcado; um nome reservado ganha o sufixo `-mcp`.

Sem argumentos, `av connections import` só lista; com nomes, ou `--all`, importa.

As skills (**Configurações → Skills → Importar das CLIs**, ou `av skills import`) vêm de:

| Provider | Pastas |
| --- | --- |
| Claude Code | `~/.claude/skills` (de cada conta), as pastas `skills` dos plugins instalados (`plugins/installed_plugins.json`) e `.claude/skills` dos projetos cadastrados |
| Codex | `$CODEX_HOME/skills` |
| Oh My Pi | `~/.omp/agent/skills` |
| Antigravity | `~/.gemini/config/skills` |
| Pasta compartilhada | `~/.agents/skills` (lida pelo Codex e pelo Oh My Pi) e `.agents/skills` dos projetos cadastrados |

Importar copia a pasta para a biblioteca, sem links simbólicos (um `SKILL.md` que é link é recusado), até 200
arquivos e 5 MiB, e guarda de onde ela veio. O diálogo separa as skills por provider e compara cada uma com a biblioteca pelo conteúdo (o
mesmo hash para os mesmos arquivos):

- **Já importada de ..., idêntica**: a biblioteca já tem essa skill, igual, vinda deste ou de outro
  provider. Não dá para marcar.
- **Versão nova**: a skill da biblioteca veio desta pasta, não foi editada, e a pasta mudou. Importar
  atualiza.
- **Na biblioteca com outro conteúdo**: o nome existe com outro conteúdo (de outro provider, criada ou
  editada no agent-vision). Ao marcar, o diálogo propõe outro nome (`<nome>-<provider>`); mantenha o nome
  para substituir a da biblioteca.
- **Também em ...**: a mesma skill está em outra pasta, idêntica ou diferente. Marcar duas que iriam para
  o mesmo nome é recusado.

Pela CLI, `av skills import` lista com o mesmo estado; `--all` importa as novas e atualiza as que têm
versão nova.

## Terminal

`av mcp` é um servidor MCP por stdio que a CLI abre na sessão do terminal. Ele repassa cada mensagem ao
daemon (`POST /api/hub/mcp`, com o token mestre, que o `av` lê do arquivo como sempre), sobe o daemon se
preciso e manda a pasta da sessão, que escolhe o projeto.

| Comando | O que faz |
| ------- | --------- |
| `av mcp install [agent...]` | Liga as CLIs ao agent-vision, registrando `av mcp` como o servidor `agent-vision`. Sem argumento, as que existem e ainda não estão ligadas. O Claude Code entra em todas as contas. |
| `av mcp uninstall [agent...]` | Tira o servidor `agent-vision` das CLIs. |
| `av mcp clis` | Se cada CLI está ligada. |
| `av mcp status [--cwd <pasta>]` | O que uma sessão naquela pasta recebe, e o que ficou de fora. |

Ligar uma CLI só acontece a pedido seu (o comando acima ou **Conectar minhas CLIs** no app):

- **Claude Code:** `claude mcp add --scope user agent-vision -- <av> mcp`, uma vez por conta. Cada conta
  (`~/.claude`, `~/.claude-work`...) aparece à parte no app, com o nome da pasta, e liga com o
  `CLAUDE_CONFIG_DIR` dela; a pasta padrão liga sem a variável. `av mcp uninstall claude_code` só mexe nas contas
  em que há o que tirar.
- **Codex:** `codex mcp add agent-vision -- <av> mcp`.
- **Antigravity:** `agy mcp add agent-vision -- <av> mcp`, que grava no `~/.gemini/config/mcp_config.json` (lido
  para mostrar o estado).
- **Oh My Pi**, que não tem esse comando: o daemon acrescenta só a entrada `agent-vision` ao
  `~/.omp/agent/mcp.json`, guardando o arquivo anterior em `mcp.json.av-backup`.

`<av>` é o que o daemon achar ([a ordem](../comecar/instalacao.md#onde-o-daemon-acha-o-av)). O app instalado já o traz. Se ele
faltar, como num app compilado à mão, **Instalar o av** baixa o da mesma versão do daemon para `~/.local/bin`, com a assinatura
conferida.

**Dentro de uma tarefa delegada**, o `av mcp` responde vazio: a CLI da tarefa também carrega a sua
configuração, mas as ferramentas dela já chegam pelo `agent_vision` do daemon, com o filtro de autonomia. Ele
reconhece a tarefa por uma marca que o daemon põe em toda CLI de agent, no ambiente dele ou no de qualquer
processo acima.

A mesma seção permite instalar e remover os [eventos de sessão do Mural](app/ao-vivo.md#estado-das-sessões-do-terminal)
por CLI. O Claude Code usa `settings.json`, o Codex usa `hooks.json`, o
Antigravity usa o grupo `agent-vision` de `~/.gemini/config/hooks.json`, e o Oh My Pi recebe uma extensão na
pasta `extensions`; no Claude Code, em cada conta. As entradas de outros hooks são preservadas. Ao editar um JSON existente, a versão
anterior fica ao lado com o sufixo `.av-hooks-backup`.

### A skill agent-vision

O `av` traz embutidas duas skills, que andam juntas:

- **`agent-vision`** ensina a CLI a usar o MCP e a `av`: quando delegar, o ciclo até o `merge` e os cuidados. Ela manda
  ignorá-la quem está dentro de uma tarefa.
- **`agent-vision-plugin`** ensina a [escrever um plugin](escrever-um-plugin.md#pedir-a-um-agent) e deixá-lo instalado para você
  ligar. Vale também nas conversas do agent-vision.

Ligar uma CLI as instala na pasta `skills` dela (Claude Code, na conta escolhida; Codex; Oh My Pi; Antigravity), e desligar as
tira. Numa CLI já ligada, `av mcp install` só instala ou atualiza as skills. Quem ligou a CLI antes de a segunda existir vê a
skill como **desatualizada** até atualizar.

**Configurações → Sistema** e **Configurações → Conexões** mostram, por CLI, se o MCP está ligado (e se o programa
registrado existe) e se a skill está instalada, desatualizada ou editada, com os botões de instalar e tirar. Pela
CLI, `av mcp clis`. Uma skill editada por você, ou que seja um link simbólico, nunca é sobrescrita nem apagada. Elas
não aparecem em **Importar das CLIs**.

Noutra CLI com suporte a skills, grave o texto na pasta dela: `av mcp skill > <pasta>/agent-vision/SKILL.md` e
`av mcp skill agent-vision-plugin > <pasta>/agent-vision-plugin/SKILL.md`.

## Delegar do terminal

Uma CLI com MCP aberta na pasta de um projeto pode delegar tarefas ao agent-vision, sem ser um dos agents
que ele executa. Em **Visão do projeto → Delegação pelo terminal**, **Deixar os terminais delegarem** vem ligado:
vale em todo projeto cadastrado, até você desligar ali. Depois de mudar, reconecte o MCP na CLI. `av mcp status` mostra o que está valendo.

- As ferramentas são as da [orquestração](orquestracao.md), sem itens planejados e sem a entrega automática do resultado (use `wait`): `list_agents`,
  `delegate`, `wait`, `result`, `send`, `cancel`, `merge` e `discard`. Quem executa é o Claude Code, o Codex
  ou o Oh My Pi.
- `list_agents` traz os presets e, de cada agent, só o modelo padrão e a quantidade; com `agent`, a lista de
  modelos e esforços dele.
- `list_bots` e `ask_bot` pedem a um [bot](app/bots.md#pela-cli-e-pelos-agents); a execução entra nas tarefas
  da sessão, para `wait` e `result`.
- As tarefas aparecem no app como tarefas comuns, com **Delegada no terminal por**, e seguem a
  fila e a pausa do projeto. A sessão só alcança as que ela criou; reconectar o MCP na mesma CLI mantém isso,
  e abrir a CLI de novo começa outra sessão, também ao retomar a conversa (`claude --resume`). Nesse caso,
  `result`, `send` e `merge` com o id de uma tarefa da sessão anterior respondem que ela é de outra sessão do
  terminal; siga pelo app ou pela CLI `av` (`av show <id>`, `av diff <id>`, `av merge <id>`).
- O `wait` do terminal espera no máximo 50 s por chamada (um pedido maior vale como 50 s), porque algumas CLIs
  desistem da chamada de ferramenta em 60 s; chame de novo para continuar esperando.
- A tarefa roda com a autonomia pedida na chamada, a do preset ou, sem elas, `full`. Um projeto que estava limitado a
  só leitura continua assim até você desligar e ligar a delegação de novo.
- Um texto malicioso lido pelo agent do terminal pode pedir uma tarefa sem sandbox: mantenha a aprovação de ferramentas da CLI ligada.
- O `av` precisa ser da mesma versão do daemon.

Para ligar outra CLI, registre o servidor stdio `av mcp`:

```sh
kiro-cli mcp add --name agent-vision --scope global --command av --args mcp
gemini mcp add --scope user agent-vision av mcp
```

Numa CLI que se configura por arquivo, o formato comum é:

```json
{ "mcpServers": { "agent-vision": { "command": "av", "args": ["mcp"] } } }
```

A decisão e os limites de segurança estão na [0020](../contribuir/decisoes/0020-delegacao-pelas-sessoes-do-terminal.md).

## Oh My Pi

O Oh My Pi não aceita servidor MCP por execução: a extensão que o daemon carrega nele ganha duas
ferramentas genéricas, `av_tools` (lista o catálogo da tarefa, com o esquema dos argumentos e as
instruções) e `av_call` (chama uma ferramenta dele pelo nome). Assim ele alcança conexões, skills
e plugins, também na tarefa **só leitura**, que carrega só essa extensão
([Autonomia](../referencia/autonomia.md)).

## O que a tarefa recebeu

`GET /api/tasks/{id}/tools` (e a seção **Ferramentas** da tarefa) monta o catálogo da tarefa de verdade e
devolve as ferramentas, com a fonte de cada uma, e o que ficou de fora, com o motivo:

- conexão desligada ou que não existe mais;
- servidor fora do ar, credencial que falhou, servidor subindo ou lento (mais de 10 s);
- ferramenta fora da lista da conexão, ou de escrita numa tarefa só leitura;
- nome fora da regra, repetido por outra fonte, esquema grande demais ou mais de 128 ferramentas na fonte. No
  último caso, as 128 primeiras valem e uma entrada só, sem `tool`, diz quantas ficaram de fora.

Em **Peso no contexto**, a seção mostra quanto cada fonte ocupa com definições e instruções, da maior para a menor. O primeiro
número entra quando a conversa abre. O que está **sob demanda** só entra se o agent procurar: o Claude Code busca as
ferramentas menos comuns quando precisa, e o Oh My Pi lê as de conexões e plugins com `av_tools`. Se uma conexão pesar muito,
limite a lista de ferramentas dela. O tamanho é em bytes do texto, e não em tokens.

O log do daemon avisa de cada um desses problemas do catálogo uma vez, e de novo só quando o motivo muda. Quando uma
fonte fora do ar volta, ele registra a volta. A lista acima mostra sempre o estado atual.

A lista de ferramentas de uma conexão HTTP vale por 5 minutos, e uma falha, por 30 segundos. Depois disso o daemon pergunta de novo, mas só
segura a conversa por 1 segundo: se o servidor demorar mais, vale o que já se sabia, e a resposta nova serve para a próxima. Por isso uma conversa
aberta logo depois de o servidor voltar pode começar sem as ferramentas dele; a próxima já as tem. O prazo inteiro, de 9 segundos, só vale no
primeiro contato depois de abrir o daemon.

Para o terminal, o mesmo em `av mcp status` (`GET /api/hub/status`).

## Uso

Cada chamada de ferramenta que passa pelo agent-vision fica guardada por 30 dias, sem os argumentos nem a resposta. Em
**Conexões**, abra **Uso das ferramentas nos últimos 7 dias**. A lista separa as **Conexões e plugins** das ferramentas **Do
agent-vision** (delegar, serviços, perguntas...).

| Coluna | O que mostra |
| ------ | ------------ |
| Erros | Quantas não deram certo. As causas vêm embaixo do nome: erro da ferramenta, recusada, login, demora, conexão, grande demais ou desistência. |
| ms em média, ms no máximo | Só o tempo da chamada. As que esperam de propósito, como o `wait`, não mostram tempo. |
| ms do catálogo | Quanto a lista de ferramentas segurou a chamada. Só conta a da fonte dona da ferramenta: uma conexão lenta não atrasa as chamadas das outras. |
| Tamanho médio | O que entra no contexto do agent a cada chamada. Passe o mouse para ver o maior. |
| Do terminal, Última chamada | Quantas vieram das sessões do terminal, e quando foi a última. |

**Desistência** é a CLI que fechou o pedido antes da resposta; o tempo até ali conta. **Resposta encurtada para caber** aparece
quando a própria ferramenta do agent-vision cortou o resultado. Um nome de ferramenta que o agent inventou é contado sem ser
guardado. Um resultado acima de 64 KiB também gera um aviso no log do daemon.

A API é `GET /api/connections/usage`.

## Kits

A exportação de configuração (`GET /api/config/export`, `av config export`) leva as conexões, com a
credencial só como referência, e as skills, com os arquivos de texto. Na importação, o que já existe com o
mesmo nome fica como está, e **o que vem do arquivo nunca liga sozinho**: a conexão entra desligada, com uma
nota (ela roda um comando ou manda uma variável do daemon para uma URL), e a skill entra sem valer em lugar
nenhum: os presets e projetos do arquivo que citavam uma skill nova chegam sem ela, com um aviso no
relatório. Um preset no formato antigo (`mcp_servers`) também vira conexão desligada. Uma lista vazia de
conexões ou skills de um projeto no arquivo não apaga a lista que ele já tem aqui. Revise e ligue onde quiser.

## Servidores MCP de antes das conexões

Os presets guardavam servidores MCP HTTP (`mcp_servers`). Ao abrir o banco, cada um vira uma conexão (um
servidor igual a uma conexão existente reaproveita a conexão; nome já usado ganha sufixo `-2`) e o preset
passa a citá-la. Um nome que hoje não vale perde o `_` ou `-` do começo, e um nome reservado (`memory`,
`skills`...) ganha `-mcp` no fim. Um preset que não converte fica como estava, com aviso no log, e não
impede os outros. O `mcp_servers` ainda é aceito ao criar ou mudar um preset pela API e vira conexão do
mesmo jeito. Tarefas que já existiam continuam com os servidores que copiaram.
