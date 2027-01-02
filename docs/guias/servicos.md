---
id: servicos
title_en: Services
category: automation
order: 40
icon: Server
panels: ["services"]
---

# Serviços

Abra **Serviços** para iniciar um servidor do projeto e acompanhar o log sem ocupar uma aba de terminal.
Cadastre um comando como `pnpm dev` em um projeto que tenha esse script. O daemon mantém o processo
e o log disponível para os clientes conectados.

## Configuração

Uma configuração é `{name, command, cwd, env, env_file?, health_url?, prepare?}` e fica no banco do daemon
(tabela `services`).

- O nome é único no projeto, sem diferenciar maiúsculas.
- `cwd` e `env_file` são relativos à pasta do projeto (vazio é a raiz) e não podem sair dela, nem por
  link.
- `health_url`, se houver, precisa ser `http(s)://` em host local (`localhost`, `127.0.0.1` ou `[::1]`),
  sem usuário nem senha.
- Excluir um serviço ou projeto espera os processos correspondentes pararem antes de apagar as configurações. Enquanto a exclusão ocorre, novas operações de serviço aguardam.
- As variáveis de `env` ficam em texto puro no banco do daemon. Para segredos, use o arquivo `.env`.

## Execução

- O comando roda num PTY (o log mantém as cores) pelo shell do daemon (ver
  [O shell que roda o comando](#o-shell-que-roda-o-comando)), carregando o perfil dele, para pegar o PATH,
  sdkman etc. No Linux é `$SHELL -lc "<comando>"`.
- O ambiente é o do daemon (mais `TERM`/`COLORTERM`), mais o `env_file`, com o `env` da configuração por
  cima. No `env_file`: `NOME=valor` por linha, `export` opcional, linhas em branco e `#` ignoradas, aspas em
  volta do valor removidas. O perfil do shell de login ainda pode sobrescrever uma variável.
- No máximo um processo por configuração.
- O estado de execução fica só na memória: depois de reiniciar o daemon todo serviço volta parado, e nada
  sobe sozinho. Cada start começa um log novo (o scrollback é zerado).

### Estados

> Versão interativa, com links para o código: [ciclo de um serviço](../diagramas/ciclo-de-um-servico.html)
> (abra no navegador a partir de um clone).

```mermaid
stateDiagram-v2
    [*] --> stopped
    stopped --> preparing: start com preparação
    stopped --> starting: start
    preparing --> starting: preparação deu certo
    preparing --> exited: preparação falhou
    starting --> running: vivo 1 s depois
    starting --> exited: saiu antes
    starting --> ready: saúde 2xx
    running --> ready: saúde 2xx
    ready --> running: saúde falhou
    running --> exited: saiu sozinho
    ready --> exited: saiu sozinho
    preparing --> stopping: parar
    starting --> stopping: parar
    running --> stopping: parar
    ready --> stopping: parar
    stopping --> stopped
    exited --> preparing: start com preparação
    exited --> starting: start
```

| Estado      | Significado                                                                         |
| ----------- | ----------------------------------------------------------------------------------- |
| `stopped`   | nunca rodou neste daemon, ou o usuário parou (guarda o `exit_code` dessa execução)  |
| `preparing` | rodando a preparação                                                                |
| `starting`  | vira `running` quando o processo segue vivo 1 s depois do fim da preparação (ou do start) |
| `running`   | processo vivo                                                                       |
| `ready`     | processo vivo e saúde respondendo 2xx                                               |
| `stopping`  | sinal enviado, esperando o grupo sair                                               |
| `exited`    | saiu sozinho, com `exit_code`                                                       |

### Preparação

A preparação (`prepare: {command, cwd, every_start}`, como o "Before launch" do IntelliJ), por exemplo
`mvn -q generate-sources`, roda antes do comando:

- no mesmo PTY (a saída fica no mesmo log), com o mesmo ambiente e na própria pasta (relativa ao projeto,
  com as regras do `cwd`);
- se falhar, o serviço fica `exited` com o código dela e o comando não roda;
- `every_start` (padrão `true`) roda a cada start. Desligado, só roda enquanto não houver uma preparação
  bem-sucedida do mesmo comando e pasta desde que o daemon subiu;
- parar durante a preparação para tudo (é o mesmo grupo de processos);
- `POST /api/services/{id}/prepare` roda só a preparação e termina em `exited` com o código dela.

Por dentro, o processo é `/bin/sh -c` com um roteiro fixo que recebe o shell, a pasta e os dois comandos
como argumentos (nada do usuário é colado no roteiro). Ele roda `$SHELL -lc "<preparação>"` na pasta dela
e, se deu certo, escreve uma marca (uma sequência OSC com um código aleatório da execução, que o terminal
ignora) e troca a si mesmo por `$SHELL -lc "<comando>"`. O daemon vê a marca e passa de `preparing` para
`starting`. No Windows, o mesmo papel é de um roteiro fixo do PowerShell (ver abaixo).

### O shell que roda o comando

O comando (e a preparação) é texto do shell do daemon, escolhido por `AV_SHELL` ([Ambiente](../referencia/ambiente.md#serviços)),
o mesmo dos terminais soltos. A janela do serviço diz qual é.

- **Linux:** `$SHELL` (ou `/bin/sh`), sempre como shell POSIX de login: `<shell> -lc "<comando>"`.
- **Windows:** `pwsh` (PowerShell 7) se estiver no PATH, senão `powershell` (o Windows PowerShell 5.1),
  senão o `cmd`. Escreva o comando para ele:
  - **PowerShell:** roda como `<shell> -NoLogo -EncodedCommand <comando em base64>`, com o perfil do
    usuário e a política de execução dele (como no terminal). Para valer também no 5.1, não use `&&`:
    encadeie com `; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; `. Wrappers com a extensão
    (`./mvnw.cmd`, `./gradlew.bat`) e argumentos com `.`, `,` ou `=` entre aspas simples
    (`'-Dspring-boot.run.profiles=dev,local'`): o 5.1 parte esses argumentos.
  - **cmd:** roda como `cmd /s /c "<comando>"`, com caminhos de `\` (`.\mvnw.cmd`).
  - **Outro shell em `AV_SHELL`** (o `bash` do Git): como no Linux, `-lc`.
  - Com preparação (e sempre no cmd), o processo do PTY é um roteiro fixo do PowerShell, que recebe os
    passos numa variável de ambiente, roda a preparação e o comando como processos filhos no mesmo console,
    escreve a mesma marca entre os dois e sai com o código de quem falhou ou do comando. Parar manda Ctrl+C
    ao console e, passado `AV_SERVICE_STOP_SECS`, encerra a árvore inteira (Job Object).
- As sugestões dos perfis já vêm na sintaxe do shell do daemon. No cmd, o perfil Java genérico não sugere
  nada (as formas dele precisam de substituição de comando).

### Saúde

Com `health_url`, o daemon consulta o endereço a cada `AV_SERVICE_HEALTH_SECS` (padrão 5 s) do início do
comando principal até a parada.

- Resposta 2xx deixa o serviço `ready`; outra resposta, erro ou demora acima de 2 s o devolve a `running`.
- A URL é conferida de novo antes de cada consulta, o daemon não segue redirecionamento nem usa proxy,
  `localhost` vai sempre para `127.0.0.1` e o corpo é ignorado: ele nunca consulta endereços fora da
  máquina.
- Sem `health_url`, nada disso acontece.

### Porta

O daemon lê a saída do serviço (sem as cores, juntando linhas partidas) e procura as marcas dos perfis de
linguagem, como `Tomcat started on port 8080` ou `Netty started on port(s): 8080`. A porta achada aparece
em `port` enquanto há processo. No Spring Boot com `management.server.port`, vale a porta da aplicação, não a de gerenciamento.

### Parar

Parar manda `SIGTERM` ao grupo de processos inteiro (a JVM filha do Maven também) e `SIGKILL` se ainda
houver processo depois de `AV_SERVICE_STOP_SECS` (padrão 10 s). Vale também para o serviço que já saiu e
deixou filhos no grupo: parar os encerra, e subir de novo não deixa os dois lado a lado. Um processo que saiu do grupo de
propósito (`setsid`) escapa. Desligar o daemon para todos.

Ao fechar o app com um serviço rodando, você escolhe entre deixá-lo de pé e parar tudo
([Ao fechar a janela](../comecar/daemon-e-app.md#ao-fechar-a-janela)).

As variáveis estão em [Ambiente](../referencia/ambiente.md).

## Perfis de linguagem

O que depende da linguagem fica num perfil (**Java/Spring Boot**, **Java/Maven**, **Node.js**, **Python** e **Go**): sugestões de
serviço, marcas de porta, formato de stack trace (com os pacotes das bibliotecas conhecidas), formatos das
linhas de log e URL de saúde sugerida. O Rust também tem um perfil, mas ele não sugere serviços: cadastre o comando à mão. O que cada
linguagem tem está em [Suporte por linguagem](../referencia/suporte-por-linguagem.md). Para criar um perfil, veja
[Adicionar um perfil de serviço](../contribuir/adicionar-perfil-de-servico.md).

### Sugestões

`GET /api/projects/{id}/services/suggestions` lê os arquivos de build do projeto e sugere serviços, sem
salvar nem rodar nada.

- O comando é sempre montado pelo daemon, nunca copiado de um arquivo.
- A busca de manifestos é compartilhada, vai até 4 pastas abaixo da raiz e pula pastas ocultas, de build
  e de dependências (como `node_modules` e `vendor`). A consulta examina até 20 mil entradas e lê até
  200 arquivos de até 256 KiB, com orçamento reservado para os perfis encontrados. As leituras do projeto
  não seguem links simbólicos.
- Serviços já cadastrados (mesmo comando e pasta) não voltam como sugestão.

### Spring Boot

- `pom.xml` com `spring-boot-maven-plugin` (fora do `<pluginManagement>`) sugere `./mvnw spring-boot:run`
  (com o wrapper mais perto, como `../mvnw`) ou `mvn spring-boot:run`, um por módulo, com a pasta do
  módulo.
- `build.gradle(.kts)` com o plugin `org.springframework.boot` sugere `./gradlew bootRun` ou
  `gradle bootRun`. O plugin também vale pelo apelido em `gradle/libs.versions.toml`
  (`alias(libs.plugins.spring.boot)`).
- `.run/*.run.xml` do IntelliJ (Spring Boot, Application e Maven) vira sugestão quando dá para traduzir com
  segurança (perfis, classe principal e metas conhecidas; variáveis de ambiente e argumentos de VM ficam de
  fora).
- Com o Actuator, a URL de saúde considera a porta, HTTPS e caminhos de gerenciamento de
  `src/main/resources/application.{properties,yml,yaml}`. O padrão é
  `http://localhost:8080/actuator/health`. Uma porta aleatória ou desativada, configuração dinâmica
  sem padrão, configuração importada (`spring.config.import`) ou arquivos de perfil ativos deixam a URL em branco para ajuste no formulário.

### Java/Maven sem Spring Boot

Vale para um módulo `jar` (ou sem `packaging`) sem o `spring-boot-maven-plugin` e com uma classe
`public static void main(String` em `src/main/java`. A busca vai até 8 pastas de pacote, lê primeiro as
classes terminadas em `Application`, `Server`, `Main` ou `App`, e até 25 arquivos por módulo.

- Com `maven-assembly-plugin` `jar-with-dependencies` e classe principal no manifesto, sugere:

  ```sh
  mvn -q package -DskipTests && java -jar "$(ls -t <saída>/*-jar-with-dependencies.jar | head -n 1)"
  ```

  com a saída (`outputDirectory`) resolvida pelas propriedades do `pom.xml` e dos pais (ou procurada em
  `target/` na hora).
- Sem assembly, sugere uma JVM própria, sem depender da configuração do `exec-maven-plugin`:

  ```sh
  mvn -q compile dependency:build-classpath … && java -cp "target/classes:$(cat target/av-classpath.txt)" <classe>
  ```

  Com mais de uma classe empatada, sai uma sugestão por classe (até 3), preferindo a que chama
  `SpringApplication.run` ou tem nome preferido.
- O wrapper (`./mvnw`, `../../mvnw`) vale como no Spring Boot.

#### JDK

A versão vem de `maven.compiler.release`/`source`/`target` ou `java.version`, no módulo ou nos pais dentro
do projeto.

- Se o JDK do ambiente do daemon (`JAVA_HOME` ou o `java` do `PATH`) não for dessa versão e houver um
  instalado que seja, a sugestão traz `JAVA_HOME` nas variáveis e o comando usa `"$JAVA_HOME/bin/java"`.
- Sem nenhum, a sugestão vem com um aviso (`warning: {kind: "jdk_missing", required, found}`).
- A versão de cada JDK vem do arquivo `release` dele, sem rodar nada. Os lugares procurados são
  `/usr/lib/jvm`, `/usr/lib64/jvm`, `/Library/Java/JavaVirtualMachines`, `~/.sdkman/candidates/java`,
  `~/.jdks`, `~/.asdf/installs/java`, as pastas de `~/.local/share` e as de `AV_JDK_DIRS` (lista separada
  por `:`; cada item pode ser um JDK ou uma pasta de JDKs).
- O JDK do ambiente do daemon é uma aproximação: o serviço roda num shell de login, que ainda pode mudar o
  PATH.

#### Preparação sugerida

`mvn -q generate-sources` na pasta do `pom.xml` mais perto, acima do módulo, que tenha execução de plugin
na fase `generate-sources` e não seja pai dele (uma raiz que só gera artefatos, por exemplo). Um módulo com
pasta `src-gen` sem esse `pom.xml` usa o mais alto acima dele.

### Node.js

- Um `package.json` com script `dev` ou `start` gera uma sugestão. Se os dois existem, prefere `dev`.
  Usa npm, pnpm, Yarn ou Bun pelo campo `packageManager` ou pelo lockfile mais próximo no projeto.
  Sem indicação, usa npm. Com gerenciador não reconhecido ou lockfiles conflitantes, configure o comando
  manualmente. Pacotes de workspaces são reconhecidos dentro do limite da busca.
- O daemon só sugere a chamada (por exemplo, `pnpm run dev`). Instale as dependências do projeto antes
  de iniciar. A detecção de porta lê a URL `Local:` anunciada por servidores como Vite e Next.js,
  e a do Fastify.

### Python

- Um `manage.py` do Django sugere `manage.py runserver`. Em projetos com `pyproject.toml`, o perfil
  procura um objeto FastAPI, Starlette ou ASGI em arquivos convencionais, incluindo o layout `src/`,
  e sugere `python -m uvicorn <módulo>:<objeto>`.
- Com `uv.lock`, usa `uv run --no-sync python` e espera que o ambiente já tenha sido sincronizado.
  Também reconhece um `.venv` local ou ancestral pelo `pyvenv.cfg`, ou usa `python3`.
  A detecção de porta lê os anúncios de Uvicorn, Django, Flask, Hypercorn e Gunicorn.

### Go

- Um `go.mod` com pacote executável na raiz ou em `cmd/*` gera uma sugestão com `go run .` ou
  `go run ./cmd/<nome>`. Em workspaces, o perfil sugere os módulos declarados no `go.work` quando os
  membros estão no projeto. A porta aparece quando anunciada por um formato reconhecido, como o do Gin.

Os três perfis deixam a URL de saúde disponível para configuração manual. Quando o runtime mostra o
caminho do arquivo em um stack trace, o app pode abri-lo na linha indicada se ele estiver dentro do
projeto. Caminhos relativos são resolvidos pela pasta do serviço.

### Marcas de porta e dados

Para o mesmo serviço rodar em mais de um lugar ao mesmo tempo (na pasta do projeto e na
[worktree de uma tarefa](#na-worktree-de-uma-tarefa)), os **valores das variáveis de ambiente** e a **URL de saúde**
aceitam marcas, que o daemon troca ao subir:

| Marca | Na pasta do projeto | Na worktree de uma tarefa |
| ----- | ------------------- | ------------------------- |
| `{port:1420}` | `1420` | uma porta livre, a mesma enquanto a worktree existir |
| `{port}` | não sobe: falta a porta | uma porta livre |
| `{port.api:7400}` | `7400` | a porta que a tarefa recebeu para o serviço `api` do projeto |
| `{data}` | `<dados>/service-data/project-<id>` | `<dados>/service-data/task-<id>` |

- As marcas **não valem no texto do comando**: o comando lê a variável, como em `vite --port $PORT` com
  `PORT={port:1420}`.
- Também não valem dentro do `env_file`: o arquivo é do projeto e entra como está. As marcas são só as das
  variáveis do cadastro e do endereço de saúde.
- `{port.<nome>}` acha o serviço pelo nome, sem diferenciar maiúsculas; nome que o projeto não tem recusa o start.
  O nome pode ter dois-pontos (`{port.dev:api}`, `{port.dev:api:7400}`): só um número no fim é a porta.
- `{data}` é a mesma pasta para todos os serviços do projeto (ou da tarefa): o banco que um grava e o outro lê
  ficam juntos. O daemon cria a pasta no primeiro start que a usa.
- O que não é exatamente uma dessas marcas fica como está, então um valor em JSON continua intacto.
- Com `{port}` ou `{port:<número>}` em algum valor, a porta mostrada no app é essa, mesmo que o log não anuncie nenhuma.

### Na worktree de uma tarefa

Uma tarefa isolada numa [worktree](../conceitos/worktrees.md) roda os serviços do projeto **com o código da
worktree dela**, ao lado dos que você tem de pé (decisão
[0037](../contribuir/decisoes/0037-servicos-na-worktree-da-tarefa.md)):

- é o mesmo cadastro; a pasta de trabalho, o `env_file` e a preparação são os da worktree. Um `env_file` que o Git ignora só
  chega lá pelo [`.worktreeinclude`](../conceitos/worktrees.md#arquivos-que-o-git-ignora);
- a porta e a pasta de dados vêm das [marcas](#marcas-de-porta-e-dados). **Um serviço sem nenhuma marca no
  cadastro não sobe para uma tarefa**: ele usaria a porta e os dados do que roda na pasta do projeto. O start
  responde com o motivo;
- a preparação com **a cada start** desligado roda uma vez por tarefa (é onde entra o `pnpm install`, já que a
  worktree parte do último commit, sem `node_modules`);
- no máximo `AV_TASK_SERVICES_MAX` execuções de tarefas de pé ao mesmo tempo (padrão 8);
- a execução para, e a pasta de dados dela é apagada, quando a tarefa é encerrada ou apagada ou a worktree é
  mesclada ou descartada.

Quem sobe é o agent, pelas ferramentas de sempre, ou você, em **Versão desta tarefa**, na seção Servidores dos
[detalhes da tarefa](app/tarefa.md#detalhes): o botão com a porta abre o endereço no [Navegador](integracoes/navegador.md#abrir-os-links-do-app-aqui).

## Credenciais do cofre

Em **Adicionar credencial do cofre**, informe o nome da variável de ambiente, selecione o segredo e
confirme o uso pelo serviço e pela preparação. O valor fica disponível para os dois e seus processos
filhos. O daemon só resolve a referência quando você inicia o serviço na pasta do projeto. Nem o MCP
nem uma worktree de tarefa podem iniciar esse serviço. Após trocar ou apagar uma chave, reinicie o serviço.

O terminal oculta ocorrências literais do valor antes de atualizar o histórico e o WebSocket.
Esse filtro não cobre valores transformados nem arquivos de log que o próprio programa grave.

## Pelo agent

As tarefas e conversas alcançam os serviços pelas ferramentas `services`, `service_logs`, `service_start`,
`service_restart` e `service_stop` do MCP do daemon ([referência](../referencia/mcp.md#serviços-do-projeto),
decisões [0032](../contribuir/decisoes/0032-servicos-e-segundo-plano-na-conversa.md) e
[0082](../contribuir/decisoes/0082-servicos-de-qualquer-lugar.md)), e as sessões do terminal pelo `av mcp`. Uma tarefa só leitura ou
uma revisão só lista, lê o log e propõe. Uma tarefa isolada numa worktree aberta opera a
[execução dela](#na-worktree-de-uma-tarefa), não a do projeto. O log que o agent lê passa pelo filtro de segredos. A conversa mostra os
serviços no painel de [detalhes](app/chat.md#detalhes-da-conversa).

### De qualquer projeto

O projeto de um serviço é a pasta onde ele roda. De qualquer conversa, peça pelo nome: "suba o `digital-arq`". O agent procura no projeto da
conversa e depois nos outros; se dois projetos têm um serviço com esse nome, ele diz qual. Os que usam
[credenciais do cofre](#credenciais-do-cofre) continuam só com você.

### Criar pela conversa

Peça, por exemplo, "cadastre um serviço para subir a API com o `.env.local`". O agent lê o projeto, cadastra com `service_add`, e a conversa
mostra num cartão tudo o que vai rodar (a preparação, o comando, a pasta e as variáveis), com **Abrir em Serviços**. Nada roda até você ou ele subir. O projeto de destino precisa estar
cadastrado, e pode não ser o da conversa.

O agent não muda nem apaga um serviço que existe: ele propõe com `service_propose`, e o cartão traz **Revisar a mudança**, que abre o diálogo
preenchido para você salvar. Ele também só propõe quando não foi você quem pediu o que ele está respondendo: numa tarefa agendada, de um
plugin ou de um token de API, ou depois de um aviso automático ou do resultado de uma subtarefa. Mande uma mensagem na conversa, e a
resposta a ela pode cadastrar. Ele vê só os nomes das variáveis já cadastradas, nunca os valores: as que ele não muda ficam como estão. Se o
serviço é de outro projeto, ele precisa dizer qual, para o rascunho não virar um serviço novo no lugar errado. Subtarefas, revisões e bots também só propõem. Para as conversas de um projeto só proporem, desligue
**Deixar as conversas cadastrarem serviços**, na página dele. O cartão também aparece na [sessão local](app/sessoes.md) em que uma
sessão do terminal cadastrou ou propôs. Uma sessão aberta antes de o daemon ganhar uma ferramenta só a recebe ao reconectar o MCP
(`/mcp` no Claude Code).

### Escolher o que aparece

Com muitos serviços, escolha quais aparecem em cada projeto: na janela Serviços, com o projeto ou uma conversa dele na tela, o botão da lista
com marcas abre a escolha, que também fica na página do projeto, em **Serviços**. Dá para marcar os de outros projetos. A escolha fica
salva no daemon e vale para a janela, para os servidores da conversa e para o que o agent lista. **Mostrar todos** a desfaz. Sem
escolha, a janela e o agent veem os de todos os projetos, também com um espaço de trabalho escolhido; os
[detalhes da conversa](app/chat.md#detalhes-da-conversa) trazem os do projeto dela e separam os de fora que estão rodando.

Ela só organiza: um serviço fora da lista continua subindo pelo nome. O que a conversa cadastra entra na escolha do projeto dela.

### Aviso de queda

Peça à conversa para avisar se um serviço cair. Ela chama `service_watch` e encerra o turno; se o serviço sair sem ninguém o parar, o
agent-vision a avisa com o código de saída, e o agent lê o log e continua. Parar ou reiniciar não conta como queda. Cada
pedido avisa uma vez, com prazo padrão de um dia e máximo de sete. Enquanto espera, a conversa mostra **Esperando um aviso**, com o
botão de cancelar. As regras são as das [esperas por outra conversa](orquestracao.md#esperar-algo-que-não-foi-delegado)
(decisão [0082](../contribuir/decisoes/0082-servicos-de-qualquer-lugar.md)).

## No app

A janela de ferramentas **Serviços** fica embaixo, fechada no começo; abre com `Alt+4` ou o botão na
faixa.

### Vários de uma vez

**Subir todos** e **Parar todos**, no topo da janela, agem em todos os serviços da lista. Com um
[espaço de trabalho](app/README.md#espaços-de-trabalho) escolhido, fora da tela de um projeto ou conversa, a lista traz só os serviços dos projetos dele:
junte o front e o back num espaço e suba os dois com um clique. Se um falhar, os outros continuam, e o erro fica
no serviço que falhou.

### Lista

Os serviços aparecem agrupados por projeto, dentro das mesmas pastas da lateral (que **Agrupar projetos por pasta**, em
**Configurações → Lateral**, desliga nos dois lugares), com:

- o estado (ponto colorido e texto; **Pronto** quando a saúde responde; **Preparando** tem cor própria e
  conta como processo vivo, então parar e reiniciar valem);
- o tempo no ar, a memória e a CPU do grupo de processos (ver
  [Consumo de recursos](../referencia/consumo-de-recursos.md)), o PID e o código de saída da última
  execução;
- a porta, quando o serviço a anuncia no log: `:8080` abre `http://localhost:8080` no
  [Navegador](integracoes/navegador.md#abrir-os-links-do-app-aqui), ou no navegador do sistema.
- o ícone de robô, quando a execução foi subida por uma conversa ou tarefa pelas ferramentas do agent: ele diz
  qual e leva a ela. O serviço para quando essa conversa é encerrada; rodar ou reiniciar pela janela o faz seu.

Cada linha tem **Rodar**/**Parar** e **Reiniciar** (desligados nos estados intermediários, `starting` e
`stopping`) e, no menu ⋮, **Editar**, **Apagar** (pede confirmação e avisa quando o serviço está rodando)
e, para quem tem preparação, **Rodar só a preparação**.

O **+** do cabeçalho cria um serviço no projeto do serviço escolhido (ou no da tela de projeto aberta;
senão no primeiro que não tenha outro projeto dentro), e o **+** de cada grupo, no projeto do grupo. O seletor de projeto
usa as mesmas pastas e, a partir de 8 projetos, tem busca.

Quando um projeto cadastrado está dentro de outro, as sugestões dele aparecem só nele, não no de fora.

As sugestões de um projeto ficam na mesma lista, agrupadas por pasta: sem serviços, ocupam a coluna
inteira; com serviços, ficam na seção **Sugestões**, recolhida no fim dela. A partir de 6, aparece um
filtro por nome, pasta, comando e linguagem. Escolher uma mostra à direita, sem cortes, o comando, a pasta,
a preparação, os nomes das variáveis, a origem e o aviso, se houver:

- **Criar e iniciar** salva o serviço, roda e mostra o log no mesmo lugar; **Criar** só salva.
- **Editar…** abre o diálogo preenchido, e **Comando manual** (sem serviços) abre o de um serviço novo.

### Diálogo

O diálogo agrupa os campos em **Execução**, **Variáveis de ambiente** e **Mais opções**. O comando tem
um campo multilinha. **Mais opções** abre quando há arquivo `.env`, URL de saúde ou preparação.
O cabeçalho e os botões de salvar e cancelar ficam à vista ao rolar.

- As sugestões do projeto aparecem agrupadas por perfil (nome, comando, preparação, arquivo de origem e aviso, se
  houver). A primeira já vem aplicada, com a indicação de onde veio; escolher outra repreenche só o que
  você não editou, e trocar de projeto recarrega as sugestões. Sem sugestão, o nome do projeto vem como
  nome.
- **Configurar com IA**, numa coluna à direita do formulário (embaixo dele em tela estreita), pede a um agent que proponha o serviço (veja [abaixo](#configurar-com-ia)).
- No diálogo, nada é salvo nem executado sem o **Salvar**. O aviso de campo obrigatório só aparece depois de tentar
  salvar e diz qual falta.
- Nas variáveis, os valores ficam mascarados (o olho de cada linha mostra).
- **Colar lista** aceita pares `NOME=valor` separados por `;` (o formato do IntelliJ) ou um por linha, com
  `export` opcional. Mostra quantas foram reconhecidas e quais nomes ficaram de fora antes de aplicar, e
  nome repetido substitui. Numa linha só, o `;` só separa antes de um nome em MAIÚSCULAS seguido de `=`
  (uma URL JDBC como `jdbc:sqlserver://h:1433;databaseName=x` fica inteira); com quebras de linha, só elas
  separam. Colar uma lista no nome de uma variável faz o mesmo.

### Configurar com IA

Quando as sugestões não bastam (um JDK que não foi achado, um projeto sem perfil, um comando que não sobe), o
diálogo pede a um agent que leia o projeto e proponha o serviço. Escolha o agent, o modelo e o esforço como no
Delegar e clique em **Pedir à IA**.

- O pedido vira um [job](app/atividade.md) do daemon, não uma tarefa: não entra no quadro nem no histórico e
  aparece na janela **Atividade**, onde dá para cancelar. Custa do plano ou dos créditos da API, e o custo aparece
  quando a CLI informa.
- O agent roda **só leitura**, na pasta do projeto e sem as ferramentas do agent-vision. Ele recebe o que o
  formulário já tem, as sugestões dos perfis com os avisos e os JDKs instalados na máquina (a pasta de cada um,
  para pôr no `JAVA_HOME`).
- A proposta aparece com o comando inteiro, as variáveis e os motivos. **Preencher o formulário** troca todos os
  campos, inclusive o que você editou; depois disso, você revisa e salva como sempre.
- O comando foi escrito a partir dos arquivos do projeto, que podem ter sido mexidos por agents ou por
  terceiros. Revise o comando antes de salvar. O daemon recusa o que um serviço salvo também recusaria (pasta
  fora do projeto, nome de variável inválido, saúde fora do host local).

### Log

À direita fica o log ao vivo do serviço escolhido, no mesmo terminal dos outros: dá para digitar nele, e
`Ctrl+C` vai para o processo.

- Um serviço que ainda não rodou desde que o daemon subiu mostra um aviso no lugar do log. Depois de um
  start ou restart, o log se reconecta à execução nova.
- Recusas do daemon (pasta ou `.env` inválidos, serviço já rodando) aparecem acima do log com a mensagem
  dele.
- O botão do cabeçalho (ou a ação **Recolher ou mostrar a lista de serviços**, sem tecla padrão)
  recolhe a lista para o log ocupar a janela; a escolha fica em `av.services.list`.
- Depois de rolar para cima, **Ir para o fim do log** volta a acompanhar a saída.
- **Stack trace com link:** linhas como `at com.loja.Pedido.salvar(Pedido.java:42)` viram link. Clicar abre
  o arquivo do projeto (preferindo `src/main/java`) no editor do centro, na linha, sem sair da tela. Classe de
  biblioteca não abre nada.
- **Busca:** `Ctrl+F` com o foco na janela (ou a lupa acima do log). `Enter` e `Shift+Enter` vão para a
  próxima e a anterior, a contagem aparece ao lado e `Esc` fecha.

#### Cores

O app colore o log que chega sem cor; o daemon guarda e repassa os bytes originais.

| Parte                                 | Cor                                   |
| ------------------------------------- | ------------------------------------- |
| `ERROR`/`FATAL`                       | vermelho e negrito                    |
| `WARN`                                | amarelo e negrito                     |
| `INFO`                                | verde                                 |
| `DEBUG`/`TRACE`                       | apagado                               |
| data, contexto, thread e PID          | apagados                              |
| logger                                | ciano                                 |
| mensagem                              | normal (vermelha nas linhas de `ERROR`) |

As linhas seguintes herdam o nível: a exceção e o `Caused by:` em destaque, os frames do projeto na cor
normal, e os de biblioteca (JDK, Spring, Apache... ou sem arquivo) e o `... N more` apagados.

Os formatos vêm dos perfis. No Java: `NÍVEL (contexto) [thread] Logger - mensagem`,
`tempo [thread] NÍVEL logger - mensagem` e o padrão do Spring Boot. Para as outras linguagens há um
reconhecimento genérico do nível no começo da linha. Só entram cores ANSI básicas, que seguem a paleta do
tema do terminal; linha que já vem colorida, ou com `\r` e outros controles, fica como está.

#### Log compacto

O botão **Log compacto** acima do log (ou a ação de mesmo nome, sem tecla padrão) esconde a thread e o
contexto vazio e encurta os UUIDs do contexto para 8 caracteres, sem cortar mensagem nem stack trace.
Ligar ou desligar refaz o log a partir do que o daemon guarda.

As cores e o log compacto ficam em **Configurações → Serviços** (cores ligadas e compacto desligado por
padrão). Ver [Configurações do app](../referencia/configuracoes-do-app.md).

### Atalhos

Com o foco na janela:

| Tecla      | Ação                         |
| ---------- | ---------------------------- |
| `Shift+F10` | roda o serviço escolhido    |
| `Ctrl+F2`  | para                         |
| `Ctrl+F5`  | reinicia                     |
| `Ctrl+F`   | busca no log                 |

As teclas mudam em **Configurações → Atalhos**, onde também dá para pôr uma tecla em **Rodar só a
preparação** e em **Log compacto**, que vêm sem. Ver [Atalhos](../referencia/atalhos.md).

## API

As rotas (`/api/services*`, `/api/projects/{id}/services*`, `/api/tasks/{id}/services*`, `/api/service-profiles`,
`/api/projects/{id}/resolve-source`) e o WebSocket do log (`/api/services/{id}/ws`) estão na
[API REST](../referencia/api-rest.md).
