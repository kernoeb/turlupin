<p align="center">
  <img src="assets/icon-macos.png" width="128" height="128" alt="Turlupin icon">
</p>

<h1 align="center">Turlupin</h1>

<p align="center">Open each link in the right browser profile on macOS.</p>

<p align="center">
  <img src="https://img.shields.io/badge/licence-MIT-blue" alt="Licence: MIT">
  <img src="https://img.shields.io/badge/platform-macOS-lightgrey" alt="Platform: macOS">
  <img src="https://img.shields.io/badge/Rust-1.100%2B-orange?logo=rust" alt="Rust 1.100 or later">
</p>

Turlupin becomes your default browser and sends each link to a browser profile, based on rules in a small text file. Work links open in your work profile, everything else in your personal one. It does what [Finicky](https://github.com/johnste/finicky) does for profiles, with no window, no menu bar icon and no JavaScript config.

A *turlupin* is an old French word for a joker. This one hides a URL in its name, t**url**upin, and sends each link where you want it.

## Highlights

- **Invisible.** No window, no Dock icon, no menu bar icon. It starts on the first link and stays in the background.
- **One text file.** Rules in TOML, read again on every link, so changes apply at once.
- **Profiles by name.** Write the name you see in the browser, such as "Work". Turlupin finds the folder behind it.
- **Small.** 924 KB on disk, extension included, and about 10 MB of memory. See the [comparison with Finicky](#compared-with-finicky).
- **Links clicked in the browser too.** An optional extension moves a link clicked in the wrong profile to the right one.
- **Any Chromium browser.** Brave, Chrome, Edge, Vivaldi, Opera, Chromium and the other browsers in Finicky's list.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/kernoeb/turlupin/main/install.sh | sh
```

The script downloads the latest release, checks it against the release's `SHA256SUMS`, and installs the app in `/Applications`, or in `~/Applications` if you cannot write there. It registers the app with macOS and copies [example.toml](example.toml) to `~/.config/turlupin.toml` if you have no config yet. The app runs on Apple silicon and Intel Macs. Run the same command to update.

Then make it the default browser: open System Settings, go to Desktop and Dock, and pick Turlupin under Default web browser.

### Install with a coding agent

Paste this into Claude Code or Codex, or another agent that can run commands on your Mac:

```text
Install Turlupin on my Mac and set it up with me: https://github.com/kernoeb/turlupin

1. Read https://raw.githubusercontent.com/kernoeb/turlupin/main/install.sh, tell me
   what it does, then run it with:
   curl -fsSL https://raw.githubusercontent.com/kernoeb/turlupin/main/install.sh | sh
2. List my browser profiles with `turlupin --profiles`. The binary is in
   /Applications/Turlupin.app/Contents/MacOS/ (or ~/Applications/).
3. Write ~/.config/turlupin.toml with me, using the README's Configuration section.
   If ~/.finicky.js or ~/.config/finicky.js exists, convert its rules, and tell me
   about any that Turlupin cannot express. Unlike Finicky, a `*` before the first `/`
   stays inside the host. Otherwise ask me which sites go to which
   profile. Show me the file before you save it.
4. Check 3 sites I use with `turlupin --test <url>`.
5. Tell me how to make Turlupin my default browser, and how to load the browser
   extension (README section "Links clicked inside the browser") if I want it.
```

### Install by hand

The app is not notarised. A copy downloaded in a browser is blocked by macOS on first launch, while one installed with `curl` is not. To install by hand, download `Turlupin-macos.zip` from [Releases](https://github.com/kernoeb/turlupin/releases), unzip it into `/Applications`, then remove the quarantine flag once. Use the full path: a Homebrew `xattr` does not know `-r`.

```sh
/usr/bin/xattr -dr com.apple.quarantine /Applications/Turlupin.app
```

### Build from source

You need Rust 1.100 or later and [Bun](https://bun.com), which builds the extension.

```sh
./bundle.sh && ./install.sh --app dist/Turlupin.app
```

`bundle.sh --universal` builds for Apple silicon and Intel, as releases do.

### Development

```sh
cargo test                                # rules, matching, native messaging
cargo deny check                          # known vulnerabilities, licences, crate sources
bun install                               # the extension's types and Playwright
bun check --no-script && bun lint extension/src tests && bun fmt --check extension/src tests
bunx playwright install chromium          # once
bun run test:extension                    # the extension in a real Chromium
```

The extension is written in TypeScript in `extension/src`. `bun run build:extension` turns it into the plain JavaScript files the browser loads. The browser test runs headless, with its own home folder and config, and never opens your browser: `TURLUPIN_OPEN_LOG` makes the binary write each `open` command to a file instead of running it.

## Configuration

Edit `~/.config/turlupin.toml`:

```toml
browser = "Brave Browser"   # as named in /Applications, without ".app"
default = "Personal"        # profile for links that no rule matches

[[rule]]
profile = "Work"
background = true           # open without bringing the browser to the front
match = ["*.atlassian.net/*", "*.sharepoint.com/*"]

[[rule]]
browser = "Safari"          # this rule uses another browser
match = ["apple.com/*"]
```

Rules are tried from top to bottom, and the first match wins. In a pattern:

- `*` matches any text, and case is ignored
- a pattern without `https://` matches the link with or without it
- the part before the first `/` matches the host only: `*.example.com/*` matches `https://a.example.com/x`, but not `https://other.site/?a.example.com/`
- a pattern without `/` matches the host alone: `*example*` matches `https://my-example.org/docs`
- `example.com/*` also matches `https://example.com`, with no path
- a link wrapped by Outlook or Teams Safe Links, Google, Facebook or Slack matches by the link inside it. The wrapped link is still what opens, so your company's Safe Links check keeps running.

A `*` in the host never reaches the path or the query, so another site cannot craft a link that opens in your work profile. In this, Turlupin differs from Finicky, where `*` matches across the whole link.

A rule can set:

| Key | What it does |
|---|---|
| `match` | list of patterns, required |
| `profile` | browser profile, by default `default` |
| `browser` | another browser for this rule. The rule then gets no profile unless it sets one |
| `background` | open without bringing the browser to the front |
| `private` | open in a private window |
| `new_window` | open in a new window |

`private` and `new_window` work in Chromium browsers only. To make every link private, end with a rule that matches `*`.

An unknown key is an error, so a typo does not go unnoticed. With a broken config, links still open, in Brave Browser, and the error goes to `~/Library/Logs/turlupin.log`.

### Profiles

A profile is the name shown in the browser's profile menu. Turlupin reads the browser's `Local State` file to find the folder behind each name. List them with:

```sh
/Applications/Turlupin.app/Contents/MacOS/turlupin --profiles
# Brave Browser
#   Personal                 Default
#   Work                     Profile 2
```

You can also write the folder, such as `Profile 2`. A folder still works when macOS blocks access to browser data, as macOS 27 does, while a name then cannot be found. If a profile is not found, the link opens without a profile, and the log says why.

### Check a rule

Ask where a link would go, without opening it:

```sh
/Applications/Turlupin.app/Contents/MacOS/turlupin --test https://example.atlassian.net/browse/X-1
# open -a Brave Browser -g -n --args --profile-directory=Profile 2 https://example.atlassian.net/browse/X-1
```

## Links clicked inside the browser

As the default browser, Turlupin gets the links you click in other apps. A link clicked in a web page stays in the browser, in the profile you are in. The Turlupin extension moves it to the profile your rules choose.

It only moves a link that a rule matches. A link that only matches `default` stays where you clicked it, and so do URLs you type and bookmarks. A link opened in a new tab moves before the page loads. A link opened in the same tab loads first, then moves, and the tab goes back. Each time, the extension icon shows an orange → for 2 seconds, and its tooltip says where the link went. A message in the page would need permission to read and change every site, so there is none.

To set it up, in each browser and profile where you click links that should leave:

1. Open `brave://extensions` (or `chrome://extensions`) and turn on Developer mode.
2. Select Load unpacked, then the folder `/Applications/Turlupin.app/Contents/Resources/extension`. In the file dialog, press ⇧⌘G to type the path.

The extension then finds which browser and profile it runs in, and opens a page that says so. If it cannot, that page asks you, and its icon shows a red **!** until you choose. Click the icon to check or change it.

It works across browsers. With the extension in Brave and in Chrome, a work link clicked in Chrome goes to your main browser's work profile, and a link whose rule names Chrome leaves Brave for Chrome. Any Chromium browser Turlupin knows can run it: Brave, Chrome, Edge, Vivaldi, Opera and the others.

The extension holds no rules: it asks the Turlupin app, through the browser's native messaging. `install.sh` registers Turlupin for this with each Chromium browser it finds. Only this extension, by its ID, can start Turlupin this way.

The extension is not on the Chrome Web Store. On macOS, browsers refuse a `.crx` file from anywhere else, so it loads unpacked.

## What Turlupin reads

Turlupin has no network code. It reads, and never writes:

- `~/.config/turlupin.toml`, your rules
- the browser's `Local State` file, to turn a profile name such as "Work" into its folder, such as `Profile 2`
- the `Local State` file of each other Chromium browser installed, to list their profiles on the extension's page
- with the extension, its own storage in each profile of each Chromium browser (`<profile>/Local Extension Settings/bkmddcldgfomfnmlcokhaldehgkohcfi/`), to find where it runs

An extension cannot see its own profile. So it saves a random code, and Turlupin looks for that code in the extension's storage of each profile, in each Chromium browser. That storage only holds the code and the chosen profile. Turlupin never opens another extension's data, your history, cookies or passwords, and a test checks this.

It writes errors only to `~/Library/Logs/turlupin.log`.

## Compared with Finicky

| | Finicky 4 | Turlupin |
|---|---|---|
| Rules | JavaScript: patterns, regex, functions | TOML: patterns |
| `*` in a pattern | matches across the whole link | stays inside the host or the path |
| Chromium profiles | yes | yes |
| Firefox and Safari profiles | Firefox | no |
| Browser per rule | yes | yes |
| Background, private, new window | yes | yes |
| Rules by opening app or keys held | yes | no |
| URL rewriting, short link expansion | yes | no |
| Config reload | watches the file | reads it on every link |
| Links clicked inside the browser | right click, then "Open with Finicky" | moved by the extension |
| Window, menu bar icon | yes, can be hidden | none |
| Permissions asked | Automation | none |
| App size | 56 MB | 924 KB |
| Memory | 145 MB | about 10 MB |

Memory is the footprint shown by `footprint` on one Mac, after a few days of use. If you need a feature that only Finicky has, use Finicky.

## How it works

The app declares that it opens `http` and `https` links, so macOS can make it the default browser. macOS sends it each link. It matches the link against your rules, then runs `open -n -a <browser> --args --profile-directory=<folder> <link>`, the same command Finicky uses. Without a profile or an option, it runs `open -a <browser> <link>`. The `-n` flag starts a short-lived copy of the browser, which hands the link to the one already open. The extension sends links to the same binary, which Chrome starts as a native messaging host.

## Licence

Turlupin is under the [MIT licence](LICENSE).

Not affiliated with Finicky. The list of Chromium browsers and their profile folders comes from Finicky's `browsers.json`, MIT licence, copyright (c) 2015-2025 John Sterling.
