import { expect, test } from "vitest";
import i18n from "@/lib/i18n";
import { CUSTOM_SETTINGS } from "@/components/settings/custom";
import { BLOCK_ICON } from "@/components/settings/block-icons";
import { SETTINGS_PANELS } from "@/components/settings/panels";
import {
  SETTINGS,
  SETTINGS_AREAS,
  SETTINGS_SECTIONS,
  areaTopics,
  isModified,
  resetPatch,
  resolveSettingsView,
  searchPlaces,
  searchSettings,
} from "@/lib/settings-registry";
import { DEFAULT_SETTINGS, loadUserSettings } from "@/lib/user-settings";

test("toda configuração tem rótulo e descrição nos dois idiomas, id único e controle", () => {
  const ids = SETTINGS.map((def) => def.id);
  expect(new Set(ids).size).toBe(ids.length);
  for (const def of SETTINGS) {
    for (const lng of ["en", "pt-BR"]) {
      expect(i18n.exists(def.label, { lng }), `${def.id}: ${def.label} (${lng})`).toBe(true);
      if (def.description) expect(i18n.exists(def.description, { lng }), `${def.id}: ${def.description} (${lng})`).toBe(true);
      if (def.block) expect(i18n.exists(`settings.block.${def.block}`, { lng }), `bloco ${def.block} (${lng})`).toBe(true);
      if (def.topic) expect(i18n.exists(`settings.topic.${def.topic}`, { lng }), `tópico ${def.topic} (${lng})`).toBe(true);
      if (def.impact) {
        expect(i18n.exists(`settings.impact.${def.impact}`, { lng }), `impacto ${def.impact} (${lng})`).toBe(true);
        expect(i18n.exists(`settings.impactDesc.${def.impact}`, { lng }), `descrição de impacto ${def.impact} (${lng})`).toBe(true);
      }
    }
    if (def.kind === "custom") expect(CUSTOM_SETTINGS[def.id], def.id).toBeDefined();
    if (def.kind === "panel" && !def.agent) expect(SETTINGS_PANELS[def.id], def.id).toBeDefined();
    const topics = areaTopics(def.section) as readonly string[];
    if (topics.length > 0 && !def.agent) {
      expect(def.topic && topics.includes(def.topic), `${def.id} sem tópico válido em ${def.section}`).toBe(true);
    }
  }
});

test("as áreas da barra lateral têm rótulo nos dois idiomas e todo tópico tem conteúdo", () => {
  expect(SETTINGS_AREAS.map((area) => area.id)).toEqual(SETTINGS_SECTIONS);
  for (const area of SETTINGS_AREAS) {
    for (const lng of ["en", "pt-BR"]) {
      expect(i18n.exists(`settings.tab.${area.id}`, { lng }), `área ${area.id} (${lng})`).toBe(true);
    }
    expect(SETTINGS.some((def) => def.section === area.id), area.id).toBe(true);
    for (const topic of area.topics) {
      expect(SETTINGS.some((def) => def.section === area.id && def.topic === topic), `${area.id}/${topic}`).toBe(true);
    }
  }
  expect(resolveSettingsView("integrations")).toBe("extensions/providers");
  expect(resolveSettingsView("conversation")).toBe("conversation/messages");
  expect(resolveSettingsView("conversation/messages")).toBe("conversation/messages");
  expect(resolveSettingsView("conversation/details")).toBe("conversation/details");
  expect(resolveSettingsView("sidebar")).toBe("appearance/sidebar");
  expect(resolveSettingsView("vault")).toBe("security/vault");
  expect(resolveSettingsView("autonomy")).toBe("work/delegate");
  expect(resolveSettingsView("cost")).toBe("system/maintenance");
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
  expect(searchSettings("DENSIDADE", t).map((def) => def.id)).toEqual(["density", "detailDensity", "sidebarDensity"]);
  expect(searchSettings("animacoes", t).map((def) => def.id)).toContain("reduceMotion");
  expect(searchSettings("terminal inteira", t).map((def) => def.id)).toEqual(["terminalFullBleed"]);
  expect(searchSettings("   ", t)).toEqual([]);
  // "Tema e cor" inclui o Modo. A opção "Sistema" do Idioma não basta para dar resultado.
  const tema = searchSettings("tema", t).map((def) => def.id);
  expect(tema).toContain("preset");
  expect(tema).not.toContain("language");
  expect(tema).toContain("theme");
  expect(searchSettings("avatares", t).map((def) => def.id)).toContain("cliFaces");
  expect(searchSettings("chat imagens", t).map((def) => def.id)).toContain("toolImages");
});

