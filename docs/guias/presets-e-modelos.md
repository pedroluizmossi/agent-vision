---
id: presets
title: Presets
title_en: Presets
category: settings
order: 15
icon: SlidersHorizontal
keywords: [modelos, agents]
---

# Presets

Presets são agents já configurados para um papel. Esta página explica como criar e usar um, o que a tarefa
copia dele e como levá-los para outra máquina.

## Presets de agent

Um preset é um agent já configurado para um papel:

- nome, descrição de quando usar e **avatar** (uma arte do app, um ícone com cor ou uma imagem sua, PNG, JPEG
  ou WebP até 1 MiB; sem avatar, o app sorteia uma arte pelo nome, sempre a mesma; os presets padrão vêm com a arte deles, também
  num banco de antes dos avatares, uma vez só);
- CLI, modelo, esforço e autonomia;
- se roda em worktree própria;
- instruções;
- para quais presets pode delegar (**Pode delegar para**);
- ferramentas dos [plugins ligados](plugins.md#os-que-já-vêm-com-o-app);
- **Conexões** e **Skills** (ver [abaixo](#conexões-e-skills)).

Ficam no banco do daemon (tabela `presets`) e são editados no app em **Bots → Agents** (ou **Agents** na paleta),
onde cada um mostra os bots que o usam (ver [Bots](app/bots.md#a-área-de-bots)). Um banco novo já vem com sete presets padrão, do Tech lead ao
Integrador (ver [Presets padrão](#presets-padrão)). No diálogo, **Duplicar** cria uma cópia editável do preset aberto e
**Usar agora** abre o Delegar com ele escolhido. Com uma edição sem salvar, abrir outro preset, criar um novo ou fechar
pergunta antes de descartar.

O nome é único, sem diferenciar maiúsculas, e não pode ser o de um agent (`claude`, `codex`, `omp`).

### Presets padrão

Os presets que vêm com o agent-vision aparecem com o selo **Padrão**. A marca (`builtin`) é do daemon: ela
fica quando você edita ou renomeia o preset, e uma cópia feita com **Duplicar** não a leva.

| Preset | Quando usar | Worktree própria |
| --- | --- | --- |
| **Tech lead** | uma tarefa maior, para dividir e delegar aos outros seis | não |
| **Implementador** | escrever ou alterar código a partir de um pedido claro | sim |
| **Revisor** | conferir uma mudança pronta: lê o diff e roda os testes, sem corrigir | não |
| **Investigador** | responder uma pergunta ou achar onde algo é feito | não |
| **Caçador de bugs** | procurar erros numa área inteira, sem partir de um diff. Só chama de bug o que provou, e não corrige | não |
| **Testador** | usar o programa de verdade, como um usuário, para ver se uma mudança ou função faz o que promete, sem corrigir | não |
| **Integrador** | deixar uma branch ou um pull request pronto para entrar: atualizar, resolver conflitos e consertar o CI. Só faz push ou mescla se você pedir | sim |

- **Padrão novo:** quando uma versão do agent-vision traz um padrão que o seu banco nunca teve, ele aparece na primeira subida,
  uma vez só. O Caçador de bugs, o Testador e o Integrador chegam assim a quem já usava o app
  ([ADR 0116](../contribuir/decisoes/0116-padrao-novo-e-oferecido-uma-vez.md)).
- **Nome repetido:** se você já tem um preset com o nome de um padrão novo, o seu fica como está e o padrão chega como
  "Testador (padrão)", por exemplo. Dá para renomear ou apagar qualquer um dos dois.
- **Atualização**: quando uma versão do agent-vision muda um preset padrão, a subida do daemon troca a
  descrição, as instruções, a autonomia e a worktree **só daquele preset, inclusive se
  você o editou**. Os padrões que não mudaram ficam como você deixou. Continuam os seus: nome, modelo, esforço, conexões, skills, plugins, acessos anteriores às integrações e
  os presets que você acrescentou em **Pode delegar para**. Para uma versão só sua, duplique. Um padrão
  apagado não volta, nem numa versão futura.
- **CLI**: é a primeira instalada na ordem de preferência do preset (o Implementador e o Integrador, que
  escrevem código, preferem o Codex; os outros, o Claude Code). Se a CLI de um preset padrão não está
  instalada quando o daemon sobe e outra está, ele passa para a outra, a menos que você tenha escolhido o modelo ou o
  esforço dele. Ele não volta sozinho quando a primeira for instalada.
- **Prontos para trabalhar**: todos vêm com autonomia
  **Total** e, no Windows, as integrações nativas. No Linux os plugins são opcionais. O Revisor, o
  Investigador, o Caçador de bugs e o Testador rodam comandos para conferir (testes, `git log`, `gh`, `az`), mas as
  instruções pedem que não alterem os arquivos do projeto.
- **Referências**: nas instruções, `{{preset:<id>}}` cita outro preset e vira o nome atual dele no envio, então
  renomear não quebra o texto. Num bundle a referência vai pelo nome e volta a ser id ao importar.
- **Revisão e teste**: o Tech lead delega ao Revisor com `review`, e ele acha o diff sozinho. Se a mudança aparece para quem
  usa, pede também ao Testador, na mesma worktree, antes do `merge` (ver [Orquestração](orquestracao.md#regras)).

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
  de para quem pode delegar, as conexões e as skills. Editar ou apagar o preset depois não muda as tarefas já
  criadas. O preset apagado sai dos padrões dos projetos e espaços que o usavam.
- **Instruções do projeto** (na visão do projeto) e as [preferências para os agents](app/delegar.md#preferências-para-os-agents) entram
  junto com as do preset e também são copiadas no envio: editá-las não muda as tarefas que já existem.
- As instruções vão como texto de sistema no Claude Code e no Oh My Pi. O Codex não tem opção para isso,
  então elas abrem o primeiro prompt (ver [Autonomia](../referencia/autonomia.md#função-e-instruções)).
- **Pode delegar para**: com a lista vazia, as tarefas do preset não recebem as ferramentas de
  delegação. Com presets marcados, só delegam para eles. Uma tarefa sem preset continua livre para
  delegar a qualquer preset ou agent.
- Os plugins oferecem ferramentas pelo MCP do daemon: o GitHub, o Azure DevOps, o [ai-memory](integracoes/ai-memory.md) e os demais que você instalar. As que gravam só chegam à tarefa que pode escrever.

### Conexões e skills

O preset escolhe, pelo nome, **conexões** (servidores MCP cadastrados uma vez no agent-vision) e **skills**
da biblioteca do daemon. As tarefas do preset recebem as ferramentas das conexões como
`<conexão>__<ferramenta>` (no Claude Code, `mcp__agent_vision__jira__buscar`) e as skills por `skill_get`,
pelo mesmo MCP da [orquestração](orquestracao.md). Elas se somam às que valem em toda tarefa e às do
projeto; no Delegar, a lista ainda pode ser ajustada só para aquela tarefa. Numa tarefa só leitura, cada
conexão entrega só as ferramentas de leitura.

O cadastro, a credencial (cofre, variável ou comando), as camadas, o filtro de leitura e o terminal estão em
[Conexões e skills](conexoes.md).

Os servidores MCP que os presets guardavam antes (`mcp_servers`, HTTP com a variável do token) viraram
conexões ao abrir o banco, e o preset passou a citá-las
([Servidores MCP de antes das conexões](conexoes.md#servidores-mcp-de-antes-das-conexões)).

### Ferramentas de plugins

Um preset também pode listar plugins (`plugin_tools`, uma lista de ids, até 8) cujas ferramentas as tarefas
dele recebem, como `<id do plugin>__<ferramenta>`. Vale só para plugins ligados com `contributes.tools`; o
daemon sobe o plugin na primeira chamada. No editor de presets, marque-os em **Ferramentas de plugins**, que só
aparece quando há um plugin assim ligado ou o preset já cita algum. Um plugin citado que foi desligado ou removido continua
na lista, com aviso, para você tirar. Uma tarefa enviada sem preset não escolhe plugins. Ver [Plugins](plugins.md#ferramentas-para-os-agents).

## Um envio que se repete

Para guardar um pedido e rodá-lo de novo, use um [workflow](app/workflows.md): ele pode ter um passo só, pergunta as
entradas que mudam a cada vez e roda por um clique, por um agendamento ou por um gatilho de bot. Para reaproveitar só o
texto do pedido, use os [prompts favoritos](app/delegar.md#instruções).

## Exportar e importar

Em **Configurações → Manutenção**, **Presets, bots e configurações** exporta os presets, os bots e as configurações num
JSON (`agent-vision-config.json`) e importa um arquivo desses em outra máquina.

- As referências vão por nome (presets) e por caminho (projetos), não por id.
- Itens com o mesmo nome (sem diferenciar maiúsculas) são atualizados; os outros são criados. O que não
  existir lá (projeto, preset) vira aviso. Um preset seu com o nome de um [padrão](#presets-padrão) atualiza o padrão de lá:
  para manter os dois, renomeie o seu antes de exportar.
- **Pode delegar para** é ligado pelos nomes depois de importar todos os presets. Num preset que já
  existia, a lista atual só é trocada se o arquivo trouxer uma.
- As **conexões** e as **skills** vão junto, com a credencial só como referência (nunca o valor). Na
  outra máquina, as que não existem são criadas desligadas, para você revisar, e o resultado diz quantas (ver
  [Kits](conexoes.md#kits)).
- O arquivo também leva as instruções e os padrões de delegação de cada projeto,
  pela pasta. Ao importar, valem para os projetos com a mesma pasta já cadastrados. O que o arquivo traz vazio
  não apaga as instruções nem os padrões de lá.
- Vão junto as regras de etiqueta automática e os prompts favoritos: ao importar, juntam-se aos que já
  existem sem repetir, e a regra de um projeto que não está cadastrado vira aviso. Ficam no máximo 50
  regras e 50 favoritos (cada favorito com até 20.000 caracteres); o que passar vira aviso.
- As [preferências para os agents](app/delegar.md#preferências-para-os-agents) também se juntam às que já existem, sem repetir. A que não
  cabe na lista ou parece ter um segredo fica de fora, com aviso.
- O **avatar** vai junto. Uma imagem enviada vai só pela referência, sem os bytes: na outra máquina, onde
  ela não existe, o preset fica sem avatar e mostra a arte padrão.
- Os [bots](app/bots.md), os [vínculos](app/bots.md#vínculos) e os [agendamentos](app/agendamentos.md) vão
  junto, sem ids desta máquina: projeto pela pasta, preset e bot pelo nome, e o vínculo por uma chave que só vale
  dentro do arquivo (o nome dele, ou "origem → destino").
  - Vínculo cuja origem ou destino não está cadastrado lá fica de fora, com aviso, e sai dos bots que o usam. O
    mesmo par origem → destino com o mesmo nome é atualizado; um vínculo sem nome só é atualizado se for igual em
    tudo, senão o arquivo cria outro. Atualizar nunca amplia o vínculo de lá: a edição e o teto de autonomia podem ficar mais restritos, nunca mais abertos (o que ficou como estava vira aviso).
  - Bot de mesmo nome é atualizado, menos se estiver ativo lá (não pausado e com um
    gatilho ligado): aí fica como está, com aviso, até você pausar ou desligar os gatilhos. Preset ou projeto da
    casa que não existe lá vira aviso e fica vazio. O avatar segue a regra do preset.
  - **Nada importado começa a agir sozinho:** gatilhos de PR novos e agendamentos novos chegam desligados, com
    aviso. Num bot ou agendamento que já existia, o que você ligou continua ligado.
- Um arquivo da 0.42 ou anterior pode trazer modelos de tarefa, que o app não tem mais: eles ficam de fora, com aviso, e o
  resto é importado.
- Um arquivo de outra versão do formato é recusado.

Na CLI, `av config export` e `av config import` (ver [CLI](cli.md)).
