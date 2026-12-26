// "Executar no terminal" nos blocos de comando da conversa: em que blocos ele vale e quando o texto pode rodar.
import type { ShellKind } from "@/api";

export const SHELL_LANGUAGES = ["bash", "sh", "zsh", "shell", "shellscript"];
const POWERSHELL_LANGUAGES = ["powershell", "pwsh", "ps1"];
const CMD_LANGUAGES = ["cmd", "bat"];
/** Só valem quando o shell do daemon é o delas. */
export const WINDOWS_LANGUAGES = [...POWERSHELL_LANGUAGES, ...CMD_LANGUAGES];

export function runsInShell(language: string, shell: ShellKind | undefined): boolean {
  if (SHELL_LANGUAGES.includes(language)) return true;
  if (shell === "powershell") return POWERSHELL_LANGUAGES.includes(language);
  return shell === "cmd" && CMD_LANGUAGES.includes(language);
}

/** A pasta em que o agent da tarefa roda, como o `Task::run_dir` do daemon. */
export const runDir = ({ cwd, worktree, chat }: { cwd: string; chat?: boolean; worktree: { dir: string; state?: string } | null }) =>
  !worktree || (chat && worktree.state !== undefined && worktree.state !== "active") ? cwd : worktree.dir;

/** O texto acaba dentro de um bloco cercado que ainda não fechou. */
export function hasOpenFence(text: string): boolean {
  let open: string | null = null;
  for (const line of text.split(/\r\n|\r|\n/)) {
    if (open) {
      const close = /^[ \t>]*(`{3,}|~{3,})[ \t]*$/.exec(line)?.[1];
      if (close && close[0] === open[0] && close.length >= open.length) open = null;
    } else {
      // A cerca pode estar dentro de uma citação ou de um item de lista.
      const start = /^[ \t>]*(?:(?:[-*+]|\d+[.)])[ \t]+)*[ \t>]*(`{3,}(?!.*`)|~{3,})/.exec(line)?.[1];
      if (start) open = start;
    }
  }
  return open !== null;
}

const squeeze = (text: string) => text.replace(/[\s>]+/g, "");

/**
 * `code` é o bloco que ainda está chegando em `text`. O aviso do Streamdown só vale com a animação ligada, então a
 * conferência é pelo texto: a cerca está aberta e ele termina neste bloco (sem contar recuo e `>`).
 */
export function isUnfinished(code: string, text: string): boolean {
  return hasOpenFence(text) && squeeze(text).endsWith(squeeze(code));
}

// Emoji usam caracteres invisíveis para se juntar (família, coração vermelho, teclas): ali eles aparecem.
const EMOJI = /[0-9#*]\uFE0F\u20E3|\p{Extended_Pictographic}[\uFE0F\p{Emoji_Modifier}]?(?:\u200D\p{Extended_Pictographic}[\uFE0F\p{Emoji_Modifier}]?)*/gu;
// Controle (fora tab e quebra de linha), formato (inclui as marcas bidirecionais e os espaços de largura zero),
// separadores de linha do Unicode, preenchimentos em branco e seletores de variação.
const HIDDEN = /(?![\t\n])[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\u034F\u115F\u1160\u17B4\u17B5\u180B-\u180F\u2800\u3164\uFE00-\uFE0F\uFFA0\u{E0100}-\u{E01EF}]/u;

/** O primeiro caractere que faz o texto mostrado diferir do executado, como `U+202E`; `null` se não há. */
export function hiddenCharacter(code: string): string | null {
  const found = HIDDEN.exec(code.replace(EMOJI, " "))?.[0];
  return found ? `U+${found.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}` : null;
}
