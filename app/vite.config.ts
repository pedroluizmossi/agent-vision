import { docIndex } from "./build/doc-index.ts";
import { narrowUiSdk } from "./build/narrow-has.ts";
import { pluginKit } from "./build/plugin-kit.ts";
import mdx from "@mdx-js/rollup";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const DAEMON_ADDR = process.env.VITE_AV_ADDR ?? "127.0.0.1:7317";

/** O arquivo `token` ao lado do banco do daemon: `AV_DB` ou a pasta de dados padrão (a de `dirs::data_dir`). */
function tokenFile(): string {
  if (process.env.AV_DB) return path.join(path.dirname(process.env.AV_DB), "token");
  const data =
    process.platform === "darwin"
      ? path.join(os.homedir(), "Library", "Application Support")
      : process.platform === "win32"
        ? (process.env.APPDATA ?? path.join(os.homedir(), "AppData", "Roaming"))
        : (process.env.XDG_DATA_HOME ?? path.join(os.homedir(), ".local", "share"));
  return path.join(data, "agent-vision", "token");
}

/** Lido a cada pedido: o daemon pode ter subido (e criado o arquivo) depois do Vite. */
function authorization(): string | undefined {
  try {
    const token = fs.readFileSync(tokenFile(), "utf8").trim();
    return token ? `Bearer ${token}` : undefined;
  } catch {
    return undefined;
  }
}

// Porta fixa: o Tauri aponta para ela e o daemon a aceita como origem.
export default defineConfig({
  plugins: [docIndex(path.resolve(import.meta.dirname, "../docs")), mdx({ include: /\.mdx$/ }), pluginKit(import.meta.dirname), react(), narrowUiSdk(), tailwindcss()],
  resolve: { dedupe: ["react", "react-dom"], alias: { "@": path.resolve(import.meta.dirname, "./src") } },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
    // No navegador o app fala com o daemon por aqui (caminhos relativos `/api`): o proxy põe o token
    // em cada pedido, inclusive no upgrade dos WebSockets, e o token não chega ao JavaScript.
    proxy: {
      "/api": {
        target: `http://${DAEMON_ADDR}`,
        ws: true,
        configure: (proxy) => {
          const inject = (req: { setHeader(name: string, value: string): void }) => {
            const value = authorization();
            if (value) req.setHeader("authorization", value);
          };
          proxy.on("proxyReq", inject);
          proxy.on("proxyReqWs", inject);
        },
      },
    },
  },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    target: "es2022",
    // A CSP do app desktop (`img-src 'self' blob:`) bloqueia `data:` no Chromium/CEF; manter SVGs
    // e outros arquivos pequenos como arquivos locais garante que ícones como `claude.svg` carreguem.
    assetsInlineLimit: 0,
    rolldownOptions: {
      output: {
        // Bibliotecas que o app carrega sempre ficam em pedaços próprios: o principal fica menor e
        // cada um tem cache separado. Só entram as usadas na abertura, para não antecipar o que
        // é carregado sob demanda (Monaco, xterm, linguagens do Shiki).
        codeSplitting: {
          groups: [
            { name: "react", test: /node_modules[\\/](react|react-dom|scheduler)[\\/]/, priority: 30 },
            { name: "tanstack", test: /node_modules[\\/]@tanstack[\\/]/, priority: 20 },
            { name: "ui-sdk-react", test: /node_modules[\\/]@ui-sdk[\\/]react[\\/]/, priority: 25 },
            { name: "ui-sdk", test: /node_modules[\\/]@ui-sdk[\\/]/, priority: 20 },
            { name: "i18n", test: /node_modules[\\/](i18next|react-i18next)[\\/]/, priority: 20 },
            // Parser de HTML usado pelo Markdown (rehype-raw); sozinho já passa de 300 kB.
            { name: "html-parser", test: /node_modules[\\/](parse5|entities)[\\/]/, priority: 15 },
            // Markdown da conversa (Streamdown e o parser). As linguagens do Shiki continuam à parte.
            {
              name: "markdown",
              test: /node_modules[\\/](streamdown|marked|unified|vfile[^\\/]*|micromark[^\\/]*|mdast-[^\\/]+|hast-[^\\/]+|unist-[^\\/]+|remark-[^\\/]+|rehype-[^\\/]+)[\\/]/,
              priority: 10,
            },
          ],
        },
      },
    },
  },
});
