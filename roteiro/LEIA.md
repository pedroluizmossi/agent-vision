# Roteiro dos prints

Um daemon à parte, com banco, worktrees e pasta de usuário próprios, roda os workflows de `workflows/` no projeto
`loja/`. A CLI é o script `claude` desta pasta: ele age de verdade na pasta em que o daemon o abre e responde pelo que
encontra nela, mas nenhum modelo é chamado.

Na raiz do repositório, com a branch do PR e uma cópia desta pasta em `$R`:

```sh
cp "$R/evidencias.rs" crates/daemon/examples/
cargo build -p av-daemon --example evidencias
(cd "$R/loja" && git init -qb main && git add -A && git commit -qm "primeira versão da loja")
env AV_DB="$R/av.db" AV_ADDR=127.0.0.1:7417 AV_WORKTREES="$R/worktrees" AV_CLAUDE_BIN="$R/claude" \
  AV_LIVE_SESSIONS=0 HOME="$R" DEMO_LIBERA="$R/libera" target/debug/examples/evidencias "$R"
```

Em outro terminal, o app em http://localhost:1420:

```sh
cd app && VITE_AV_ADDR=127.0.0.1:7417 AV_DB="$R/av.db" pnpm dev
```

E o workflow, que aparece como tarefas do projeto `loja`:

```sh
echo "roda calcular-frete" > "$R/comando"
```

- **Depois:** `integrar` recebe o trabalho de `backend` e `frontend`, `revisar` corrige o JSON na mesma conversa e sobra uma
  tarefa para revisar.
- **Antes:** os mesmos passos no commit `d4414b6f`.
- **Mesclar recusado:** `echo "roda testar-devagar" > "$R/comando"` e, com o passo `testar` rodando, mescle a tarefa
  `implementar`. `touch "$R/libera"` solta o passo.

## Prints das telas (`telas-*.png`)

Aqui o workflow nasce e roda pelo app, sem `evidencias.rs`. Com `loja/` já como repositório git, suba o daemon:

```sh
cargo build -p av
mkdir -p "$R/home"
env AV_DB="$R/telas.db" AV_ADDR=127.0.0.1:7417 AV_WORKTREES="$R/worktrees" AV_CLAUDE_BIN="$R/claude" \
  AV_LIVE_SESSIONS=0 HOME="$R/home" target/debug/av daemon
```

E o app, como acima, com `AV_DB="$R/telas.db"`. Cadastre a pasta `loja/` e, em Configurações → Agents e modelos, ponha o
Claude Code nos três níveis.

1. **Workflows → Novo workflow → Propor, confirmar e aplicar** e **Criar e abrir**.
2. **Rodar**, no projeto `loja`. A primeira proposta usa R$ 200.
3. Escreva "Grátis a partir de R$ 150, não 200." e clique em **Refazer**. A nova proposta usa R$ 150.
4. **Aprovar**. No fim aparece **Revisar e mesclar**, e a pasta do projeto continua como estava.
5. Para o print em paralelo, crie **Dividir e distribuir**, rode e aprove a divisão.
