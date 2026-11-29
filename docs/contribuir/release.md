# Release

Como publicar uma versão: a tag `vX.Y.Z` dispara o workflow `.github/workflows/release.yml`, que gera
o app desktop e a CLI `av` e os anexa a um GitHub Release.

## Passo a passo

1. Suba a versão nos três lugares, que o workflow confere:
   - `version` em `[workspace.package]` do `Cargo.toml` da raiz;
   - `version` em `app/src-tauri/tauri.conf.json`;
   - `version` em `app/package.json`.
2. Commite (`chore: versão 0.4.0`, por exemplo), abra o PR e espere o CI passar.
3. Opcional, mas recomendado: rode o **ensaio** (Actions → Release → Run workflow, na branch do PR). Ele
   gera os instaladores e a CLI como artefatos do workflow, sem criar release, e pega quebra de
   empacotamento que o CI não roda.
4. Depois do merge, crie e envie a tag no commit de merge da `master`:

```sh
git tag v0.4.0
git push origin v0.4.0
```

Se a tag não bater com as três versões, ou se o CI do commit da tag não tiver passado, o primeiro job
falha e nada é publicado.

## O que o workflow faz

```mermaid
flowchart LR
    tag[tag vX.Y.Z] --> prepare[Conferir versão e criar rascunho]
    prepare --> desktop[App desktop: Linux x86_64 e Windows x86_64]
    prepare --> cli[CLI av: Linux x86_64]
    desktop --> publish[Publicar release]
    cli --> publish
```

1. **Conferir versão e criar rascunho**: compara a tag (sem o `v`) com as três versões; confere que os
   checks obrigatórios da `master` (Rust, App e os dois Tauri) passaram no commit da tag, esperando até
   30 min se ainda estiverem rodando; e cria o release como rascunho, com o título `agent-vision vX.Y.Z` e
   as notas geradas pelo GitHub.
2. **App desktop**: `tauri-apps/tauri-action` roda `pnpm tauri build` (que chama `pnpm build` antes)
   para cada alvo e anexa os instaladores ao rascunho. No Linux, compila no Ubuntu 22.04, com glibc
   mais antiga, para o `.deb` e o AppImage rodarem em mais distribuições.
3. **CLI av**: `cargo build --release --locked -p av` por alvo, empacotado como
   `av-vX.Y.Z-<alvo>.tar.gz` (com o binário e o `README.md`) e um `.sha256` ao lado.
4. **Publicar release**: tira do rascunho e marca como a mais recente, só depois que todos os alvos
   terminarem.

No **ensaio** (`workflow_dispatch`), a versão vem do `Cargo.toml` (as três ainda precisam bater), não há
conferência do CI nem rascunho, e os pacotes ficam 7 dias como artefatos `ensaio-*` do workflow; o passo
de publicar não roda.

## Plataformas

| Alvo | App desktop | CLI `av` |
| ---- | ----------- | -------- |
| `x86_64-unknown-linux-gnu` | sim | sim |
| `x86_64-pc-windows-msvc` | sim, sem daemon embutido | não (no Windows o `av` roda dentro do WSL2) |

O daemon usa APIs de Unix (grupos de processos, PTY, `rustix`) e só roda no Linux; no Windows, roda dentro
do WSL2 e o app é só a interface ([0012](decisoes/0012-linux-e-windows-pelo-wsl2.md)). O macOS não é
suportado.
