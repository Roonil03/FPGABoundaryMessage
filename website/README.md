# Build the static workbench

Install Node.js 20 or newer with npm, Bash, Git, tar, Yosys with its CXXRTL development headers, and Emscripten. From a checkout or extracted source archive, run

```sh
npm ci --prefix website --ignore-scripts
node website/build.mjs
node tests/browser_engine.mjs website/dist
```

Serve `website/dist/` over HTTPS or localhost, with `.wasm` as `application/wasm` and `.mjs` as JavaScript. Navigation, code links and runtime assets support a project subpath. Canonical and social URLs identify the public GitHub Pages deployment. A browser needs WebAssembly and Web Crypto. Frames, policy and session state stay in the tab.

The production build minifies the CSS and JavaScript, fingerprints the interface assets and versions the loader and WASM requests together. Source links are rendered at build time, so browsing files works with JavaScript disabled. The interface uses local system fonts. GitHub Pages manages response headers. On a configurable static host, cache fingerprinted `assets/` files for one year with `immutable`, and revalidate HTML. The output includes a root-mount `_headers` file for hosts that support it.

The masthead's wireframe terrain is a precomputed hidden-line drawing. Its grid gives the instrument a recognizable silhouette while keeping attention on gate decisions. The [artwork generator](artwork/README.md) rebuilds the terrain and social preview independently of the website and FPGA builds.

For frontend iterations, reuse a matching engine compiled with `bash website/build-engine.sh build/website`, then run `node website/build.mjs --engine-dir build/website`. The normal build always compiles the engine from the current RTL.

The build synthesizes the runtime-policy RTL to CXXRTL and compiles it to WebAssembly. It packages the frontend, the selected repository source files, a browsing index and a downloadable source archive. The Node test clocks the compiled module on the checked-in corpus and exercises policy updates. The [engine contract](../docs/browser-engine.md) describes the allowlist size, order-ID storage and hardware integration.

The [Pages workflow](../.github/workflows/pages.yml) builds and tests pull requests and keeps the downloadable preview artifact for seven days. The `delivery` branch publishes the initial site. Once the workbench reaches `main`, its current tip owns Pages deployments. The [image workflow](../.github/workflows/container.yml) tests the native container and manages its tags.
