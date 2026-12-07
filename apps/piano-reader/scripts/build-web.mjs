import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const app = fileURLToPath(new URL("../", import.meta.url));
const workspace = fileURLToPath(new URL("../../../", import.meta.url));
const dist = join(app, "dist-web");
const web = join(dist, "web");
const cargo = (args, stdio = "inherit") => execFileSync("cargo", args, { cwd: workspace, stdio });
const target = "wasm32-unknown-unknown";
const { target_directory: targetDir } = JSON.parse(cargo(
  ["metadata", "--format-version", "1", "--no-deps", "--locked"], "pipe",
));

cargo(["build", "--locked", "--release", "--target", target, "-p", "piano-reader-web"]);
const wasm = join(targetDir, target, "release", "piano_reader_web.wasm");
const worker = join(app, "scripts/web/score-worker.mjs");
const revision = createHash("sha256").update(readFileSync(wasm)).update(readFileSync(worker)).digest("hex").slice(0, 16);
const parser = join(web, "parser-" + revision);
execFileSync(process.execPath, [process.env.npm_execpath, "run", "build", "--", "--mode", "web", "--outDir", "dist-web"],
  { cwd: app, stdio: "inherit", env: { ...process.env, VITE_SCORE_PARSER_REVISION: revision } });
mkdirSync(parser, { recursive: true });
execFileSync("wasm-bindgen", [
  "--target", "web", "--no-typescript", "--out-dir", parser, "--out-name", "score_parser", wasm,
], { cwd: workspace, stdio: "inherit" });
copyFileSync(worker, join(parser, "score-worker.mjs"));
copyFileSync(join(workspace, "crates/fm-vector/tests/fixtures/small.pdf"), join(web, "sample.pdf"));
for (const license of ["LICENSE-APACHE", "LICENSE-MIT", "LICENSE.md"]) {
  copyFileSync(join(workspace, license), join(dist, license));
}
writeFileSync(join(dist, ".nojekyll"), "");
