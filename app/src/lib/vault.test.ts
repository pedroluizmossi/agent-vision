import { expect, test } from "vitest";
import type { TFunction } from "i18next";
import { missingSecrets, validVaultName, vaultUseLabel } from "@/lib/vault";

test("nome do cofre: simples ou escopado em três partes", () => {
  expect(validVaultName("jira")).toBe(true);
  expect(validVaultName("JIRA_token-2")).toBe(true);
  expect(validVaultName("loja/dify/api_key")).toBe(true);
  expect(validVaultName("a".repeat(64))).toBe(true);
  expect(validVaultName("a".repeat(65))).toBe(false);
  expect(validVaultName("1jira")).toBe(false);
  expect(validVaultName("")).toBe(false);
  expect(validVaultName("loja/dify")).toBe(false);
  expect(validVaultName("loja//x")).toBe(false);
  expect(validVaultName("com espaço")).toBe(false);
});

test("uso do cofre vira texto, e um tipo novo aparece como veio", () => {
  const t = ((key: string, values?: { name?: string }) => (values?.name !== undefined ? `${key}:${values.name}` : key)) as unknown as TFunction;
  expect(vaultUseLabel(t, { kind: "connection", name: "jira" })).toBe("vault.use.connection:jira");
  expect(vaultUseLabel(t, { kind: "novo", name: "x" })).toBe("novo x");
});

test("faltando é só o citado sem valor", () => {
  const base = { created_at: null };
  const list = missingSecrets([
    { ...base, name: "a", defined: false, used_by: [{ kind: "connection", name: "a" }] },
    { ...base, name: "b", defined: false, used_by: [] },
    { ...base, name: "c", defined: true, used_by: [{ kind: "connection", name: "c" }] },
  ]);
  expect(list.map((s) => s.name)).toEqual(["a"]);
});
