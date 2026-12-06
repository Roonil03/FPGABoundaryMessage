const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const http = require("node:http");
const path = require("node:path");
const { chromium } = require("playwright-core");

const layoutWidths = [320, 360, 480, 481, 512, 687, 688, 689, 690, 768, 831, 832, 847, 848, 849, 850, 863, 864, 865, 1024, 1088, 1089, 1280, 1440];

async function checkPageWidth(page) {
  const size = await page.evaluate(() => ({ viewport: innerWidth, document: document.documentElement.scrollWidth }));
  if (size.document <= size.viewport) return;
  const offenders = await page.locator("body *").evaluateAll(elements => elements.filter(element => {
    const rect = element.getBoundingClientRect();
    return element.checkVisibility() && rect.width && (rect.left < 0 || rect.right > innerWidth);
  }).slice(0, 15).map(element => {
    const rect = element.getBoundingClientRect();
    const selector = element.tagName.toLowerCase() + (element.id ? `#${element.id}` : "")
      + [...element.classList].map(name => `.${name}`).join("");
    return `${selector}: left=${rect.left.toFixed(1)}, right=${rect.right.toFixed(1)}, width=${rect.width.toFixed(1)}`;
  }));
  assert.fail(`Page overflows at ${size.viewport}px (document width ${size.document}px). Visible elements beyond viewport:\n${offenders.join("\n")}`);
}

async function checkResponsiveWidths(page) {
  const viewport = page.viewportSize();
  try {
    for (const width of layoutWidths) {
      await page.setViewportSize({ width, height: 1000 });
      await checkPageWidth(page);
    }
  } finally {
    await page.setViewportSize(viewport);
  }
}

async function checkNumericFieldFit(page) {
  const viewport = page.viewportSize();
  const fields = page.locator('input[inputmode="numeric"]');
  const draft = await fields.evaluateAll(elements => elements.map(element => element.value));
  const timing = page.locator("#message-form details.options");
  const timingOpen = await timing.evaluate(element => element.open);
  const gate = await page.locator("#gate-state").innerText();
  const session = await page.locator("#session-status").innerText();
  const ledger = await page.locator("#ledger-count").innerText();
  try {
    await timing.evaluate(element => { element.open = true; });
    for (let i = 0; i < await fields.count(); i++) {
      const field = fields.nth(i);
      const length = await field.getAttribute("maxlength");
      await field.fill({ 5: "65535", 10: "4294967295", 20: "18446744073709551615" }[length]);
    }
    for (const width of layoutWidths) {
      await page.setViewportSize({ width, height: 1000 });
      const measurements = await fields.evaluateAll(elements => {
        const context = document.createElement("canvas").getContext("2d");
        return elements.filter(element => element.checkVisibility()).map(element => {
          const style = getComputedStyle(element);
          context.font = style.font;
          return {
            field: `${element.form.id}.${element.name}`,
            text: context.measureText(element.value).width,
            available: element.getBoundingClientRect().width - parseFloat(style.paddingLeft)
              - parseFloat(style.paddingRight) - parseFloat(style.borderLeftWidth) - parseFloat(style.borderRightWidth),
          };
        });
      });
      for (const { field, text, available } of measurements) {
        assert(available >= text + 2, `${field} clips its maximum value at ${width}px: ${available.toFixed(1)}px available for ${text.toFixed(1)}px of text`);
      }
      await checkPageWidth(page);
    }
  } finally {
    await fields.evaluateAll((elements, values) => elements.forEach((element, i) => { element.value = values[i]; }), draft);
    await timing.evaluate((element, open) => { element.open = open; }, timingOpen);
    await page.setViewportSize(viewport);
  }
  assert.deepEqual(await fields.evaluateAll(elements => elements.map(element => element.value)), draft);
  assert.equal(await page.locator("#gate-state").innerText(), gate);
  assert.equal(await page.locator("#session-status").innerText(), session);
  assert.equal(await page.locator("#ledger-count").innerText(), ledger);
}

