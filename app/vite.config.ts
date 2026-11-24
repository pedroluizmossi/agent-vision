import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// Porta fixa: o Tauri aponta para ela e o daemon a aceita como origem.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": path.resolve(import.meta.dirname, "./src") } },
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    target: "es2022",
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
