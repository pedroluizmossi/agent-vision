import { mergeConfig, defineConfig } from "vitest/config";
import viteConfig from "./vite.config.ts";

export default mergeConfig(
  viteConfig,
  defineConfig({
    test: {
      environment: "jsdom",
      setupFiles: ["./src/test/setup.ts"],
      // Os testes de UI montam o app inteiro; com a suíte toda em paralelo, 5 s às vezes não bastam.
      testTimeout: 15_000,
    },
  }),
);
