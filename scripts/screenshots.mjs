// Standalone UI checks use only a synthetic demo or an explicitly supplied private fixture.
import assert from "node:assert/strict";
import { mkdtemp, readFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "playwright-core";

const sample = process.argv[2] === "demo-dist/fixture.json";
const scan = JSON.parse(await readFile(process.argv[2], "utf8"));
const directory = await mkdtemp(join(tmpdir(), "appsmanager-layout-"));
const browser = await chromium.launch({
  executablePath: process.env.CHROMIUM,
  chromiumSandbox: true,
});
try {
  const page = await browser.newPage({
    viewport: { width: 1100, height: 730 },
    colorScheme: "light",
  });
  const errors = [];
  page.on("pageerror", (e) => errors.push(e.message));
  page.setDefaultTimeout(5000);
  let native = false;
  await page.route("**/*", (route) => {
    const { origin, pathname } = new URL(route.request().url());
    if (origin !== "http://app.test") return route.abort();
    if (pathname === "/fixture.json") return route.fulfill({ json: scan });
    if (pathname === "/" || pathname.startsWith("/assets/"))
      return route.fulfill({
        path:
          (native ? "dist" : "demo-dist") +
          (pathname === "/" ? "/index.html" : pathname),
      });
    return route.abort();
  });
  const button = (name) => page.getByRole("button", { name, exact: true });
  const press = (key) => page.keyboard.press(key);
  const snap = async (name) => {
    await page.evaluate(() => document.fonts.ready);
    const overflow = await page.evaluate(() =>
      Array.from(
        document.querySelectorAll(
          ".main,.sidebar,.view-body,.filters,.tabs,.detail,.app-columns,.entry-open,.app-storage,.view-header,.table-scroll",
        ),
      )
        .filter((el) => el.scrollWidth > el.clientWidth + 1)
        .map((e) => e.className),
    );
    assert.deepEqual(overflow, [], name + " overflow: " + overflow.join(", "));
    await page.screenshot({ path: join(directory, name + ".png") });
  };
  await page.goto("http://app.test/");
  await page.locator(".my-apps").waitFor();
  await snap("apps");
  if (sample) {
    await page.getByRole("button", { name: /^Flatpak / }).click();
    assert.equal(await page.locator(".entry").count(), 1);
    await page.locator(".entry-open").click();
    await page.getByText("org.demo.Platform/x86_64/25").waitFor();
    assert.equal(await button("Uninstall").count(), 0);
    await press("Escape");
    await button("All sources").click();
    const filter = page.getByRole("combobox", { name: "Filter apps" });
    await filter.selectOption("repeated");
    assert.equal(await page.locator(".entry-open").count(), 2);
    await filter.selectOption("");
    await button("Archive Manager · Ubuntu package").click();
    await button("Uses (2)").click();
    await page.locator(".relations button", { hasText: "libui" }).click();
    await button("Needed by (3)").waitFor();
    await snap("dependencies");
    await button("Previous package").click();
    await button("Uses (2)").waitFor();
    await press("Escape");
    await press("Control+f");
    await page.keyboard.type("no-such-app");
    await button("Show all apps").click();
    await button("Files · Ubuntu package").waitFor();
  }
  await button("Services & Docker").click();
  await snap("services");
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
  if (sample) {
    await page.setViewportSize({ width: 1100, height: 730 });
    await snap("dark");
    await page.setViewportSize({ width: 390, height: 844 });
    await snap("mobile");
    const links = page.getByRole("navigation", { name: "Demo examples" });
    assert.equal(
      await links.getByText("Feedback ↗").getAttribute("href"),
      "https://github.com/nishant-ng-bit/AppsManager/issues/new?template=feedback.yml",
    );
    await links.getByText("Compare copies").click();
    await button("Notes · AppImage").waitFor();
    assert.equal(await page.locator(".entry-open").count(), 2);
    await snap("compare");
    await links.getByText("All apps").click();
    await button("Files · Ubuntu package").waitFor();
    await links.getByText("Shared library").click();
    await button("Needed by (3)").waitFor();
    await press("Escape");
    for (const label of [
      "Updates",
      "Developer tools",
      "Packages",
      "Free up space",
      "Services & Docker",
      "My apps",
    ]) {
      await button(label).click();
      await snap("mobile-" + label);
    }
    await page.setViewportSize({ width: 1100, height: 730 });
  }

  // Exercise native-only controls with a closed IPC stub. Fail on any attempt to
  // execute a command, install a file, or touch the network.
  native = true;
  const calls = [];
  await page.exposeFunction("mockInvoke", async (command) => {
    calls.push(command);
    if (command === "scan") return scan;
    if (command === "updates") return [scan.updates ?? [], []];
    throw Error("Unexpected command " + command);
  });
  await page.addInitScript(() => {
    window.__TAURI_INTERNALS__ = {
      invoke: (...args) => window.mockInvoke(...args),
    };
  });
  await page.goto("http://app.test/?try=compare");
  if (sample) await button("Files · Ubuntu package").waitFor();
  assert.equal(await page.locator(".examples").count(), 0);
  await button("Install file").waitFor();
  await snap("desktop");
  const protectedApp = page
    .locator('.entry:has(.entry-lock[title="Protected"]) .entry-open')
    .first();
  if (await protectedApp.count()) {
    await protectedApp.click();
    assert.equal(await button("Uninstall").count(), 0);
    await press("Escape");
  }
  if (scan.items.some((i) => i.id.startsWith("appimage:"))) {
    await page
      .getByRole("combobox", { name: "Filter apps" })
      .selectOption("images");
    await page.locator(".entry-open").first().click();
    await button("Update from AppImage").waitFor();
    await button("Uninstall").waitFor();
    await snap("portable");
    await press("Escape");
  }
  if (sample) {
    await page.getByRole("combobox", { name: "Filter apps" }).selectOption("");
    await button("Canvas · Flatpak · user").click();
    assert.equal(await button("Uninstall").count(), 0);
    await press("Escape");
  }
  assert(
    calls.includes("scan") &&
      calls.every((name) => ["scan", "updates"].includes(name)),
  );
  assert.deepEqual(errors, []);
  console.log("View checks passed. Screenshots in", directory);
} finally {
  await browser.close();
}
