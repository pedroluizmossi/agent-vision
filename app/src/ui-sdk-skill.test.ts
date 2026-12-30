import fs from "node:fs";
import path from "node:path";
import { expect, test } from "vitest";

const app = path.resolve(import.meta.dirname, "..");
const installed = path.join(app, "node_modules/@ui-sdk/core/skills/ui-sdk");

function read(folder: string) {
  const files = fs.readdirSync(folder, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile());
  return Object.fromEntries(files.map((entry) => {
    const file = path.join(entry.parentPath, entry.name);
    return [path.relative(folder, file).replaceAll("\\", "/"), fs.readFileSync(file, "utf8").replaceAll("\r\n", "\n")];
  }).sort());
}

test.each([".claude", ".agents"])("a skill ui-sdk de %s é a do pacote instalado", (folder) => {
  const hint = "atualize com `npx skills update ui-sdk -p`, na raiz do repositório";
  expect(read(path.join(app, "..", folder, "skills/ui-sdk")), hint).toEqual(read(installed));
});
