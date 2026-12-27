// "Executar no terminal" nos blocos de comando da conversa: em que blocos ele vale e quando o texto pode rodar.
import type { ShellKind } from "@/api";

export const SHELL_LANGUAGES = ["bash", "sh", "zsh", "shell", "shellscript"];
/** Bloco cercado sem linguagem, e o que já fechou e é claramente um comando (ver [`looksLikeCommand`]). */
export const PLAIN = "av-plain";
export const PLAIN_COMMAND = "av-plain-command";
const POWERSHELL_LANGUAGES = ["powershell", "pwsh", "ps1"];
const CMD_LANGUAGES = ["cmd", "bat"];
/** Só valem quando o shell do daemon é o delas. */
export const WINDOWS_LANGUAGES = [...POWERSHELL_LANGUAGES, ...CMD_LANGUAGES];

export function runsInShell(language: string, shell: ShellKind | undefined): boolean {
  if (SHELL_LANGUAGES.includes(language)) return true;
  // O reconhecimento é de shell POSIX: sem saber que o daemon usa um, não oferece.
  if (language === PLAIN_COMMAND) return shell === "posix";
  if (shell === "powershell") return POWERSHELL_LANGUAGES.includes(language);
  return shell === "cmd" && CMD_LANGUAGES.includes(language);
}

/** A pasta em que o agent da tarefa roda, como o `Task::run_dir` do daemon. */
export const runDir = (task: { cwd: string; worktree: { dir: string } | null }) => task.worktree?.dir ?? task.cwd;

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

type Word = { text: string; quoted: boolean };
type Command = { words: Word[]; piped: boolean };

