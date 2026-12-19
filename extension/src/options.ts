type Profile = { browser: string; dir: string; name: string };
type Profiles = { error?: string; browser: string; profiles: Profile[] };

const select = document.getElementById("profile") as HTMLSelectElement;
const statusLine = document.getElementById("status") as HTMLParagraphElement;

function show(text: string, error = false) {
  statusLine.textContent = text;
  statusLine.className = error ? "error" : "";
}

// The same page opens in a tab on install and in the toolbar popup.
const inTab = chrome.tabs.getCurrent().then((tab) => tab !== undefined);
const closeHint = async () => ((await inTab) ? " If this is right, you can close this tab." : "");

const valueOf = (p: { browser: string; dir: string }) => JSON.stringify([p.browser, p.dir]);
let shown: Profile[] = [];

async function render(reply?: Profiles) {
  const problem = chrome.runtime.lastError?.message ?? reply?.error;
  if (problem || !reply) {
    select.replaceChildren(new Option("Turlupin not found"));
    show(
      `${problem ?? "No answer"}. Install Turlupin with its install.sh, then open this page again.`,
      true,
    );
    return;
  }
  const saved = await chrome.storage.local.get(["profile", "browser"]);
  // A copy set up before it knew its browser runs in the main one.
  const here =
    typeof saved.profile === "string"
      ? {
          browser: typeof saved.browser === "string" ? saved.browser : reply.browser,
          dir: saved.profile,
        }
      : undefined;
  shown = [...reply.profiles];
  // The browser's profile list can be unreadable, as on macOS 27: keep the saved one.
  if (here && !shown.some((p) => valueOf(p) === valueOf(here))) {
    shown.push({ ...here, name: here.dir });
  }
  const groups = new Map<string, HTMLOptGroupElement>();
  for (const p of shown) {
    let group = groups.get(p.browser);
    if (!group) {
      group = document.createElement("optgroup");
      group.label = p.browser;
      groups.set(p.browser, group);
    }
    const label = p.name === p.dir ? p.dir : `${p.name} (${p.dir})`;
    group.append(
      new Option(label, valueOf(p), false, here !== undefined && valueOf(p) === valueOf(here)),
    );
  }
  select.replaceChildren(new Option("Choose…", ""), ...groups.values());
  select.disabled = false;
  const found = here && shown.find((p) => valueOf(p) === valueOf(here));
  show(
    found
      ? `Set up: this is ${found.name} in ${found.browser}. Links that your rules send elsewhere leave it.${await closeHint()}`
      : "Choose this profile so Turlupin knows where it runs.",
  );
}

async function save() {
  const chosen = shown.find((p) => valueOf(p) === select.value);
  if (chosen) await chrome.storage.local.set({ profile: chosen.dir, browser: chosen.browser });
  else await chrome.storage.local.remove(["profile", "browser"]);
  show(chosen ? `Saved.${await closeHint()}` : "Turned off for this profile.");
}

const fail = (e: unknown) => show(e instanceof Error ? e.message : String(e), true);

chrome.runtime.sendNativeMessage(
  "io.github.kernoeb.turlupin",
  { type: "profiles" },
  (reply?: Profiles) => {
    render(reply).catch(fail);
  },
);
select.addEventListener("change", () => {
  save().catch(fail);
});
