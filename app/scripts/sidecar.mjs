// O `av` que vai dentro dos pacotes do app (ADR 0119): o `pnpm tauri build` o compila antes e o entrega ao empacotador como `externalBin`.
//
// Ele fica fora do `tauri.conf.json` porque o `tauri-build` exige o arquivo até para conferir o código do app (`cargo clippy -p agent-vision-app`).
import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { join } from "node:path";

const ROOT = join(import.meta.dirname, "../..");
const BINARIES = join(import.meta.dirname, "../src-tauri/binaries");

/**
 * O que compilar para os argumentos da CLI do Tauri; `null` quando o comando não gera pacote.
 *
 * @param {string[]} args
 * @returns {{ target: string | null, debug: boolean } | null}
 */
export function sidecarFor(args) {
  const end = args.indexOf("--");
  const own = end < 0 ? args : args.slice(0, end);
  if (!["build", "bundle"].includes(own[0] ?? "") || own.some((arg) => ["--no-bundle", "-h", "--help"].includes(arg))) return null;
  const at = own.findIndex((arg) => arg === "-t" || arg === "--target");
  const target = at < 0 ? own.find((arg) => arg.startsWith("--target="))?.slice("--target=".length) : own[at + 1];
  return { target: target ?? null, debug: own.some((arg) => arg === "-d" || arg === "--debug") };
}

/**
 * Compila o `av` e devolve os argumentos com ele no pacote.
 *
 * @param {string[]} args
 */
export function withSidecar(args) {
  const wanted = sidecarFor(args);
  if (!wanted) return args;
  const cargo = ["build", "--locked", "-p", "av"];
  if (!wanted.debug) cargo.push("--release");
  if (wanted.target) cargo.push("--target", wanted.target);
  execFileSync("cargo", cargo, { cwd: ROOT, stdio: "inherit" });

  const read = (/** @type {string} */ program, /** @type {string[]} */ list) => execFileSync(program, list, { cwd: ROOT, encoding: "utf8", maxBuffer: 64 << 20 });
  const triple = wanted.target ?? /^host: (.+)$/m.exec(read("rustc", ["-vV"]))?.[1]?.trim();
  if (!triple) throw new Error("o rustc não disse qual é este sistema");
  const suffix = triple.includes("windows") ? ".exe" : "";
  const out = JSON.parse(read("cargo", ["metadata", "--no-deps", "--format-version", "1"])).target_directory;
  mkdirSync(BINARIES, { recursive: true });
  copyFileSync(join(out, wanted.target ?? "", wanted.debug ? "debug" : "release", `av${suffix}`), join(BINARIES, `av-${triple}${suffix}`));
  return [args[0], "--config", JSON.stringify({ bundle: { externalBin: ["binaries/av"] } }), ...args.slice(1)];
}
