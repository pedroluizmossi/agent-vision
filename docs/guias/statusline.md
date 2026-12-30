# Statusline do Claude Code

Como levar ao av a porcentagem do plano por assinatura de uma conta do Claude Code usada fora das
tarefas. O Claude Code entrega essa porcentagem só ao comando do statusline, então o av precisa passar
por ele: pelo botão do app ou à mão.

## Por que é preciso

Nas tarefas do av, o Claude Code informa os limites no próprio stream. Fora delas, a sessão só registra
o limite quando bloqueia: a porcentagem das janelas de 5 horas e semanal (`rate_limits`) só chega ao
statusline. Sem o repasse, os **Limites do plano** de uma conta usada só no terminal ficam
desatualizados (ver [Visão geral](app/visao-geral.md#limites-do-plano)).

No Windows, o AV instala um comando do Windows PowerShell que grava somente `rate_limits`. Se já
houver uma linha de status, a entrada original é repassada ao comando anterior usando o Git Bash
configurado em `CLAUDE_CODE_GIT_BASH_PATH` ou encontrado pela instalação do Git. Sem ele, o AV usa
o Windows PowerShell.

## Pelo app

Em **Configurações → CLIs → Claude Code** (ver [Contas do Claude Code](app/contas.md)), cada conta mostra se o uso
do plano chega ao app.

- **Mostrar o uso desta conta** põe no `settings.json` da conta um comando do av
  (no Linux, `<AV_LIMITS_DIR>/statusline.sh`) que grava os limites para o daemon e repassa a entrada ao statusline
  que já existia, que continua aparecendo. Tipo e opções do statusline anterior ficam como estavam; sem
  intervalo definido, o av põe `refreshInterval: 60`.
- O `statusLine` anterior é guardado numa cópia em `<AV_LIMITS_DIR>/statusline-backup/`.
- **Parar de repassar** volta o `statusLine` ao que era (sem cópia, tira o do av).
- Rotas: `POST`/`DELETE /api/accounts/claude/{conta}/statusline`.
- Depois de instalar, a primeira leitura chega quando você usar o Claude Code naquela conta; a tela
  mostra a hora da última leitura.

É a única escrita do app nas pastas do Claude, e só com o botão. `AV_LIMITS_DIR` está em
[Ambiente](../referencia/ambiente.md).

## À mão

Quem preferir, grava os limites no próprio script do statusline:

```bash
# no script do statusLine, com a entrada do Claude Code em $input
av_dir="${XDG_DATA_HOME:-$HOME/.local/share}/agent-vision/limits/claude_code"
av_acct=$(basename "${CLAUDE_CONFIG_DIR:-$HOME/.claude}"); av_acct=${av_acct#.}
mkdir -p "$av_dir" && printf '%s' "$input" | jq -c '{rate_limits}' > "$av_dir/.$av_acct.tmp" \
  && mv -f "$av_dir/.$av_acct.tmp" "$av_dir/$av_acct.json"
```

O daemon lê `<AV_LIMITS_DIR>/claude_code/<conta>.json`, em que a conta é o nome da pasta de configuração
sem o ponto (`~/.claude-work` vira `claude-work`). O caminho do exemplo é o padrão no Linux, com o banco
no lugar padrão; se você mudou `AV_DB` ou `AV_LIMITS_DIR`, ajuste `av_dir`. Arquivos ocultos, maiores que
64 KiB ou sem `rate_limits` são ignorados, e o horário da leitura é o do arquivo.
