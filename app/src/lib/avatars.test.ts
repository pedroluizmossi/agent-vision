import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import { AVATAR_ART, AVATAR_COLORS, AVATAR_ICONS, artSvg, avatarHue, defaultAvatar, shownAvatar } from "./avatars";

const DIR = join(__dirname, "../assets/avatars");

describe("defaultAvatar", () => {
  test("é determinístico: o mesmo nome dá sempre a mesma arte", () => {
    expect(defaultAvatar("Revisor")).toEqual(defaultAvatar("Revisor"));
    expect(defaultAvatar("  revisor ")).toEqual(defaultAvatar("Revisor"));
    expect(defaultAvatar("Revisor").kind).toBe("art");
    expect(AVATAR_ART.some((a) => a.id === defaultAvatar("Revisor").id)).toBe(true);
  });

  test("a arte só de escolha fica fora do sorteio, e ninguém troca de avatar por causa dela", () => {
    const drawn = new Set(Array.from({ length: 400 }, (_, i) => defaultAvatar(`nome ${i}`).id));
    expect(drawn.size).toBe(AVATAR_ART.filter((a) => !a.pickOnly).length);
    expect(drawn.has("crow")).toBe(false);
    expect(shownAvatar({ kind: "art", id: "crow" }, "X")).toEqual({ kind: "art", id: "crow" });
  });

  test("nomes diferentes se espalham pelas artes", () => {
    const names = ["Implementador", "Revisor", "Investigador", "Tech lead", "Caçador de bugs", "Testador", "Integrador", "Docs", "Relatório", "QA", "Bot de PR"];
    expect(new Set(names.map((n) => defaultAvatar(n).id)).size).toBeGreaterThan(3);
  });
});

describe("shownAvatar", () => {
  test("cai na arte padrão quando a arte, o ícone ou a cor não existem nesta versão", () => {
    const fallback = defaultAvatar("X");
    expect(shownAvatar(null, "X")).toEqual(fallback);
    expect(shownAvatar({ kind: "art", id: "dragao" }, "X")).toEqual(fallback);
    expect(shownAvatar({ kind: "icon", icon: "nao-existe", color: "blue" }, "X")).toEqual(fallback);
    expect(shownAvatar({ kind: "icon", icon: "bot", color: "fucsia" }, "X")).toEqual(fallback);
    expect(shownAvatar({ kind: "icon", icon: "bot", color: "blue" }, "X")).toEqual({ kind: "icon", icon: "bot", color: "blue" });
    expect(shownAvatar({ kind: "image", id: "abc" }, "X")).toEqual({ kind: "image", id: "abc" });
  });
});

describe("artes", () => {
  test("há pelo menos 16, cada uma com o seu SVG, e todo SVG da pasta está na lista", () => {
    expect(AVATAR_ART.length).toBeGreaterThanOrEqual(16);
    const files = readdirSync(DIR).filter((f) => f.endsWith(".svg")).map((f) => f.replace(/\.svg$/, ""));
    expect(files.sort()).toEqual(AVATAR_ART.map((a) => a.id).sort());
    for (const art of AVATAR_ART) expect(artSvg(art.id), art.id).toBeTruthy();
  });

  test("os SVGs são limpos: 64x64, fundo pela cor do tema, sem script, fonte, id ou link", () => {
    for (const art of AVATAR_ART) {
      const svg = readFileSync(join(DIR, `${art.id}.svg`), "utf8");
      expect(svg, art.id).toMatch(/^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg" viewBox="0 0 64 64"/);
      expect(svg, art.id).toContain('<rect width="64" height="64" fill="currentColor"/>');
      // Embutidos várias vezes na mesma página: um `id` repetido quebraria os outros.
      expect(svg, art.id).not.toMatch(/<script|<text|<image|<foreignObject|\sid=|href=|on[a-z]+=|url\(/i);
    }
  });

  test("ids de arte, ícone e cor cabem na regra do daemon", () => {
    const valid = /^[a-z0-9-]{1,32}$/;
    for (const id of [...AVATAR_ART.map((a) => a.id), ...Object.keys(AVATAR_ICONS), ...Object.keys(AVATAR_COLORS)]) {
      expect(id).toMatch(valid);
    }
  });
});

test("ícone ou cor com nome de propriedade do objeto (`constructor`) cai na arte padrão", () => {
  expect(shownAvatar({ kind: "icon", icon: "constructor", color: "constructor" }, "Docs")).toEqual(defaultAvatar("Docs"));
  expect(shownAvatar({ kind: "icon", icon: Object.keys(AVATAR_ICONS)[0]!, color: "toString" }, "Docs")).toEqual(defaultAvatar("Docs"));
  expect(avatarHue({ kind: "icon", icon: "bot", color: "constructor" })).toBe(260);
});
