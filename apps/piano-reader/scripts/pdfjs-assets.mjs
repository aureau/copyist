import { cpSync, mkdirSync } from "node:fs";

const root = new URL("../", import.meta.url);
mkdirSync(new URL("public/pdfjs/", root), { recursive: true });
cpSync(new URL("node_modules/pdfjs-dist/LICENSE", root), new URL("public/pdfjs/LICENSE", root));
for (const dir of ["cmaps", "standard_fonts", "wasm", "iccs"]) {
  cpSync(new URL("node_modules/pdfjs-dist/" + dir, root), new URL("public/pdfjs/" + dir, root), {
    recursive: true,
  });
}
