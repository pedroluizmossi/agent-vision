import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import type { Plugin } from "vite";

const MIT = `Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.`;

/** As fontes embutidas, com o aviso que cada arquivo traz na tabela `name`. */
const FONTS: [name: string, license: string, copyright: string][] = [
  ["Assistant", "OFL-1.1", "Copyright 2020 The Assistant Project Authors (https://github.com/hafontia/Assistant). Copyright 2010 The Source Sans Pro Authors (https://github.com/adobe-fonts/source-sans-pro), with Reserved Font Name 'Source'."],
  ["Cascadia Code", "OFL-1.1", "© 2020 Microsoft Corporation. All Rights Reserved. (https://github.com/microsoft/cascadia-code)"],
  ["Comic Shanns", "MIT", "Copyright (c) 2018 Shannon Miwa\nCopyright (c) 2023 Jesus Gonzalez\nCopyright (c) 2023 Rodrigo Batista de Moraes\nCopyright (c) 2024 Fini Jastrow\nCopyright (c) 2024 Kyle Beechly"],
  ["Excalifont", "OFL-1.1", "Copyright (c) 2024 by Excalidraw. (https://plus.excalidraw.com/excalifont)"],
  ["Lilita One", "OFL-1.1", "Copyright (c) 2011 Juan Montoreano (juan@remolacha.biz), with Reserved Font Names \"Lilita One\""],
  ["Nunito", "OFL-1.1", "Copyright 2014 The Nunito Project Authors (https://github.com/googlefonts/nunito)"],
  ["Virgil", "OFL-1.1", "Copyright (c) 2011 by Your Own Font Foundry. All rights reserved."],
];

/** Pacotes publicados sem o arquivo de licença. */
const COPYRIGHT: Record<string, string> = {
  "@excalidraw/excalidraw": "Copyright (c) 2020 Excalidraw",
};

function packageOf(id: string): string | null {
  const at = id.lastIndexOf("/node_modules/");
  if (at === -1) return null;
  const rest = id.slice(at + "/node_modules/".length).split("/");
  return path.join(id.slice(0, at), "node_modules", ...rest.slice(0, rest[0].startsWith("@") ? 2 : 1));
}

/** Escreve os avisos de licença do que o `board.html` redistribui: cada pacote que entrou no build e as fontes. */
export function thirdPartyNotices(output: string): Plugin {
  return {
    name: "third-party-notices",
    generateBundle() {
      const folders = new Set<string>();
      for (const id of this.getModuleIds()) {
        const folder = packageOf(id.replaceAll("\\", "/").replace(/^\0/, "").split("?")[0]);
        if (folder && existsSync(path.join(folder, "package.json"))) folders.add(folder);
      }
      const sections = new Map<string, string>();
      for (const folder of folders) {
        const pkg = JSON.parse(readFileSync(path.join(folder, "package.json"), "utf8"));
        const license = typeof pkg.license === "string" ? pkg.license : pkg.license?.type ?? pkg.licenses?.[0]?.type ?? "";
        const file = readdirSync(folder).filter((name) => /^(licen[sc]e|copying)/i.test(name)).sort()[0];
        const author = typeof pkg.author === "string" ? pkg.author : pkg.author?.name;
        const body = file
          ? readFileSync(path.join(folder, file), "utf8").replaceAll("\r\n", "\n").trim()
          : [COPYRIGHT[pkg.name] ?? (author ? `Copyright (c) ${author}` : ""), license === "MIT" ? MIT : ""].filter(Boolean).join("\n\n");
        if (!license && !body) this.warn(`${pkg.name} não diz a licença`);
        sections.set(`${pkg.name} ${pkg.version}`, `${pkg.name} ${pkg.version}${license ? ` (${license})` : ""}\n\n${body}`);
      }
      const packages = [...sections.keys()].sort().map((key) => sections.get(key)!);
      const fonts = FONTS.map(([name, license, copyright]) => `${name} (${license})\n${copyright}`);
      const ofl = readFileSync(path.join(import.meta.dirname, "licenses/OFL-1.1.txt"), "utf8").trim();
      const rule = `\n\n${"=".repeat(80)}\n\n`;
      writeFileSync(output, [
        "Avisos de terceiros do plugin Excalidraw\n\nO arquivo ui/board.html redistribui os pacotes e as fontes abaixo, cada um sob a própria licença.\nEste arquivo é gerado pelo build da interface (ui-src): não o edite.",
        ...packages,
        `Fontes\n\n${fonts.join("\n\n")}\n\nAs fontes sob OFL-1.1 seguem a licença abaixo. A Comic Shanns segue a licença MIT, a mesma dos pacotes acima.`,
        ofl,
      ].join(rule) + "\n");
    },
  };
}
