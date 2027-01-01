---
id: escrever-plugin
title: Escrever um plugin
title_en: Writing a plugin
category: extensions
order: 40
icon: Blocks
keywords: [sdk]
---

# Escrever um plugin

Do zero até um plugin ligado no daemon, com a CLI `av`. O que um plugin é, como ele é aprovado e quando roda
está em [Plugins](plugins.md); o manifesto e o protocolo, campo a campo, em
[Plugins: manifesto e protocolo](../referencia/plugins.md).

## Pedir a um agent

Numa conversa do agent-vision ou no terminal, peça: **"Crie um plugin do agent-vision que mostra os PRs parados há mais de
três dias"**. Com a CLI [ligada](conexoes.md#a-skill-agent-vision), o agent segue os passos desta página: gera a pasta, escreve o
código, confere e instala. Precisa do `av` e da autonomia total, porque a tarefa só leitura não roda comandos.

O plugin chega **desligado**. Numa conversa do agent-vision, aparece um cartão com o que ele pede, **Ver o código** e **Revisar e
ligar**; quem vem do terminal liga em **Configurações → Plugins**. Dentro de uma tarefa, o `av plugin enable` recusa: ligar é só seu. No Windows ele roda sem sandbox, com o
mesmo acesso que você: leia o código antes. Se o agent não reconhecer o pedido, cite a skill `agent-vision-plugin`.

## 1. Gerar a pasta

```sh
av plugin new meu-plugin --lang rust --contributes events,tools,work-items
```

