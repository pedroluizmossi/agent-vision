import { accessSync, constants, statSync } from "node:fs";
import { delimiter, join } from "node:path";

const SHIM_DIR = join(import.meta.dirname, "bin");

/** @param {string} path */
function realXvfbRun(path) {
  return path
    .split(delimiter)
    .filter((dir) => dir && dir !== SHIM_DIR)
    .map((dir) => join(dir, "xvfb-run"))
    .find((file) => {
      try {
        accessSync(file, constants.X_OK);
        return statSync(file).isFile();
      } catch {
        return false;
      }
    });
}

/**
 * O que muda no ambiente da CLI do Tauri para gerar o AppImage sem tocar no display da sessão (#266).
 *
 * O empacotador baixa o `quick-sharun.sh` e o roda com o PATH herdado. Para achar as bibliotecas abertas com `dlopen`,
 * ele abre o app em `xvfb-run -d`, e com `-d` é o Xvfb que escolhe o display, sem olhar o `/tmp/.X<n>-lock`. Se o
 * compositor não cria o socket abstrato (o padrão do Hyprland), ele troca o `/tmp/.X11-unix/X<n>` da sessão pelo dele
 * e o apaga ao sair. O `bin/xvfb-run` na frente do PATH troca o `-d` por `-a`.
 *
 * Sem um `xvfb-run` instalado nada muda: o `quick-sharun.sh` precisa ver que ele falta.
 *
 * @param {NodeJS.ProcessEnv} env
 * @param {NodeJS.Platform} platform
 * @returns {Record<string, string>}
 */
export function xvfbEnv(env, platform = process.platform) {
  const path = env.PATH ?? "";
  const real = platform === "linux" ? realXvfbRun(path) : undefined;
  if (!real) return {};
  return {
    PATH: SHIM_DIR + delimiter + path,
    XVFB_RUN_REAL: real,
    // Os 5 s que o `quick-sharun.sh` deixa o app aberto, mais os 3 s que o `-a` gasta esperando o Xvfb.
    STRACE_TIME: env.STRACE_TIME ?? "8",
  };
}
