const HOST = "io.github.kernoeb.turlupin";

type Reply = {
  error?: string;
  move?: boolean;
  ok?: boolean;
  browser?: string;
  profile?: string | null;
};

function ask(msg: Record<string, string>): Promise<Reply> {
  return new Promise((resolve, reject) =>
    chrome.runtime.sendNativeMessage(HOST, msg, (reply?: Reply) => {
      if (chrome.runtime.lastError) reject(new Error(chrome.runtime.lastError.message));
      else if (reply?.error) reject(new Error(reply.error));
      else resolve(reply ?? {});
    }),
  );
}

async function shouldMove(url: string): Promise<boolean> {
  const { profile, browser } = await chrome.storage.local.get(["profile", "browser"]);
  if (typeof profile !== "string" || !/^https?:/.test(url)) return false;
  const msg: Record<string, string> = { type: "route", url, profile };
  if (typeof browser === "string") msg.browser = browser;
  return (await ask(msg)).move === true;
}

async function send(url: string): Promise<boolean> {
  const reply = await ask({ type: "open", url });
  if (reply.ok === true) void flash(reply.browser, reply.profile).catch(warn);
  return reply.ok === true;
}

// No permission lets an extension draw in the page, so the icon says where the link went.
async function flash(browser?: string, profile?: string | null) {
  const where = profile ? `${profile} (${browser})` : (browser ?? "another browser");
  await chrome.action.setTitle({ title: `Turlupin: last link opened in ${where}` });
  await chrome.action.setBadgeBackgroundColor({ color: "#f79962" });
  await chrome.action.setBadgeText({ text: "→" });
  await new Promise((done) => setTimeout(done, 2_000));
  await updateBadge();
}

const warn = (e: unknown) => console.warn("Turlupin:", e instanceof Error ? e.message : e);

// A link opened in a new tab is moved before the page loads. The tab's first commit
// reports the same click: it skips a tab claimed here. Chrome may only know the
// address later, as about:blank: then nothing is claimed and the commit handles it.
const claimed = new Set<number>();
async function onNewTab(url: string, tabId: number) {
  if (!/^https?:/.test(url)) return;
  claimed.add(tabId);
  try {
    if (await shouldMove(url)) {
      if (await send(url)) await chrome.tabs.remove(tabId);
    }
  } catch (e) {
    warn(e);
  }
}
chrome.webNavigation.onCreatedNavigationTarget.addListener(
  ({ url, tabId }) => void onNewTab(url, tabId),
);

// A link clicked in the same tab: ask while the page starts loading, act once
// the navigation is known to come from a link, not from typing or a bookmark.
const pending = new Map<number, { url: string; move: Promise<boolean> }>();
chrome.webNavigation.onBeforeNavigate.addListener(({ frameId, tabId, url }) => {
  if (frameId !== 0) return;
  pending.set(tabId, { url, move: shouldMove(url).catch(() => false) });
});

async function onCommitted(tabId: number, transitionType: string, qualifiers: string[]) {
  const job = pending.get(tabId);
  pending.delete(tabId);
  if (claimed.delete(tabId)) return;
  // Back and Forward keep the "link" type of the first visit. A page that redirects
  // by itself would redirect again after going back, and loop.
  const notAClick = qualifiers.includes("forward_back") || qualifiers.includes("client_redirect");
  if (!job || transitionType !== "link" || notAClick) return;
  try {
    if (!(await job.move) || !(await send(job.url))) return;
    // A tab with nothing to go back to was opened for this link alone.
    await chrome.tabs.goBack(tabId).catch(() => chrome.tabs.remove(tabId));
  } catch (e) {
    warn(e);
  }
}
chrome.webNavigation.onCommitted.addListener(
  ({ frameId, tabId, transitionType, transitionQualifiers }) => {
    if (frameId === 0) void onCommitted(tabId, transitionType, transitionQualifiers);
  },
);

// Until this copy knows which profile it runs in, nothing moves: show it on the icon.
async function updateBadge() {
  const { profile } = await chrome.storage.local.get("profile");
  await chrome.action.setBadgeBackgroundColor({ color: "#d33" });
  await chrome.action.setBadgeText({ text: typeof profile === "string" ? "" : "!" });
}

// An extension cannot see its browser or profile. It saves a random token, and the
// app finds the browser and profile folder whose copy of its storage holds it.
async function detectProfile(): Promise<boolean> {
  const { profile } = await chrome.storage.local.get("profile");
  if (typeof profile === "string") return true;
  const token = crypto.randomUUID();
  await chrome.storage.local.set({ token });
  for (let i = 0; i < 5; i++) {
    const found = await ask({ type: "whoami", token });
    if (typeof found.profile === "string") {
      await chrome.storage.local.set({ profile: found.profile, browser: found.browser });
      await chrome.storage.local.remove("token");
      return true;
    }
    await new Promise((done) => setTimeout(done, 200));
  }
  return false;
}

// On install, the setup page shows the profile found, or asks for it.
async function setUp(firstInstall: boolean) {
  await detectProfile().catch(warn);
  await updateBadge();
  if (firstInstall) await chrome.tabs.create({ url: chrome.runtime.getURL("options.html") });
}

chrome.storage.onChanged.addListener(() => void updateBadge().catch(warn));
chrome.runtime.onStartup.addListener(() => void setUp(false).catch(warn));
chrome.runtime.onInstalled.addListener(
  ({ reason }) => void setUp(reason === "install").catch(warn),
);
