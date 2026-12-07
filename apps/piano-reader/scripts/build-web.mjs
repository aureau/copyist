import { execFileSync } from "node:child_process";
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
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
execFileSync(process.execPath, [process.env.npm_execpath, "run", "build", "--", "--mode", "web", "--outDir", "dist-web"],
  { cwd: app, stdio: "inherit" });
mkdirSync(web, { recursive: true });
execFileSync("wasm-bindgen", [
  "--target", "web", "--no-typescript", "--out-dir", web, "--out-name", "score_parser",
  join(targetDir, target, "release", "piano_reader_web.wasm"),
], { cwd: workspace, stdio: "inherit" });
copyFileSync(join(app, "scripts/web/score-worker.mjs"), join(web, "score-worker.mjs"));
copyFileSync(join(workspace, "crates/fm-vector/tests/fixtures/small.pdf"), join(web, "sample.pdf"));
for (const license of ["LICENSE-APACHE", "LICENSE-MIT", "LICENSE.md"]) {
  copyFileSync(join(workspace, license), join(dist, license));
}
writeFileSync(join(dist, ".nojekyll"), "");
