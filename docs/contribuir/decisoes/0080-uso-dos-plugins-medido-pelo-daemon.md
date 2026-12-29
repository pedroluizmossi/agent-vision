# 0080. O daemon mede os plugins, e eles não participam

- **Estado:** aceita e implementada (`crates/core/src/plugin_usage.rs`, `crates/daemon/src/plugins/telemetry.rs`, `crates/core/src/origin.rs`)
- **Data:** 2026-12-29

## Contexto

O GitHub, o Azure DevOps, o ai-memory e o Code Index são plugins ([0071](0071-provedores-por-capacidade.md),
[0074](0074-integracoes-locais-como-oficiais.md)), e as próximas integrações também serão. Quando um deles falhava, a causa
virava um texto de erro na tela de quem pediu. As contagens por método ficavam em memória e sumiam ao reiniciar. Não dava para
saber se o problema era o login, a rede ou o limite da API, nem quem fazia tantos pedidos.

## Decisão

**O daemon conta o que passa por ele: o pedido ao plugin e o que o plugin pede para fora.** O protocolo, os SDKs e os plugins
não mudam, e um plugin que ainda não existe já nasce medido.

- **Somas por hora, não uma linha por pedido** (`plugin_usage`): plugin, versão, método ou domínio, origem, resultado e código.
  Ficam em memória e vão para o banco a cada 30 segundos, antes de uma leitura e no desligamento. Se o daemon cair, perde-se
  esse intervalo.
- **Nada do trabalho é gravado.** O nome é um método do protocolo ou um domínio liberado. Um domínio que o plugin pediu e não
  tem é contado sem nome. Endereço, argumento, resposta e texto de erro não têm coluna: a URL traz o nome do repositório e da
  organização.
- **A causa vem do que o daemon viu** (status, falha de conexão, prazo), e não do texto do plugin. Um 404 ou um conflito é uma
  resposta normal, e não uma falha.
- **O protocolo não diz qual pedido causou cada HTTP.** Com um só em andamento, é dele. Com vários, vale o que eles têm em
  comum: a origem, se for a mesma, e a causa, se for uma só. O tempo de espera no serviço e o número de HTTP por chamada saem
  só dos pedidos medidos sozinhos.
- **A origem acompanha a task do tokio** e é definida na entrada do daemon: roteador, MCP, vigias, sincronização, bots e
  workflows. Serve só para contar, e nenhuma permissão depende dela.
- **O estado olha a última vez de cada domínio, e não a soma do dia.** Um login recusado de manhã deixa de ser problema quando o
  mesmo domínio volta a responder.
- **O limite da API vem dos cabeçalhos que o manifesto indica** (`[rate_limit]`), porque o nome muda de um serviço para outro. O
  daemon os lê e não os repassa ao plugin.
- **Limite esgotado pausa as consultas automáticas** (vigias, sincronização e bots) até ele renovar. Elas gastariam pedidos que
  já se sabe que falham. Um pedido com alguém esperando segue, e o que der certo encerra a pausa. O que pausa é o limite (o
  domínio e o grupo que o serviço informa), e não o método que o esgotou: o daemon aprende com as respostas quais métodos gastam
  cada um, e um agent que esgota o limite também segura as vigias que o dividem. A regra fica no pedido ao plugin, e não em cada
  vigia: uma vigia nova já nasce com ela. Depois de reiniciar, o primeiro pedido de cada método ensina de novo.
- **O usuário escolhe por quantos dias guardar.** O padrão é 30, e 0 desliga e apaga.

### As ferramentas dos agents

As chamadas de ferramenta seguem na `tool_calls`, uma linha cada, porque ali a pergunta é qual ferramenta e qual tarefa. Mudou o
que se mede:

- **Toda chamada termina gravada.** A CLI que desiste larga o pedido, e ele é gravado como desistência ao ser largado. Antes, a
  chamada mais lenta não deixava rastro.
- **O catálogo tem tempo próprio.** Ele é montado a cada mensagem, e uma fonte lenta atrasava a chamada de outra sem aparecer.
- **Quem corta a resposta avisa** (`av_core::cuts`). Procurar o aviso no texto confundiria um log que o cita com um corte.
- **Um nome que o modelo inventou não é gravado**, só contado.

### O diagnóstico que sai da máquina

O usuário pode mandar o que foi medido a outra pessoa. O filtro de segredos (`redaction`) não serve para isso: ele tira
credenciais e deixa nome de conexão, projeto e servidor da empresa. O diagnóstico (`av_core::diagnostics`) parte do contrário:
**só sai o que tem campo, e nome que o usuário escolheu vira apelido.** O app mostra o texto inteiro antes de copiar ou salvar.

## Consequências

- O que um plugin de fora faz com a rede do próprio sandbox (`permissions.network`) não aparece.
- Uma medida largada no meio conta como cancelada, com o tempo até ali.
- No GraphQL, o GitHub responde 200 com o limite esgotado. Se o cabeçalho diz que não sobrou nada e o pedido ao plugin falhou,
  a causa contada é o limite. O HTTP, sozinho, conta como certo.
- O código de erro só é guardado se for do contrato do protocolo. Os outros viram um valor só: quem os escolhe é o plugin.
- Os oficiais rodam dentro do daemon, sem processo próprio: consumo de CPU e memória por plugin fica de fora.
- O manifesto recusa campos desconhecidos. Um plugin de fora que use `[rate_limit]` não abre numa versão anterior a esta.

## Alternativas consideradas

- **O plugin enviar as próprias métricas.** Cada um precisaria de código para isso, e o plugin quebrado é justamente o que não
  reporta. Também exigiria uma capacidade nova. Se um dia for preciso, ela entra na versão 1.1 do protocolo: os SDKs só
  reconhecem `"1.1"`, e anunciar `1.2` faria os plugins instalados caírem para 1.0.
- **Mandar um id do pedido em cada `http/request`.** Daria a conta exata com vários pedidos ao mesmo tempo, mas só nos plugins
  com o SDK novo.
- **Reaproveitar `tool_calls`.** Ela guarda uma linha por chamada de ferramenta de um agent. As vigias e a sincronização fazem
  muito mais pedidos, e a pergunta aqui é sobre o serviço, não sobre a tarefa.
