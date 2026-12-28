import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { xvfbEnv } from "./xvfb.mjs";

// Nenhum teste sobe um servidor X: o `xvfb-run` do PATH é falso e só mostra o que recebeu.
describe.skipIf(process.platform !== "linux")("xvfb-run do build do AppImage", () => {
  let bin = "";
  beforeEach(() => {
    bin = mkdtempSync(join(tmpdir(), "av-xvfb-"));
    writeFileSync(join(bin, "xvfb-run"), "#!/bin/sh\nprintf '%s\\n' \"$@\"\n", { mode: 0o755 });
  });
  afterEach(() => rmSync(bin, { recursive: true }));

  const run = (command) => {
    const env = { PATH: `${bin}:/usr/bin:/bin` };
    return execFileSync("/bin/sh", ["-c", command], { env: { ...env, ...xvfbEnv(env) }, encoding: "utf8" }).trimEnd().split("\n");
  };

  test("não deixa o Xvfb escolher o display", () => {
    // O comando que o `quick-sharun.sh` monta em `_set_xvfb_cmd`. O `-d` depois do `--` é do app.
    expect(run("xvfb-run -d -w 0.5 -- env LD_DEBUG=libs app -d")).toEqual(
      ["-a", "-w", "0.5", "-w", "3", "--", "env", "LD_DEBUG=libs", "app", "-d"],
    );
    expect(run("xvfb-run --auto-display app --auto-display")).toEqual(["-a", "-w", "3", "app", "--auto-display"]);
  });

  test("repassa o resto como veio", () => {
    expect(run("xvfb-run --help")).toEqual(["--help"]);
    expect(run("xvfb-run -a -s '-screen 0 1x1x24' -- app -w 1")).toEqual(["-a", "-s", "-screen 0 1x1x24", "--", "app", "-w", "1"]);
  });

  test("só entra no Linux com um xvfb-run instalado, e nunca aponta para si mesmo", () => {
    const env = xvfbEnv({ PATH: bin });
    expect(env.XVFB_RUN_REAL).toBe(join(bin, "xvfb-run"));
    expect(xvfbEnv(env).XVFB_RUN_REAL).toBe(env.XVFB_RUN_REAL);
    expect(xvfbEnv({ PATH: "/nao-existe" })).toEqual({});
    expect(xvfbEnv({ PATH: bin }, "win32")).toEqual({});
  });
});
