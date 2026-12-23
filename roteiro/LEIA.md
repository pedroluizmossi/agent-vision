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
