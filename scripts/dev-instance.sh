#!/usr/bin/env bash
# Instância de desenvolvimento isolada: um daemon que recompila ao editar e a UI no navegador, com banco,
# porta e pastas próprios. O daemon de uso (127.0.0.1:7317, o `av` instalado ou o app) não é tocado, então
# dá para delegar pelo agent-vision o trabalho no próprio agent-vision sem derrubar as tarefas.
#
#   scripts/dev-instance.sh            # daemon em 127.0.0.1:7400, UI em http://localhost:1421
#
# Variáveis: AV_DEV_ADDR (endereço do daemon), AV_DEV_UI_PORT (porta da UI) e AV_DEV_DATA (pasta do banco,
# do token, das worktrees, dos plugins e das skills desta instância).
set -euo pipefail

root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
addr=${AV_DEV_ADDR:-127.0.0.1:7400}
ui_port=${AV_DEV_UI_PORT:-1421}
data=${AV_DEV_DATA:-${XDG_DATA_HOME:-$HOME/.local/share}/agent-vision-dev}

# Pela porta: `0.0.0.0:7317` e `[::1]:7317` também tomariam o lugar dele.
if [ "${addr##*:}" = "7317" ]; then
  echo "AV_DEV_ADDR não pode usar a porta do daemon de uso (7317)." >&2
  exit 1
fi

mkdir -p "$data"
# O daemon lê AV_ADDR, AV_DB e AV_ALLOWED_ORIGINS; o Vite lê VITE_AV_ADDR e acha o token ao lado de AV_DB.
export AV_ADDR="$addr"
export AV_DB="$data/agent-vision.db"
export AV_ALLOWED_ORIGINS="http://localhost:$ui_port,http://127.0.0.1:$ui_port"
export VITE_AV_ADDR="$addr"

echo "daemon de desenvolvimento: http://$addr   dados: $data"
echo "UI:                        http://localhost:$ui_port"

# Encerra os dois juntos no Ctrl+C ou quando um deles cai.
trap 'trap - EXIT INT TERM; kill 0' EXIT INT TERM

cd "$root"
if command -v watchexec >/dev/null 2>&1; then
  watchexec -r --debounce 5sec -e rs,toml -w crates -- cargo run -p av -- daemon &
else
  echo "watchexec não encontrado: o daemon não recompila sozinho (cargo install watchexec-cli)." >&2
  cargo run -p av -- daemon &
fi
(cd app && exec ./node_modules/.bin/vite --port "$ui_port" --strictPort) &
wait -n
