---
id: plugins
title_en: Plugins
category: extensions
order: 20
icon: Puzzle
routes: ["/plugins/$pluginId/$screenId"]
panels: ["plugins", "pluginsLeft", "pluginsBottom"]
---

# Plugins

Para instalar uma integração, comece pela [Loja](#instalar-pela-loja). Confira antes se ela
[já vem com o app](#os-que-já-vêm-com-o-app). Um plugin pode receber eventos, oferecer ferramentas
aos agents e chamar a API conforme as permissões aprovadas. O daemon só executa plugins ligados.
No Linux, o sandbox é obrigatório. No Windows, cada versão exige confirmação para rodar sem sandbox.
Para desenvolver uma integração, consulte o [manifesto e o protocolo](../referencia/plugins.md)
e a [decisão 0011](../contribuir/decisoes/0011-plugins-fora-do-processo-e-identidades.md).

## Os que já vêm com o app

[GitHub](integracoes/github.md) e [Azure DevOps](integracoes/azure-devops.md) são plugins compilados com o app (junto com Webhook e Navegador). Eles já vêm ligados, não têm pasta e não pedem aprovação: dá
para **Desligar**, **Ligar**, configurar, testar a conexão e ver os logs. O id deles é reservado, e uma pasta com o mesmo nome aparece
como inválida.

Ligado não quer dizer em uso. As ferramentas de cada um só chegam às tarefas dos presets em que você o marcar, em **Agents →
Ferramentas de plugins**. Os [workflows](app/workflows.md#usar-um-plugin-num-passo) podem usá-las direto. Uma tarefa que só lê
recebe só as que consultam.

| Plugin | Consulta | Grava |
| --- | --- | --- |
| GitHub | `issue_list`, `issue_get`, `pull_list`, `pull_get` | `issue_create`, `issue_set_state`, `comment` |
| Azure DevOps | `item_list`, `item_get`, `item_states`, `pull_list`, `pull_get` | `item_set_state`, `comment`, `pull_comment` |

As do GitHub e do Azure DevOps valem só para o repositório ou o board do projeto da tarefa, com o seu login. O nome completo leva o id
do plugin, como `github__comment`.

Em **Acessos e extensões** você limita um deles a certos projetos, muda a configuração em cada projeto e escolhe se as tarefas sem
preset também o recebem.

## Instalar pela loja

Os outros plugins do projeto ficam na [Loja](app/loja.md#plugins), que mostra o que cada um pede, instala e atualiza sem esperar uma versão do app:

- [My TODO](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/todo-plugin/plugin/README.md): as suas pendências, ao lado das conversas.
- [Excalidraw](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/excalidraw-plugin/plugin/README.md): quadros para desenhar junto com os agents.
- [Explorador de arquivos](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/explorer-plugin/plugin/README.md), [Git](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/git-plugin/plugin/README.md) e [Pesquisar](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/search-plugin/plugin/README.md): os [arquivos dos projetos](arquivos-da-tarefa.md#explorador-de-arquivos).
- [ai-memory](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/ai-memory-plugin/plugin/README.md): consulta e grava a memória de longo prazo dos projetos ([guia](integracoes/ai-memory.md)).
- [Artificial Analysis](https://github.com/pedroluizmossi/agent-vision-store/blob/main/packages/artificial-analysis-plugin/plugin/README.md): benchmarks e preços de modelos pela API v2 do Artificial Analysis.

Em **Configurações → Plugins**, **Plugins na loja** leva até lá. No terminal, `av plugin catalog` lista o que a loja oferece e `av plugin install-official <id>` instala ou atualiza. Instalar deixa o plugin desligado: para rodar, revise as permissões e ligue.

Instalar pela loja precisa de internet. O que já está instalado funciona sem ela.

### Integrar uma tela ao app

Em **Acessos e extensões**, se o manifesto sugerir ações, clique em **Substituir ações do rascunho pelas sugestões do plugin**. Confira a lista antes de aplicar. As ações podem acrescentar entradas ao menu do topo e botões com contador à faixa de ferramentas. O botão da faixa abre a janela sem sair da conversa.

Cada botão da faixa abre e fecha a tela dele, no lugar da que estava aberta daquele lado. Para ver duas juntas, como o Explorador em cima do Git, arraste o botão de uma para cima da outra, ou use **Mostrar junto com a que está aberta** no botão direito. Elas seguem juntas até você fechar uma. Arraste a divisória para mudar a altura, clique no nome para recolher e no **×** para fechar. O app guarda quais estão abertas e o tamanho de cada uma. Com as **Barras das janelas de ferramentas** desligadas, os botões das telas ficam na parte superior da janela.

O autor escolhe só o lado inicial. Para mudar uma tela de lugar, arraste o botão dela para outra altura, para a outra faixa ou para a parte de baixo da faixa esquerda, ou use **Mover para** no botão direito. Só ela muda: os outros plugins ficam onde estavam.

Para pôr uma tela no menu do topo, arraste o botão dela da faixa de ferramentas até o cabeçalho. Para tirar, puxe o ícone para fora do cabeçalho. O botão direito nos dois tem **Mostrar no menu do topo** e **Tirar do menu do topo**. A escolha fica neste app e vale mais que a do autor do plugin. Uma tela sem botão na faixa começa no topo, e com **Barras das janelas de ferramentas** desligadas todas começam lá.

Em **Configurações → Atalhos**, procure o nome do plugin para escolher as teclas das ações de paleta e telas aprovadas. O autor não escolhe combinações pelo usuário. Ao desligar o plugin ou revogar as ações, elas deixam de responder aos atalhos.

## Onde ficam

Cada plugin é uma pasta dentro da pasta dos plugins:

- `plugins` ao lado do banco (no Linux, `~/.local/share/agent-vision/plugins/`), ou
- a pasta de [`AV_PLUGINS_DIR`](../referencia/ambiente.md).

A aba **Sistema** mostra a pasta em uso. O nome da subpasta é o `id` do plugin, e o manifesto é o
`plugin.toml` dentro dela:

```text
plugins/
└── workflow/
    ├── plugin.toml
    ├── settings.schema.json   (opcional)
    ├── bin/plugin
    └── data/                  (criada pelo daemon ao ligar; a única pasta em que o plugin grava)
```

Links simbólicos e pastas ocultas na pasta dos plugins são ignorados. Para instalar, use `av plugin install
<pasta|arquivo.tar.gz>` (ou copie a pasta); para remover, `av plugin rm <id>` (ou apague a pasta). A
configuração guardada no banco fica, e volta se a pasta voltar. Para escrever um, veja
[Escrever um plugin](escrever-um-plugin.md). O repositório traz um
plugin de exemplo pronto para copiar ([referência](../referencia/plugins.md)).

## Estados

| Estado | Quando |
| ------ | ------ |
| Inválido | O manifesto ou o esquema tem erro; a tela mostra a mensagem. Não dá para ligar. |
| Desligado | Padrão de um plugin novo, ou desligado por você. |
| Ligado | Você aprovou as permissões e o manifesto continua pedindo as mesmas. |
| Precisa de aprovação | O manifesto mudou as permissões, o comando ou as contribuições, ou a origem de um plugin com privilégios mudou. O daemon encerra o processo e a tela indica o motivo. |

## Aprovação

Ligar abre um diálogo com o que o plugin pede: rede, cada escopo com a descrição, a autonomia máxima e, com
`tasks:write`, o aviso de que ele **pode executar código** por meio de agents; e o comando que será
executado. No Windows, confirme o aviso de confiança apenas após verificar a procedência do código. O plugin
terá acesso a arquivos, credenciais e rede com suas permissões e poderá iniciar junto com o daemon.
Para revogar a permissão, clique em **Desligar**. Se um plugin antigo aparecer bloqueado, desligue e
ligue novamente para revisar a autorização. Veja os [limites da proteção](../conceitos/seguranca.md#sandbox-dos-plugins).

O diálogo também mostra o **conteúdo (SHA-256)**: um resumo dos arquivos da pasta do plugin, sem a `data/`,
que fica gravado com a aprovação (o `av plugin ls` mostra o atual). Ele diz se o que está na pasta é o que
estava quando você aprovou; não é uma assinatura, e não diz quem fez o plugin.

Se o manifesto declara ações de interface (`contributes.actions`: tela própria, cartão na visão geral,
painel na conversa, itens da paleta e dos menus), o diálogo as lista em **Onde aparece no app**, todas
marcadas. As que ficarem marcadas são liberadas junto com a aprovação; o resto das extensões (credenciais,
ganchos, agenda, ferramentas sem preset) começa vazio. No `av plugin enable`, a lista aparece antes da
pergunta, e `--no-actions` liga sem liberar nenhuma. Quando o resumo da pasta estiver indisponível, as
ações ficam desmarcadas no diálogo, e a CLI exige `--no-actions` para prosseguir sem elas.

O pedido de ligar leva de volta as permissões que o diálogo mostrou. Se o manifesto mudou entre abrir o
diálogo e confirmar, o daemon recusa (`409`) e a tela relê. Ligar cria a pasta `data` do plugin com modo
`0700`; desligar encerra o processo e não apaga nada.

## Quando o plugin roda

- **Com o daemon:** o plugin com agenda, o que recebe eventos (`contributes.events`), ou que não oferece ferramentas nem
  fonte de work items, sobe quando o daemon sobe, e logo depois de ser ligado.
- **Sob demanda:** o plugin que só oferece ferramentas (`contributes.tools`) ou uma fonte de work items
  (`contributes.work_items`) sobe na primeira vez que uma tarefa pede as ferramentas dele ou que a fonte é
  consultada, e para depois de 10 minutos sem uso.
- **Quedas:** se o processo cai, o daemon o abre de novo depois de 1 s, dobrando a espera a cada queda
  (até 30 s). Na terceira queda em 60 s, ele desiste: o plugin fica **Caiu** até você desligar e ligar de
  novo, ou **Reiniciar** (botão da seção Plugins, `av plugin restart`). Um plugin que não consegue nem iniciar (não responde ao `initialize` em 10 s, por exemplo) fica
  **Caiu** na hora.
- **Arquivos novos.** Com rede, escopos ou extensões, alterações no SHA-256 exigem nova aprovação, inclusive no `dev`. Sem esses privilégios, o daemon reinicia o plugin e avisa no log. A pasta `data/` fica fora do cálculo. A versão no manifesto faz parte do resumo.
- **Desligar, manifesto alterado e daemon saindo** encerram o processo: o daemon pede `shutdown`, espera
  2 s e encerra a árvore de processos. Nenhum processo de plugin fica rodando sem o daemon.

### Estados de execução

A seção Plugins mostra, para cada plugin ligado:

| Estado | Quando |
| ------ | ------ |
| Não iniciado | Ainda não subiu (sob demanda, sem nenhuma chamada). |
| Iniciando | Abrindo o processo, esperando o `initialize`, ou esperando para reiniciar depois de uma queda. |
| Rodando | O processo está de pé e respondeu ao `initialize`. |
| Bloqueado | Não pode rodar aqui, com o motivo: sem sandbox (o bubblewrap não está instalado, ou o teste real dele falhou) ou com o interpretador fora do sandbox. Nada foi executado. |
| Caiu | Não iniciou ou caiu vezes demais, com o motivo. Reinicie (ou desligue e ligue) para tentar de novo. |
| Parado | Ficou ocioso (sob demanda) ou caiu sendo sob demanda; volta na próxima chamada. |

A seção também mostra o estado do sandbox: a ferramenta e a versão (no Linux, o bubblewrap, que
[`AV_BWRAP_BIN`](../referencia/ambiente.md) troca) ou por que ele está indisponível. No Windows a seção mostra o aviso de execução sem isolamento.

### Saber se o plugin está funcionando

O cartão de cada plugin ligado, em **Plugins** e em **Integrações**, resume as últimas 24 horas. Por exemplo:

> **Atenção**
> O login não existe ou foi recusado. Entre de novo e teste a conexão. (github.com, há 5 min)
> Limite da API: restam 340 de 5.000, renova às 15:20
> Pedidos nas últimas 24 horas: 1.204 · 71% de sincronização de itens
> Falhas: login (3), rede (1)

| Estado | O que quer dizer |
| ------ | ---------------- |
| Funcionando | O último pedido a cada serviço deu certo. |
| Atenção | O último pedido falhou, o limite da API está quase no fim ou o plugin caiu três vezes ou mais. O motivo vem embaixo. |
| Parado | O plugin está bloqueado ou desistiu depois de cair. |
| Não instalado ou não configurado | O serviço local do plugin, como o ai-memory, não foi encontrado nesta máquina. |
| Sem uso | Ninguém pediu nada a ele nas últimas 24 horas. |

Um plugin em **Atenção** também aparece na lista de problemas da aba **Sistema**.

Quando o limite da API acaba, as consultas automáticas param até ele renovar, e o cartão mostra a hora da volta. São as vigias
de pull requests e de itens, a sincronização e os gatilhos dos bots. Telas, agents e workflows continuam pedindo, e o primeiro
pedido que der certo encerra a pausa. Se o serviço não disser quando renova, a pausa é de um minuto.
Se ele tiver limites separados, só param as consultas que gastam o que acabou.

O estado volta a **Funcionando** sozinho assim que o mesmo serviço responde. Um item que não existe ou um conflito não conta
como falha. O limite da API só aparece quando o serviço o informa.

O agent-vision mede o que passa por ele. O que um plugin de fora faz com a própria rede (`permissions.network`) fica de
fora. As contagens ficam só nesta máquina e não guardam endereço, conteúdo nem texto de erro. Em **Guardar o uso dos plugins
por**, no fim da seção Plugins, escolha 7, 30 ou 90 dias. **Desligado** para de medir e apaga o que foi guardado.

## Eventos

Um plugin com `contributes.events` recebe as mudanças das tarefas (criada, mudou de estado, apagada) do
[feed durável](automacao.md), em ordem. O daemon guarda até onde cada plugin confirmou: um plugin parado,
desligado ou com o daemon fora do ar recebe, quando volta, o que aconteceu no meio (dentro da retenção do
feed). Ligado pela primeira vez, ele começa do que acontecer dali em diante.

## Agenda e diagnóstico

Em **Acessos e extensões**, escolha um intervalo em segundos ou uma expressão cron de cinco campos em UTC. Limpe o outro campo. Em **Diagnóstico e histórico**, consulte o próximo disparo, as últimas tentativas, as entregas pendentes, a versão negociada, quantas vezes o plugin subiu e caiu, e os tempos por método, por serviço e por versão do plugin. **HTTP por chamada** e **Espera no serviço** mostram se a demora é do plugin ou do serviço por trás dele. As contagens cobrem os dias guardados. A atualização ocorre a cada cinco segundos enquanto o painel está aberto.

## Ferramentas para os agents

Para tarefas sem preset, marque **Oferecer ferramentas a novas tarefas sem preset** no plugin e revise o alcance por projeto antes de aplicar. A lista é copiada no envio. Revogar o acesso também impede chamadas futuras em tarefas antigas. Tarefas com preset continuam usando a lista do preset.

Um plugin com `contributes.tools` oferece ferramentas às tarefas de um preset que o lista (campo
`plugin_tools` do preset; no app, a seção **Plugins** do diálogo de presets mostra os plugins ligados que
oferecem ferramentas). Os agents
dessas tarefas veem as ferramentas como `<id do plugin>__<ferramenta>`, pelo mesmo MCP do daemon que leva as
ferramentas de orquestração. As outras tarefas não as veem nem conseguem chamá-las.

## Integrações

Um plugin com `[provides]` é um [provedor](../referencia/provedores.md): atende itens de trabalho, pull requests, CI e outras capacidades, como o
GitHub. Ele aparece em **Configurações → Integrações**.

## Fonte de work items

Um plugin com `contributes.work_items` vira mais uma fonte de work items, ao lado do GitHub e do Azure
DevOps, por padrão para todo projeto cadastrado. Veja [Fonte por plugin](integracoes/fonte-por-plugin.md).

## Extensões

Em **Configurações → Plugins**, abra **Acessos e extensões** no cartão de um plugin ligado. Defina os limites, os domínios HTTPS e os ganchos. Para credenciais, projetos e ações, preencha os campos JSON conforme a [referência](../referencia/extensoes.md). Selecione **Revisar alterações** e confira a política completa antes de **Aplicar e reiniciar**. **Revogar extensões** mostra uma política vazia para confirmar. Desligar ou aprovar de novo também limpa as concessões adicionais; aprovar de novo libera só as ações de interface que ficarem marcadas no diálogo.

Na CLI, salve a política em arquivo, edite e aplique. O arquivo pode incluir nomes de variáveis e argumentos de comandos. Não coloque tokens ou senhas nele.

```sh
av plugin extensions meu-plugin > politica.json
av plugin extensions meu-plugin --apply politica.json
av plugin extensions meu-plugin --revoke
```

## Tarefas criadas por um plugin

Com `tasks:write`, o plugin cria e continua tarefas como você faria pela API, mas com um teto: a autonomia
não passa da que você aprovou (`max_autonomy`) e a pasta fica dentro de um projeto cadastrado. As tarefas que
ele cria ou reenvia levam a chave de `meta` `<id do plugin>.by = "plugin"`, que mostra a origem (e filtra:
a lista de tarefas da API aceita `meta.<id>.by=plugin`). Detalhes em
[Plugins: manifesto e protocolo](../referencia/plugins.md#tarefas-criadas-por-um-plugin).

## Configuração e logs

Plugins com esquema mostram um formulário gerado dele. Os valores são conferidos contra o esquema no daemon e
guardados com o estado (tabela `settings`, chave `plugin:<id>`; ver
[Armazenamento](../conceitos/armazenamento.md)). Salvar com o plugin rodando o avisa na hora
(`config_changed`).

**Logs**, por plugin, na seção Plugins (atualizados enquanto abertos): a saída de erro do processo, as
linhas que o plugin manda pelo método `log` (com o nível) e os avisos do daemon (subiu, caiu, linha
inválida, mudanças não confirmadas). A tela mostra as últimas 500 linhas desde que o daemon subiu; o
histórico fica em `plugin-logs/<id>.log` ao lado do banco, até 1 MiB (o anterior vira `<id>.log.1`). O
arquivo fica fora da pasta do plugin, que não consegue apagá-lo.

As rotas estão em [API REST](../referencia/api-rest.md#plugins).

## Pela CLI

Tudo o que a seção Plugins faz tem um `av plugin` (lista completa na [referência da CLI](../referencia/cli.md#av-plugin)):

| Comando | O quê |
| ------- | ----- |
| `av plugin ls` | Os plugins da pasta, com o estado, o estado de execução e o motivo (inválido, bloqueado, caiu). |
| `av plugin enable <id>` | Mostra o que o plugin pede (rede, cada escopo com a descrição, a autonomia máxima, o comando e o que ele oferece) e pergunta antes de ligar. Liga com exatamente o que mostrou: se o manifesto mudar no meio, o daemon recusa. `--yes` pula a pergunta, não a lista; sem terminal e sem `--yes`, recusa. No Windows é preciso também `--trust-windows` para aceitar a execução sem sandbox. Libera junto as ações de interface do manifesto; `--no-actions` liga sem elas. |
| `av plugin disable <id>` | Desliga e encerra o processo. |
| `av plugin restart <id>` | Reinicia o processo de um plugin ligado (como o botão **Reiniciar**); também o tira de **Caiu**. |
| `av plugin logs <id> [-f]` | O log do plugin; `-f` segue as linhas novas. |
| `av plugin config get <id>` / `set <id> chave=valor...` | A configuração; o `set` converte cada valor pelo tipo do campo (número, `true`/`false`, uma das opções) e `chave=` volta ao padrão. |
| `av plugin new <id> --lang rust\|ts\|python --contributes events,tools,work-items,screen` | Gera a pasta de um plugin novo (manifesto, esquema, código sobre o SDK da linguagem e README), que já passa no `validate`. Em TypeScript e Python, o SDK é um arquivo sem dependências copiado para a pasta, e o `command` usa o `node` ou o `python3` do sistema. Ver [Escrever um plugin](escrever-um-plugin.md). |
| `av plugin install <pasta\|arquivo.tar.gz>` | Copia (ou extrai) para a pasta dos plugins, valida e mostra o que o plugin pede. **Nunca liga.** Um `.tar.gz` com link, caminho absoluto ou `..` é recusado inteiro. Sobre um id já instalado, mostra o que mudou no manifesto, pergunta (`--yes` pula) e preserva a `data` e a configuração; se a atualização exigir aprovação, o plugin para até o novo aceite. |
| `av plugin rm <id>` | Desliga e apaga a pasta do plugin inteira, com a `data` (pergunta antes; `--yes` pula). A configuração no banco fica. |
| `av plugin validate <pasta>` | Confere uma pasta de plugin **sem daemon e sem executar nada**: o `plugin.toml`, o esquema das configurações e se o sandbox aceita o executável (o do `command` e o da linha `#!` de um script). Quando o interpretador fica fora do sandbox (um `node` do nvm, por exemplo), diz a saída. Sai com código 1 se algo impede o plugin de rodar. A pasta de origem pode ter outro nome que não o id. |
| `av plugin check --run <pasta>` | Abre o plugin **no sandbox de verdade**, numa cópia temporária da pasta e sem daemon, e faz `initialize`, `tools/list` (se ele oferece ferramentas) e `shutdown`, relatando cada passo, o log e a saída de erro. A ponte `api` responde erro (não há daemon). Sem sandbox, diz isso e sai com erro. Sem `--run`, só confere, como o `validate`. |
| `av plugin dev <pasta>` | O ciclo de desenvolvimento: valida, copia para a pasta dos plugins do daemon, reinicia o plugin e segue o log; a cada arquivo salvo na pasta de origem, repete. **Não liga o plugin**: desligado (ou pedindo outra coisa desde a aprovação), ele copia e avisa para rodar `av plugin enable`. |

### O que a cópia leva

O `dev` e o `install` copiam a pasta **sem seguir links simbólicos** (cada link fica de fora, com aviso) e deixa de fora as
entradas ocultas (`.git`...), a `data/` da origem e, com um `Cargo.toml` na raiz, a `target/`. A cópia vai
primeiro para uma pasta oculta ao lado, é conferida como o daemon a leria e só então troca de lugar com a
instalada; a `data/` instalada passa para a nova, e a configuração (guardada no banco pelo id) continua.

## Segredos do plugin

Um plugin que precisa de uma chave a pede na própria configuração. Depois de ligar, o cartão mostra o campo; cole o valor e clique em **Salvar**. O link
**Onde conseguir**, se houver, abre a página do serviço.

O valor fica no chaveiro do sistema e só esse plugin o lê. Para trocar ou apagar, abra **Configurações** no cartão. Atualizar o plugin mantém o valor, e
remover o apaga.

## Credenciais do cofre

Use o cofre quando a mesma chave serve a mais de um lugar.

Nas permissões adicionais de um plugin aprovado, escolha **Adicionar credencial do cofre**.
Indique o nome esperado pelo plugin e selecione o segredo. Revise a política e aplique a mudança.
Por exemplo, `{"api":{"from":"vault","name":"jira"}}` em `credentials` entrega o valor ao
processo como `api`. Para restringir ao projeto, configure a credencial na política desse projeto,
com a lista fechada e só esse projeto habilitado. Uma nova aprovação descarta as permissões adicionais.
