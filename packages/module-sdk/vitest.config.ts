import { fileURLToPath } from "node:url";
import { defineConfig } from "vitest/config";

const pkg = (name: string) => fileURLToPath(new URL(`../${name}/src/index.ts`, import.meta.url));

export default defineConfig({
  resolve: {
    alias: { "@orkestr/protocol": pkg("protocol"), "@orkestr/client": pkg("client") },
  },
  test: { environment: "node", include: ["src/**/*.test.ts"] },
});
