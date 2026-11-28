# Presets e modelos de tarefa

Presets são agents já configurados para um papel; modelos guardam um envio que se repete. Esta página
explica como criar e usar os dois, o que a tarefa copia deles e como levá-los para outra máquina.

## Presets de agent

Um preset é um agent já configurado para um papel:

- nome e descrição de quando usar;
- CLI, modelo, esforço e autonomia;
- se roda em worktree própria;
- instruções;
- para quais presets pode delegar (**Pode delegar para**);
- **Consulta o code-index**;
- **Consulta o ai-memory**;
- **Servidores MCP** (ver [abaixo](#servidores-mcp));
- teto de custo.

Ficam no banco do daemon (tabela `presets`) e são editados no app, no botão **Presets de agent** do
cabeçalho. Um banco novo já vem com cinco exemplos editáveis: Tech lead, Implementador, Revisor,
Investigador e Assistente code-index. No diálogo, **Duplicar** cria uma cópia editável do preset aberto e
**Usar agora** abre o Delegar com ele escolhido.

O nome é único, sem diferenciar maiúsculas, e não pode ser o de um agent (`claude`, `codex`, `omp`).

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
  de para quem pode delegar, os servidores MCP e o teto de custo. Editar ou apagar o preset depois não muda as tarefas já
  criadas.
- **Instruções do projeto** (na visão do projeto) entram junto com as do preset e também são copiadas no
  envio: editá-las não muda as tarefas que já existem.
- As instruções vão como texto de sistema no Claude Code e no Oh My Pi. O Codex não tem opção para isso,
  então elas abrem o primeiro prompt (ver [Autonomia](../referencia/autonomia.md#função-e-instruções)).
- **Pode delegar para**: com a lista vazia, as tarefas do preset não recebem as ferramentas de
  delegação. Com presets marcados, só delegam para eles. Uma tarefa sem preset continua livre para
  delegar a qualquer preset ou agent.
- **Consulta o code-index**: as tarefas do preset recebem as ferramentas de busca do code-index pelo MCP
  do daemon (ver [code-index](integracoes/code-index.md)). Um banco novo também traz o **Assistente
  code-index**, usado pelo botão de ajuda.
- **Consulta o ai-memory**: as tarefas do preset recebem as ferramentas `memory_*` do ai-memory pelo MCP do
  daemon, presas ao projeto da tarefa; as que gravam na memória só quando o preset não é só leitura (ver
  [ai-memory](integracoes/ai-memory.md)).
- **Teto de custo**: vale por tarefa, somando os turnos; atingido, a tarefa não aceita novas mensagens.
  Como cada CLI recebe o teto está em [Custos e limites](../conceitos/custos-e-limites.md#tetos-de-gasto).

### Servidores MCP

Um preset pode listar até 8 servidores MCP **HTTP** (Streamable HTTP). O daemon fala com eles e repassa as
ferramentas às tarefas do preset pelo próprio MCP (o mesmo endpoint da [orquestração](orquestracao.md)),
com o nome `<servidor>__<ferramenta>`: o servidor `jira` com a ferramenta `buscar` vira `jira__buscar`
(no Claude Code, `mcp__agent_vision__jira__buscar`). Cada servidor tem:

- **Nome**: de 1 a 32 letras minúsculas, números, `-` ou `_`, sem `__`, único no preset. `agent_vision`,
  `code_index` e outros nomes do próprio daemon são reservados.
- **URL**: `https://`, ou `http://` só em `localhost`, `127.0.0.1` ou `[::1]`, sem usuário, `?` nem `#`.
- **Variável do token** (opcional): o **nome** de uma variável de ambiente do daemon, como
  `JIRA_MCP_TOKEN` (`A-Z`, `0-9` e `_`, começando por letra). O daemon lê a variável a cada pedido e manda o
  valor em `Authorization: Bearer`; o valor nunca vai para o banco, para o arquivo exportado nem para a CLI
  do agent. Sem a variável no ambiente do daemon, as ferramentas daquele servidor ficam de fora (com um
  aviso no log) e o servidor nem é chamado.

O que esperar:

- O catálogo de cada servidor fica em cache por 5 minutos; um servidor fora do ar ou lento (mais de 10 s)
  fica de fora por 30 s, e as outras ferramentas continuam.
- Descrição, instruções e resultado vêm de terceiros e chegam ao agent como conteúdo não confiável, com
  tamanho limitado; ferramenta com nome fora da regra, com `inputSchema` acima de 32 KiB ou com o nome de
  outra já oferecida fica de fora. Os limites estão em [Segurança](../conceitos/seguranca.md#conteúdo-não-confiável).
- O Oh My Pi ainda não recebe essas ferramentas: a extensão dele só conhece as de orquestração.
- Servidor por comando (stdio) não entra aqui: seria um processo de terceiro sem sandbox (ver
  [ADR 0011](../contribuir/decisoes/0011-plugins-fora-do-processo-e-identidades.md)).
- Uma tarefa enviada pela API sem preset pode levar `mcp_servers`, validados com as mesmas regras, mas sem
  variável de token: só um preset escolhe qual variável do daemon vai para qual servidor.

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

Em **Configurações → Manutenção**, **Presets e modelos de tarefa** exporta os presets e os modelos num
JSON (`agent-vision-config.json`) e importa um arquivo desses em outra máquina.

- As referências vão por nome (presets) e por caminho (projetos), não por id.
- Itens com o mesmo nome (sem diferenciar maiúsculas) são atualizados; os outros são criados. O que não
  existir lá (projeto, preset) vira aviso.
- **Pode delegar para** é ligado pelos nomes depois de importar todos os presets. Num preset que já
  existia, a lista atual só é trocada se o arquivo trouxer uma.
- Os **servidores MCP** de cada preset vão junto, com o nome da variável do token (nunca o valor): na
  outra máquina, a variável precisa existir no ambiente do daemon.
- O arquivo também leva as instruções e os padrões de delegação de cada projeto (inclusive o teto de
  gasto diário), pela pasta: ao importar, valem para os projetos com a mesma pasta já cadastrados.
- Vão junto as regras de etiqueta automática e os prompts favoritos: ao importar, juntam-se aos que já
  existem sem repetir, e a regra de um projeto que não está cadastrado vira aviso. Ficam no máximo 50
  regras e 50 favoritos (cada favorito com até 20.000 caracteres); o que passar vira aviso.
- Um arquivo de outra versão do formato é recusado.

Na CLI, `av config export` e `av config import` (ver [CLI](cli.md)).
