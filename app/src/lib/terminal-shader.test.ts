import { describe, expect, test } from "vitest";
import {
  SHADER_PRESETS,
  fragmentShader,
  effectSources,
  readEffects,
  shaderAnimates,
  userErrorLog,
} from "@/lib/terminal-shader";

describe("effectSources", () => {
  test("segue a ordem dos efeitos ligados", () => {
    expect(effectSources(["crt", "glow"], "")).toEqual([SHADER_PRESETS.crt, SHADER_PRESETS.glow]);
    expect(effectSources(["status", "rain"], "")).toEqual([SHADER_PRESETS.status, SHADER_PRESETS.rain]);
  });

  test("personalizado vazio fica de fora da cadeia", () => {
    expect(effectSources(["phosphor", "custom"], "  \n ")).toEqual([SHADER_PRESETS.phosphor]);
    expect(effectSources(["custom"], "void mainImage(out vec4 c, in vec2 f) {}")[0]).toContain("mainImage");
  });
});

test("a lista salva perde o que não é efeito e os repetidos, mantendo a ordem", () => {
  expect(readEffects(["crt", "vhs", "glow", "crt", 3])).toEqual(["crt", "glow"]);
  expect(readEffects("crt")).toEqual([]);
});

describe("fragmentShader", () => {
  test("põe as declarações do Shadertoy antes e o main depois", () => {
    const code = fragmentShader("void mainImage(out vec4 c, in vec2 f) { c = texture(iChannel0, f); }");
    expect(code.startsWith("#version 300 es\n")).toBe(true);
    expect(code).toContain("uniform sampler2D iChannel0;");
    expect(code).toContain("uniform vec3 iResolution;");
    expect(code).toMatch(/void main\(\) \{ mainImage\(avFragColor, gl_FragCoord\.xy\); \}\s*$/);
  });

  test("tira #version e precision vindos de outro lugar", () => {
    const code = fragmentShader("#version 330\nprecision mediump float;\nvoid mainImage(out vec4 c, in vec2 f) {}");
    expect(code.match(/#version/g)).toHaveLength(1);
    expect(code).not.toContain("mediump");
  });
});

test("o log do compilador aponta a linha do código do usuário", () => {
  const prelude = fragmentShader("").split("\n").findIndex((line) => line.startsWith("#define texture2D"));
  const line = prelude + 1 + 3;
  expect(userErrorLog(`ERROR: 0:${line}: 'foo' : undeclared identifier\0`)).toBe("ERROR: 0:3: 'foo' : undeclared identifier");
});

test("só os efeitos com iTime animam", () => {
  expect(shaderAnimates(SHADER_PRESETS.crt)).toBe(true);
  expect(shaderAnimates(SHADER_PRESETS.glow)).toBe(false);
  expect(shaderAnimates("float iTimeout;")).toBe(false);
});
