// Loads the extension in Playwright's Chromium, with the real turlupin binary as its
// native host. TURLUPIN_OPEN_LOG makes the binary write what it would open.
import { afterAll, afterEach, beforeAll, beforeEach, expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { chromium, type BrowserContext, type Page, type Worker } from "playwright";

const EXTENSION_ID = "bkmddcldgfomfnmlcokhaldehgkohcfi";
const root = resolve(import.meta.dir, "..");
const binary = join(root, "target/debug/turlupin");
const extension = join(root, "extension");
const tmp = mkdtempSync(join(tmpdir(), "turlupin-e2e-"));
const openLog = join(tmp, "open.log");

const server = Bun.serve({
  port: 0,
  hostname: "127.0.0.1",
  fetch(req) {
    const path = new URL(req.url).pathname;
    const body =
      path === "/start"
        ? `<a id="work" href="/work/same">work</a>
           <a id="work-new" href="/work/new" target="_blank">work in a new tab</a>
           <a id="other" href="/other">other</a>
           <a id="home" href="/home/page">home</a>
           <a id="redirector" href="/redirector">a page that redirects</a>`
        : path === "/redirector"
          ? `<script>location.href = "/work/redirected";</script>`
          : `<p>${path}</p>`;
    return new Response(`<!doctype html><title>${path}</title>${body}`, {
      headers: { "content-type": "text/html" },
    });
  },
});
const base = `http://127.0.0.1:${server.port}`;

type Browser = { context: BrowserContext; worker: Worker };

// A home folder of its own, with the browser's data where a real browser keeps it
// (Brave by default), so the app finds profiles the way it does on a real Mac.
async function launch(name: string, dataDir = "BraveSoftware/Brave-Browser"): Promise<Browser> {
  const home = join(tmp, name);
  mkdirSync(join(home, ".config"), { recursive: true });
  writeFileSync(
    join(home, ".config/turlupin.toml"),
    `browser = "Brave Browser"
default = "Default"
[[rule]]
profile = "Profile 2"
match = ["127.0.0.1:*/work/*"]
[[rule]]
profile = "Default"
match = ["127.0.0.1:*/home/*"]
`,
  );
  const data = join(home, "Library/Application Support", dataDir);
  mkdirSync(join(data, "NativeMessagingHosts"), { recursive: true });
  // The rules send work links to "Profile 2", so it must exist, as a real second
  // profile would. Without it, the app rightly refuses once Chromium lists profiles.
  mkdirSync(join(data, "Profile 2"), { recursive: true });
  writeFileSync(
    join(data, "Local State"),
    JSON.stringify({
      profile: { info_cache: { Default: { name: "Personal" }, "Profile 2": { name: "Work" } } },
    }),
  );
  writeFileSync(
    join(data, "NativeMessagingHosts/io.github.kernoeb.turlupin.json"),
    JSON.stringify({
      name: "io.github.kernoeb.turlupin",
      description: "Turlupin test",
      path: binary,
      type: "stdio",
      allowed_origins: [`chrome-extension://${EXTENSION_ID}/`],
    }),
  );
  const context = await chromium.launchPersistentContext(data, {
    channel: "chromium",
    args: [`--disable-extensions-except=${extension}`, `--load-extension=${extension}`],
    env: { ...process.env, HOME: home, TURLUPIN_OPEN_LOG: openLog },
  });
  const worker = context.serviceWorkers()[0] ?? (await context.waitForEvent("serviceworker"));
  // The extension's own warnings, shown when a test times out.
  worker.on("console", (m) => workerLog.push(`${name}: ${m.text()}`));
  // Chrome's navigation events, in order, also shown when a test times out.
  await worker.evaluate(() => {
    const log: string[] = [];
    (globalThis as unknown as { navLog: string[] }).navLog = log;
    const t0 = Date.now();
    const at = () => `${Date.now() - t0}ms`;
    // Every native message and warning, with its timing.
    const send = chrome.runtime.sendNativeMessage.bind(chrome.runtime) as unknown as (
      host: string,
      msg: object,
      done: (reply: unknown) => void,
    ) => void;
    (chrome.runtime as unknown as { sendNativeMessage: unknown }).sendNativeMessage = (
      host: string,
      msg: object,
      done: (reply: unknown) => void,
    ) => {
      const start = Date.now();
      log.push(`${at()} ask ${JSON.stringify(msg)}`);
      send(host, msg, (reply: unknown) => {
        const error = chrome.runtime.lastError?.message;
        log.push(`${at()} reply after ${Date.now() - start}ms ${error ?? JSON.stringify(reply)}`);
        done(reply);
      });
    };
    const warn = console.warn.bind(console);
    console.warn = (...args: unknown[]) => {
      log.push(`${at()} warn ${args.map(String).join(" ")}`);
      warn(...args);
    };
    chrome.webNavigation.onCreatedNavigationTarget.addListener((d) =>
      log.push(`${at()} created tab=${d.tabId} from=${d.sourceTabId} ${d.url}`),
    );
    chrome.webNavigation.onBeforeNavigate.addListener((d) => {
      if (d.frameId === 0) log.push(`${at()} before tab=${d.tabId} ${d.url}`);
    });
    chrome.webNavigation.onCommitted.addListener((d) => {
      if (d.frameId === 0)
        log.push(
          `${at()} committed tab=${d.tabId} ${d.transitionType} [${d.transitionQualifiers.join(",")}] ${d.url}`,
        );
    });
  });
  workers.push(worker);
  return { context, worker };
}

const badge = (w: Worker) => w.evaluate(() => chrome.action.getBadgeText({}));
const storedProfile = (w: Worker) =>
  w.evaluate(async () => (await chrome.storage.local.get("profile")).profile);
const storedBrowser = (w: Worker) =>
  w.evaluate(async () => (await chrome.storage.local.get("browser")).browser);
const setupTab = (c: BrowserContext) => c.pages().find((p) => p.url().endsWith("/options.html"));

const workerLog: string[] = [];
const workers: Worker[] = [];

async function navigationLog(): Promise<string> {
  const logs = await Promise.all(
    workers.map((w) =>
      w
        .evaluate(() => (globalThis as unknown as { navLog?: string[] }).navLog ?? [])
        .catch(() => []),
    ),
  );
  return logs.flat().slice(-40).join("\n");
}

async function eventually(check: () => boolean | Promise<boolean>, what: string) {
  for (let i = 0; i < 50; i++) {
    if (await check()) return;
    await Bun.sleep(100);
  }
  const navigation = await navigationLog();
  throw new Error(
    `timed out waiting: ${what}\nExtension log:\n${workerLog.join("\n") || "(empty)"}\nNavigation:\n${navigation}`,
  );
}

const count = (path: string) => opened().split(`${base}${path}\n`).length - 1;

function opened(): string {
  return existsSync(openLog) ? readFileSync(openLog, "utf8") : "";
}

const waitForOpen = (path: string) =>
  eventually(() => opened().includes(`${base}${path}`), `${path} sent to Turlupin`);

let main: Browser;
let page: Page;

beforeAll(async () => {
  if (!existsSync(binary)) throw new Error("Run `cargo build` first.");
  main = await launch("home");
}, 60_000);

// A fresh tab for each test: a tab the extension is still sending back must not
// interrupt the next test.
beforeEach(async () => {
  page = await main.context.newPage();
});
afterEach(async () => {
  await page.close();
});

afterAll(async () => {
  await main?.context.close();
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

test("the extension has the ID install.sh registers", () => {
  expect(main.worker.url().split("/")[2]).toBe(EXTENSION_ID);
});

const setupText = async (c: BrowserContext) => {
  await eventually(() => setupTab(c) !== undefined, "setup tab");
  const tab = setupTab(c)!;
  await tab.waitForFunction(() => !document.querySelector("select")?.disabled);
  return (await tab.locator("#status").textContent()) ?? "";
};

test("on install, the extension finds its profile and the setup page says so", async () => {
  await eventually(async () => (await storedProfile(main.worker)) === "Default", "profile found");
  expect(await storedBrowser(main.worker)).toBe("Brave Browser");
  await eventually(async () => (await badge(main.worker)) === "", "badge cleared");
  const text = await setupText(main.context);
  expect(text).toStartWith("Set up: this is ");
  expect(text).toEndWith("If this is right, you can close this tab.");
  await setupTab(main.context)!.close();
}, 20_000);

test("a link a rule sends elsewhere leaves the tab, which goes back", async () => {
  await page.goto(`${base}/start`);
  await page.click("#work");
  await waitForOpen("/work/same");
  await page.waitForURL(`${base}/start`);
  expect(opened()).toContain(`--profile-directory=Profile 2 ${base}/work/same`);
  // The icon flashes and its tooltip says where the link went, then calms down.
  await eventually(async () => (await badge(main.worker)) === "→", "icon flash");
  expect(await main.worker.evaluate(() => chrome.action.getTitle({}))).toBe(
    "Turlupin: last link opened in Profile 2 (Brave Browser)",
  );
  await eventually(async () => (await badge(main.worker)) === "", "flash over");
}, 20_000);

test("clicking the same link again moves it again", async () => {
  const before = count("/work/same");
  await page.goto(`${base}/start`);
  await page.click("#work");
  await eventually(() => count("/work/same") === before + 1, "first click sent");
  await page.waitForURL(`${base}/start`);
  await page.click("#work");
  await eventually(() => count("/work/same") === before + 2, "second click sent");
  await page.waitForURL(`${base}/start`);
}, 20_000);

test("Forward to a moved link does not move it again", async () => {
  await page.goto(`${base}/start`);
  await page.click("#work");
  await waitForOpen("/work/same");
  await page.waitForURL(`${base}/start`);
  const before = count("/work/same");
  await page.goForward();
  await page.waitForURL(`${base}/work/same`);
  await Bun.sleep(1_000);
  expect(page.url()).toBe(`${base}/work/same`);
  expect(count("/work/same")).toBe(before);
}, 20_000);

test("a page that redirects by itself to a matching link does not loop", async () => {
  await page.goto(`${base}/start`);
  await page.click("#redirector");
  await page.waitForURL(`${base}/work/redirected`);
  await Bun.sleep(1_500);
  expect(page.url()).toBe(`${base}/work/redirected`);
  expect(count("/work/redirected")).toBe(0);
}, 20_000);

test("a link opened in a new tab moves, and the tab closes", async () => {
  await page.goto(`${base}/start`);
  const [popup] = await Promise.all([main.context.waitForEvent("page"), page.click("#work-new")]);
  await waitForOpen("/work/new");
  if (!popup.isClosed()) await popup.waitForEvent("close", { timeout: 5_000 });
  expect(popup.isClosed()).toBe(true);
  await Bun.sleep(500);
  expect(count("/work/new")).toBe(1);
}, 20_000);

test("a link that only matches default stays", async () => {
  await page.goto(`${base}/start`);
  await page.click("#other");
  await page.waitForURL(`${base}/other`);
  await Bun.sleep(1_000);
  expect(page.url()).toBe(`${base}/other`);
  expect(opened()).not.toContain(`${base}/other`);
}, 20_000);

test("a link whose rule names this very profile stays", async () => {
  await page.goto(`${base}/start`);
  await page.click("#home");
  await page.waitForURL(`${base}/home/page`);
  await Bun.sleep(1_000);
  expect(page.url()).toBe(`${base}/home/page`);
  expect(opened()).not.toContain("/home/page");
}, 20_000);

test("a typed URL stays, even when a rule matches", async () => {
  await page.goto(`${base}/work/typed`);
  await Bun.sleep(1_000);
  expect(page.url()).toBe(`${base}/work/typed`);
  expect(opened()).not.toContain("/work/typed");
}, 20_000);

test("the popup shows the profile found", async () => {
  const popup = await main.context.newPage();
  await popup.goto(`chrome-extension://${EXTENSION_ID}/options.html`);
  await popup.waitForFunction(() => !document.querySelector("select")?.disabled);
  expect(await popup.locator("#status").textContent()).toStartWith("Set up: this is ");
  await popup.close();
}, 20_000);

test("in a second browser, a work link goes to the main browser's work profile", async () => {
  // The browser's data sits where Chrome keeps it; the config's main browser is Brave.
  const chrome2 = await launch("home-chrome", "Google/Chrome");
  try {
    await eventually(async () => (await storedProfile(chrome2.worker)) === "Default", "profile");
    expect(await storedBrowser(chrome2.worker)).toBe("Google Chrome");
    await setupTab(chrome2.context)?.close();
    const tab = await chrome2.context.newPage();
    await tab.goto(`${base}/start`);
    await tab.click("#other");
    await tab.waitForURL(`${base}/other`);
    await tab.goto(`${base}/start`);
    const before = opened();
    await tab.click("#work");
    await eventually(() => opened().length > before.length, "work link sent");
    // The extension sends the tab back: let that finish before the next page.
    await tab.waitForURL(`${base}/start`);
    expect(opened().slice(before.length)).toContain(
      `-a Brave Browser -n --args --profile-directory=Profile 2 ${base}/work/same`,
    );
    expect(opened()).not.toContain(`${base}/other`);
    // Same folder name, other browser: the link still leaves Chrome for Brave.
    await tab.goto(`${base}/start`);
    await tab.click("#home");
    await waitForOpen("/home/page");
    expect(opened()).toContain(
      `-a Brave Browser -n --args --profile-directory=Default ${base}/home/page`,
    );
  } finally {
    await chrome2.context.close();
  }
}, 30_000);

test("when detection fails, the setup page opens and the icon asks for a profile", async () => {
  // The browser's data sits where no known browser keeps it, so the app finds nothing.
  const other = await launch("home-fallback", "Elsewhere/Browser");
  try {
    expect(await setupText(other.context)).toBe(
      "Choose this profile so Turlupin knows where it runs.",
    );
    expect(await badge(other.worker)).toBe("!");
    expect(await storedProfile(other.worker)).toBeUndefined();
  } finally {
    await other.context.close();
  }
}, 30_000);
