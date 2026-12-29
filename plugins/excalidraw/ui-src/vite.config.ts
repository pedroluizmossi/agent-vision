import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { viteSingleFile } from "vite-plugin-singlefile";
import { readFileSync } from "node:fs";
import path from "node:path";
import { thirdPartyNotices } from "./notices.ts";

/** Remove a chave pública de Firebase embutida no pacote upstream `@excalidraw/excalidraw` (não usada offline). */
function stripUpstreamFirebaseKey(): Plugin {
  return {
    name: "strip-upstream-firebase-key",
    enforce: "post",
    generateBundle(_, bundle) {
      for (const asset of Object.values(bundle)) {
        if (asset.type === "asset" && typeof asset.source === "string") {
          asset.source = asset.source.replace(/AIza[0-9A-Za-z_-]{35}/g, "");
        } else if (asset.type === "chunk" && typeof asset.code === "string") {
          asset.code = asset.code.replace(/AIza[0-9A-Za-z_-]{35}/g, "");
        }
      }
    },
  };
}

/**
 * Embute as fontes do desenho. O pacote as busca pela rede (`./fonts/…`), que a CSP do iframe bloqueia, mas aceita um endereço
 * `data:` no lugar. Ficam de fora a Xiaolai (chinês, japonês e coreano), de 13 MB, e a Liberation, que o editor não oferece.
 */
function inlineDrawingFonts(): Plugin {
  return {
    name: "inline-drawing-fonts",
    enforce: "pre",
    transform(code, id) {
      if (!id.includes("/@excalidraw/excalidraw/dist/") || !code.includes("./fonts/")) return;
      const folder = path.dirname(id.split("?")[0]);
      return {
        code: code.replace(/"(\.\/fonts\/(?:Cascadia|ComicShanns|Excalifont|Lilita|Nunito|Virgil)\/[^"]+\.woff2)"/g, (_, file) =>
          `"data:font/woff2;base64,${readFileSync(path.join(folder, file)).toString("base64")}"`),
        map: null,
      };
    },
  };
}

export default defineConfig({
  plugins: [inlineDrawingFonts(), thirdPartyNotices(path.resolve(import.meta.dirname, "../THIRD_PARTY_NOTICES.txt")), react(), viteSingleFile({ removeViteModuleLoader: true }), stripUpstreamFirebaseKey()],
  define: {
    "process.env.IS_PREACT": JSON.stringify("false"),
  },
  build: {
    outDir: path.resolve(import.meta.dirname, "../ui"),
    emptyOutDir: true,
    assetsInlineLimit: 100_000_000,
    cssCodeSplit: false,
    rollupOptions: {
      input: path.resolve(import.meta.dirname, "board.html"),
    },
  },
});
