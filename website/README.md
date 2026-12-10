# Build the static workbench

Install Node.js 18 or newer with npm, Bash, tar, Yosys with its CXXRTL development headers, and Emscripten. Ubuntu 24.04 supplies `nodejs npm tar yosys yosys-dev emscripten`. From a checkout or extracted source archive, run

```sh
npm ci --prefix website --ignore-scripts
node website/build.mjs
```

Serve `website/dist/` over HTTPS or localhost, with `.wasm` as `application/wasm` and `.mjs` as JavaScript. Navigation, code links and runtime assets support a project subpath. Canonical and social URLs identify the public GitHub Pages deployment. A browser needs WebAssembly and Web Crypto. Frames, policy and session state stay in the tab.

The production build minifies CSS and JavaScript, loads the compiled gate separately from the interface, fingerprints the interface assets and versions the loader and WASM requests together. The [release notes](release.html) load without JavaScript or WebAssembly. Source links also work with JavaScript disabled. Both pages use system fonts. GitHub Pages manages its response headers. The output includes root-mount caching rules in `_headers` for hosts that support it. The [artwork generator](artwork/README.md) rebuilds the checked-in terrain and social preview independently from the website and FPGA builds.

The build synthesizes the runtime-policy RTL to CXXRTL and compiles it to WebAssembly. For frontend iterations, compile the current engine with `bash website/build-engine.sh build/website`, then reuse it with `node website/build.mjs --engine-dir build/website`. The source archive includes production code and public reports. The [engine contract](../docs/browser-engine.md) describes the allowlist size, order-ID storage and hardware integration.

The Pages workflow builds a preview on pull requests, checks the archive and exercises the packaged engine. The current `main` tip publishes the site. The [workflow definition](../.github/workflows/pages.yml) includes the deployment check.
