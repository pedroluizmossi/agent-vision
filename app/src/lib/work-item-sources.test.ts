import { expect, test } from "vitest";
import { closesItem, isBuiltinProvider, itemNumber, sourceBrand } from "./work-item-sources";

test("as embutidas têm marca e número próprios; outra fonte usa o padrão", () => {
  expect(isBuiltinProvider("github") && isBuiltinProvider("azure_devops")).toBe(true);
  expect(isBuiltinProvider("jira") || isBuiltinProvider("toString")).toBe(false);
  expect([sourceBrand("github"), sourceBrand("azure_devops"), sourceBrand("jira")]).toEqual(["github", "azure", "other"]);
  expect(itemNumber("github", "12")).toBe("#12");
  expect(itemNumber("azure_devops", "345", "Bug")).toBe("Bug 345");
  expect(itemNumber("azure_devops", "345")).toBe("#345");
  expect(itemNumber("jira", "PROJ-12", "Bug")).toBe("PROJ-12");
});

test("fechar o item pede confirmação", () => {
  expect(closesItem("github", { id: "closed", label: "Closed" })).toBe(true);
  expect(closesItem("github", { id: "open", label: "Open" })).toBe(false);
  for (const label of ["Closed", "Done", "Removed", "Resolved", "Completed", "Fechado", "Concluído"]) {
    expect(closesItem("azure_devops", { id: label, label })).toBe(true);
  }
  expect(closesItem("jira", { id: "31", label: "Feito / Concluído" })).toBe(true);
  for (const label of ["New", "Active", "Em andamento"]) {
    expect(closesItem("jira", { id: label, label })).toBe(false);
  }
});
