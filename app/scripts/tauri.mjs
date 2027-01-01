// O `pnpm tauri`: a CLI do Tauri com o `xvfb-run` protegido de `xvfb.mjs` no PATH. Roda no mesmo processo, para o
// Ctrl+C e o código de saída continuarem sendo os dela.
//
// Ao gerar pacotes, compila antes o `av` que vai neles (`sidecar.mjs`).
//
// O app que ela abre leva o daemon dentro (`AV_EMBEDDED_DAEMON`): no `dev`, um daemon à parte continuaria com o código antigo depois de
// recompilar; no `build`, o empacotador do AppImage abre o app por uns segundos, e o daemon ficaria para trás.
//
// Não converta para TypeScript: com dois módulos `.ts` neste processo, a CLI termina às vezes com falha de segmentação
// (cerca de 1 em 4 execuções de `tauri --version` no Node 26.15).
import { createRequire } from "node:module";
import { withSidecar } from "./sidecar.mjs";
import { xvfbEnv } from "./xvfb.mjs";

Object.assign(process.env, xvfbEnv(process.env));
// O `libcef.so` abre `libpulse.so.0` por `dlopen`: sem `DEPLOY_PULSE=1`, o `quick-sharun` não a leva no AppImage e o
// CEF cai no ALSA cru, listando cada plugin PCM como microfone separado.
if (process.platform === "linux") process.env.DEPLOY_PULSE ??= "1";
process.env.AV_EMBEDDED_DAEMON ??= "1";
process.argv.splice(2, Infinity, ...withSidecar(process.argv.slice(2)));
createRequire(import.meta.url)("@tauri-apps/cli/tauri.js");
