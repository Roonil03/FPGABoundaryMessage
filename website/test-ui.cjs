const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const http = require("node:http");
const path = require("node:path");
const { chromium } = require("playwright-core");

async function main() {
  const dist = path.resolve(__dirname, "dist");
  const prefix = "/FPGABoundaryMessage/";
  const types = { ".html": "text/html", ".mjs": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".json": "application/json" };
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
    await page.goto(base);
    await page.getByText("Gate ready", { exact: true }).waitFor();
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
    await button("Send frame").click();
    await page.getByText("Forwarded", { exact: true }).first().waitFor();
    assert.equal(await page.locator("#result-input-hex").innerText(), await page.locator("#result-output-hex").innerText());
    const download = page.waitForEvent("download");
    await button("Download input stream").click();
    const input = await fs.readFile(await (await download).path());
    assert.equal(input.readUInt32BE(0), 54);
    assert.equal(input.readUInt32BE(58), 41);
    assert.equal(input.length, 103);
    await button("Assert kill").click();
    await button("Send frame").click();
    await page.waitForFunction(() => document.getElementById("result-reason").textContent.startsWith("KILLED"));
    await button("Hard reset").click();
    assert.equal(await page.locator("#session-status").innerText(), "Closed");
    await button("Open session").click();
    await button("Apply policy").click();
    assert.equal(await page.locator("#session-status").innerText(), "Closed");
    await page.setViewportSize({ width: 320, height: 780 });
    assert(await page.evaluate(() => document.documentElement.scrollWidth <= 320));
    assert.deepEqual(errors, []);
    console.log("Workbench passed the browser checks at desktop and mobile widths.");
  } finally {
    await browser?.close();
    server.close();
  }
}

main().catch(error => { console.error(error); process.exitCode = 1; });
