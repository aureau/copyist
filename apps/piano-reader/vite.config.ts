import { defineConfig } from "vite";

export default defineConfig(({ mode }) => ({
  base: mode === "web" ? "./" : "/",
  css: { postcss: { plugins: [] } },
  build: { target: mode === "web" ? "es2022" : "chrome130" },
  resolve: {
    alias: mode === "web" ? [
      { find: /^pdfjs-dist$/, replacement: "pdfjs-dist/legacy/build/pdf.mjs" },
      { find: /^pdfjs-dist\/build\//, replacement: "pdfjs-dist/legacy/build/" },
    ] : [],
  },
  server: { host: "localhost", port: 1420, strictPort: true },
  clearScreen: false,
}));
