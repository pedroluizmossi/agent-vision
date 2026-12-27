import { expect, test } from "vitest";
import { hasOpenFence, hiddenCharacter, isUnfinished, looksLikeCommand, PLAIN, PLAIN_COMMAND, runDir, runsInShell, withoutLooseFence } from "./run-command";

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

test.each([
  "cd /home/pedro/Projetos/parkoon\ngit pull\ncargo run --release -p game",
  "ls",
  "yarn",
  "cd app",
  "pnpm install\npnpm vitest run src/a.test.ts\n",
  "# instala as dependências, sem pressa: não é o 'build'\nnpm ci\n\nnpm run build # gera a dist",
  "FOO=1 cargo test",
  "FOO=\"a b\" BAR=2 cargo test -- --nocapture",
  "PORT=3000\nnpm start",
  "sudo apt install git curl build-essential",
  "sudo -u postgres psql -c 'select 1'",
  "docker run --rm \\\n  -v \"$PWD:/app\" \\\n  node:22 npm test",
  "git add . && git commit -m \"feat: add support for this (and that)\" && git push -u origin feat/x",
  "git add -A &&\n  git commit -m 'primeira linha\n\nsegunda linha: não é comando'",
  "cat package.json | jq '.scripts' | sort | head -20",
  "./script.sh",
  "./scripts/release.sh 1.2.0 --dry-run",
  "./target/release/game --port 3000",
  "/usr/bin/env --version",
  "git --version",
  "git -C app status",
  "cargo +nightly clippy --all-targets 2>&1 | tee log.txt",
  "npm run dev > out.log 2>&1 &",
  "mkdir -p build; cd build",
  "docker compose up -d db cache",
  "curl -fsSL https://exemplo.dev/a?b=1",
  "export RUST_LOG=debug",
  "source .venv/bin/activate\npython -m pytest tests/",
  "make\nmake install PREFIX=/usr/local",
  "find . -name '*.ts' | xargs grep -l foo",
  "go test ./...",
  "rm -rf node_modules",
])("reconhece o comando: %s", (code) => expect(looksLikeCommand(code)).toBe(true));

test.each([
  // Nada, só comentário ou só variáveis.
  "", "  \n", "# só um título", "FOO=1\nBAR=2",
  // Prosa que começa com o nome de um programa.
  "git é uma ferramenta de versionamento", "make sure to run the tests", "git is a version control system", "find the file and open it",
  "go to the settings page", "test the login flow", "git commit messages should be short", "git push failed", "npm test passed",
  "cat sat on the mat", "cargo build: ok", "Rode git status, depois git diff.", "git status, git diff", "docker build falhou",
  "npm install completed in 3s", "sort imports", "make button blue", "touch up styles", "git commit messages", "sudo make me a sandwich",
  "python script", "echo", "time to go", "curl output", "cd is a builtin", "don't use git push",
  // Mensagem de commit.
  "feat(app): mostra o botão", "fix: corrige o git pull\n\nCo-Authored-By: X <x@y.z>",
  // Saída, logs e versões.
  "On branch master\nnothing to commit, working tree clean", "git status\nOn branch master", "   Compiling av v0.1.0 (/p)\n    Finished dev",
  "npm ERR! code ELIFECYCLE", "npm warn deprecated glob@7.2.3", "make: *** [Makefile:3: build] Error 1", "make[1]: Entering directory '/p'",
  "[2026-12-27 10:00] INFO start", "git version 2.43.0", "node v22.1.0", "node 22.1.0\npython 3.12.1", "cargo 1.80.0 (abc 2026-01-01)",
  "bash: foo: command not found", "./a.sh: line 3: foo: not found", "total 8\ndrwxr-xr-x 2 a a 4096 src", "a.ts\nb.ts", "error: failed to push",
  // Sessão copiada com prompt.
  "$ ls", "$ ls\na.txt\nb.txt", "% ls", "> npm test", "pedro@pc:~$ git pull", "# ls\nbin etc usr",
  // Caminhos e árvores.
  "/home/pedro/Projetos", "./src/main.rs", "src/lib/a.ts", "./README", "./a.sh\n./b.sh", "~/.config/av", "src/\n├── a.ts\n└── b.ts", "src\n  a.ts",
  "/review --fix", "/api/tasks", "C:\\Users\\pedro", "cd C:\\Users\\pedro",
  // Diff, dados e outras linguagens.
  "diff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b", "-git pull\n+git fetch", "{\"a\": 1}", "[1, 2]", "a: 1\nrun: cargo test", "- git pull\n- git push",
  "const x = 1;", "export const x = 1", "export default App", "import os\nprint(os.getcwd())", "fn main() {}", "SELECT * FROM t;", "echo \"oi\";", "echo $nome;",
  "test('a', () => {})", "FROM node:22\nRUN npm ci", "build:\n\tcargo build", "<div>git</div>", "x = 1", "go 1.22", "if true; then ls; fi", "git push();",
  // Texto de ajuda, lugar a preencher, incompleto ou que não dá para conferir.
  "git checkout <branch>", "git push [remote]", "git add ...", "npm install …", "git commit -m \"aberta", "git pull &&", "ls |", "| sort", "git log >", "&& ls",
  "cat <<EOF\noi\nEOF", "cd $(git rev-parse --show-toplevel)", "echo `date`", "echo \"$(date)\"", "(cd app && ls)", "foobar --version", "ls\r\nfoo", "git pull\u200B",
  // Uma linha que não é comando derruba o bloco.
  "git pull\nfoo bar\ncargo test", "git pull && foo", "Get-ChildItem -Recurse",
])("não reconhece: %s", (code) => expect(looksLikeCommand(code)).toBe(false));

test("o bloco reconhecido só vale com o daemon num shell POSIX", () => {
  expect(runsInShell(PLAIN_COMMAND, "posix")).toBe(true);
  for (const shell of [undefined, "powershell", "cmd"] as const) expect(runsInShell(PLAIN_COMMAND, shell)).toBe(false);
  expect(runsInShell(PLAIN, "posix")).toBe(false);
});

test("a cerca no fim do texto que está chegando espera a linha acabar", () => {
  expect(withoutLooseFence("```\nls\n```")).toBe("```\nls\n");
  expect(withoutLooseFence("oi\n\n  ```")).toBe("oi\n\n");
  for (const text of ["```\nls\n```\n", "```bash", "um ```trecho```"]) expect(withoutLooseFence(text)).toBe(text);
});
