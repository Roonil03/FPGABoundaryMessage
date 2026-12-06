const assert = require("node:assert/strict");

// Check what a crawler, link unfurler or operator with scripting disabled receives.
module.exports = async function checkStaticPage(browser, base) {
  const page = await browser.newPage({ javaScriptEnabled: false });
  try {
    await page.goto(base);
    assert.equal(await page.locator("h1").count(), 1);
    assert.match(await page.title(), /Order-entry gate workbench/);
    assert(await page.locator('meta[name="description"]').getAttribute("content"));
    const canonical = await page.locator('link[rel="canonical"]').getAttribute("href");
    assert.equal(await page.locator('meta[property="og:url"]').getAttribute("content"), canonical);
    const publisher = JSON.parse(await page.locator('script[type="application/ld+json"]').textContent());
    assert.equal(publisher["@type"], "Organization");
    assert.equal(publisher.url, canonical);
    const image = new URL(await page.locator('meta[property="og:image"]').getAttribute("content"));
    assert.equal(image.href, new URL("social.png", canonical).href);
    const png = await page.request.get(new URL("social.png", base).href);
    assert(png.ok());
    const bytes = await png.body();
    assert.deepEqual([bytes.readUInt32BE(16), bytes.readUInt32BE(20)], [1200, 630]);

    await page.locator("#all-sources summary").click();
    const links = await page.locator("#source-files a").evaluateAll(items => items.map(a => a.href));
    const index = await page.request.get(new URL("source/index.json", base).href);
    assert(index.ok());
    const files = await index.json();
    assert(files.includes("website/artwork/main.go") && files.includes("rtl/boundary_gate.sv"));
    assert.deepEqual(links, files.map(file => new URL(`source/${file}`, base).href));
    assert(files.every(file => !file.split("/").some(part => part === "agents" || part.startsWith("."))));
  } finally {
    await page.close();
  }
};
