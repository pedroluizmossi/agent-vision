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
As versões dos plugins são independentes.

## Publicar depois do merge

Assim que o PR entrar na `master`, dispare **Actions → Release → Run workflow** na `master`
e informe `v0.18.0` em `publish_tag`. Pela CLI:

```sh
gh workflow run release.yml --ref master -f publish_tag=v0.18.0
```

O workflow usa o commit selecionado na partida. A compilação pode começar enquanto o CI
daquele commit roda. A tag só é criada após as verificações. Se já existir, deve apontar
para o mesmo commit. Uma release publicada nunca é sobrescrita.

Também continua disponível o disparo pelo envio da tag no commit de merge da `master`:

```sh
git tag v0.18.0 <sha-do-merge>
git push origin v0.18.0
```

Escolha um único disparo. Prefira o manual na `master` para manter o cache Rust disponível
para as próximas versões. As entradas de cache separam CLI e desktop por alvo. Só a
`master` grava o cache Rust. PRs e tags podem restaurá-lo sem acumular cópias próprias.

## Ensaio

Deixe `publish_tag` vazio para ensaiar em qualquer branch, inclusive antes do merge:

```sh
gh workflow run release.yml --ref minha-branch
```

O ensaio gera e confere os mesmos pacotes, sem criar tag, consultar o CI ou publicar.
Os quatro artefatos da execução ficam disponíveis por sete dias.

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
