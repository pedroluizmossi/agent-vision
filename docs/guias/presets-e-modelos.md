# Presets e modelos de tarefa

Presets são agents já configurados para um papel; modelos guardam um envio que se repete. Esta página
explica como criar e usar os dois, o que a tarefa copia deles e como levá-los para outra máquina.

## Presets de agent

Um preset é um agent já configurado para um papel:

- nome, descrição de quando usar e **avatar** (uma arte do app, um ícone com cor ou uma imagem sua, PNG, JPEG
  ou WebP até 1 MiB; sem avatar, o app sorteia uma arte pelo nome, sempre a mesma; os presets padrão vêm com a arte deles, também
  num banco de antes dos avatares, uma vez só);
- CLI, modelo, esforço e autonomia;
- se roda em worktree própria;
- instruções;
- para quais presets pode delegar (**Pode delegar para**);
- **Consulta o code-index**;
- **Consulta o ai-memory**;
- **Conexões** e **Skills** (ver [abaixo](#conexões-e-skills));
- **Comandos liberados** (ver [abaixo](#comandos-liberados));
- teto de custo.

Ficam no banco do daemon (tabela `presets`) e são editados no app em **Bots → Agents** (ou **Agents** na paleta),
onde cada um mostra os bots que o usam (ver [Bots](app/bots.md#a-área-de-bots)). Um banco novo já vem com quatro presets padrão: Tech lead, Implementador, Revisor e
Investigador (ver [Presets padrão](#presets-padrão)). No diálogo, **Duplicar** cria uma cópia editável do preset aberto e
**Usar agora** abre o Delegar com ele escolhido.

O nome é único, sem diferenciar maiúsculas, e não pode ser o de um agent (`claude`, `codex`, `omp`).

### Presets padrão

Os presets que vêm com o agent-vision aparecem com o selo **Padrão**. A marca (`builtin`) é do daemon: ela
fica quando você edita ou renomeia o preset, e uma cópia feita com **Duplicar** não a leva.

- **Atualização**: quando uma versão do agent-vision muda um preset padrão, a subida do daemon troca a
  descrição, as instruções, a autonomia, a worktree, o teto de custo e o acesso ao code-index, **inclusive se
  você os editou**. Continuam os seus: nome, modelo, esforço, conexões, skills, plugins, acesso ao ai-memory e
  os presets que você acrescentou em **Pode delegar para**. Os comandos liberados do padrão só entram num preset
  que não libera nenhum, e o ai-memory do padrão só liga, nunca desliga. Para uma versão só sua, duplique. Um padrão
  apagado não volta.
- **CLI**: é a primeira instalada na ordem de preferência do preset (o Implementador prefere o Codex; os
  outros, o Claude Code). Numa atualização, a CLI só troca se a atual não estiver instalada.
- **Teto de custo**: os padrões vêm sem teto (desde a versão 2 das definições, que também tira o teto dos que
  já existiam). O gasto fica limitado pelos tetos gerais de [Custos e limites](../conceitos/custos-e-limites.md)
  e pelo teto que você puser no preset.
- **Prontos para trabalhar**: Tech lead, Implementador, Revisor e Investigador vêm com **Pode editar**, **Qualquer
  comando**, **Consulta o code-index** e **Consulta o ai-memory** (versão 3 das definições, aplicada também aos que
  já existiam). Sem o code-index ou o ai-memory configurado, a tarefa roda sem as ferramentas deles. O Revisor e o
  Investigador rodam comandos para conferir (testes, `git log`, `gh`, `az`), mas as instruções pedem que não
  alterem arquivos. O Assistente code-index, que é a ajuda do app, continua só leitura.
- **Referências**: nas instruções, `{{preset:<id>}}` cita outro preset e vira o nome atual dele no envio, então
  renomear não quebra o texto. Num bundle a referência vai pelo nome e volta a ser id ao importar.
- **Revisão**: o Tech lead delega ao Revisor com `review`, e ele acha o diff sozinho (ver
  [Orquestração](orquestracao.md)).

### Onde usar

- **No app**: o campo **Preset ou função** do diálogo de delegar. Escolher um preset preenche agent,
  modelo, esforço, autonomia e worktree, que ainda podem ser ajustados antes de enviar. Digitar outro
  texto vale como função livre, sem preset.
- **Na CLI**: `av run <preset> "..."`. As opções da linha de comando (`-m`, `-e`, `-a`, `-w`) ganham do
  preset.
- **Por outro agent**: `list_agents` mostra os presets com a descrição, e `delegate` aceita
  `{preset, prompt}` (ver [Orquestração](orquestracao.md)).

### Como funciona

- **A tarefa copia o preset no envio.** Ela leva do preset o nome (como função), as instruções, a lista
  de para quem pode delegar, as conexões, as skills, os comandos liberados e o teto de custo. Editar ou apagar o preset depois não muda as tarefas já
  criadas.
- **Instruções do projeto** (na visão do projeto) entram junto com as do preset e também são copiadas no
  envio: editá-las não muda as tarefas que já existem.
- As instruções vão como texto de sistema no Claude Code e no Oh My Pi. O Codex não tem opção para isso,
  então elas abrem o primeiro prompt (ver [Autonomia](../referencia/autonomia.md#função-e-instruções)).
- **Pode delegar para**: com a lista vazia, as tarefas do preset não recebem as ferramentas de
  delegação. Com presets marcados, só delegam para eles. Uma tarefa sem preset continua livre para
  delegar a qualquer preset ou agent.
- **Consulta o code-index**: as tarefas do preset recebem as ferramentas de busca do code-index pelo MCP
  do daemon (ver [code-index](integracoes/code-index.md)). O **Assistente
  code-index**, usado pelo botão de ajuda, é criado na primeira vez, com o code-index configurado.
- **Consulta o ai-memory**: as tarefas do preset recebem as ferramentas `memory_*` do ai-memory pelo MCP do
  daemon, presas ao projeto da tarefa; as que gravam na memória só quando o preset não é só leitura (ver
  [ai-memory](integracoes/ai-memory.md)).
- **Teto de custo**: vale por tarefa, somando os turnos; atingido, a tarefa não aceita novas mensagens.
  Como cada CLI recebe o teto está em [Custos e limites](../conceitos/custos-e-limites.md#tetos-de-gasto).

### Conexões e skills

O preset escolhe, pelo nome, **conexões** (servidores MCP cadastrados uma vez no agent-vision) e **skills**
da biblioteca do daemon. As tarefas do preset recebem as ferramentas das conexões como
`<conexão>__<ferramenta>` (no Claude Code, `mcp__agent_vision__jira__buscar`) e as skills por `skill_get`,
pelo mesmo MCP da [orquestração](orquestracao.md). Elas se somam às que valem em toda tarefa e às do
projeto; no Delegar, a lista ainda pode ser ajustada só para aquela tarefa. Numa tarefa só leitura, cada
conexão entrega só as ferramentas de leitura.

O cadastro, a credencial (variável ou comando), as camadas, o filtro de leitura e o terminal estão em
[Conexões e skills](conexoes.md).

Os servidores MCP que os presets guardavam antes (`mcp_servers`, HTTP com a variável do token) viraram
conexões ao abrir o banco, e o preset passou a citá-las
([Servidores MCP de antes das conexões](conexoes.md#servidores-mcp-de-antes-das-conexões)).

### Comandos liberados

O preset escolhe comandos de terminal que as tarefas dele rodam sem pedir aprovação, como `gh`, `az` ou `cargo`,
com os logins que já existem na máquina, ou **Qualquer comando** (`*`). Cada item é só o nome do programa
(`[A-Za-z0-9._+-]`, até 64 caracteres, até 32 itens), sem caminho nem argumentos: `gh` libera `gh pr list`,
`gh api ...` e o resto do `gh`.

- **A autonomia sobe para Pode editar.** Comando não roda em só leitura, então um preset só leitura com algum
  comando é salvo como Pode editar (o app avisa ao marcar). Total já roda qualquer comando e não muda.
- **Claude Code:** cada comando vira uma regra `Bash(<comando>:*)` do `--allowedTools`, e `*` libera o `Bash`
  inteiro. Sem a lista, uma tarefa Pode editar não roda nenhum comando: sem ninguém para aprovar, a CLI nega o
  que a configuração do usuário não libera.
- **Codex:** a sandbox `workspace-write` já roda comandos, sem rede e sem gravar fora da pasta. Com algum comando
  liberado, a rede da sandbox liga (`sandbox_workspace_write.network_access`), e com `az` (ou `*`) a pasta
  `~/.azure` entra como gravável (somada às pastas que o `config.toml` já libera), para o login se renovar. A
  lista não limita quais comandos rodam.
- **Oh My Pi:** segue a autonomia; a lista não vale para ele.
- Só um preset libera comandos: uma tarefa enviada sem preset com a lista é recusada. Execução de bot e de
  agendamento leva a lista do preset dele, e um teto de autonomia que desce a tarefa para só leitura desliga os
  comandos.
- **Revisão:** a revisão de uma worktree (a automática e o `review` do Delegar) continua só leitura, mas roda os
  comandos do preset para conferir, como os testes. No Claude Code ela ganha o `Bash` com as mesmas regras e
  continua sem as ferramentas de edição; no Codex roda na sandbox `workspace-write`, para os testes gravarem o
  que precisam.

Detalhes por CLI em [Autonomia](../referencia/autonomia.md#comandos-liberados).

### Ferramentas de plugins

Um preset também pode listar plugins (`plugin_tools`, uma lista de ids, até 8) cujas ferramentas as tarefas
dele recebem, como `<id do plugin>__<ferramenta>`. Vale só para plugins ligados com `contributes.tools`; o
daemon sobe o plugin na primeira chamada. Por enquanto o campo é definido pela API (`POST`/`PUT
/api/presets`) ou importando presets: o diálogo de presets do app ainda não tem o seletor. Uma tarefa
enviada sem preset não escolhe plugins. Ver [Plugins](plugins.md#ferramentas-para-os-agents).

## Modelos de tarefa

Um modelo guarda um envio que se repete (rodar os testes, revisar o último commit): prompt, agent ou
preset, modelo, esforço, autonomia, worktree e projeto. Os modelos ficam no banco do daemon (tabela
`templates`).

- Em **Delegar tarefa**, **Salvar como modelo** grava o formulário com um nome (o mesmo nome substitui o
  modelo), e **Usar modelo** preenche o formulário a partir de um modelo para ajustar antes de enviar.
- Na paleta de comandos (`Ctrl+K`), **Rodar "…"** envia o modelo com um clique, no projeto dele ou, se
  ele não fixar um, no último projeto usado. **Modelos de tarefa** lista, roda e exclui.
- Na CLI, `av templates` lista e `av templates run <nome ou prefixo do id>` roda (`-C <pasta>` ou
  `--project <nome>` escolhe o projeto; sem nenhum dos dois, vale o do modelo ou o da pasta atual; `-f`
  acompanha a saída). Ver [CLI](cli.md).
- Um preset apagado depois de salvar o modelo deixa de ser usado: o modelo roda sem ele.

### Variáveis no prompt

O prompt de um modelo pode ter variáveis `{{nome}}`, por exemplo `Revise {{arquivo}}`. Ao rodar, o app
pede os valores antes de enviar.

- Um nome tem até 40 caracteres: letras, números, `_` e `-`. Espaços dentro das chaves são ignorados
  (`{{ arquivo }}` é `arquivo`). Outro texto entre chaves (`{{não é nome!}}`) fica como está.
- A mesma variável repetida pede um valor só e é trocada em todos os lugares.
- O valor entra sem os espaços das pontas. Uma variável sem valor (ou só com espaços) faz o daemon recusar
  o envio com "faltam valores para: …".
- Na CLI, os valores vão em `--var nome=valor`, um por variável (`av templates run revisão --var arquivo=src/main.rs`).

## Exportar e importar

Em **Configurações → Manutenção**, **Presets, modelos, bots e configurações** exporta os presets, os modelos e os bots num
JSON (`agent-vision-config.json`) e importa um arquivo desses em outra máquina.

- As referências vão por nome (presets) e por caminho (projetos), não por id.
- Itens com o mesmo nome (sem diferenciar maiúsculas) são atualizados; os outros são criados. O que não
  existir lá (projeto, preset) vira aviso.
- **Pode delegar para** é ligado pelos nomes depois de importar todos os presets. Num preset que já
  existia, a lista atual só é trocada se o arquivo trouxer uma.
- As **conexões** e as **skills** vão junto, com a credencial só como referência (nunca o valor). Na
  outra máquina, as que não existem são criadas desligadas, para você revisar (ver
  [Kits](conexoes.md#kits)).
- O arquivo também leva as instruções e os padrões de delegação de cada projeto (inclusive o teto de
  gasto diário), pela pasta: ao importar, valem para os projetos com a mesma pasta já cadastrados.
- Vão junto as regras de etiqueta automática e os prompts favoritos: ao importar, juntam-se aos que já
  existem sem repetir, e a regra de um projeto que não está cadastrado vira aviso. Ficam no máximo 50
  regras e 50 favoritos (cada favorito com até 20.000 caracteres); o que passar vira aviso.
- O **avatar** vai junto. Uma imagem enviada vai só pela referência, sem os bytes: na outra máquina, onde
  ela não existe, o preset fica sem avatar e mostra a arte padrão.
- Os [bots](app/bots.md), os [vínculos](app/bots.md#vínculos) e os [agendamentos](app/agendamentos.md) vão
  junto, sem ids desta máquina: projeto pela pasta, preset e bot pelo nome, e o vínculo por uma chave que só vale
  dentro do arquivo (o nome dele, ou "origem → destino").
  - Vínculo cuja origem ou destino não está cadastrado lá fica de fora, com aviso, e sai dos bots que o usam. O
    mesmo par origem → destino com o mesmo nome é atualizado; um vínculo sem nome só é atualizado se for igual em
    tudo, senão o arquivo cria outro. Atualizar nunca amplia o vínculo de lá: a edição, o teto de autonomia e a
    publicação podem ficar mais restritos, nunca mais abertos (o que ficou como estava vira aviso).
  - Bot de mesmo nome é atualizado e mantém pedidos e lacunas, menos se estiver ativo lá (não pausado e com um
    gatilho ligado): aí fica como está, com aviso, até você pausar ou desligar os gatilhos. Preset ou projeto da
    casa que não existe lá vira aviso e fica vazio. O avatar segue a regra do preset.
  - **Nada importado começa a agir sozinho:** gatilhos de PR novos e agendamentos novos chegam desligados, com
    aviso. Num bot ou agendamento que já existia, o que você ligou continua ligado.
- Um arquivo de outra versão do formato é recusado.

Na CLI, `av config export` e `av config import` (ver [CLI](cli.md)).
