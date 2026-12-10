import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { build } from "esbuild";
import { chmod, copyFile, lstat, mkdir, mkdtemp, readFile, rename, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Build from this checkout regardless of the caller's working directory.
const website = path.dirname(fileURLToPath(import.meta.url));
const root = path.dirname(website);
const stage = await mkdtemp(path.join(website, ".stage-"));
const destination = path.join(website, "dist");
// Publish the production sources explicitly. Local verification files can coexist in this checkout.
const files = [
  "Cargo.toml", "Cargo.lock", "LICENSE", "README.md", "Dockerfile", ".dockerignore", ".gitattributes", ".gitignore",
  ".github/workflows/container.yml", ".github/workflows/pages.yml", "text-context.md",
  "benchmarks/comparison.md", "benchmarks/pipeline-timing.md", "benchmarks/buffering.md",
  "docs/architecture.md", "docs/browser-engine.md", "docs/container.md", "docs/native.md", "docs/protocol.md", "docs/threat-model.md",
  "generated/manifest.json", "generated/profile.hpp", "generated/profile.svh", "model/CMakeLists.txt",
  "model/auth.cpp", "model/auth.hpp", "model/filter.cpp", "model/gate.cpp", "model/gate.hpp",
  "policy/default.json", "rtl/boundary_gate.sv", "schema/order-entry.xml",
  "src/emit.rs", "src/main.rs", "src/profile.rs", "src/wire.rs",
  "website/.gitignore", "website/README.md", "website/build-engine.sh", "website/build.mjs", "website/engine-bridge.cpp",
  "website/engine.mjs", "website/index.html", "website/package-lock.json", "website/package.json",
  "website/policy-import.mjs", "website/release.html", "website/release.css",
  "website/social.png", "website/styles.css", "website/terrain.svg", "website/workbench.mjs",
  "website/artwork/README.md", "website/artwork/go.mod", "website/artwork/go.sum",
  "website/artwork/main.go", "website/artwork/social.go", "website/artwork/terrain.go",
].sort();
const featured = new Map([
  ["rtl/boundary_gate.sv", "SystemVerilog gate"], ["schema/order-entry.xml", "Wire schema"],
  ["policy/default.json", "Default policy"], ["docs/native.md", "Native filter integration"],
  ["docs/container.md", "Container quickstart"],
]);

// Source paths and labels are declared in the inventories above.
function sourceLink(file, label) {
  const content = label ? `${label}<code>${file}</code>` : file;
  return `<li><a href="./source/${file}" download="${path.posix.basename(file)}">${content}</a></li>`;
}

function fill(template, token, value) {
  if (!template.includes(token)) throw new Error(`Missing template token: ${token}`);
  return template.replaceAll(token, () => value);
}

try {
  const args = process.argv.slice(2);
  if (args.length === 2 && args[0] === "--engine-dir") {
    for (const file of ["gate.mjs", "gate.wasm"]) await copyFile(path.join(args[1], file), path.join(stage, file));
  } else if (!args.length) {
    execFileSync("bash", [path.join(website, "build-engine.sh"), stage], { cwd: root, stdio: "inherit" });
  } else {
    throw new Error("Usage: node website/build.mjs [--engine-dir <compiled engine directory>]");
  }

  const source = path.join(stage, "source");
  for (const name of files) {
    const input = path.join(root, name);
    if (!(await lstat(input)).isFile()) throw new Error(`Cannot publish non-regular source: ${name}`);
    const output = path.join(source, name);
    await mkdir(path.dirname(output), { recursive: true });
    await copyFile(input, output);
  }
  await writeFile(path.join(source, "index.json"), JSON.stringify(files));
  execFileSync("tar", ["-czf", path.join(stage, "boundary-source.tar.gz"), "-C", source, "."], { cwd: root });
  // Keep dotfiles in the archive and advertise only public source paths on Pages.
  const publicFiles = files.filter(name => !name.split("/").some(part => part.startsWith(".")));
  await writeFile(path.join(source, "index.json"), JSON.stringify(publicFiles));
  const hash = createHash("sha256");
  for (const name of ["gate.mjs", "gate.wasm"]) hash.update(await readFile(path.join(stage, name)));
  const revision = hash.digest("hex").slice(0, 16);
  const assets = path.join(stage, "assets");
  const entries = ["workbench.mjs", "styles.css", "release.css", "terrain.svg"];
  const outputs = await build({
    absWorkingDir: website, entryPoints: entries,
    outdir: assets, entryNames: "[name]-[hash]", bundle: true, minify: true, format: "esm",
    target: "es2020", outExtension: { ".js": ".mjs" }, loader: { ".svg": "copy" }, metafile: true,
    define: { BOUNDARY_GATE_MODULE: JSON.stringify(`../gate.mjs?v=${revision}`) },
  });
  // Keep the standalone engine module next to the compiled gate for native ES-module consumers.
  await build({
    entryPoints: [path.join(website, "engine.mjs")], outfile: path.join(stage, "engine.mjs"),
    minify: true, format: "esm", target: "es2020",
    define: { BOUNDARY_GATE_MODULE: JSON.stringify(`./gate.mjs?v=${revision}`) },
  });
  await copyFile(path.join(website, "social.png"), path.join(stage, "social.png"));
  const urls = new Map(Object.entries(outputs.metafile.outputs)
    .filter(([, info]) => entries.includes(info.entryPoint))
    .map(([output, info]) => [info.entryPoint, `./assets/${path.basename(output)}`]));
  async function page(name, dependencies) {
    let html = await readFile(path.join(website, name), "utf8");
    for (const file of dependencies) {
      if (!urls.has(file)) throw new Error(`Missing compiled asset: ${file}`);
      html = fill(html, `./${file}`, urls.get(file));
    }
    return html;
  }
  let html = await page("index.html", ["workbench.mjs", "styles.css", "terrain.svg"]);
  const release = await page("release.html", ["release.css", "terrain.svg"]);
  await writeFile(path.join(stage, "release.html"), release);
  html = fill(html, "<!-- featured-files -->", [...featured].map(([file, label]) => sourceLink(file, label)).join("\n"));
  html = fill(html, "<!-- all-files -->", publicFiles.map(file => sourceLink(file)).join("\n"));
  html = fill(html, "<!-- file-count -->", `${publicFiles.length} files`);
  await writeFile(path.join(stage, "index.html"), html);
  // GitHub Pages supplies its own headers. Compatible static hosts can use these rules.
  await writeFile(path.join(stage, "_headers"), "/assets/*\n  Cache-Control: public, max-age=31536000, immutable\n/*.html\n  Cache-Control: no-cache\n/\n  Cache-Control: no-cache\n");
  await writeFile(path.join(stage, ".nojekyll"), "");
  await chmod(stage, 0o755); // The deployment runner can differ from the container build user.
  await rm(destination, { recursive: true, force: true });
  await rename(stage, destination);
  console.log(`Built ${destination} with ${files.length} downloadable source files.`);
} finally {
  await rm(stage, { recursive: true, force: true });
}
