import { execFileSync } from "node:child_process";
import { chmod, copyFile, lstat, mkdir, mkdtemp, readFile, rename, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

// Build from this checkout regardless of the caller's working directory.
const website = path.dirname(fileURLToPath(import.meta.url));
const root = path.dirname(website);
const benchmarkSources = [
  "benchmarks/comparison.md", "benchmarks/simulation.md", "benchmarks/wide-simulation.txt",
  "benchmarks/README.md", "benchmarks/setup.cpp", "benchmarks/setup-host.csv",
  "synth/README.md", "synth/measure_ecp5.sh", "synth/summarize_ecp5.jq", "synth/ecp5.lpf",
  "synth/placement_harness.sv", "synth/results/summary.json",
  ...[8, 32, 64].map(width => `synth/results/nextpnr-${width}.json`),
];
const stage = await mkdtemp(path.join(website, ".stage-"));
const destination = path.join(website, "dist");
const runtimeFiles = ["index.html", "styles.css", "workbench.mjs", "engine.mjs", "policy-import.mjs"];
const roots = ["rtl", "generated", "schema", "policy", "src", "tests", "formal", "model", "docs", "website"];
const topLevel = ["Cargo.toml", "Cargo.lock", "LICENSE", "README.md", "Dockerfile", ".dockerignore",
  ".gitattributes", ".gitignore", ".github/workflows/pages.yml", ".github/workflows/container.yml", ...benchmarkSources];
const allowed = /\.(rs|cpp|hpp|sv|svh|md|json|xml|mjs|cjs|sh|html|css|svg)$/;

try {
  execFileSync("bash", [path.join(website, "build-engine.sh"), stage], { cwd: root, stdio: "inherit" });
  for (const name of runtimeFiles) await copyFile(path.join(website, name), path.join(stage, name));

  // The downloadable archive carries its inventory so it also builds outside Git.
  let tracked;
  try {
    tracked = JSON.parse(await readFile(path.join(root, "index.json"), "utf8"));
  } catch (error) {
    if (error.code !== "ENOENT") throw error;
    tracked = execFileSync("git", ["ls-files", "-z", "--", ...roots, ...topLevel], { cwd: root })
      .toString("utf8").split("\0").filter(Boolean);
  }
  const files = tracked.filter(name => {
    if (topLevel.includes(name)) return true;
    const parts = name.split("/");
    return roots.includes(parts[0]) && parts.length === 2 && /^[a-zA-Z0-9_.-]+$/.test(parts[1])
      && (name === "model/CMakeLists.txt" || name === "website/.gitignore" || allowed.test(name));
  }).sort();
  for (const required of ["rtl/boundary_gate.sv", "model/filter.cpp", "website/engine.mjs", "website/index.html", "Cargo.lock"]) {
    if (!files.includes(required)) throw new Error(`Missing source file: ${required}`);
  }
  const source = path.join(stage, "source");
  for (const required of benchmarkSources) {
    if (!files.includes(required)) throw new Error(`Missing benchmark source: ${required}`);
  }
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
