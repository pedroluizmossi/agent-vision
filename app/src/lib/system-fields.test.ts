import { expect, test } from "vitest";
import i18n from "@/lib/i18n";
import { en as enFoundation, pt as ptFoundation } from "@/locales/foundation";

const en: Record<string, string> = enFoundation;
const pt: Record<string, string> = ptFoundation;
import { SYSTEM_FIELDS, SYSTEM_GROUPS, fieldOrigin, searchSystemFields, shownEnv, systemField } from "@/lib/system-fields";

test("toda linha tem id único, grupo conhecido e rótulo nos dois idiomas", () => {
  expect(new Set(SYSTEM_FIELDS.map((f) => f.id)).size).toBe(SYSTEM_FIELDS.length);
  for (const field of SYSTEM_FIELDS) {
    expect(SYSTEM_GROUPS).toContain(field.group);
    if (!field.name) {
      expect(en[field.label!], field.id).toBeTruthy();
      expect(pt[field.label!], field.id).toBeTruthy();
    }
  }
  for (const group of SYSTEM_GROUPS) expect(pt[`settings.system.group.${group}`], group).toBeTruthy();
});

test("a busca acha pela variável inteira, por pedaço dela e por palavra-chave", async () => {
  await i18n.changeLanguage("pt-BR");
  const t = i18n.t.bind(i18n);
  const ids = (query: string) => searchSystemFields(query, t).map((f) => f.id);
  expect(ids("AV_MAX_RUNNING")).toEqual(["maxRunning"]);
  expect(ids("max_running")).toEqual(["maxRunning"]);
  expect(ids("bubblewrap")).toEqual(["pluginSandbox"]);
  expect(ids("AV_JDK_DIRS")).toEqual(["jdkDirs"]);
  expect(ids("av_codex")).toEqual(["cli.codex"]);
  expect(ids("")).toEqual([]);
});

test("a origem só diz padrão quando sabe: variável definida, ausente ou configuração salva", () => {
  const running = systemField("maxRunning")!;
  expect(fieldOrigin(running, ["AV_MAX_RUNNING"])).toBe("env");
  expect(fieldOrigin(running, [])).toBe("default");
  expect(fieldOrigin(running, undefined)).toBeUndefined();
  expect(fieldOrigin(systemField("benchmarks")!, [])).toBe("saved");
  expect(fieldOrigin(systemField("version")!, [])).toBeUndefined();
});

test("a variável com o nome antigo conta como definida e aparece na linha só para quem a usa", () => {
  const links = systemField("conversationLinks")!;
  expect(fieldOrigin(links, ["AV_GITHUB_LINKS"])).toBe("env");
  expect(shownEnv(links, ["AV_GITHUB_LINKS"])).toEqual(["AV_CONVERSATION_LINKS", "AV_GITHUB_LINKS"]);
  expect(shownEnv(links, [])).toEqual(["AV_CONVERSATION_LINKS"]);
  expect(searchSystemFields("AV_GITHUB_STATUS_SECS", i18n.t.bind(i18n)).map((f) => f.id)).toEqual(["repoStatusCache"]);
});
