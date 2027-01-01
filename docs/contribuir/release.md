# Release

## Preparar no último PR

Quando a próxima versão estiver definida, atualize-a na branch da última funcionalidade, antes
do merge. Assim o mesmo CI valida o código e a versão. Por exemplo, para a versão 0.18.0:

```sh
python3 scripts/release-version.py 0.18.0
git diff -- Cargo.toml Cargo.lock app/package.json app/src-tauri/tauri.conf.json
git add Cargo.toml Cargo.lock app/package.json app/src-tauri/tauri.conf.json
git commit -m 'chore: versão 0.18.0'
```

O script usa Python 3.11 ou posterior. Sem argumentos apenas confere as versões, como no CI.
Com uma versão maior, altera o workspace, seus pacotes no lockfile, o app e o Tauri.
As versões dos plugins são independentes. Um PR só para a versão custa mais uma rodada de CI antes de a release começar.

## Publicar

**O merge publica.** Quando um push na `master` muda o `Cargo.lock` e a versão ainda não tem tag, o `release.yml` começa
sozinho, junto com o CI. Não faça o merge de uma versão nova antes de querer publicá-la.

Se a execução falhar, use **Re-run failed jobs** nela. Se a correção exigir outro commit, dispare à mão na `master`,
porque um push que não mexe no `Cargo.lock` não publica:

```sh
gh workflow run release.yml --ref master -f publish_tag=v0.18.0
```

Pelo site, é **Actions → Release → Run workflow**, com a tag em `publish_tag`.

O workflow usa o commit selecionado na partida. A compilação pode começar enquanto o CI
daquele commit roda. A tag só é criada após as verificações. Se já existir, deve apontar
para o mesmo commit. Uma release publicada nunca é sobrescrita.

Também continua disponível o disparo pelo envio da tag no commit de merge da `master`:

```sh
git tag v0.18.0 <sha-do-merge>
git push origin v0.18.0
```

