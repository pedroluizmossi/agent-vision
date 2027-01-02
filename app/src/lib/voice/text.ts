import type { VoiceContext } from "./tinyasr.worker";

const TERMS = new Map(Object.entries({
  "git hub": "GitHub", "github": "GitHub", "type script": "TypeScript", "javascript": "JavaScript",
  "cargo toml": "Cargo.toml", "cargo clipe": "cargo clippy", "cargo clippy": "cargo clippy",
  "package json": "package.json", "node js": "Node.js", "tokio": "tokio",
  "pull request": "pull request", "tiny asr": "TinyASR",
}));

/** O que o ditado sabe do lugar onde foi aberto. */
export interface VoicePlace {
  /** O vocabulário do projeto, uma grafia por linha: `termo` ou `como se fala = como se escreve`. */
  words: string;
  project?: string;
  branch?: string;
  files: readonly string[];
}

const spoken = (name: string) => name.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();

const vocabulary = (words: string) => words.slice(0, 4096).split("\n").flatMap((line) => {
  // Só o primeiro "=" separa: a grafia pode ter outros ("--dry-run=client").
  const [from, ...rest] = line.split("=");
  const key = from.trim();
  return key ? [{ from: key, to: rest.join("=").trim() || key }] : [];
});

/** As dicas para o reconhecedor, que passa a preferir estas palavras às parecidas. */
export function voiceContext({ words, project = "", branch = "" }: Omit<VoicePlace, "files">): VoiceContext {
  return {
    project: spoken(project),
    words: [...vocabulary(words).map(({ from }) => from), ...TERMS.values()].join(", "),
    branch: spoken(branch),
  };
}

// O `\b` do JavaScript só conhece ASCII: para ele, "está" acaba antes do "á".
const START = "(?<![\\p{L}\\p{N}_])";
const END = "(?![\\p{L}\\p{N}_])";
const HESITATION = new RegExp(`${START}(?:h+m+|u+h+|u+m+m+|ahn+)${END}[, ]*`, "giu");
const REPEATED = new RegExp(`${START}(\\p{L}{2,})(?:\\s+\\1)+${END}`, "giu");

/** Troca o que foi ouvido pela grafia do projeto. O vocabulário do usuário vale mais que os nomes achados no projeto. */
export function normalizeVoice(text: string, { words, project, branch, files }: VoicePlace, clean: boolean) {
  const dictionary = new Map(TERMS);
  const lower = text.toLowerCase();
  // Nome de uma palavra só fica de fora: trocaria uma palavra comum da frase. Na branch, duas ainda são comuns ("nova-tela").
  const add = (name: string | undefined, least: number) => {
    const key = spoken(name ?? "");
    if (key.split(" ").length >= least && lower.includes(key)) dictionary.set(key, name!);
  };
  for (const path of files) {
    const name = path.split("/").pop()!;
    if (name.includes(".")) add(name, 2);
  }
  add(branch, 3);
  add(project, 2);
  for (const { from, to } of vocabulary(words)) dictionary.set(from.toLowerCase(), to);
  const keys = [...dictionary.keys()].sort((a, b) => b.length - a.length).map(key => key.replace(/[.*+?^$()|[\]\\{}]/g, "\\$&"));
  const value = text.replace(new RegExp(`${START}(?:${keys.join("|")})${END}`, "giu"), match => dictionary.get(match.toLowerCase()) ?? match);
  return clean ? value.replace(HESITATION, "").replace(REPEATED, "$1").replace(/ +/g, " ").trim() : value;
}
