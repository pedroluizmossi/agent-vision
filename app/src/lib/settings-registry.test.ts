import { expect, test } from "vitest";
import i18n from "@/lib/i18n";
import { CUSTOM_SETTINGS } from "@/components/settings/custom";
import { SETTINGS_PANELS } from "@/components/settings/panels";
import {
  SECTION_GROUPS,
  SETTINGS,
  SETTINGS_SECTIONS,
  isModified,
  resetPatch,
  searchSettings,
} from "@/lib/settings-registry";
import { DEFAULT_SETTINGS } from "@/lib/user-settings";

test("toda configuração tem rótulo e descrição nos dois idiomas, id único e controle", () => {
  const ids = SETTINGS.map((def) => def.id);
  expect(new Set(ids).size).toBe(ids.length);
  for (const def of SETTINGS) {
    for (const lng of ["en", "pt-BR"]) {
      expect(i18n.exists(def.label, { lng }), `${def.id}: ${def.label} (${lng})`).toBe(true);
      if (def.description) expect(i18n.exists(def.description, { lng }), `${def.id}: ${def.description} (${lng})`).toBe(true);
      if (def.block) expect(i18n.exists(`settings.block.${def.block}`, { lng }), `bloco ${def.block} (${lng})`).toBe(true);
    }
    if (def.kind === "custom") expect(CUSTOM_SETTINGS[def.id], def.id).toBeDefined();
    if (def.kind === "panel") expect(SETTINGS_PANELS[def.id], def.id).toBeDefined();
  }
});

test("os grupos da barra lateral cobrem cada seção uma vez, e toda seção tem conteúdo", () => {
  expect(SECTION_GROUPS.flatMap((group) => group.sections).toSorted()).toEqual([...SETTINGS_SECTIONS].toSorted());
  for (const section of SETTINGS_SECTIONS) {
    expect(SETTINGS.some((def) => def.section === section), section).toBe(true);
  }
});

test("as opções de cada escolha aceitam o próprio valor e o padrão está entre elas", () => {
  const t = i18n.getFixedT("pt-BR");
  for (const def of SETTINGS) {
    if (def.kind !== "choice") continue;
    const values = def.options(t).map(([value]) => value);
    expect(values, def.id).toContain(def.get(DEFAULT_SETTINGS));
    for (const value of values) expect(def.set(value), `${def.id}=${value}`).not.toBeNull();
    expect(def.set("valor-que-nao-existe"), def.id).toBeNull();
  }
});

test("alterado e restaurar comparam com o padrão; o idioma fica de fora", () => {
  const settings = { ...DEFAULT_SETTINGS, density: "compact" as const, language: "pt-BR" as const };
  const density = SETTINGS.find((def) => def.id === "density")!;
  const language = SETTINGS.find((def) => def.id === "language")!;
  expect(isModified(density, settings)).toBe(true);
  expect(isModified(language, settings)).toBe(false);
  expect(resetPatch([density, language])).toEqual({ density: "comfortable" });
});

test("a busca ignora acentos e maiúsculas e exige todas as palavras", () => {
  const t = i18n.getFixedT("pt-BR");
  expect(searchSettings("DENSIDADE", t).map((def) => def.id)).toEqual(["density"]);
  expect(searchSettings("animacoes", t).map((def) => def.id)).toContain("reduceMotion");
  expect(searchSettings("terminal efeitos", t).map((def) => def.id)).toEqual(["terminalEffects"]);
  expect(searchSettings("   ", t)).toEqual([]);
  // Por início de palavra: "tema" acha o Tema, e não as opções "Sistema" do Idioma e do Modo.
  const tema = searchSettings("tema", t).map((def) => def.id);
  expect(tema).toContain("preset");
  expect(tema).not.toContain("language");
  expect(tema).not.toContain("theme");
});
