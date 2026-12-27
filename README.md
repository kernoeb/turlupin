<p align="center">
  <img src="assets/icon-macos.png" width="128" height="128" alt="Turlupin icon">
</p>

<h1 align="center">Turlupin</h1>

<p align="center">Open each link in the right browser profile on macOS.</p>

<p align="center">
  <img src="https://badgen.net/badge/licence/MIT/blue" alt="Licence: MIT">
  <img src="https://badgen.net/badge/platform/macOS/grey" alt="Platform: macOS">
  <a href="https://www.rust-lang.org"><img src="https://badgen.net/badge/Rust/1.100%2B/orange?icon=rust" alt="Rust 1.100 or later"></a>
</p>

Turlupin becomes your default browser and sends each link to a browser profile, based on rules in a small text file. Work links open in your work profile, everything else in your personal one. A lighter alternative to [Finicky](https://github.com/johnste/finicky) for profiles.

A *turlupin* is an old French word for a joker. This one hides a URL in its name: t**url**upin.

## Highlights

- **Invisible.** No window, no Dock icon, no menu bar icon.
- **One text file.** Rules in TOML, read again on every link, so changes apply at once.
- **Profiles by name.** Write "Work", and Turlupin finds the folder behind it.
- **Links clicked in the browser too.** An optional extension moves a link clicked in the wrong profile or browser.
- **Small.** Under 1 MB on disk and about 10 MB of memory. No network code.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/kernoeb/turlupin/main/install.sh | sh
```

The script installs the latest release in `/Applications` (or `~/Applications`), after checking it against the release's `SHA256SUMS`. It also copies [example.toml](example.toml) to `~/.config/turlupin.toml` if you have no config. Run it again to update.

Then open System Settings, go to Desktop and Dock, and choose Turlupin as the default web browser.

<details>
<summary>Install with a coding agent</summary>

Paste this into Claude Code, Codex or another agent that can run commands on your Mac:

```text
Install Turlupin on my Mac and set it up with me: https://github.com/kernoeb/turlupin

1. Read https://raw.githubusercontent.com/kernoeb/turlupin/main/install.sh, tell me
   what it does, then run it with:
   curl -fsSL https://raw.githubusercontent.com/kernoeb/turlupin/main/install.sh | sh
2. List my browser profiles with /Applications/Turlupin.app/Contents/MacOS/turlupin --profiles
3. Write ~/.config/turlupin.toml with me, following the README. If I have a Finicky
   config (~/.finicky.js or ~/.config/finicky.js), convert its rules and tell me which
   ones cannot be converted. Show me the file before you save it.
4. Check 3 sites I use with `turlupin --test <url>`.
5. Tell me how to make Turlupin my default browser and how to load the extension.
```

</details>

<details>
<summary>Install by hand</summary>

Download `Turlupin-macos-arm64.zip` for Apple silicon, or `Turlupin-macos-x86_64.zip` for Intel, from [Releases](https://github.com/kernoeb/turlupin/releases), and unzip it into `/Applications`. The app is not notarised, so macOS blocks a copy downloaded in a browser. Remove that block once, with Apple's `xattr` (a Homebrew `xattr` does not know `-r`):

```sh
/usr/bin/xattr -dr com.apple.quarantine /Applications/Turlupin.app
```

</details>

## Configuration

Edit `~/.config/turlupin.toml`:

```toml
browser = "Google Chrome"   # as named in /Applications, without ".app"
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
- `https://` is optional, and `example.com/*` also matches `https://example.com`
- before the first `/`, a `*` stays inside the host: `*.example.com/*` does not match `https://other.site/?a.example.com/`, so another site cannot craft a link that opens in your work profile
- a pattern without `/` matches the host alone: `*example*` matches `https://my-example.org/docs`
- a link wrapped by Safe Links (Outlook, Teams), Google, Facebook or Slack matches by the link inside, but the wrapped link is what opens

A rule can also set:

| Key | What it does |
|---|---|
| `profile` | browser profile, by default `default` |
| `browser` | another browser for this rule, which then gets no profile unless it sets one |
| `background` | open without bringing the browser to the front |
| `private`, `new_window` | open in a private or a new window (Chromium browsers only) |

Without a `browser` line, Turlupin uses the first installed of Google Chrome, Brave, Edge, Vivaldi, Opera and Chromium, or Safari. The installer's config is all comments, so links open as before until you write rules.

An unknown key is an error, logged in `~/Library/Logs/turlupin.log`. Until you fix it, links open in that same browser, with no profile. Local files, such as an `.html` file opened from Finder, open in your main browser as they are.

Two commands help, from `/Applications/Turlupin.app/Contents/MacOS/`:

```sh
turlupin --profiles               # each profile name and its folder, such as "Work  Profile 2"
turlupin --test https://a.b/x     # where a link would go, without opening it
```

A folder name such as `Profile 2` also works in place of a profile name. It keeps working if macOS blocks access to browser data, as macOS 27 does.

## Browser extension

The default browser only gets links from other apps. A link clicked in a web page stays where it is, unless you add the extension, in each browser and profile where you need it:

1. Open `brave://extensions` (or `chrome://extensions`) and turn on Developer mode.
2. Select Load unpacked, then `/Applications/Turlupin.app/Contents/Resources/extension`. Press ⇧⌘G in the file dialog to type the path.

A page opens and shows the browser and profile the extension found. If it found none, choose one there.

- **Only a matching rule moves a link.** Links that only match `default`, typed URLs and bookmarks stay where they are.
- **Across browsers too.** With the extension in Brave and Chrome, a work link clicked in Chrome goes to Brave's work profile.
- **New tabs move before loading.** A link in the same tab loads first, then moves, and the tab goes back.
- **The icon flashes** an orange → and its tooltip says where the link went.

The extension holds no rules and asks the app through native messaging. It cannot read or change web pages. It is not on the Chrome Web Store, and macOS browsers refuse a `.crx` from anywhere else, so it loads unpacked.

## Privacy

Turlupin has no network code and writes only its error log. It reads:

- your config
- each Chromium browser's `Local State` file, for profile names
- with the extension, the extension's own storage in each profile, to find where it runs. It looks there for a random code the extension saved, and never opens another extension's data, your history, cookies or passwords.

## Compared with Finicky

| | Finicky 4 | Turlupin |
|---|---|---|
| Rules | JavaScript, regex, functions | TOML patterns |
| Firefox profiles, URL rewriting, rules by app | yes | no |
| Links clicked inside the browser | right click, then "Open with Finicky" | moved by the extension |
| Window and menu bar icon | yes, can be hidden | none |
| Permissions | Automation | none |
| App size | 56 MB | under 1 MB |
| Memory | 145 MB | about 10 MB |

Memory is the footprint after a few days of use, measured on one Mac.

## Development

You need Rust 1.100 or later and [Bun](https://bun.com).

```sh
./bundle.sh && ./install.sh --app dist/Turlupin.app   # build and install (--arch x86_64 for Intel)
cargo test && cargo deny check                         # Rust tests, dependency checks
bun install && bunx playwright install chromium --no-shell   # once
bun check --no-script && bun lint extension/src tests && bun fmt --check extension/src tests
bun run test:extension                                 # the extension in a real Chromium
```

The app sends each link with `open -n -a <browser> --args --profile-directory=<folder> <link>`. The extension is TypeScript in `extension/src`, built by `bun run build:extension`. The browser test runs headless with its own home folder, and `TURLUPIN_OPEN_LOG` makes a debug build write each `open` command to a file instead of running it.

## Licence

[MIT](LICENSE). The list of Chromium browsers and their profile folders comes from Finicky's `browsers.json`, MIT licence, copyright (c) 2015-2025 John Sterling.