test("todo bloco tem ícone, mora numa página só e junta no máximo 8 opções", () => {
  const blocks = new Map<string, { view: string; count: number }>();
  for (const def of SETTINGS) {
    if (!def.block) continue;
    const view = `${def.section}/${def.topic}`;
    const block = blocks.get(def.block) ?? { view, count: 0 };
    expect(block.view, def.id).toBe(view);
    blocks.set(def.block, { view, count: block.count + 1 });
  }
  for (const [block, { count }] of blocks) expect(count, block).toBeLessThanOrEqual(8);
  expect(Object.keys(BLOCK_ICON).sort()).toEqual([...blocks.keys()].sort());
  for (const Icon of Object.values(BLOCK_ICON)) expect(Icon).toBeTruthy();
});

test("a busca de lugares acha a página pelo nome ou apelido, e o bloco com a página dele", () => {
  const t = i18n.getFixedT("pt-BR");
  for (const query of ["voz", "microfone", "ditado", "falar"]) {
    expect(searchPlaces(query, t).map((place) => place.view), query).toContain("conversation/voice");
  }
  expect(searchPlaces("voz", t)).toEqual([
    { view: "conversation/voice", section: "conversation", topic: "voice", label: "Voz", location: "Conversa" },
  ]);
  expect(searchPlaces("MASCOTES", t)).toEqual([
    { view: "conversation/helpers", section: "conversation", topic: "helpers", label: "Ajudas e mascotes", location: "Conversa" },
    { view: "conversation/helpers", section: "conversation", topic: "helpers", block: "mascots", label: "Mascotes", location: "Conversa › Ajudas e mascotes" },
  ]);
  // O bloco com o nome da página não aparece duas vezes, e a área sem tópicos é uma página.
  expect(searchPlaces("tipografia", t).map((place) => place.block)).toEqual([undefined]);
  expect(searchPlaces("clis", t)).toEqual([{ view: "models", section: "models", label: "CLIs" }]);
  expect(searchPlaces("  ", t)).toEqual([]);
});

test("o painel descarta seções desconhecidas e duplicadas, completa as ausentes e limita a largura", () => {
  const previous = localStorage.getItem("av.settings");
  try {
    localStorage.setItem("av.settings", JSON.stringify({
      detailWidth: 2000, detailDensity: "grande",
      detailLayout: { order: ["notes", "notes", "antiga"], hidden: ["foo", "tree"], expanded: { usage: false, servers: 1 } },
    }));
    const settings = loadUserSettings();
    expect(settings.detailWidth).toBe(640);
    expect(settings.detailDensity).toBe("inherit");
    expect(settings.detailLayout).toEqual({
      order: ["notes", "environment", "links", "usage", "changes", "servers", "tree", "subagents", "background", "tools", "mcp"],
      hidden: ["tree"], expanded: { usage: false },
    });
  } finally {
    if (previous == null) localStorage.removeItem("av.settings");
    else localStorage.setItem("av.settings", previous);
  }
});

test("resolveSettingsView preserva páginas de settings_section de plugins em extensions", () => {
  expect(resolveSettingsView("extensions/plugin:demo-slots:sync")).toBe("extensions/plugin:demo-slots:sync");
  expect(resolveSettingsView("extensions/desconhecido")).toBe("extensions/plugins");
});
