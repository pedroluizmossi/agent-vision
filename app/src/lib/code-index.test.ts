import { expect, test } from "vitest";
import type { CodeIndexOverview } from "@/api";
import { dependentPrompt, drift, libLine, outdatedPrompt, vulnLabel, vulnPrompt } from "@/lib/code-index";

const vulns: NonNullable<CodeIndexOverview["vulnerabilities"]> = {
  critical: 1, high: 0, medium: 0, low: 0, stale: false, fetched_at: null, project_url: null,
  libs: [
    { lib: "org.jsoup:jsoup", version: "1.18.1", worst: "CRITICAL", ids: ["CVE-1"] },
    { lib: "lib-sem-versao", version: null, worst: null, ids: [] },
  ],
};

test("cada biblioteca vira uma linha com versão, gravidade e ids", () => {
  expect(vulnLabel(vulns.libs[0])).toBe("org.jsoup:jsoup@1.18.1 (CRITICAL): CVE-1");
  expect(vulnLabel(vulns.libs[1])).toBe("lib-sem-versao");
  const prompt = vulnPrompt("pedidos", vulns, { intro: (r) => `Corrija ${r}:`, instructions: "Rode os testes." });
  expect(prompt).toBe("Corrija pedidos:\n\n- org.jsoup:jsoup@1.18.1 (CRITICAL): CVE-1\n- lib-sem-versao\n\nRode os testes.\n");
});

test("posição do HEAD em relação ao commit indexado", () => {
  const at = (local: CodeIndexOverview["local"]) => drift({ local } as CodeIndexOverview);
  expect(at(null)).toBe("unknown");
  expect(at({ head: "a", ahead: 0, behind: 0 })).toBe("same");
  expect(at({ head: "a", ahead: 2, behind: 0 })).toBe("ahead");
  expect(at({ head: "a", ahead: 0, behind: 1 })).toBe("behind");
  expect(at({ head: "a", ahead: 1, behind: 1 })).toBe("diverged");
});

test("prompts de atualização listam versão atual, a última e onde está declarada", () => {
  const labels = { intro: (r: string) => `De ${r}:`, instructions: "Rode os testes." };
  const lib = { lib: "br.acme:a", version: "1.0", latest: "1.2", behind: true, path: "pom.xml", line: 3 };
  const same = { lib: "br.acme:b", version: "2.0", latest: "2.0", behind: false, path: null, line: null };
  expect(libLine(lib, "auditoria")).toBe("- br.acme:a: 1.0 → 1.2 (pom.xml:3) [auditoria]");
  expect(libLine(same)).toBe("- br.acme:b: 2.0");
  expect(outdatedPrompt("pedidos", [{ ...lib, repo: "auditoria" }], labels))
    .toBe("De pedidos:\n\n- br.acme:a: 1.0 → 1.2 (pom.xml:3) [auditoria]\n\nRode os testes.\n");
  // Só as atrasadas; se nenhuma estiver, vão todas (o pedido ainda faz sentido como revisão).
  expect(dependentPrompt("pedidos", [lib, same], labels)).toContain("br.acme:a");
  expect(dependentPrompt("pedidos", [lib, same], labels)).not.toContain("br.acme:b");
  expect(dependentPrompt("pedidos", [same], labels)).toContain("br.acme:b");
});
