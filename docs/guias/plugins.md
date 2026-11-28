# Plugins

Um plugin é um programa de terceiros que conversa com o daemon: recebe as mudanças das tarefas, oferece
ferramentas aos agents e chama a API com as permissões que o usuário aprovou. O daemon o executa **sempre
dentro de um sandbox** e só enquanto ele estiver ligado. A decisão de arquitetura está em
[0011](../contribuir/decisoes/0011-plugins-fora-do-processo-e-identidades.md); o manifesto campo a campo e o
protocolo, em [Plugins: manifesto e protocolo](../referencia/plugins.md).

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

Links simbólicos e pastas ocultas na pasta dos plugins são ignorados. Para instalar, copie a pasta; para
remover, apague-a (a configuração guardada no banco fica, e volta se a pasta voltar). O repositório traz um
plugin de exemplo pronto para copiar ([referência](../referencia/plugins.md)).

## Estados

| Estado | Quando |
| ------ | ------ |
| Inválido | O manifesto ou o esquema tem erro; a tela mostra a mensagem. Não dá para ligar. |
| Desligado | Padrão de um plugin novo, ou desligado por você. |
| Ligado | Você aprovou as permissões e o manifesto continua pedindo as mesmas. |
| Precisa de aprovação | Estava ligado, mas o manifesto mudou `command`, `network`, `scopes`, `max_autonomy` ou o que o plugin oferece (`events`, `tools`, `work_items`) desde a aprovação. A tela mostra o que mudou, e o processo dele é encerrado. Mudar só a `version` não pede aprovação. |

## Aprovação

Ligar abre um diálogo com o que o plugin pede: rede, cada escopo com a descrição, a autonomia máxima e, com
`tasks:write`, o aviso de que ele **pode executar código** por meio de agents; e o comando que será
executado. Plugins rodam em sandbox e não abrem sem ele ([Segurança](../conceitos/seguranca.md)).

O pedido de ligar leva de volta as permissões que o diálogo mostrou. Se o manifesto mudou entre abrir o
diálogo e confirmar, o daemon recusa (`409`) e a tela relê. Ligar cria a pasta `data` do plugin com modo
`0700`; desligar encerra o processo e não apaga nada.

## Quando o plugin roda

- **Com o daemon:** o plugin que recebe eventos (`contributes.events`), ou que não oferece ferramentas nem
  fonte de work items, sobe quando o daemon sobe, e logo depois de ser ligado.
- **Sob demanda:** o plugin que só oferece ferramentas (`contributes.tools`) ou uma fonte de work items
  (`contributes.work_items`) sobe na primeira vez que uma tarefa pede as ferramentas dele ou que a fonte é
  consultada, e para depois de 10 minutos sem uso.
- **Quedas:** se o processo cai, o daemon o abre de novo depois de 1 s, dobrando a espera a cada queda
  (até 30 s). Na terceira queda em 60 s, ele desiste: o plugin fica **Caiu** até você desligar e ligar de
  novo. Um plugin que não consegue nem iniciar (não responde ao `initialize` em 10 s, por exemplo) fica
  **Caiu** na hora.
- **Desligar, manifesto alterado e daemon saindo** encerram o processo: o daemon pede `shutdown`, espera
  2 s e encerra tudo o que estiver no sandbox. Nenhum processo de plugin fica rodando sem o daemon.

### Estados de execução

A seção Plugins mostra, para cada plugin ligado:

| Estado | Quando |
| ------ | ------ |
| Não iniciado | Ainda não subiu (sob demanda, sem nenhuma chamada). |
| Iniciando | Abrindo o processo, esperando o `initialize`, ou esperando para reiniciar depois de uma queda. |
| Rodando | O processo está de pé e respondeu ao `initialize`. |
| Bloqueado | Não pode rodar aqui, com o motivo: sem sandbox (o bubblewrap não está instalado, ou o teste real dele falhou) ou com o interpretador fora do sandbox. Nada foi executado. |
| Caiu | Não iniciou ou caiu vezes demais, com o motivo. Desligue e ligue para tentar de novo. |
| Parado | Ficou ocioso (sob demanda) ou caiu sendo sob demanda; volta na próxima chamada. |

A seção também mostra o estado do sandbox: a ferramenta e a versão (no Linux, o bubblewrap, que
[`AV_BWRAP_BIN`](../referencia/ambiente.md) troca) ou por que ele está indisponível. No Windows os plugins rodam no
daemon dentro do WSL2, com o mesmo bubblewrap ([Segurança](../conceitos/seguranca.md#sandbox-dos-plugins)).

## Eventos

Um plugin com `contributes.events` recebe as mudanças das tarefas (criada, mudou de estado, apagada) do
[feed durável](automacao.md), em ordem. O daemon guarda até onde cada plugin confirmou: um plugin parado,
desligado ou com o daemon fora do ar recebe, quando volta, o que aconteceu no meio (dentro da retenção do
feed). Ligado pela primeira vez, ele começa do que acontecer dali em diante.

## Ferramentas para os agents

Um plugin com `contributes.tools` oferece ferramentas às tarefas de um preset que o lista (campo
`plugin_tools` do preset; no app, a seção **Plugins** do diálogo de presets mostra os plugins ligados que
oferecem ferramentas). Os agents
dessas tarefas veem as ferramentas como `<id do plugin>__<ferramenta>`, pelo mesmo MCP do daemon que leva as
ferramentas de orquestração. As outras tarefas não as veem nem conseguem chamá-las.

## Fonte de work items

Um plugin com `contributes.work_items` vira mais uma fonte de work items, ao lado do GitHub e do Azure
DevOps, para todo projeto cadastrado: ver [Fonte por plugin](integracoes/fonte-por-plugin.md).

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
