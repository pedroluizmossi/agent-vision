import { expect, test } from "vitest";
import { sidecarFor } from "./sidecar.mjs";

test("o av só é compilado para os comandos que geram pacote", () => {
  for (const args of [[], ["dev"], ["icon", "x.svg"], ["build", "--no-bundle"], ["build", "--help"]]) expect(sidecarFor(args)).toBeNull();
  expect(sidecarFor(["build"])).toEqual({ target: null, debug: false });
  expect(sidecarFor(["bundle", "--bundles", "deb"])).toEqual({ target: null, debug: false });
});

test("o av segue o alvo e o perfil do app, e o que vem depois do -- é do cargo", () => {
  const target = "x86_64-pc-windows-msvc";
  expect(sidecarFor(["build", "--target", target])).toEqual({ target, debug: false });
  expect(sidecarFor(["build", "-d", "-t", target])).toEqual({ target, debug: true });
  expect(sidecarFor(["build", `--target=${target}`, "--", "--debug"])).toEqual({ target, debug: false });
});