Uma tag com sufixo, como as do [canal beta](#canal-beta), não dispara a release.

Escolha um único disparo por versão.

## Notas da versão

O GitHub monta as notas com os PRs mesclados desde a última versão estável, agrupados por `.github/release.yml` conforme as
[labels de cada PR](testes.md#labels-do-pr). Manutenção (`type: maintenance`) fica de fora, a não ser que quebre compatibilidade.
Se um `refactor` ou `chore` muda algo para quem usa, dê ao PR um título `feat:` ou `fix:`, ou marque a quebra com `!`.

Para ver as notas antes de publicar:

```sh
gh api repos/pedroluizmossi/agent-vision/releases/generate-notes \
  -f tag_name=v0.99.0 -f target_commitish=master -f previous_tag_name=v0.43.0 --jq .body
```

## Cache

Sem o cache Rust, o app do Windows compila em 15 minutos, em vez de 5. Três regras o mantêm pronto:

- **Só a `master` grava.** PRs e tags restauram sem acumular cópias. As entradas separam CLI e desktop por alvo.
- **Uma dependência nova o renova.** Um push na `master` que muda o `Cargo.lock` sem versão nova roda um [ensaio](#ensaio).
- **O substituído sai.** O repositório tem 10 GB, e acima disso o GitHub apaga o que está há mais tempo sem uso, a começar pelo da
  release. Depois do CI, do CodeQL e da release na `master`, o `cache.yml` roda `scripts/prune-caches.py`, que deixa só o mais novo
  de cada. Para ver o que sairia: `python3 scripts/prune-caches.py --dry-run`.

## Ensaio

Deixe `publish_tag` vazio para ensaiar em qualquer branch, inclusive antes do merge:

```sh
gh workflow run release.yml --ref minha-branch
```

O ensaio gera e confere os mesmos pacotes, sem criar tag, consultar o CI ou publicar.
Os quatro artefatos da execução ficam disponíveis por sete dias.

## Canal beta

Para testar uma mudança no app instalado sem fazer uma release. Para Linux e Windows x86_64, com o AppImage, o
`-setup.exe` e a `av`. O workflow não roda testes nem espera o CI, e só publica com os pacotes dos dois sistemas prontos.

### Publicar um beta

```sh
gh workflow run beta.yml --ref minha-branch
gh run watch "$(gh run list --workflow beta.yml --limit 1 --json databaseId --jq '.[0].databaseId')"
```

A branch precisa já ter o `beta.yml`: numa antiga, traga a `master` antes. Não há commit de versão. O workflow escolhe
`X.Y.Z-beta.N`, em que `N` é o número da execução:

| Versão no código | Última estável | Beta |
| --- | --- | --- |
| 0.34.1 | 0.34.1 | `0.34.2-beta.N` |
| 0.35.0 (ainda não publicada) | 0.34.1 | `0.35.0-beta.N` |
| 0.33.0 (branch antiga) | 0.34.1 | `0.34.2-beta.N` |

Cada beta é uma pré-release `vX.Y.Z-beta.N`. Ficam os cinco últimos; os outros são apagados com a tag. O canal é a pré-release de
tag `beta`, que guarda só o `latest.json` da maior versão publicada, estável ou beta. Se o canal já oferece uma versão maior que a
sua (um `0.35.0-beta.3` quando você publica `0.34.2-beta.4`), a execução avisa, e o seu beta só se instala pela página dele.

Se a publicação falhar com "Resource not accessible by integration", a branch muda arquivos de `.github/workflows`, e o token do
workflow não pode criar uma tag ali. Tire essa mudança da branch ou leve-a antes à `master`.

### Seguir o canal

Escolha **Beta** em **Configurações → Sistema → Atualizações**, ou rode `av update --channel beta`. Os detalhes estão em
[Canal de atualização](../guias/app/atualizar.md#canal-de-atualização).

Até a 0.35.0 não há essa escolha: o endereço do canal vai em
[`AV_UPDATE_URL`](../referencia/ambiente.md#endereço-armazenamento-e-segurança), no ambiente do app, do daemon separado e da `av`:

```
https://github.com/pedroluizmossi/agent-vision/releases/download/beta/latest.json
```

Quem já usa a variável pode tirá-la depois de atualizar e escolher o canal na tela: enquanto ela existir, a escolha fica travada.

O app até a 0.34.1 não reconhece um número de beta: nele, o primeiro AppImage se baixa à mão da página da pré-release. A `av` já
reconhece.

### Sair do canal

Escolha **Estável** no mesmo lugar, ou rode `av update --channel stable`. Você continua no beta até sair uma estável maior que ele.
Para voltar na hora, instale por cima o AppImage ou o `-setup.exe`, e a `av`, da
[última estável](https://github.com/pedroluizmossi/agent-vision/releases/latest) e, se ela não abrir o banco que o beta mudou,
restaure a cópia.

## Restaurar o banco

O daemon [copia o banco](../conceitos/armazenamento.md#cópia-antes-de-trocar-de-versão) antes de abri-lo em outra versão. Voltar a
uma cópia perde o que foi feito depois dela.

1. Feche o app e pare o daemon (`av daemon stop`).
2. Guarde o banco atual, com os arquivos `-wal` e `-shm`: se eles ficarem, o SQLite os aplica sobre a cópia e a estraga.

   ```sh
   cd ~/.local/share/agent-vision
   ls agent-vision.db.copies
   mkdir -p banco-trocado
   for f in agent-vision.db agent-vision.db-wal agent-vision.db-shm; do [ ! -e "$f" ] || mv "$f" banco-trocado/; done
   ```

3. Ponha a cópia no lugar: `cp -p agent-vision.db.copies/0.34.2_20261228T170501123Z.db agent-vision.db`.
4. Abra com a versão que está no nome da cópia. Uma mais nova migraria o banco de novo.

## O que o workflow confere

1. O número da versão precisa coincidir nos manifestos, no lockfile e, se informada, na tag.
2. Quatro jobs compilam em paralelo. O Tauri inclui o daemon e roda o build do frontend.
   A CLI usa `cargo build --release --locked -p av` e inclui o README. No Linux o build
   usa Ubuntu 22.04 para compatibilidade com distribuições de glibc mais antiga.
3. O job final confere os nove arquivos esperados e valida os dois SHA-256 da CLI. Depois assina os pacotes e monta o
   `latest.json`, que o app e a `av` leem para se atualizar (`scripts/update-manifest.py`).
4. Para publicar, exige sucesso dos cinco checks no SHA exato (Rust e Tauri no Linux e
   Windows, mais App). Se ainda estiverem rodando, espera até 30 minutos. Falha,
   cancelamento ou ausência de um check impede a publicação.
5. O workflow cria ou retoma o rascunho no GitHub, anexa os pacotes e publica a versão
   como a mais recente. Os jobs de compilação só têm permissão de leitura do repositório.
6. Se o [canal beta](#canal-beta) existe, passa a oferecer esta versão. Uma falha aqui não desfaz a publicação.

| Alvo | Desktop | CLI com arquivo `.sha256` |
| --- | --- | --- |
| Linux x86_64 | `.deb`, `.rpm`, AppImage | `av-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` |
| Windows x86_64 | `.exe`, `.msi` | `av-vX.Y.Z-x86_64-pc-windows-msvc.zip` |

## Chave de assinatura

O workflow assina com dois segredos do repositório: `TAURI_SIGNING_PRIVATE_KEY` (o conteúdo do arquivo da chave) e
`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Sem eles o ensaio segue com um aviso, e a publicação falha.

```sh
gh secret set TAURI_SIGNING_PRIVATE_KEY < update.key
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD < password
```

**Guarde uma cópia da chave e da senha fora do GitHub, que não mostra um segredo depois de salvo.** Sem elas, quem já instalou não
atualiza mais pelo app nem pela `av`. A chave pública fica em `crates/core/src/update.pub` e em `app/src-tauri/tauri.conf.json`, e um
teste confere que são iguais. O motivo está na [ADR 0062](decisoes/0062-atualizacao-pelo-app-e-pela-cli.md).

Veja a [decisão sobre plataformas](decisoes/0027-linux-e-windows-nativos.md).