`--lang` é `rust` (padrão), `ts` ou `python` ([abaixo](#typescript-e-python)). `--contributes` escolhe o que o plugin oferece (`events`: recebe as mudanças das tarefas; `tools`: ferramentas
para os agents; `work-items`: uma fonte de work items; `screen`: uma [tela própria](#fazer-uma-tela), que inclui `tools`). O comando cria `meu-plugin/` na pasta atual (ou em
`--dir`) com:

| Arquivo | O quê |
| ------- | ----- |
| `plugin.toml` | O manifesto: id, comando, o que ele oferece e as permissões que pede. |
| `settings.schema.json` | O esquema das configurações, com um campo de exemplo. |
| `src/main.rs` | Os manipuladores, sobre o SDK, só com o que você escolheu em `--contributes`. |
| `sdk/` | Uma cópia do SDK em Rust (`av-plugin-sdk`, da mesma versão da CLI): o plugin compila sem o repositório do agent-vision. |
| `bin/plugin` | O programa que o daemon executa. Até compilar, é um script que só avisa. |
| `README.md` | Os comandos deste guia, para quem pegar a pasta. |

O resultado já passa no `av plugin validate`. Com ferramentas, o modelo pede o escopo `tasks:read`, porque a
ferramenta de exemplo `contar_tarefas` chama a API pela ponte; tire o que não usar.

## 2. Escrever os manipuladores

O SDK fala o protocolo (JSON-RPC por linha na entrada e na saída padrão) e chama os métodos do trait `Plugin`,
um por pedido do daemon, todos com padrão: implemente só os do que o manifesto declara.

| Método | Pedido | Com |
| ------ | ------ | --- |
| `initialize` | `initialize` | sempre |
| `changes` | `changes` (lote do feed; `Ok` confirma, erro repete o lote) | `events` |
| `tools`, `call_tool` | `tools/list`, `tools/call` | `tools` |
| `list_work_items`, `get_work_item`, `comment_work_item`, `work_item_states`, `set_work_item_state` | `work_items/*` | `work_items` |
| `config_changed`, `shutdown` | a notificação e o pedido de mesmo nome | sempre |

O `Context` de cada chamada faz o resto: `ctx.get("/api/tasks")` (e `post`, `put`, `delete`, `api`) chama a
API do daemon com a identidade do plugin, `ctx.info(...)` (e `warn`, `error`, `debug`) escreve no log dele, e
`ctx.config()` devolve a configuração atual.

O que vale para qualquer plugin, em qualquer linguagem:

- **A saída padrão é do protocolo.** Nada de imprimir nela: use o log do SDK ou a saída de erro, que também vai
  para o log do plugin.
- **O plugin roda no sandbox.** Ele lê a própria pasta, grava só em `data/` (que também é o `HOME` e o diretório
  de trabalho), não vê o seu `HOME` nem a pasta do agent-vision, e fica sem rede enquanto o manifesto não pedir
  `network = true`. Ver [Segurança](../conceitos/seguranca.md#sandbox-dos-plugins).
- **O interpretador precisa estar no sistema ou na pasta do plugin.** Um binário compilado em `bin/` sempre
  serve; um `node` ou `python3` instalado pelo nvm, pyenv ou asdf (no `HOME`) não. O `av plugin validate` avisa e
  diz a saída. No Windows, sem sandbox, serve qualquer `.exe` instalado.
- **A API só alcança os escopos aprovados.** Peça em `permissions.scopes` só o que o plugin usa; fora deles a
  ponte responde `403`. Com `tasks:write`, ele cria tarefas, e a tela avisa que pode executar código.
- **Nada de segredo na configuração:** o esquema recusa campo secreto. Declare os [segredos](../referencia/plugins.md#segredos) de que o plugin precisa: o usuário os preenche na tela, e cada um chega só a ele, em `AV_PLUGIN_<name>`. Nunca os inclua em respostas ou logs.

### TypeScript e Python

```sh
av plugin new meu-plugin --lang ts --contributes tools
av plugin new meu-plugin --lang python --contributes events
```

O SDK dessas linguagens é **um arquivo só, sem dependências**, copiado para dentro do plugin (`av-plugin-sdk.ts`
ou `av_plugin_sdk.py`, ao lado do `main.ts` ou `main.py`): no sandbox não há rede nem `node_modules` ou `pip` de
fora da pasta do plugin. Os métodos são os mesmos da tabela acima, com o nome de cada linguagem (`callTool`,
`listWorkItems`... no TypeScript; `call_tool`, `list_work_items`... no Python), e o `ctx` também (`ctx.get`,
`ctx.info`, `ctx.config`). No TypeScript cada pedido é uma promessa; no Python, uma thread.

O `command` gerado usa o interpretador **do sistema**, o primeiro `node` ou `python3` do `PATH` numa pasta do
sistema (senão `/usr/bin/...`), e o script como `../main.ts` (dentro do sandbox o diretório de trabalho é `data/`,
dentro da pasta do plugin). O TypeScript roda direto no `node` 22.18 ou mais novo, que tira os tipos sem
compilar; o `tsconfig.json` é só para o editor. A regra do interpretador não muda: um `node` do nvm ou um
`python3` do pyenv ficam fora do sandbox, e o `av plugin validate` diz a saída (instalar o do sistema, pelo
gerenciador de pacotes, ou empacotar um binário em `bin/` e apontar o `command` para ele). Não há o que compilar:
pule o passo 3 até o `validate`.

### Fazer uma tela

```sh
av plugin new minha-tela --lang ts --contributes screen
```

O modelo cria `ui/tela.html`, com um campo, botões e uma lista, e a declara em `actions`. Depois de
[ligar o plugin](#4-desenvolver-com-o-daemon), ela abre pelo botão dele na faixa de ferramentas.

O app entrega à tela os componentes do [ui-sdk](https://ui-sdk.dev), o tema escolhido pelo usuário e a ponte `av`. Você não instala
nem compila nada: basta esta linha no `<head>`, que o modelo já tem.

```html
<meta name="agent-vision-ui" content="1" />
```

Escreva as tags `ui-*` em volta dos elementos nativos e chame as ferramentas do plugin com `av.call`:

```html
<ui-field>
  <ui-field-label>Texto</ui-field-label>
  <ui-input><input id="texto" /></ui-input>
</ui-field>
<ui-button id="apagar"><button>Apagar</button></ui-button>

<script>
  document.getElementById("apagar").addEventListener("action", async () => {
    const certeza = await av.confirm({ title: "Apagar o texto?", action: "Apagar", danger: true });
    if (!certeza) return;
    try {
      await av.call("apagar", { texto: document.getElementById("texto").value });
      av.toast("Texto apagado");
    } catch (erro) {
      av.toast(erro.message, { error: true });
    }
  });
</script>
```

- **O HTML é um arquivo só**, com script e estilo dentro: a tela roda isolada e sem rede.
- **O botão espera sozinho:** passe a promessa a `event.detail.waitUntil(...)`, e ele ignora cliques até ela terminar.
- **Cores e espaços** vêm das variáveis do tema, como `var(--ui-border)`. Assim a tela acompanha o modo claro, o escuro e os outros temas.
- **Uma ferramenta que só a tela usa** leva `_meta: { ui: { visibility: ["app"] } }`, e os agents não a veem.

A lista de componentes e tudo o que a ponte `av` faz estão na [referência](../referencia/extensoes.md#kit-de-interface). Para uma
tela simples, os [blocos prontos](../referencia/extensoes.md#blocos-interativos) dispensam o HTML.

## 3. Compilar e testar sem o daemon

```sh
cd meu-plugin
cargo build --release
cp target/release/plugin bin/plugin
av plugin validate .
av plugin check --run .
```

O `validate` confere o manifesto, o esquema e o interpretador sem executar nada. O `check --run` abre o plugin
**no sandbox de verdade**, numa cópia temporária da pasta, e faz `initialize`, `tools/list` (se ele oferece
ferramentas) e `shutdown`, mostrando cada passo, o log e a saída de erro. Ali não há daemon: um pedido `api`
recebe erro (`-32003`) e aparece no relatório.

## 4. Desenvolver com o daemon

```sh
av plugin dev .
```

O `dev` copia a pasta para a pasta dos plugins do daemon (sem seguir links, sem `.git`, sem `target/` e sem a
`data/` da origem; a `data/` instalada fica), reinicia o plugin e segue o log. A cada arquivo salvo, repete:
recompile para o `bin/plugin` mudar e o `dev` recopia. Ele **não liga** o plugin: na primeira vez, aprove as
permissões noutro terminal.

```sh
av plugin enable meu-plugin
```

O `enable` mostra a rede, cada escopo com a descrição, a autonomia máxima, o comando e o que o plugin oferece, e
pergunta. Mudanças no código exigem nova aprovação se o plugin tem rede, escopos ou extensões.
Para recarregar sem cliques durante o desenvolvimento, use uma instalação separada sem esses privilégios.
O `av plugin ls` mostra o SHA-256 do conteúdo e se ele mudou desde a aprovação.


Com o plugin ligado, `av plugin logs meu-plugin -f` segue o log, `av plugin restart meu-plugin` reinicia e
`av plugin config set meu-plugin prefixo=">> "` muda a configuração (o plugin recebe `config_changed`). Para as
ferramentas chegarem a um agent, ponha o plugin no preset (campo `plugin_tools`; no app, seção **Plugins** do
diálogo de presets).

## 5. Distribuir e instalar

Um plugin é a pasta. Para levar a outra máquina, empacote-a:

```sh
tar czf meu-plugin.tar.gz meu-plugin
av plugin install meu-plugin.tar.gz
```

O `install` aceita a pasta ou o `.tar.gz` (com o `plugin.toml` no topo ou numa única pasta do topo). O arquivo
é recusado inteiro se tiver link, caminho absoluto ou `..`. Ele valida, mostra o que o plugin pede e **nunca
liga**. Sobre um plugin já instalado, mostra o que mudou no manifesto, pergunta, e preserva a `data/` e a
configuração; se ele estava ligado, reinicia.

`av plugin rm meu-plugin` desliga e apaga a pasta inteira, com a `data/` (pergunta antes; não dá para desfazer).
A configuração guardada no banco fica e volta se o plugin voltar.

## Reconhecer a fala do ditado

Um plugin com a capacidade `speech` acrescenta modelos ao [ditado](app/tarefa.md#escolher-o-modelo). O mais simples recebe a gravação pronta e
devolve o texto. Este usa a API de transcrição da OpenAI, e serve a outra com o mesmo formato. Gere a pasta com
`av plugin new transcricao --lang python`, apague o `settings.schema.json` e troque os dois arquivos.

`plugin.toml`:

```toml
id = "transcricao"
name = "Transcrição"
version = "0.1.0"
api = 1
command = ["/usr/bin/python3", "../main.py"]

[provides]
label = "OpenAI"
capabilities = ["speech"]

[provides.speech]
models = [{ id = "gpt-transcribe", label = "GPT Transcribe" }]

[[secrets]]
name = "OPENAI_API_KEY"
label = "Chave da API da OpenAI"
url = "https://platform.openai.com/api-keys"

[[http]]
host = "api.openai.com"
secret = "OPENAI_API_KEY"
```

`main.py`:

```python
"""Transcreve o ditado do agent-vision com a API de áudio da OpenAI, ou outra com o mesmo formato."""

import json

from av_plugin_sdk import Plugin, PluginError, run

URL = "https://api.openai.com/v1/audio/transcriptions"


class Transcricao(Plugin):
    def extension(self, ctx, method, params):
        if method != "speech/finish":
            return NotImplemented
        form = {
            "model": params["model"],
            "file": {"$file": params["file"], "name": "ditado.wav", "type": "audio/wav"},
            "keywords[]": [word for word in params["words"] if not set("<>") & set(word)],
        }
        if params["language"]:
            form["languages[]"] = [params["language"]]
        reply = ctx.http("POST", URL, form=form)
        if reply["status"] != 200:
            raise PluginError("o serviço respondeu %s" % reply["status"])
        return {"text": json.loads(reply["text"])["text"]}


if __name__ == "__main__":
    run(Transcricao())
```

1. Instale e ligue: `av plugin install ./transcricao` e `av plugin enable transcricao`.
2. Em **Configurações → Extensões → Plugins**, cole a chave no cartão do plugin. O daemon a põe em cada pedido a `api.openai.com`.

3. Escolha **OpenAI · GPT Transcribe** em **Configurações → Conversa → Voz → Modelo do ditado**.

Para um servidor no seu computador, tire `[[secrets]]` e `[[http]]`, troque `URL` por `http://127.0.0.1:<porta>/...` e libere `http://127.0.0.1:<porta>` em
[Acessos e extensões](../referencia/extensoes.md#chamadas-com-credencial).

Para mostrar o texto durante a fala, declare `streaming = true` e atenda também `speech/start`, `speech/audio` e `speech/cancel`. Os campos e os limites estão
em [Fala](../referencia/provedores.md#fala).

## Extensões dos três SDKs

Para atualizar um plugin gerado antes dessas capacidades, atualize a cópia local do SDK. Gere outro plugin em uma pasta temporária e compare os arquivos do SDK com os seus.

Os SDKs atuais negociam o protocolo 1.1. O método `notify` trata eventos e agenda antes de confirmar o pedido. Para sinalizar falha em Rust, trate o método em `extension` e retorne `Some(Err(...))`. Em Python ou TypeScript, lance uma exceção. Grave o `delivery_id` junto ao efeito da operação para tolerar repetições. Veja [entrega e recuperação](../referencia/extensoes.md#entrega-e-recuperação) e [blocos interativos](../referencia/extensoes.md#blocos-interativos).

O manipulador opcional `extension(ctx, method, params)` recebe os parâmetros completos dos pedidos, inclusive `tools/call.context`, `work_items/list.cursor`, `work_items/create`, `work_items/update`, `hook`, `ui/action` e `ui/render`. Veja os [formatos de resposta](../referencia/extensoes.md). O método `initialize` continua próprio. Para deixar o SDK usar o manipulador original, devolva `None` em Rust, `undefined` em TypeScript ou `NotImplemented` em Python.

| Operação | Rust | TypeScript | Python |
| --- | --- | --- | --- |
| Responder ao pedido | `Some(Ok(json!(...)))` | objeto ou promessa | dicionário |
| Receber `event` e `schedule` | `notify` | `notify` | `notify` |
| Consultar referência por nome | `ctx.credential(name)` | `ctx.credential(name)` | `ctx.credential(name)` |
| Ler arquivo autorizado | `ctx.read_file(project_id, path)` | `await ctx.readFile(projectId, path)` | `ctx.read_file(project_id, path)` |
| Avisar de um evento que [dispara bots](../referencia/plugins.md#triggersfire) | `ctx.fire(&Fire { .. })` | `await ctx.fire({ trigger, key, title })` | `ctx.fire(trigger, key, title)` |
| Dizer se a ferramenta [só consulta](../referencia/plugins.md#toolslist-e-toolscall) | `Tool::new(..).read_only(true)` | `tool(name, description, schema, true)` | `tool(..., read_only=True)` |
| GET mediado | `ctx.https_get(url)` | `await ctx.httpsGet(url)` | `ctx.https_get(url)` |

No Linux, rode `cargo build --locked -p av` e `python3 scripts/plugins-e2e.py` na raiz do repositório. O teste usa um daemon temporário e gera um plugin real em cada linguagem. Requer bubblewrap, Node 22.18+, Python 3 e as dependências Rust no cache do Cargo.
