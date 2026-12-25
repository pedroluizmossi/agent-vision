import { expect, test } from "vitest";
import { hasOpenFence, hiddenCharacter, isUnfinished, runDir, runsInShell } from "./run-command";

test("as linguagens do Windows só valem no shell delas", () => {
  for (const language of ["bash", "sh", "zsh", "shell", "shellscript"]) expect(runsInShell(language, undefined)).toBe(true);
  expect(runsInShell("ps1", "powershell")).toBe(true);
  expect(runsInShell("bat", "powershell")).toBe(false);
  expect(runsInShell("bat", "cmd")).toBe(true);
  for (const shell of [undefined, "posix"] as const) expect(runsInShell("powershell", shell)).toBe(false);
  for (const language of ["", "text", "python", "console"]) expect(runsInShell(language, "posix")).toBe(false);
});

test("a pasta é a de execução dentro da worktree, não a raiz dela", () => {
  expect(runDir({ cwd: "/p/app", worktree: { dir: "/w/1/app" } })).toBe("/w/1/app");
  expect(runDir({ cwd: "/p/app", worktree: null })).toBe("/p/app");
});

test("a cerca aberta marca só o bloco que está chegando", () => {
  const text = "```bash\nls\n```\n\n```bash\nrm -rf ./build";
  expect(isUnfinished("rm -rf ./build", text)).toBe(true);
  expect(isUnfinished("ls\n", text)).toBe(false);
  expect(isUnfinished("rm -rf ./build\n", `${text}\n\`\`\``)).toBe(false);
  // Em lista e citação o texto vem recuado; a cerca maior guarda a menor.
  expect(isUnfinished("cd app\npnpm i", "1. rode\n\n   ```bash\n   cd app\n   pnpm i")).toBe(true);
  expect(isUnfinished("echo a\n", "> ```sh\n> echo a\n")).toBe(true);
  expect(isUnfinished("echo a", "- ```sh\n  echo a")).toBe(true);
  expect(hasOpenFence("````md\n```bash\nls\n```\n")).toBe(true);
  expect(hasOpenFence("~~~sh\nls\n```\n")).toBe(true);
  expect(hasOpenFence("um ```trecho``` na linha")).toBe(false);
});

test("acusa o que faria o texto mostrado diferir do executado", () => {
  expect(hiddenCharacter("echo a\u202Eb")).toBe("U+202E");
  expect(hiddenCharacter("echo a\u200Bb")).toBe("U+200B");
  expect(hiddenCharacter("echo \u001B[8m")).toBe("U+001B");
  expect(hiddenCharacter("echo a\rb")).toBe("U+000D");
  expect(hiddenCharacter("echo \u{E0041}")).toBe("U+E0041");
  expect(hiddenCharacter("echo a\uFE0F")).toBe("U+FE0F");
  expect(hiddenCharacter("cat <<'EOF'\n\t\"ação\" 日本 العربية ❤️ 👨‍👩‍👧 👍🏽 1️⃣ 🚀\nEOF\n")).toBeNull();
});
