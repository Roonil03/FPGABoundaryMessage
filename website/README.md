# Build the static workbench

Install Node.js 18 or newer, Bash, tar, Yosys with its CXXRTL development headers, and Emscripten. Ubuntu 24.04 supplies `nodejs tar yosys yosys-dev emscripten`. From a checkout or extracted source archive, run:

```sh
node website/build.mjs
```

Serve `website/dist/` over HTTPS or localhost. Serve `.wasm` as `application/wasm` and `.mjs` as JavaScript. Every asset URL is relative to the workbench. A browser needs WebAssembly and Web Crypto. Frames, policy and session state stay in the tab.

The build synthesizes the runtime-policy RTL to CXXRTL and compiles it to WebAssembly. It packages the frontend, the selected repository source files, a browsing index and a downloadable source archive. The source inventory includes production code and public reports. The [engine contract](../docs/browser-engine.md) describes the allowlist size, order-ID storage and hardware integration.

The [Pages workflow](../.github/workflows/pages.yml) builds the workbench and verifies the release archive on pull requests. The `delivery` branch publishes the initial site. Once the workbench reaches `main`, its current tip owns Pages deployments. The [image workflow](../.github/workflows/container.yml) tests the native container and manages its tags.
