import path from "node:path";
import { build, type Plugin } from "vite";

const NAME = "virtual:av-plugin-kit";

/**
 * `virtual:av-plugin-kit`: o kit das telas de plugin (`src/plugin-kit`) como texto, num script só e sem `import`. A tela roda sem rede,
 * então nada nele pode vir de outro arquivo.
 */
export function pluginKit(root: string): Plugin {
  const folder = path.join(root, "src/plugin-kit");
  return {
    name: "av-plugin-kit",
    resolveId(id) {
      if (id === NAME) return "\0" + NAME;
    },
    async load(id) {
      if (id !== "\0" + NAME) return;
      for (const file of ["kit.ts", "bridge.ts"]) this.addWatchFile(path.join(folder, file));
      const output = await build({
        root,
        configFile: false,
        logLevel: "warn",
        define: { "process.env.NODE_ENV": JSON.stringify("production") },
        build: {
          write: false,
          target: "es2022",
          minify: true,
          lib: { entry: path.join(folder, "kit.ts"), formats: ["iife"], name: "AvPluginKit" },
        },
      });
      const files = [output].flat().flatMap((result) => ("output" in result ? result.output : []));
      const [script] = files;
      if (files.length !== 1 || script?.type !== "chunk") throw new Error("o kit das telas de plugin precisa sair num arquivo só");
      return `export default ${JSON.stringify(script.code)};`;
    },
  };
}