async function checkStartupFailure(browser, base) {
  const page = await browser.newPage({ viewport: { width: 320, height: 780 } });
  try {
    await page.route(/\/gate\.mjs(?:\?|$)/, route => route.fulfill({ status: 503, contentType: "text/javascript", body: "" }));
    await page.goto(base);
    await page.locator('#session-status[data-state="error"]').waitFor();
    assert.equal(await page.locator("#session-status").textContent(), "Unavailable");
    assert.equal(await page.locator("#engine-status").textContent(), "Gate unavailable");
    assert.equal(await page.locator("#gate-state").getAttribute("aria-busy"), null);
    assert.match(await page.locator("#startup-error").innerText(), /Unable to load the WebAssembly gate\. Reload the page to try again\./);
    assert(await page.locator("[data-engine-control]").evaluateAll(elements => elements.every(element => element.disabled)));
    assert(await page.getByRole("button", { name: "Download input stream" }).isDisabled());
    await checkResponsiveWidths(page);
  } finally {
    await page.close();
  }
}

async function main() {
  const dist = path.resolve(__dirname, "dist");
  const prefix = "/FPGABoundaryMessage/";
  const types = {
    ".html": "text/html", ".mjs": "text/javascript", ".css": "text/css", ".wasm": "application/wasm",
    ".json": "application/json", ".svg": "image/svg+xml", ".png": "image/png",
  };
  const server = http.createServer(async (req, res) => {
    try {
      const url = new URL(req.url, "http://localhost");
      if (!url.pathname.startsWith(prefix)) throw new Error();
      const file = path.resolve(dist, decodeURIComponent(url.pathname.slice(prefix.length)) || "index.html");
      if (!file.startsWith(dist + path.sep)) throw new Error();
      const bytes = await fs.readFile(file);
      res.writeHead(200, { "Content-Type": types[path.extname(file)] ?? "application/octet-stream" }).end(bytes);
    } catch { res.writeHead(404).end(); }
  });
  await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
  let browser;
  try {
    browser = await chromium.launch(process.env.BROWSER_BIN ? { executablePath: process.env.BROWSER_BIN } : { channel: "chrome" });
    const page = await browser.newPage({ viewport: { width: 1440, height: 1000 }, acceptDownloads: true });
    const errors = [];
    page.on("pageerror", error => errors.push(error.message));
    const base = process.env.WORKBENCH_URL || `http://localhost:${server.address().port}${prefix}`;
    let allowGate;
    const gatePermission = new Promise(resolve => { allowGate = resolve; });
    await page.route(/\.wasm(?:\?|$)/, async route => {
      await gatePermission;
      await route.continue();
    });
    await page.goto(base, { waitUntil: "domcontentloaded" });
    try {
      await page.locator('#gate-state[aria-busy="true"]').waitFor();
      assert(await page.getByRole("button", { name: "Open session" }).isDisabled());
      await checkResponsiveWidths(page);
    } finally {
      allowGate();
    }
    await page.getByText("Gate ready", { exact: true }).waitFor();
    assert.equal(await page.locator("#gate-state").getAttribute("aria-busy"), null);
    const terrain = await page.locator(".intro-terrain").getAttribute("src");
    const artwork = await page.request.get(new URL(terrain, base).href);
    assert(artwork.ok());
    assert.match(artwork.headers()["content-type"], /^image\/svg\+xml/);
    await page.keyboard.press("Tab");
    assert.equal(await page.evaluate(() => document.activeElement.textContent), "Skip to workbench");
    await page.keyboard.press("Enter");
    assert.equal(await page.evaluate(() => document.activeElement.id), "main");
    await page.getByRole("link", { name: "Download source archive" }).waitFor();
    const archive = await page.request.get(new URL("boundary-source.tar.gz", base).href);
    assert(archive.ok());
    assert.equal((await archive.body()).readUInt16BE(0), 0x1f8b);
    const button = name => page.getByRole("button", { name, exact: true });
    await button("Open session").click();
    await page.waitForFunction(() => document.getElementById("result-reason").textContent.startsWith("SETUP_ACCEPTED"));
    const large = "18446744073709551615";
    await page.locator("#policy-file").setInputFiles({
      name: "large-policy.json", mimeType: "application/json",
      buffer: Buffer.from(`{"allowed_instruments":[1],"max_quantity":4,"min_price":1,"max_price":${large},"max_notional":${large},"max_orders_per_window":4,"order_id_capacity":16}`),
    });
    await page.waitForFunction(max => document.querySelector('[name="max_price"]').value === max, large);
    assert.equal(await page.locator("#session-status").innerText(), "Armed");
    await page.locator("#policy-file").setInputFiles({
      name: "invalid.json", mimeType: "application/json", buffer: Buffer.from("{"),
    });
    await page.locator('#policy-feedback[data-kind="error"]').waitFor();
    assert.equal(await page.getByLabel("Max price", { exact: true }).inputValue(), large);
    await checkNumericFieldFit(page);
    await button("Send frame").click();
    await page.getByText("Forwarded", { exact: true }).first().waitFor();
    assert.equal(await page.locator("#result-input-hex").innerText(), await page.locator("#result-output-hex").innerText());
    await checkResponsiveWidths(page);
    const download = page.waitForEvent("download");
    await button("Download input stream").click();
    const input = await fs.readFile(await (await download).path());
    assert.equal(input.readUInt32BE(0), 54);
    assert.equal(input.readUInt32BE(58), 41);
    assert.equal(input.length, 103);
    await page.locator('#message-form [name="sequence"]').fill("1");
    await button("Send frame").click();
    await page.waitForFunction(() => document.getElementById("result-reason").textContent.startsWith("DUPLICATE_SEQ"));
    assert.equal(await page.locator("#session-status").innerText(), "Armed");
    await checkResponsiveWidths(page);
    await button("Assert kill").click();
    await button("Send frame").click();
    await page.waitForFunction(() => document.getElementById("result-reason").textContent.startsWith("KILLED"));
    await page.locator('#ledger-list button[data-number="2"]').click();
    assert.equal(await page.locator("#result-disposition").textContent(), "Forwarded");
    assert.equal(await page.locator("#session-status").textContent(), "Killed");
    assert.match(await page.locator("#path-meta").textContent(), /KILLED$/);
    assert.equal(await page.evaluate(() => document.activeElement.id), "decision");
    await button("Hard reset").click();
    assert.equal(await page.locator("#session-status").innerText(), "Closed");
    await button("Open session").click();
    await button("Apply policy").click();
    assert.equal(await page.locator("#session-status").innerText(), "Closed");
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.setViewportSize({ width: 320, height: 780 });
    const navigation = page.getByRole("navigation", { name: "Workbench sections" });
    for (const width of [320, 848, 864]) {
      await page.setViewportSize({ width, height: 780 });
      for (const [name, id] of [["Gate", "session"], ["Compose", "compose"], ["Result", "decision"],
        ["Ledger", "ledger"], ["Policy", "policy"], ["Source", "source"]]) {
        await navigation.getByRole("link", { name, exact: true }).click();
        assert.equal(new URL(page.url()).hash, `#${id}`);
        assert.equal(await page.evaluate(() => document.activeElement.id), id);
        const visible = await page.evaluate(id => {
          const header = document.querySelector(".site-header");
          return getComputedStyle(header).position !== "sticky"
            || document.getElementById(id).getBoundingClientRect().top >= header.getBoundingClientRect().bottom;
        }, id);
        assert(visible, `${name} focus target is hidden under the sticky header at ${width}px`);
      }
    }
    await page.setViewportSize({ width: 320, height: 780 });
    await navigation.getByRole("link", { name: "Gate", exact: true }).click();
    await button("Open session").click();
    const frameType = page.getByLabel("Frame type");
    await frameType.selectOption("raw");
    assert(await page.getByLabel("Frame bytes").isVisible());
    assert(await page.getByLabel("Order ID", { exact: true }).isHidden());
    await frameType.selectOption("heartbeat");
    assert(await page.getByLabel("Frame bytes").isHidden());
    assert(await page.getByLabel("Order ID", { exact: true }).isHidden());
    await button("Send frame").click();
    assert.equal(await page.locator("#result-disposition").textContent(), "Consumed");
    await checkPageWidth(page);
    assert.deepEqual(errors, []);
    await checkStartupFailure(browser, base);
    await require("./test-launch.cjs")(browser, base);
    console.log(`Workbench passed browser checks, numeric field fit at ${layoutWidths.length} widths, and startup failure handling.`);
  } finally {
    await browser?.close();
    server.close();
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