/** Separa os comandos de um texto de shell, sem interpretá-lo; `null` no que não dá para reconhecer com segurança. */
function splitCommands(code: string): Command[] | null {
  const commands: Command[] = [];
  let words: Word[] = [];
  let word: Word | null = null;
  let piped = false;
  // Depois de `&&`, `||` e `|` ainda falta um comando; depois de `>` e `<`, o arquivo.
  let pending = false;
  let redirect = false;
  const endWord = () => {
    if (word && !redirect) words.push(word);
    if (word) redirect = false;
    word = null;
  };
  /** Fecha o comando; `false` se não havia nenhum. */
  const endCommand = () => {
    endWord();
    if (redirect || !words.length) return false;
    commands.push({ words, piped });
    words = [];
    piped = pending = false;
    return true;
  };
  const add = (text: string, quoted = false) => {
    word ??= { text: "", quoted: false };
    word.text += text;
    word.quoted ||= quoted;
  };
  for (let i = 0; i < code.length; i++) {
    const char = code[i]!;
    const rest = code.slice(i);
    if (char === "'" || char === '"') {
      let end = i + 1;
      while (end < code.length && code[end] !== char) end += char === '"' && code[end] === "\\" ? 2 : 1;
      const inside = code.slice(i + 1, end);
      if (end >= code.length || (char === '"' && /`|\$\(/.test(inside))) return null;
      add(inside, true);
      i = end;
    } else if (char === "\\") {
      // Continuação de linha ou caractere escapado; `\` antes de letra é caminho do Windows.
      if (!/^\\[\n -/:-@[-`{-~]/.test(rest)) return null;
      if (code[++i] !== "\n") add(code[i]!);
    } else if (char === "\n") {
      endWord();
      if (redirect) return null;
      if (words.length) endCommand();
    } else if (char === " " || char === "\t") {
      endWord();
    } else if (char === "#" && !word) {
      while (i + 1 < code.length && code[i + 1] !== "\n") i++;
    } else if (char === ";") {
      // No fim da linha é a pontuação de outra linguagem.
      if (!endCommand() || !/^;[ \t]*[^\s;#]/.test(rest)) return null;
    } else if (rest.startsWith("&>")) {
      endWord();
      if (redirect) return null;
      redirect = true;
      i += rest.startsWith("&>>") ? 2 : 1;
    } else if (char === "&" || char === "|") {
      if (!endCommand()) return null;
      const double = code[i + 1] === char;
      if (double) i++;
      pending = double || char === "|";
      piped = char === "|" && !double;
    } else if (char === "<" || char === ">") {
      // `<<` traz um texto qualquer, e `<nome>` é um lugar a preencher.
      if (/^<(?:<|[^\s<>][^<>\n]*>)/.test(rest)) return null;
      // O número colado ao sinal é o descritor (`2>`), não um argumento.
      if (word && !/^\d$/.test((word as Word).text)) endWord();
      word = null;
      if (redirect) return null;
      const copy = /^[<>]&(?:\d|-)(?=[\s;|&]|$)/.exec(rest)?.[0];
      if (copy) i += copy.length - 1;
      else {
        redirect = true;
        if (rest.startsWith(">>")) i++;
      }
    } else if (/[`()]/.test(char) || rest.startsWith("$(") || !/[!-~]/.test(char)) {
      // Substituição, subshell, chamada de função de outra linguagem ou letra que não é de comando.
      return null;
    } else {
      add(char);
    }
  }
  endWord();
  if (redirect || (words.length > 0 && !endCommand()) || pending) return null;
  return commands;
}

const list = (text: string) => new Set(text.split(/\s+/));

/** Programas de subcomando: só valem com um destes (ou só com opções, como `git --version`). */
const SUBCOMMANDS = new Map(Object.entries({
  git: "add am apply bisect blame branch checkout cherry-pick clean clone commit config describe diff fetch grep init log ls-files merge mv pull push rebase reflog remote reset restore revert rev-parse rm show stash status submodule switch tag worktree",
  gh: "api auth issue pr release repo run workflow",
  cargo: "add bench build check clean clippy doc fetch fix fmt init install metadata new nextest publish remove run search test tree uninstall update",
  rustup: "component default override show target toolchain update",
  npm: "audit ci exec i init install link ls outdated publish run run-script start test uninstall update",
  pnpm: "add approve audit build check dev dlx exec i install lint list outdated preview remove run start store test tsc typecheck update vite vitest",
  yarn: "add build check dev dlx exec install lint preview remove run start test tsc typecheck up upgrade vite vitest workspace",
  bun: "add build create dev i install remove run start test update x",
  deno: "bench cache check fmt install lint run task test",
  go: "build clean env fmt generate get install list mod run test tool version vet work",
  pip: "check download freeze install list show uninstall",
  pip3: "check download freeze install list show uninstall",
  uv: "add build init lock pip remove run sync tool venv",
  poetry: "add build install lock remove run shell update",
  dotnet: "add build clean new publish restore run test tool",
  docker: "build buildx compose cp exec image images inspect kill logs network ps pull push restart rm rmi run start stop system tag volume",
  podman: "build compose cp exec images inspect logs ps pull push restart rm rmi run start stop volume",
  "docker-compose": "build down exec logs ps pull restart run start stop up",
  kubectl: "apply config create delete describe exec get logs port-forward rollout scale",
  helm: "install lint list repo template uninstall upgrade",
  terraform: "apply destroy fmt init output plan validate",
  systemctl: "daemon-reload disable enable is-active list-units reload restart start status stop",
  brew: "cleanup doctor info install list search services tap uninstall update upgrade",
  apt: "autoremove install list purge remove search show update upgrade",
  "apt-get": "autoremove clean install purge remove update upgrade",
  dnf: "install remove search update upgrade",
  make: "all build check clean dev format fmt help install lint release run test",
}).map(([program, names]) => [program, list(names)]));
/** Subcomandos que recebem quantos nomes soltos vierem (`npm install a b c`); nos outros, dois já são muitos. */
const MANY_NAMES = list("add apply build clean compose exec i install purge remove rm run stop start restart test uninstall up");
/** Subcomandos que não recebem nome solto: `git commit messages` é uma frase. */
const NO_NAMES = list("clippy commit fmt status");

/** Valem sozinhos. */
const ALONE = list("ls pwd df env ps make yarn pnpm");
/** Um nome solto basta: `cd app`. */
const ONE_NAME = list("cd ls mkdir rm rmdir");
/** Pedem um argumento que só um comando teria: opção, caminho, variável, texto entre aspas. */
const TOOLS = list("cd ls mkdir rm rmdir cp mv ln chmod chown grep rg sed awk jq fd curl wget tar unzip zip ssh scp rsync ps df du node npx pnpx bunx uvx python python3 pytest bash sh zsh psql sqlite3 xargs pkill journalctl pacman vitest tsc cmake ninja");
/** Também são palavras comuns, então o argumento de comando vem logo no começo. */
const COMMON_WORDS = list("cat echo printf export source find sort head tail touch cut uniq wc tee diff kill open less file which tr");
/** Sem argumento, só filtram o que veio pelo pipe. */
const FILTERS = list("sort uniq wc cat less head tail jq");

/** Palavras de frase e de relato de resultado: nenhuma vem solta num comando que valha adivinhar. */
const PROSE = list(`a an the is are was were be been to of for from with without and or not that this these those it its in on at by as if when
  then than so but should must can could will would has have had does did you your we our i they before after because into about between using use
  sure fails failed failing passed passes succeeded completed done finished works worked error errors warning warnings
  o os as um uma uns umas de do da dos das no na nos nas em por para com sem que e ou se mas foi ser tem como quando antes depois
  isso esse essa este esta falha falhou falharam passou passaram terminou deu erro erros aviso avisos`);

const isFlag = ({ text, quoted }: Word) => !quoted && /^--?[A-Za-z\d]/.test(text);
const isAssignment = ({ text }: Word) => /^[A-Za-z_]\w*=/.test(text);
/** Uma versão solta (`node 22.3.0`) não conta: é o jeito de uma lista de versões. */
const isShelly = (word: Word) =>
  word.quoted || isFlag(word) || (/[/._=:@~*$\d]/.test(word.text) && !/^v?\d+(?:\.\d+)*$/.test(word.text));

/** O argumento tem cara de frase, de pontuação ou de texto de ajuda (`[opções]`, `...`). */
function isProse({ text, quoted }: Word): boolean {
  if (quoted || text === "--") return false;
  return PROSE.has(text.toLowerCase()) || /^[-+=*[{}\]]+$|^\[|[A-Za-z\d][.,:;?!]+$|^\.{3}$/.test(text);
}

function isCommand({ words: all, piped }: Command): boolean {
  let words = all;
  const skip = (count: number) => { words = words.slice(count); };
  while (words[0] && isAssignment(words[0])) skip(1);
  while (words[0] && /^(?:sudo|time|nohup|env)$/.test(words[0].text) && words.length > 1) {
    const sudo = words[0].text === "sudo";
    skip(1);
    while (sudo && words[0] && isFlag(words[0])) skip(words[0].text === "-u" ? 2 : 1);
    while (words[0] && isAssignment(words[0])) skip(1);
  }
  const [program, ...args] = words;
  if (!program || program.quoted || args.some(isProse)) return false;
  const name = program.text;

  if (/^(?:\.\.?|~)?\//.test(name)) {
    if (isProse(program)) return false;
    // Um caminho solto pode ser só um caminho: sem opção, vale o script. `/nome` sozinho é comando de barra ou rota.
    if (/^(?:\.\.?|~)\/(?:.*\/)?(?:[^/]+\.(?:sh|bash|zsh)|gradlew|mvnw|configure)$/.test(name)) return true;
    return /^(?:\.\.?|~|\/[^/]+)\/.*[^/]$/.test(name) && args.some(isFlag);
  }

  if (!args.length) return ALONE.has(name) || (piped && FILTERS.has(name));

  const known = SUBCOMMANDS.get(name);
  if (known) {
    if (args.every((arg) => isFlag(arg) || (name === "make" && isAssignment(arg)))) return true;
    // Antes do subcomando só cabem opções, com o valor de cada uma, e o `+nightly` do cargo.
    const at = args.findIndex((arg, i) => known.has(arg.text) && !(i > 0 && /^-[A-Za-z]$/.test(args[i - 1]!.text)));
    if (at < 0 || !args.slice(0, at).every((arg, i) => isFlag(arg) || arg.text.startsWith("+") || (i > 0 && isFlag(args[i - 1]!)))) return false;
    const loose = args.slice(at + 1).filter((arg, i) => arg.text !== "--" && !isShelly(arg) && !isFlag(args[at + i]!));
    if (name === "make") return loose.every((arg) => known.has(arg.text));
    const sub = args[at]!.text;
    if (NO_NAMES.has(sub)) return loose.length === 0;
    return MANY_NAMES.has(sub) || loose.length <= 2;
  }
  if (name === "export") return args.every(isAssignment);
  if (COMMON_WORDS.has(name)) return isShelly(args[0]!) || args.some(isFlag);
  return TOOLS.has(name) && (args.some(isShelly) || (args.length === 1 && ONE_NAME.has(name) && !/^v?\d/.test(args[0]!.text)));
}

/**
 * O texto de um bloco sem linguagem é claramente um comando de shell POSIX. Todos os comandos dele precisam ser
 * reconhecidos, um a um: na dúvida é `false`, porque oferecer executar o que não é comando é pior do que não oferecer.
 */
export function looksLikeCommand(code: string): boolean {
  const commands = splitCommands(code);
  if (!commands) return false;
  // Variáveis soltas só acompanham um comando: sozinhas são um arquivo `.env`.
  const run = commands.filter(({ words }) => !words.every((word) => isAssignment(word)));
  // Vários caminhos sem argumento são uma lista de arquivos.
  const paths = run.filter(({ words }) => words.length === 1 && words[0]!.text.includes("/"));
  return run.length > 0 && paths.length < 2 && run.every(isCommand);
}

type CodeNode = {
  type?: string; lang?: string | null; value?: string; children?: CodeNode[];
  position?: { start: { offset?: number }; end: { offset?: number } };
};

/**
 * Plugin de remark: dá a linguagem [`PLAIN`] ao bloco cercado sem linguagem e [`PLAIN_COMMAND`] ao que também já fechou e
 * é um comando. O Streamdown não procura renderer para o bloco sem linguagem; com as duas no mesmo renderer, o bloco não é
 * remontado quando fecha.
 */
export function remarkPlainCommands() {
  return (tree: CodeNode, file: unknown) => {
    const source = String(file);
    const visit = (node: CodeNode) => {
      if (node.type === "code" && !node.lang) {
        const lines = source.slice(node.position?.start.offset, node.position?.end.offset).split(/\r\n|\r|\n/);
        const fence = /^(`{3,}|~{3,})/.exec(lines[0]!)?.[1];
        // O bloco recuado, sem cerca, segue como está.
        if (!fence) return;
        const value = node.value ?? "";
        const close = /^[ \t>]*(`{3,}|~{3,})[ \t]*$/.exec(lines.at(-1)!)?.[1];
        // A contagem separa a cerca final de uma linha do conteúdo parecida com ela.
        const closed = !!close && close.startsWith(fence) && lines.length === value.split("\n").length + 2;
        node.lang = closed && looksLikeCommand(value) ? PLAIN_COMMAND : PLAIN;
      }
      node.children?.forEach(visit);
    };
    visit(tree);
  };
}

/** Tira a cerca do fim do texto que ainda está chegando: até a linha acabar, ela pode ser outra coisa (três crases, `bash`...). */
export const withoutLooseFence = (text: string) => text.replace(/(^|\n)[ \t>]*(?:`{3,}|~{3,})$/, "$1");
