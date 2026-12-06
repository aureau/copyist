import { defineConfig } from "vite";

export default defineConfig({
  css: { postcss: { plugins: [] } },
  build: { target: "chrome130" },
  server: { host: "localhost", port: 1420, strictPort: true },
  clearScreen: false,
});
