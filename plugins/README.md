# Plugins oficiais

O catálogo inclui o [My TODO](todo/README.md). GitHub, Azure DevOps, ai-memory e Code Index não ficam aqui: são [compilados com o app](../crates/official-plugins). Em `catalog.json`, `retired` guarda os resumos dos pacotes que saíram do catálogo. Cada futuro plugin oficial fica em uma pasta com o mesmo nome do seu `id`. A pasta contém `plugin.toml`, os arquivos necessários para execução e `package.toml`. Para gerar modelos locais nas três linguagens, use `av plugin new` (ver [guia de autoria](../docs/guias/escrever-um-plugin.md)).

O manifesto define nome, versão, descrição e API. Para distribuição use versão independente no formato `x.y.z`. O arquivo de empacotamento define os arquivos permitidos e os metadados adicionais. Um exemplo de formato para um interpretador do sistema é

```toml
category = "productivity"
runtime = "python"
license = "MIT"
tags = ["organization"]
files = ["plugin.toml", "main.py", "av_plugin_sdk.py"]
executables = []
```

Liste também o esquema de configuração se houver. Para binários, inclua o caminho em `files` e em `executables`. Revise cada arquivo antes de distribuí-lo. Arquivos ocultos, links, travessia de diretórios e `data/` são recusados. Use apenas arquivos que possam ser distribuídos publicamente. Nenhum segredo deve entrar no pacote.

## Gerar e conferir

Na raiz, com Python 3.11 ou mais recente, rode

```sh
python3 scripts/plugin-catalog.py
python3 scripts/plugin-catalog.py --check --output target/plugin-packages
```

O primeiro comando iguala as cópias do SDK que os plugins levam (`av-plugin-sdk.ts`, `av_plugin_sdk.py`) à fonte em `crates/plugin-sdk` e gera `plugins/catalog.json`. Versione o resultado no mesmo commit das alterações. O segundo confere as cópias e o catálogo e grava os arquivos `av-plugin-<id>-<versão>.tar.gz`. O CI confere e empacota, sem publicar releases.

O build do daemon verifica o SHA-256 dos arquivos e os inclui no executável. A instalação oficial usa essa cópia local, funciona sem rede e exige aprovação independente para executar. Uma alteração no catálogo requer recompilar o daemon. A instalação por pasta ou arquivo continua disponível pela CLI. Veja o [guia de plugins](../docs/guias/plugins.md).
