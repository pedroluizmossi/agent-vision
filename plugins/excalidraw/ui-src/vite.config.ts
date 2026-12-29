import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import { viteSingleFile } from "vite-plugin-singlefile";
import path from "node:path";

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

export default defineConfig({
  plugins: [react(), viteSingleFile({ removeViteModuleLoader: true }), stripUpstreamFirebaseKey()],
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
