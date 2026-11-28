import { describe, expect, test } from "vitest";
import type { SkillCandidate } from "@/api";
import { groupByOrigin, headerWarnings, parseSkillHeader, repeatedTargets, sourceName, twinsOf, validSkillName } from "@/lib/skills";

const candidate = (over: Partial<SkillCandidate>): SkillCandidate => ({
  origin: "claude", place: "user", name: "revisar", description: "", path: "/c/revisar", files: 0, hash: "h1", status: "new", ...over,
});

describe("skills", () => {
  test("agrupa na ordem dos providers, desconhecida depois e as criadas aqui no fim", () => {
    const groups = groupByOrigin(["local", "omp", "novo", "claude", "agents", "claude"], (o) => o);
    expect(groups.map((g) => g.origin)).toEqual(["claude", "omp", "agents", "novo", "local"]);
    expect(groups[0].items).toHaveLength(2);
  });

  test("acha a mesma skill em outras pastas e diz se é idêntica", () => {
    const a = candidate({});
    const b = candidate({ origin: "agents", path: "/a/revisar" });
    const c = candidate({ origin: "codex", path: "/x/revisar", hash: "h2" });
    expect(twinsOf(a, [a, b, c, candidate({ name: "outra", path: "/o" })]).map((t) => [t.candidate.origin, t.identical])).toEqual([
      ["agents", true],
      ["codex", false],
    ]);
  });

  test("lê o cabeçalho como o daemon", () => {
    expect(parseSkillHeader("---\nname: x\ndescription: >-\n  linha um\n  linha dois\n---\ncorpo")).toEqual({
      header: true, name: "x", description: "linha um linha dois",
    });
    expect(parseSkillHeader("# sem cabeçalho").header).toBe(false);
    expect(headerWarnings("---\nname: outra\n---\n", "revisar")).toEqual(["no_description", "name_mismatch"]);
    expect(headerWarnings("---\nname: revisar\ndescription: \"Faz.\"\n---\n", "revisar")).toEqual([]);
    expect(headerWarnings("corpo", "revisar")).toEqual(["no_header"]);
  });

  test("nomes, pasta de origem e escolhas repetidas", () => {
    expect(validSkillName("revisar-pr.v2")).toBe(true);
    expect(validSkillName("Revisar")).toBe(false);
    expect(sourceName({ origin: "claude", place: "user", path: "/h/.claude/skills/deploy/", hash: "", imported_at: "" })).toBe("deploy");
    expect(repeatedTargets(["a", "b", "a"])).toEqual(["a"]);
  });
});
