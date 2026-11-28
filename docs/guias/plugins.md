# Plugins

Um plugin é um programa de terceiros que conversa com o daemon: recebe as mudanças das tarefas, oferece
ferramentas aos agents e chama a API com as permissões que o usuário aprovou. A decisão de arquitetura está
em [0011](../contribuir/decisoes/0011-plugins-fora-do-processo-e-identidades.md).

> **Nesta versão o plugin ainda não é executado.** O daemon lê os manifestos, mostra os plugins em
> **Configurações → Plugins** e guarda a aprovação e a configuração de cada um. A execução (em sandbox) vem
> numa versão seguinte; até lá, um plugin ligado fica com o estado de execução "não iniciado".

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
remover, apague-a (a configuração guardada no banco fica, e volta se a pasta voltar).

## O manifesto

```toml
id = "workflow"
name = "Gerenciador de workflow"
version = "0.1.0"
api = 1
description = "Move as tarefas pelo quadro do Azure DevOps."
command = ["bin/plugin", "--stdio"]

[contributes]
events = true
tools = true
settings = "settings.schema.json"

[permissions]
network = false
scopes = ["tasks:read", "tasks:write", "events:read"]
max_autonomy = "edit"
```

A leitura é estrita: um campo que o daemon não conhece invalida o manifesto.

| Campo | Obrigatório | Regra |
| ----- | ----------- | ----- |
| `id` | sim | `^[a-z][a-z0-9-]{1,31}$`, igual ao nome da pasta. |
| `name` | sim | Até 80 caracteres, sem caracteres de controle. |
| `version` | sim | Até 32 caracteres entre letras, números, `.`, `+` e `-`. |
| `api` | sim | Versão do protocolo entre daemon e plugin. Hoje só `1`. |
| `description` | não | Até 300 caracteres. |
| `command` | sim | Programa e argumentos (até 32 itens). O programa é um caminho relativo **dentro** da pasta do plugin (sem `..`; seguindo os links simbólicos, continua dentro dela) ou um caminho absoluto, sem `..`, de um arquivo que existe. |
| `contributes.events` | não | Recebe as mudanças das tarefas. |
| `contributes.tools` | não | Oferece ferramentas MCP aos agents. |
| `contributes.settings` | não | Arquivo do esquema das configurações, dentro da pasta (ver abaixo). |
| `permissions.network` | não | Rede ligada ou desligada (padrão desligada). Não existe lista de domínios: o sandbox não teria como aplicar. |
| `permissions.scopes` | não | Escopos da API que o plugin usa (tabela abaixo). Escopo desconhecido invalida o manifesto. |
| `permissions.max_autonomy` | não | `read_only`, `edit` ou `full`: teto da autonomia das tarefas que o plugin cria. Só vale com `tasks:write` (padrão `read_only`); sem ele, é erro. |

O `plugin.toml` tem até 64 KiB e não pode ser link simbólico.

### Escopos

| Escopo | O que permite |
| ------ | ------------- |
| `tasks:read` | Ler tarefas, eventos e conversas. |
| `tasks:write` | Criar tarefas, mandar mensagens, cancelar e reenviar. **Pode executar código**: o agent que o plugin dispara roda fora do sandbox, com a autonomia até `max_autonomy`. |
| `tasks:delete` | Apagar tarefas. |
| `worktrees:write` | Fazer merge e descartar as worktrees das tarefas. |
| `projects:read` | Ler os projetos cadastrados. |
| `projects:write` | Cadastrar, editar e remover projetos. |
| `presets:read` | Ler presets e modelos de tarefa. |
| `presets:write` | Criar, editar e apagar presets e modelos. |
| `events:read` | Seguir o feed de mudanças das tarefas. |
| `work_items:read` | Ler os work items das integrações. |
| `work_items:write` | Comentar e mudar work items. |
| `stats:read` | Ler uso, custo e estatísticas. |

### Esquema das configurações

O arquivo de `contributes.settings` é JSON (até 64 KiB) num formato fechado, não JSON Schema:

```json
{
  "fields": [
    { "key": "board", "label": "Quadro", "type": "select",
      "options": [{ "value": "dev", "label": "Desenvolvimento" }, { "value": "ops", "label": "Operação" }],
      "default": "dev" },
    { "key": "limit", "label": "Tarefas por vez", "type": "number", "default": 2,
      "description": "Quantas tarefas o plugin cria em paralelo." },
    { "key": "dry_run", "label": "Só simular", "type": "boolean", "default": false },
    { "key": "prefix", "label": "Prefixo do título", "type": "text" }
  ]
}
```

- `key`: `^[a-z][a-z0-9_]{0,63}$`, sem repetir. `label` até 80 caracteres, `description` até 300.
- `type`: `text` (até 4096 caracteres), `number`, `boolean` ou `select` (com 1 a 50 `options`; só ele as aceita).
- `default`: opcional, do tipo do campo.
- **Campo secreto é recusado** (`"secret": true`, `"type": "password"` e afins): a configuração fica no
  banco em texto claro e aparece na tela. Plugin que precisa de credencial usa o login de uma CLI, como as
  integrações do daemon.

## Estados

| Estado | Quando |
| ------ | ------ |
| Inválido | O manifesto ou o esquema tem erro; a tela mostra a mensagem. Não dá para ligar. |
| Desligado | Padrão de um plugin novo, ou desligado por você. |
| Ligado | Você aprovou as permissões e o manifesto continua pedindo as mesmas. |
| Precisa de aprovação | Estava ligado, mas o manifesto mudou `command`, `network`, `scopes` ou `max_autonomy` desde a aprovação. A tela mostra o que mudou. Mudar só a `version` não pede aprovação. |

## Aprovação

Ligar abre um diálogo com o que o plugin pede: rede, cada escopo com a descrição, a autonomia máxima e, com
`tasks:write`, o aviso de que ele **pode executar código** por meio de agents; e o comando que será
executado. Plugins rodam em sandbox e não abrem sem ele ([Segurança](../conceitos/seguranca.md)).

O pedido de ligar leva de volta as permissões que o diálogo mostrou. Se o manifesto mudou entre abrir o
diálogo e confirmar, o daemon recusa (`409`) e a tela relê. Ligar cria a pasta `data` do plugin com modo
`0700`; desligar não apaga nada.

## Configuração e logs

Plugins com esquema mostram um formulário gerado dele. Os valores são conferidos contra o esquema no daemon e
guardados com o estado (tabela `settings`, chave `plugin:<id>`; ver
[Armazenamento](../conceitos/armazenamento.md)). A área de logs fica vazia nesta versão.

As rotas estão em [API REST](../referencia/api-rest.md#plugins).
