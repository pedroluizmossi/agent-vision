# Serviços

A janela **Serviços** roda os serviços dos seus projetos, como a janela Services/Run do IntelliJ: por
projeto, você cadastra configurações de execução (um comando qualquer, como `mvn spring-boot:run` ou
`pnpm dev`) e o daemon roda cada uma como dono do processo, guarda o log e deixa os clientes acompanharem
ao vivo. Esta página cobre a configuração, a execução, os perfis de linguagem e a janela no app.

## Configuração

Uma configuração é `{name, command, cwd, env, env_file?, health_url?, prepare?}` e fica no banco do daemon
(tabela `services`).

- O nome é único no projeto, sem diferenciar maiúsculas.
- `cwd` e `env_file` são relativos à pasta do projeto (vazio é a raiz) e não podem sair dela, nem por
  link.
- `health_url`, se houver, precisa ser `http(s)://` em host local (`localhost`, `127.0.0.1` ou `[::1]`),
  sem usuário nem senha.
- Remover o projeto apaga os serviços dele (e para os que rodam).
- As variáveis de `env` ficam em texto puro no banco do daemon. Para segredos, use o arquivo `.env`.

## Execução

- O comando roda num PTY (o log mantém as cores) por `$SHELL -lc "<comando>"`, para carregar o PATH,
  sdkman etc.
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
`starting`.

### Saúde

Com `health_url`, o daemon consulta o endereço a cada `AV_SERVICE_HEALTH_SECS` (padrão 5 s) enquanto há
processo.

- Resposta 2xx deixa o serviço `ready`; outra resposta, erro ou demora acima de 2 s o devolve a `running`.
- A URL é conferida de novo antes de cada consulta, o daemon não segue redirecionamento nem usa proxy,
  `localhost` vai sempre para `127.0.0.1` e o corpo é ignorado: ele nunca consulta endereços fora da
  máquina.
- Sem `health_url`, nada disso acontece.

### Porta

O daemon lê a saída do serviço (sem as cores, juntando linhas partidas) e procura as marcas dos perfis de
linguagem, como `Tomcat started on port 8080` ou `Netty started on port(s): 8080`. A porta achada aparece
em `port` enquanto há processo.

### Parar

Parar manda `SIGTERM` ao grupo de processos inteiro (a JVM filha do Maven também) e `SIGKILL` se ainda
houver processo depois de `AV_SERVICE_STOP_SECS` (padrão 10 s). Um processo que saiu do grupo de
propósito (`setsid`) escapa. Desligar o daemon para todos.

O app com o daemon embutido para os serviços ao fechar: o aviso de fechamento conta os serviços com
processo, e o app espera até `AV_SERVICE_STOP_SECS` (mais 5 s de folga) para eles saírem.

As variáveis estão em [Ambiente](../referencia/ambiente.md).

## Perfis de linguagem

O que depende da linguagem fica num perfil (hoje **Java/Spring Boot** e **Java/Maven**): sugestões de
serviço, marcas de porta, formato de stack trace (com os pacotes das bibliotecas conhecidas), formatos das
linhas de log e URL de saúde sugerida. Para criar um perfil, veja
[Adicionar um perfil de serviço](../contribuir/adicionar-perfil-de-servico.md).

### Sugestões

`GET /api/projects/{id}/services/suggestions` lê os arquivos de build do projeto e sugere serviços, sem
salvar nem rodar nada.

- O comando é sempre montado pelo daemon, nunca copiado de um arquivo.
- A busca vai até 4 pastas abaixo da raiz, ignora pastas ocultas e de build (`target`, `build`, `out`,
  `node_modules`, `dist`, `bin`, `obj`) e lê no máximo 200 arquivos de até 256 KiB.
- Serviços já cadastrados (mesmo comando e pasta) não voltam como sugestão.

### Spring Boot

