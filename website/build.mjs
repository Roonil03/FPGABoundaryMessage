import { execFileSync } from "node:child_process";
import { chmod, copyFile, lstat, mkdir, mkdtemp, rename, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Build from this checkout regardless of the caller's working directory.
const website = path.dirname(fileURLToPath(import.meta.url));
const root = path.dirname(website);
const stage = await mkdtemp(path.join(website, ".stage-"));
const destination = path.join(website, "dist");
const runtimeFiles = ["index.html", "styles.css", "workbench.mjs", "engine.mjs", "policy-import.mjs"];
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
  ...runtimeFiles.map(name => `website/${name}`),
].sort();

try {
  execFileSync("bash", [path.join(website, "build-engine.sh"), stage], { cwd: root, stdio: "inherit" });
  for (const name of runtimeFiles) await copyFile(path.join(website, name), path.join(stage, name));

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
  // The official Pages uploader excludes .github directories. Keep workflows
  // in the downloadable archive and advertise only files served individually.
  await writeFile(path.join(source, "index.json"), JSON.stringify(files.filter(name => !name.startsWith(".github/"))));
  await writeFile(path.join(stage, ".nojekyll"), "");
  await chmod(stage, 0o755); // The deployment runner can differ from the container build user.
  await rm(destination, { recursive: true, force: true });
  await rename(stage, destination);
  console.log(`Built ${destination} with ${files.length} downloadable source files.`);
} finally {
  await rm(stage, { recursive: true, force: true });
}
