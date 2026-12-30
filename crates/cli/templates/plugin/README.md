# {{name}}

Plugin `{{id}}` do agent-vision, gerado pelo `av plugin new`. Na documentação do agent-vision, o guia é
*Escrever um plugin* (`docs/guias/escrever-um-plugin.md`), e o manifesto e o protocolo, campo a campo, estão em
*Plugins: manifesto e protocolo* (`docs/referencia/plugins.md`).

## O que tem aqui

- `plugin.toml`: o manifesto (o que o plugin oferece e as permissões que pede).
- `settings.schema.json`: o esquema das configurações (o formulário do app e o `av plugin config`).
<!-- {{#screen}} -->
- `ui/tela.html`: a tela do plugin, com os componentes do ui-sdk e a ponte `av`, que o app entrega (a lista está em
  *Kit de interface*, em `docs/referencia/extensoes.md`).
<!-- {{/screen}} -->
<!-- {{#rust}} -->
- `src/main.rs`: os manipuladores, sobre o SDK em Rust.
- `sdk/`: uma cópia do `av-plugin-sdk` (o protocolo JSON-RPC), para compilar sem o repositório do agent-vision.
- `bin/plugin`: o programa que o daemon executa. Até você compilar, é um script que só avisa.
<!-- {{/rust}} -->
<!-- {{#ts}} -->
- `main.ts`: os manipuladores. Roda direto no `node` do sistema ({{interpreter}}, 22.18 ou mais novo), sem compilar.
- `av-plugin-sdk.ts`: o SDK (o protocolo JSON-RPC), um arquivo só e sem dependências.
- `package.json` (`"type": "module"`, sem dependências) e `tsconfig.json` (só para o editor conferir os tipos).
<!-- {{/ts}} -->
<!-- {{#python}} -->
- `main.py`: os manipuladores, no `python3` do sistema ({{interpreter}}).
- `av_plugin_sdk.py`: o SDK (o protocolo JSON-RPC), um arquivo só e só com a biblioteca padrão.
<!-- {{/python}} -->

O plugin roda **no sandbox**: lê a própria pasta, grava só em `data/` (que também é o `HOME` e o diretório de
trabalho), não vê o seu `HOME` e fica sem rede enquanto o manifesto não pedir. A saída padrão é do protocolo:
para registrar algo, use o log do SDK (ou a saída de erro).

## Compilar
<!-- {{#rust}} -->

```sh
cargo build --release
cp target/release/plugin bin/plugin
```
<!-- {{/rust}} -->
<!-- {{^rust}} -->

Não há o que compilar. O `command` do manifesto usa o interpretador do sistema achado ao gerar
(`{{interpreter}}`): o sandbox só monta as pastas do sistema e a pasta do plugin, então um interpretador do nvm,
pyenv ou asdf (no `HOME`) não serve. Sem um do sistema, instale pelo gerenciador de pacotes ou empacote um binário
em `bin/` e aponte o `command` para ele. Dentro do sandbox não há rede nem pacotes de fora da pasta: o SDK não tem
dependências, e o que o plugin usar precisa estar na pasta dele.
<!-- {{/rust}} -->

## Testar

```sh
av plugin validate .       # o manifesto, o esquema e o interpretador, sem executar nada
av plugin check --run .    # abre no sandbox: initialize, tools/list e shutdown
av plugin dev .            # copia para a pasta dos plugins, reinicia e segue o log a cada mudança
av plugin enable {{id}}    # mostra as permissões e pede para ligar (o dev não liga sozinho)
```

Para instalar de vez, `av plugin install .` (ou um `.tar.gz` desta pasta).