- `pom.xml` com `spring-boot-maven-plugin` (fora do `<pluginManagement>`) sugere `./mvnw spring-boot:run`
  (com o wrapper mais perto, como `../mvnw`) ou `mvn spring-boot:run`, um por módulo, com a pasta do
  módulo.
- `build.gradle(.kts)` com o plugin `org.springframework.boot` sugere `./gradlew bootRun` ou
  `gradle bootRun`.
- `.run/*.run.xml` do IntelliJ (Spring Boot, Application e Maven) vira sugestão quando dá para traduzir com
  segurança (perfis, classe principal e metas conhecidas; variáveis de ambiente e argumentos de VM ficam de
  fora).
- Com o Actuator, a URL de saúde sugerida é `http://localhost:<server.port>/actuator/health` (porta de
  `application.properties`/`.yml`, ou 8080).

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

## No app

A janela de ferramentas **Serviços** fica embaixo, fechada no começo; abre com `Alt+4` ou o botão na
faixa.

### Lista

Os serviços aparecem agrupados por projeto, com:

- o estado (ponto colorido e texto; **Pronto** quando a saúde responde; **Preparando** tem cor própria e
  conta como processo vivo, então parar e reiniciar valem);
- o tempo no ar, a memória e a CPU do grupo de processos (ver
  [Consumo de recursos](../referencia/consumo-de-recursos.md)), o PID e o código de saída da última
  execução;
- a porta, quando o serviço a anuncia no log: `:8080` abre `http://localhost:8080` no navegador do
  sistema.

Cada linha tem **Rodar**/**Parar** e **Reiniciar** (desligados nos estados intermediários, `starting` e
`stopping`) e, no menu ⋮, **Editar**, **Apagar** (pede confirmação e avisa quando o serviço está rodando)
e, para quem tem preparação, **Rodar só a preparação**.

O **+** do cabeçalho cria um serviço no projeto do serviço escolhido (ou no da tela de projeto aberta;
senão no primeiro), e o **+** de cada grupo, no projeto do grupo. Sem serviços, a janela mostra as
sugestões de um projeto: escolher uma abre o diálogo preenchido.

### Diálogo

O diálogo tem projeto, nome, comando, pasta, variáveis de ambiente e, em **Mais opções** (que abre
sozinha quando há valor), arquivo `.env`, URL de saúde e a preparação.

- As sugestões do projeto aparecem no topo (nome, comando, preparação, arquivo de origem e aviso, se
  houver). A primeira já vem aplicada, com a indicação de onde veio; escolher outra repreenche só o que
  você não editou, e trocar de projeto recarrega as sugestões. Sem sugestão, o nome do projeto vem como
  nome.
- Nada é salvo nem executado sem o **Salvar**. O aviso de campo obrigatório só aparece depois de tentar
  salvar e diz qual falta.
- Nas variáveis, os valores ficam mascarados (o olho de cada linha mostra).
- **Colar lista** aceita pares `NOME=valor` separados por `;` (o formato do IntelliJ) ou um por linha, com
  `export` opcional. Mostra quantas foram reconhecidas e quais nomes ficaram de fora antes de aplicar, e
  nome repetido substitui. Numa linha só, o `;` só separa antes de um nome em MAIÚSCULAS seguido de `=`
  (uma URL JDBC como `jdbc:sqlserver://h:1433;databaseName=x` fica inteira); com quebras de linha, só elas
  separam. Colar uma lista no nome de uma variável faz o mesmo.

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
  o arquivo do projeto (preferindo `src/main/java`) no editor da visão do projeto, na linha. Classe de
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

As cores e o log compacto ficam em **Configurações → Aparência** (cores ligadas e compacto desligado por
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

As rotas (`/api/services*`, `/api/projects/{id}/services*`, `/api/service-profiles`,
`/api/projects/{id}/resolve-source`) e o WebSocket do log (`/api/services/{id}/ws`) estão na
[API REST](../referencia/api-rest.md).
