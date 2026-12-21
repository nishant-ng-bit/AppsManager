// Run after npm run build, with playwright-core and Chromium available.
// node scripts/screenshots.mjs /path/to/private-scan.json
// Keep the inventory and screenshots outside public/ and dist/.
import assert from "node:assert/strict";
import { mkdtemp, readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join } from "node:path";

const { chromium } = createRequire(import.meta.url)("playwright-core");
const scan = JSON.parse(await readFile(process.argv[2], "utf8"));
scan.items = scan.items.filter(
  (i) => !["apps-manager", "AppsManager.desktop"].includes(i.name),
);
const directory = await mkdtemp(join(tmpdir(), "appsmanager-layout-"));
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM });
try {
  const page = await browser.newPage({
    viewport: { width: 1100, height: 710 },
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e));
  page.setDefaultTimeout(5000);
  // Intercept every request locally. No IPC or system operations are available.
  await page.route("**/*", (route) => {
    const { origin, pathname } = new URL(route.request().url());
    if (origin !== "http://app.test") return route.abort();
    if (pathname === "/fixture.json") return route.fulfill({ json: scan });
    if (pathname === "/" || pathname.startsWith("/assets/"))
      return route.fulfill({
        path: "dist" + (pathname === "/" ? "/index.html" : pathname),
      });
    return route.abort();
  });
  const button = (name) => page.getByRole("button", { name, exact: true });
  const snap = async (name) => {
    await page.evaluate(() => document.fonts.ready);
    const overflow = await page.evaluate(() =>
      Array.from(
        document.querySelectorAll(
          ".main,.sidebar,.view-body,.filters,.tabs,.detail",
        ),
        (el) => el.scrollWidth - el.clientWidth,
      ),
    );
    assert(
      overflow.every((px) => px <= 1),
      name + " has horizontal overflow",
    );
    await page.screenshot({ path: join(directory, name + ".png") });
  };
  await page.goto("http://app.test/");
  await button("Install file").waitFor();
  await snap("apps");
  const protectedApp = page
    .locator(".entry")
    .filter({ has: page.locator('.entry-lock[title="Protected"]') })
    .first();
  if (await protectedApp.count()) {
    await protectedApp.locator(".entry-open").click();
    assert.equal(await button("Uninstall").count(), 0);
    await page.keyboard.press("Escape");
  }
  if (scan.items.some((i) => i.id.startsWith("appimage:"))) {
    const filter = page.getByRole("combobox", { name: "Filter apps" });
    await filter.selectOption("images");
    await page.locator(".entry-open").first().click();
    await button("Update from AppImage").waitFor();
    await button("Uninstall").waitFor();
    await snap("portable");
    await page.keyboard.press("Escape");
  }
  await button("Services & Docker").click();
  await snap("services");
  const task = scan.items.find(
    (i) => i.backend === "systemd" && i.safety.headline === "Completed",
  );
  if (task) {
    await page.getByRole("searchbox").fill(task.name);
    const row = page
      .locator(".entry.service")
      .filter({ hasText: "Completed" })
      .first();
    await row.click();
    assert.equal(await button("Start").count(), 0);
    await snap("task");
    await page.keyboard.press("Escape");
  }
  await page.setViewportSize({ width: 800, height: 510 });
  await page.emulateMedia({ colorScheme: "dark" });
  for (const [label, name] of [
    ["Updates", "updates"],
    ["Developer tools", "tools"],
    ["Packages", "packages"],
    ["Free up space", "cleanup"],
    ["Services & Docker", "background"],
    ["My apps", "small"],
  ]) {
    await button(label).click();
    if (name === "tools") await button("Global tools").click();
    await snap(name);
  }
  assert.deepEqual(errors, []);
  console.log("View checks passed. Screenshots in", directory);
} finally {
  await browser.close();
}
