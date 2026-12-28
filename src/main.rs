use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
};

use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send, rc::Retained, runtime::ProtocolObject,
};
use objc2_app_kit::{NSApplication, NSApplicationDelegate};
use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSURL};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default = "default_browser")]
    browser: String,
    default: Option<String>,
    #[serde(default, rename = "rule")]
    rules: Vec<Rule>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Rule {
    #[serde(rename = "match")]
    patterns: Vec<String>,
    browser: Option<String>,
    profile: Option<String>,
    #[serde(default)]
    background: bool,
    #[serde(default)]
    private: bool,
    #[serde(default)]
    new_window: bool,
}

/// Where one link goes.
#[derive(Debug, PartialEq)]
struct Target<'a> {
    browser: &'a str,
    profile: Option<&'a str>,
    background: bool,
    private: bool,
    new_window: bool,
}

/// Tried in this order when the config names no browser. Safari is on every Mac.
const PREFERRED: &[&str] = &[
    "Google Chrome",
    "Brave Browser",
    "Microsoft Edge",
    "Vivaldi",
    "Opera",
    "Chromium",
];

fn choose_browser(installed: impl Fn(&str) -> bool) -> String {
    PREFERRED
        .iter()
        .find(|name| installed(name))
        .map_or("Safari", |name| name)
        .to_string()
}

/// The first preferred browser installed, in /Applications or ~/Applications.
fn default_browser() -> String {
    choose_browser(|name| {
        let app = format!("{name}.app");
        [PathBuf::from("/Applications"), home().join("Applications")]
            .iter()
            .any(|dir| dir.join(&app).exists())
    })
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

fn config_path() -> PathBuf {
    home().join(".config/turlupin.toml")
}

// Read on every link, so edits apply without a restart.
fn load_config() -> Result<Config, String> {
    let p = config_path();
    let text = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))
}

/// `*` matches any run of characters. Everything else is literal, case ignored.
fn glob(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.to_lowercase(), text.to_lowercase());
    let parts: Vec<&str> = p.split('*').collect();
    let (first, last) = (parts[0], parts[parts.len() - 1]);
    if parts.len() == 1 {
        return p == t;
    }
    if !t.starts_with(first) || t.len() < first.len() + last.len() || !t.ends_with(last) {
        return false;
    }
    let mut rest = &t[first.len()..t.len() - last.len()];
    for mid in &parts[1..parts.len() - 1] {
        match rest.find(mid) {
            Some(i) => rest = &rest[i + mid.len()..],
            None => return false,
        }
    }
    true
}

/// Adds the `/` a browser shows after a host with no path: `https://a.b?q` becomes
/// `https://a.b/?q`, as in Finicky, so `a.b/*` matches it.
fn normalise(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else {
        return url.into();
    };
    // A browser also ends the host at `\`, so `a.b\@c.d` goes to a.b, not c.d.
    let host_end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    if rest[host_end..].starts_with('/') {
        return url.into();
    }
    format!("{scheme}://{}/{}", &rest[..host_end], &rest[host_end..])
}

/// Splits `user@host:port/path` into the host with its port, and the rest from `/`.
/// Expects a URL from `normalise`, so the `/` is there.
fn split_host(rest: &str) -> (&str, &str) {
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    (host, path)
}

/// The part of a pattern before its first `/` only matches the host, so a `*` there
/// cannot reach into the path or query. A pattern without `/` matches the host alone.
fn matches(pattern: &str, url: &str) -> bool {
    let url = normalise(url);
    // mailto:, tel: and the like have no host.
    let Some((url_scheme, url_rest)) = url.split_once("://") else {
        return glob(pattern, &url);
    };
    let pattern = match pattern.split_once("://") {
        Some((scheme, rest)) if glob(scheme, url_scheme) => rest,
        Some(_) => return false,
        None => pattern,
    };
    let (host, path) = split_host(url_rest);
    match pattern.find('/') {
        Some(i) => glob(&pattern[..i], host) && glob(&pattern[i..], path),
        None => glob(pattern, host),
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (byte, _) => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_param(url: &str, name: &str) -> Option<String> {
    let query = url.split_once('?')?.1;
    let query = query.split_once('#').map_or(query, |(q, _)| q);
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name).then(|| percent_decode(value))
    })
}

/// The link inside a known redirect wrapper, such as Outlook Safe Links, or None.
fn unwrap_once(url: &str) -> Option<String> {
    let url = normalise(url);
    let rest = url.split_once("://")?.1;
    let (host, path) = split_host(rest);
    let host = host.to_ascii_lowercase();
    let safe_links = host.ends_with(".safelinks.protection.outlook.com")
        || (matches!(
            host.as_str(),
            "statics.teams.cdn.office.net" | "teams.public.onecdn.static.microsoft"
        ) && path.contains("/safelinks/"));
    let param = if safe_links {
        "url"
    } else if is_google(&host) && path.starts_with("/url?") {
        return query_param(&url, "q")
            .or_else(|| query_param(&url, "url"))
            .filter(|u| is_web(u));
    } else if matches!(host.as_str(), "l.facebook.com" | "lm.facebook.com")
        && path.starts_with("/l.php?")
    {
        "u"
    } else if host == "slack-redir.net" && path.starts_with("/link?") {
        "url"
    } else {
        return None;
    };
    query_param(&url, param).filter(|u| is_web(u))
}

/// google.com, google.fr or google.co.uk, but not google.evil.site, which anyone can own.
fn is_google(host: &str) -> bool {
    let host = host.split(':').next().unwrap_or_default();
    let host = host.strip_prefix("www.").unwrap_or(host);
    match host.strip_prefix("google.").map(|tld| tld.split_once('.')) {
        Some(None) => true,
        Some(Some((second, country))) => {
            matches!(second, "co" | "com") && !country.is_empty() && !country.contains('.')
        }
        None => false,
    }
}

fn is_web(url: &str) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(scheme))
    })
}

/// Rules match the real destination of a wrapped link. The wrapped link is still
/// what opens, so a company's Safe Links check keeps running.
fn unwrap(url: &str) -> String {
    let mut url = url.to_string();
    for _ in 0..3 {
        match unwrap_once(&url) {
            Some(inner) => url = inner,
            None => break,
        }
    }
    url
}

/// The link inside a wrapper decides first. A rule that names the wrapper's host
/// still applies when no rule matches the link inside.
fn rule_for<'a>(cfg: &'a Config, url: &str) -> Option<&'a Rule> {
    let find = |u: &str| {
        cfg.rules
            .iter()
            .find(|r| r.patterns.iter().any(|p| matches(p, u)))
    };
    let inner = unwrap(url);
    find(&inner).or_else(|| if inner == url { None } else { find(url) })
}

fn pick<'a>(cfg: &'a Config, url: &str) -> Target<'a> {
    match rule_for(cfg, url) {
        Some(r) => Target {
            browser: r.browser.as_deref().unwrap_or(&cfg.browser),
            // A rule with its own browser does not inherit the default profile.
            profile: r.profile.as_deref().or(if r.browser.is_none() {
                cfg.default.as_deref()
            } else {
                None
            }),
            background: r.background,
            private: r.private,
            new_window: r.new_window,
        },
        None => Target {
            browser: &cfg.browser,
            profile: cfg.default.as_deref(),
            background: false,
            private: false,
            new_window: false,
        },
    }
}

// Where each Chromium browser keeps its profiles, under ~/Library/Application Support.
// Same list as Finicky's browsers.json.
const CHROMIUM: &[(&str, &str)] = &[
    ("Brave Browser", "BraveSoftware/Brave-Browser"),
    ("Brave Origin", "BraveSoftware/Brave-Origin"),
    (
        "Brave Browser Nightly",
        "BraveSoftware/Brave-Browser-Nightly",
    ),
    ("Google Chrome", "Google/Chrome"),
    ("Google Chrome Beta", "Google/Chrome Beta"),
    ("Google Chrome Canary", "Google/Chrome Canary"),
    ("Chromium", "Chromium"),
    ("Microsoft Edge", "Microsoft Edge"),
    ("Vivaldi", "Vivaldi"),
    ("Wavebox", "WaveboxApp"),
    ("Helium", "net.imput.helium"),
    ("Comet", "Comet"),
    ("Yandex", "Yandex/YandexBrowser"),
    ("Opera", "com.operasoftware.Opera"),
    ("Opera GX", "com.operasoftware.OperaGX"),
    ("Ecosia Browser", "EcosiaBrowser"),
];

type Profiles = serde_json::Map<String, serde_json::Value>;

fn browser_data(base: &str) -> PathBuf {
    home().join("Library/Application Support").join(base)
}

fn local_state_path(base: &str) -> PathBuf {
    browser_data(base).join("Local State")
}

/// The extension's ID, fixed by the `key` in its manifest.
const EXTENSION_ID: &str = "bkmddcldgfomfnmlcokhaldehgkohcfi";

/// Finds the profile folder whose copy of the extension saved `token`. Reads only the
/// extension's own storage, never another extension's data or the browser's.
fn find_token(data: &Path, token: &str) -> Option<String> {
    // A random UUID. A short or empty token would match any file.
    if token.len() != 36 || !token.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        return None;
    }
    for profile in fs::read_dir(data).ok()?.flatten() {
        let store = profile
            .path()
            .join("Local Extension Settings")
            .join(EXTENSION_ID);
        let Ok(files) = fs::read_dir(&store) else {
            continue;
        };
        for file in files.flatten() {
            let small = file
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() < 1 << 20);
            if small
                && fs::read(file.path())
                    .is_ok_and(|b| b.windows(token.len()).any(|w| w == token.as_bytes()))
            {
                return profile.file_name().into_string().ok();
            }
        }
    }
    None
}

/// Profile folders and their details, from a Chromium `Local State` file.
fn read_profiles(file: &Path) -> Result<Profiles, String> {
    let bytes = fs::read(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let json: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", file.display()))?;
    json["profile"]["info_cache"]
        .as_object()
        .cloned()
        .ok_or_else(|| format!("no profiles in {}", file.display()))
}

/// Whether a profile is written as a Chromium folder name.
fn is_folder_name(profile: &str) -> bool {
    profile == "Default"
        || profile
            .strip_prefix("Profile ")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn find_profile(profiles: &Profiles, browser: &str, profile: &str) -> Result<String, String> {
    profiles
        .iter()
        .find(|(_, v)| v["name"] == profile)
        .map(|(dir, _)| dir.clone())
        .ok_or_else(|| {
            let mut names: Vec<&str> = profiles
                .values()
                .filter_map(|v| v["name"].as_str())
                .collect();
            names.sort_unstable();
            format!(
                "no profile {profile:?} in {browser}, found: {}",
                names.join(", ")
            )
        })
}

fn chromium_base(browser: &str) -> Option<&'static str> {
    CHROMIUM
        .iter()
        .find(|(name, _)| *name == browser)
        .map(|(_, base)| *base)
}

/// Chromium names profile folders "Default", "Profile 1"... and shows the user another name.
fn profile_dir(browser: &str, profile: &str) -> Result<String, String> {
    let Some(base) = chromium_base(browser) else {
        return Err(format!("{browser} has no profiles Turlupin knows of"));
    };
    lookup(read_profiles(&local_state_path(base)), browser, profile)
}

/// A name shown in the browser wins over a folder of the same name. A folder name
/// still works when the file cannot be read: macOS 27 blocks it.
fn lookup(
    profiles: Result<Profiles, String>,
    browser: &str,
    profile: &str,
) -> Result<String, String> {
    match profiles {
        Ok(p) => find_profile(&p, browser, profile).or_else(|e| {
            if p.contains_key(profile) {
                Ok(profile.into())
            } else {
                Err(e)
            }
        }),
        Err(_) if is_folder_name(profile) => Ok(profile.into()),
        Err(e) => Err(e),
    }
}

/// Arguments for `open`. -n starts a short-lived instance that hands the URL to the
/// running browser: without it, `open` drops --args when the browser is already open.
fn open_args(t: &Target, dir: Option<&str>, url: &str) -> Vec<String> {
    let mut args: Vec<String> = vec!["-a".into(), t.browser.into()];
    if t.background {
        args.push("-g".into());
    }
    let mut extra = Vec::new();
    if let Some(dir) = dir {
        extra.push(format!("--profile-directory={dir}"));
    }
    // Other browsers do not know these flags, and -n would start a second copy of them.
    let chromium = chromium_base(t.browser).is_some();
    if t.private && chromium {
        extra.push("--incognito".into());
    }
    if t.new_window && chromium {
        extra.push("--new-window".into());
    }
    if !extra.is_empty() {
        args.extend(["-n".into(), "--args".into()]);
        args.extend(extra);
    }
    args.push(url.into());
    args
}

/// Resolves the profile folder. On failure, logs why and opens without a profile.
fn resolve(t: &Target) -> Option<String> {
    let profile = t.profile?;
    profile_dir(t.browser, profile)
        .map_err(|e| log(&format!("{e}. Opening without a profile.")))
        .ok()
}

// `open` exits with an error, and opens nothing, when the browser name is wrong.
fn run_open(args: &[String]) -> bool {
    // The browser test sets this, to see what would open without opening it.
    // Release builds ignore it, so nothing can make links silently not open.
    if let Some(file) = std::env::var_os("TURLUPIN_OPEN_LOG").filter(|_| cfg!(debug_assertions)) {
        return fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)
            .and_then(|mut f| writeln!(f, "{}", args.join(" ")))
            .is_ok();
    }
    match Command::new("open").args(args).status() {
        Ok(s) if s.success() => true,
        Ok(s) => {
            log(&format!("open {} failed: {s}", args.join(" ")));
            false
        }
        Err(e) => {
            log(&format!("open failed: {e}"));
            false
        }
    }
}

fn open_with(cfg: &Config, url: &str) -> bool {
    let target = pick(cfg, url);
    if (target.private || target.new_window) && chromium_base(target.browser).is_none() {
        log(&format!(
            "private and new_window work in Chromium browsers only, ignored for {}",
            target.browser
        ));
    }
    run_open(&open_args(&target, resolve(&target).as_deref(), url))
}

/// A local file, such as an .html file opened from Finder. A default browser gets
/// these too, and they go to the main browser as they are, with no rules.
fn is_file(url: &str) -> bool {
    url.get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("file://"))
}

fn open(url: &str) {
    if is_file(url) {
        let browser = load_config().map_or_else(|_| default_browser(), |c| c.browser);
        run_open(&["-a".into(), browser, url.into()]);
        return;
    }
    // Any app can send other kinds, such as javascript: or chrome://, with
    // `open -a Turlupin`. A browser would run them, so they are refused.
    if !is_web(url) {
        log(&format!("not a web or file link, ignored: {url}"));
        return;
    }
    match load_config() {
        Ok(cfg) => {
            open_with(&cfg, url);
        }
        Err(e) => {
            let browser = default_browser();
            log(&format!("config error, opening in {browser}: {e}"));
            run_open(&["-a".into(), browser, url.into()]);
        }
    }
}

/// Where a copy of the extension runs: a browser, and a profile folder in it.
struct Here<'a> {
    browser: &'a str,
    profile: &'a str,
}

/// For the browser extension: should a link clicked `here` go elsewhere? Only a
/// matching rule moves it, never `default`.
fn should_move(
    cfg: &Config,
    url: &str,
    here: &Here,
    dir: impl Fn(&str, &str) -> Result<String, String>,
) -> bool {
    if rule_for(cfg, url).is_none() {
        return false;
    }
    let target = pick(cfg, url);
    if target.browser != here.browser {
        return true;
    }
    match target.profile.map(|p| dir(target.browser, p)) {
        Some(Ok(d)) => d != here.profile,
        Some(Err(e)) => {
            log(&format!("{e}. The extension leaves the link where it is."));
            false
        }
        None => false,
    }
}

/// Every profile of every Chromium browser installed, the main browser first.
fn all_profiles(main: &str) -> Vec<serde_json::Value> {
    let mut list = Vec::new();
    for (browser, base) in CHROMIUM {
        let Ok(profiles) = read_profiles(&local_state_path(base)) else {
            continue;
        };
        for (dir, v) in &profiles {
            let name = v["name"].as_str().unwrap_or(dir);
            list.push(serde_json::json!({ "browser": browser, "dir": dir, "name": name }));
        }
    }
    let key = |p: &serde_json::Value| {
        let browser = p["browser"].as_str().unwrap_or_default();
        let name = p["name"].as_str().unwrap_or_default().to_lowercase();
        (browser != main, browser.to_string(), name)
    };
    list.sort_by_key(key);
    list
}

/// Answers one message from the browser extension.
fn handle(cfg: Result<Config, String>, msg: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    // Finding the profile needs no rules, so a broken config does not block setup.
    if msg["type"] == "whoami" {
        let token = msg["token"].as_str().unwrap_or_default();
        let found = CHROMIUM.iter().find_map(|(browser, base)| {
            find_token(&browser_data(base), token).map(|dir| (*browser, dir))
        });
        return match found {
            Some((browser, profile)) => json!({ "browser": browser, "profile": profile }),
            None => json!({ "profile": null }),
        };
    }
    let cfg = match cfg {
        Ok(c) => c,
        Err(e) => return json!({ "error": e }),
    };
    let url = msg["url"].as_str().unwrap_or_default();
    // The extension only handles web links. Refuse anything else, such as file://.
    if matches!(msg["type"].as_str(), Some("route" | "open")) && !is_web(url) {
        return json!({ "error": "only http and https links" });
    }
    match msg["type"].as_str() {
        Some("route") => {
            // A copy set up before it knew its browser runs in the main one.
            let here = Here {
                browser: msg["browser"].as_str().unwrap_or(&cfg.browser),
                profile: msg["profile"].as_str().unwrap_or_default(),
            };
            json!({ "move": should_move(&cfg, url, &here, profile_dir) })
        }
        Some("open") => {
            // Where it went, for the extension's tooltip.
            let target = pick(&cfg, url);
            let (browser, profile) = (
                target.browser.to_string(),
                target.profile.map(str::to_string),
            );
            json!({ "ok": open_with(&cfg, url), "browser": browser, "profile": profile })
        }
        Some("profiles") => {
            json!({ "browser": cfg.browser, "profiles": all_profiles(&cfg.browser) })
        }
        _ => json!({ "error": "unknown message" }),
    }
}

/// Chrome's native messaging: each message is a 32-bit length in native byte order,
/// then that much JSON. Chrome sends nothing bigger than a few URLs here.
fn serve(
    mut input: impl Read,
    mut output: impl Write,
    mut answer: impl FnMut(&serde_json::Value) -> serde_json::Value,
) {
    loop {
        let mut len = [0u8; 4];
        if input.read_exact(&mut len).is_err() {
            return;
        }
        let len = u32::from_ne_bytes(len) as usize;
        if len > 1 << 20 {
            return;
        }
        let mut buf = vec![0; len];
        if input.read_exact(&mut buf).is_err() {
            return;
        }
        let reply = match serde_json::from_slice(&buf) {
            Ok(msg) => answer(&msg),
            Err(e) => serde_json::json!({ "error": e.to_string() }),
        };
        let out = reply.to_string();
        let Ok(out_len) = u32::try_from(out.len()) else {
            return;
        };
        if output
            .write_all(&out_len.to_ne_bytes())
            .and_then(|()| output.write_all(out.as_bytes()))
            .and_then(|()| output.flush())
            .is_err()
        {
            return;
        }
    }
}

/// Prints each profile of each installed Chromium browser, with its folder.
fn list_profiles() {
    for (browser, base) in CHROMIUM {
        let Ok(cache) = read_profiles(&local_state_path(base)) else {
            continue;
        };
        println!("{browser}");
        let mut rows: Vec<(&str, &str)> = cache
            .iter()
            .map(|(dir, v)| (v["name"].as_str().unwrap_or("?"), dir.as_str()))
            .collect();
        rows.sort();
        for (name, dir) in rows {
            println!("  {name:<24} {dir}");
        }
    }
}

fn log(msg: &str) {
    // Tests run with the user's HOME, and must not write to their log.
    if cfg!(test) {
        return;
    }
    use std::io::Write;
    let p = home().join("Library/Logs/turlupin.log");
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
        let _ = writeln!(f, "{msg}");
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(application:openURLs:))]
        fn open_urls(&self, _app: &NSApplication, urls: &NSArray<NSURL>) {
            for u in urls.iter() {
                if let Some(s) = u.absoluteString() {
                    open(&s.to_string());
                }
            }
        }
    }
);

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        // Prints where a URL would go, without opening it.
        [_, "--test", url] => {
            match load_config() {
                Ok(cfg) => {
                    let target = pick(&cfg, url);
                    let dir = match target.profile.map(|p| profile_dir(target.browser, p)) {
                        Some(Err(e)) => {
                            eprintln!("{e}");
                            None
                        }
                        other => other.and_then(Result::ok),
                    };
                    println!("open {}", open_args(&target, dir.as_deref(), url).join(" "));
                }
                Err(e) => eprintln!("{e}"),
            }
            return;
        }
        [_, "--profiles"] => return list_profiles(),
        // Chrome starts a native messaging host with the extension's origin.
        [_, origin, ..] if origin.starts_with("chrome-extension://") => {
            return serve(std::io::stdin().lock(), std::io::stdout().lock(), |msg| {
                handle(load_config(), msg)
            });
        }
        _ => {}
    }

    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(mtm), init] };
    app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    app.run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wildcard_subdomain() {
        assert!(matches("*.example.com/*", "https://shop.example.com/cart"));
        assert!(!matches("*.example.com/*", "https://example.com/cart"));
        assert!(matches("example.com/*", "https://example.com/cart"));
    }

    #[test]
    fn bare_host_gets_a_slash() {
        assert!(matches("example.com/*", "https://example.com"));
        assert!(!matches("example.com/*", "https://www.example.com/"));
    }

    #[test]
    fn anywhere_and_case() {
        assert!(matches("*acme*", "https://docs.ACME.org/"));
        assert!(matches(
            "login.example.com/device*",
            "https://login.example.com/device?code=1"
        ));
        assert!(!matches(
            "login.example.com/device*",
            "https://login.example.com/other"
        ));
    }

    #[test]
    fn scheme_in_pattern() {
        assert!(matches("https://example.com/*", "https://example.com/a"));
        assert!(!matches("https://example.com/*", "http://example.com/a"));
    }

    fn config(text: &str) -> Config {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn first_rule_wins() {
        let cfg = config(
            r#"
            browser = "Brave Browser"
            default = "Personal"
            [[rule]]
            profile = "Work"
            background = true
            match = ["*.example.com/*"]
            [[rule]]
            profile = "Other"
            match = ["shop.example.com/*"]
            "#,
        );
        let t = pick(&cfg, "https://shop.example.com/");
        assert_eq!(
            (t.browser, t.profile, t.background),
            ("Brave Browser", Some("Work"), true)
        );
        let t = pick(&cfg, "https://example.org/");
        assert_eq!((t.profile, t.background), (Some("Personal"), false));
    }

    #[test]
    fn rule_browser_and_profile() {
        let cfg = config(
            r#"
            browser = "Brave Browser"
            default = "Personal"
            [[rule]]
            browser = "Safari"
            match = ["apple.com/*"]
            [[rule]]
            match = ["news.example.com/*"]
            private = true
            "#,
        );
        let t = pick(&cfg, "https://apple.com/");
        assert_eq!((t.browser, t.profile), ("Safari", None));
        let t = pick(&cfg, "https://news.example.com/");
        assert_eq!(
            (t.browser, t.profile, t.private),
            ("Brave Browser", Some("Personal"), true)
        );
    }

    #[test]
    fn typo_is_an_error() {
        assert!(toml::from_str::<Config>("defualt = \"Work\"").is_err());
        assert!(toml::from_str::<Config>("[[rule]]\nmatch = []\nbackgroud = true").is_err());
    }

    #[test]
    fn folder_names_skip_the_lookup() {
        assert!(is_folder_name("Default"));
        assert!(is_folder_name("Profile 12"));
        assert!(!is_folder_name("Profile"));
        assert!(!is_folder_name("Work"));
        assert!(profile_dir("Safari", "Work").is_err());
    }

    #[test]
    fn open_arguments() {
        let mut t = Target {
            browser: "Brave Browser",
            profile: None,
            background: false,
            private: false,
            new_window: false,
        };
        assert_eq!(
            open_args(&t, None, "https://a.b/"),
            ["-a", "Brave Browser", "https://a.b/"]
        );
        t.background = true;
        t.private = true;
        t.new_window = true;
        assert_eq!(
            open_args(&t, Some("Profile 2"), "https://a.b/"),
            [
                "-a",
                "Brave Browser",
                "-g",
                "-n",
                "--args",
                "--profile-directory=Profile 2",
                "--incognito",
                "--new-window",
                "https://a.b/"
            ]
        );
    }

    #[test]
    fn glob_edges() {
        assert!(glob("*", ""));
        assert!(glob("*", "anything"));
        assert!(glob("", ""));
        assert!(!glob("", "a"));
        assert!(glob("abc", "ABC"));
        assert!(!glob("abc", "abcd"));
        assert!(glob("a*b*c", "a-b-c"));
        assert!(glob("a*b*c", "abc"));
        assert!(!glob("a*b*c", "acb"));
        assert!(glob("**", "x"));
        // Prefix and suffix must not overlap.
        assert!(!glob("ab*ba", "aba"));
        assert!(glob("ab*ba", "abba"));
        assert!(glob("*.café.fr/*", "www.CAFÉ.fr/menu"));
    }

    #[test]
    fn normalise_urls() {
        assert_eq!(normalise("https://a.b"), "https://a.b/");
        assert_eq!(normalise("https://a.b?q=1"), "https://a.b/?q=1");
        assert_eq!(normalise("https://a.b#top"), "https://a.b/#top");
        assert_eq!(normalise("https://a.b/x?q"), "https://a.b/x?q");
        assert_eq!(normalise("mailto:x@a.b"), "mailto:x@a.b");
    }

    #[test]
    fn host_without_path() {
        assert!(matches("example.com/*", "https://example.com?q=1"));
        assert!(matches("example.com/*", "https://example.com#top"));
        assert!(matches("https://example.com/*", "https://example.com"));
        assert!(matches("example.com:8080/*", "http://example.com:8080"));
        assert!(!matches("example.com/*", "https://example.com.evil.org/"));
    }

    #[test]
    fn other_schemes() {
        assert!(matches("mailto:*", "mailto:someone@example.com"));
        assert!(!matches("example.com/*", "mailto:someone@example.com"));
    }

    #[test]
    fn empty_config_uses_defaults() {
        let cfg = config("");
        let t = pick(&cfg, "https://example.com/");
        assert_eq!((t.browser, t.profile), (default_browser().as_str(), None));
    }

    #[test]
    fn default_browser_is_the_first_installed() {
        assert_eq!(choose_browser(|_| true), "Google Chrome");
        assert_eq!(
            choose_browser(|b| b == "Brave Browser" || b == "Vivaldi"),
            "Brave Browser"
        );
        assert_eq!(choose_browser(|b| b == "Chromium"), "Chromium");
        assert_eq!(choose_browser(|_| false), "Safari");
    }

    #[test]
    fn config_errors() {
        // A rule needs `match`, and `match` is a list.
        assert!(toml::from_str::<Config>("[[rule]]\nprofile = \"Work\"").is_err());
        assert!(toml::from_str::<Config>("[[rule]]\nmatch = \"*\"").is_err());
        assert!(toml::from_str::<Config>("background = true").is_err());
    }

    #[test]
    fn rule_with_browser_and_profile() {
        let cfg = config(
            r#"
            browser = "Brave Browser"
            default = "Personal"
            [[rule]]
            browser = "Google Chrome"
            profile = "Work"
            new_window = true
            match = ["*.example.com/*"]
            "#,
        );
        let t = pick(&cfg, "https://a.example.com/");
        assert_eq!(
            t,
            Target {
                browser: "Google Chrome",
                profile: Some("Work"),
                background: false,
                private: false,
                new_window: true,
            }
        );
    }

    #[test]
    fn options_without_profile_still_pass_args() {
        let t = Target {
            browser: "Google Chrome",
            profile: None,
            background: false,
            private: true,
            new_window: false,
        };
        assert_eq!(
            open_args(&t, None, "https://a.b/"),
            [
                "-a",
                "Google Chrome",
                "-n",
                "--args",
                "--incognito",
                "https://a.b/"
            ]
        );
    }

    #[test]
    fn background_alone_needs_no_new_instance() {
        let t = Target {
            browser: "Safari",
            profile: None,
            background: true,
            private: false,
            new_window: false,
        };
        assert_eq!(
            open_args(&t, None, "https://a.b/"),
            ["-a", "Safari", "-g", "https://a.b/"]
        );
    }

    #[test]
    fn chromium_flags_skip_other_browsers() {
        let t = Target {
            browser: "Safari",
            profile: None,
            background: false,
            private: true,
            new_window: true,
        };
        assert_eq!(
            open_args(&t, None, "https://a.b/"),
            ["-a", "Safari", "https://a.b/"]
        );
    }

    fn local_state(json: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("turlupin-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!(
            "{:x}",
            json.len() * 31 + json.bytes().map(usize::from).sum::<usize>()
        ));
        fs::write(&file, json).unwrap();
        file
    }

    #[test]
    fn profile_names_to_folders() {
        let file = local_state(
            r#"{"profile":{"info_cache":{
                "Default":{"name":"Personal"},
                "Profile 2":{"name":"Work"},
                "Profile 3":{"name":"Side project"}}}}"#,
        );
        let profiles = read_profiles(&file).unwrap();
        assert_eq!(
            find_profile(&profiles, "Brave Browser", "Work"),
            Ok("Profile 2".into())
        );
        assert_eq!(
            find_profile(&profiles, "Brave Browser", "Side project"),
            Ok("Profile 3".into())
        );
        let err = find_profile(&profiles, "Brave Browser", "work").unwrap_err();
        assert!(err.contains("found: Personal, Side project, Work"), "{err}");
    }

    #[test]
    fn broken_local_state() {
        assert!(read_profiles(Path::new("/nonexistent/Local State")).is_err());
        assert!(read_profiles(&local_state("not json")).is_err());
        assert!(read_profiles(&local_state(r#"{"profile":{}}"#)).is_err());
    }

    #[test]
    fn browser_list_has_no_duplicates() {
        let mut names: Vec<&str> = CHROMIUM.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), CHROMIUM.len());
        assert!(names.contains(&"Brave Origin"));
    }

    #[test]
    fn names_win_over_folders() {
        let profiles = || {
            read_profiles(&local_state(
                r#"{"profile":{"info_cache":{
                    "Profile 2":{"name":"Work"},
                    "Profile 3":{"name":"Profile 2"}}}}"#,
            ))
        };
        // "Profile 2" is the name of folder "Profile 3".
        assert_eq!(
            lookup(profiles(), "Chrome", "Profile 2"),
            Ok("Profile 3".into())
        );
        assert_eq!(
            lookup(profiles(), "Chrome", "Profile 3"),
            Ok("Profile 3".into())
        );
        assert!(lookup(profiles(), "Chrome", "Profile 9").is_err());
    }

    #[test]
    fn folder_names_work_when_reading_is_blocked() {
        let blocked = || Err("cannot read: Operation not permitted".to_string());
        assert_eq!(
            lookup(blocked(), "Chrome", "Profile 4"),
            Ok("Profile 4".into())
        );
        assert_eq!(lookup(blocked(), "Chrome", "Default"), Ok("Default".into()));
        assert!(lookup(blocked(), "Chrome", "Work").is_err());
    }

    #[test]
    fn star_stays_in_the_host() {
        let crafted = "https://other.site/?x.example.com/";
        assert!(!matches("*.example.com/*", crafted));
        assert!(!matches("https://*.example.com/*", crafted));
        assert!(!matches("example.com/*", crafted));
        assert!(!matches("*example*", "https://other.site/?q=example"));
        assert!(!matches("*example*", "https://other.site/#example"));
        assert!(matches("*example*", "https://my-example.org/"));
    }

    #[test]
    fn user_info_is_not_the_host() {
        // The browser goes to the host after the last `@`.
        assert!(!matches(
            "*.example.com/*",
            "https://a.example.com@evil.site/"
        ));
        assert!(!matches("*example*", "https://example@evil.site/"));
        assert!(matches(
            "*.example.com/*",
            "https://evil.site@a.example.com/x"
        ));
    }

    #[test]
    fn host_only_patterns() {
        assert!(matches("example.com", "https://example.com/any/path?q"));
        assert!(matches("*.example.com", "https://a.example.com"));
        assert!(!matches("example.com", "https://a.example.com/"));
    }

    #[test]
    fn path_part_still_matches_anything() {
        assert!(matches("example.com/*", "https://example.com/a/b?c=d#e"));
        assert!(matches("example.com/docs*", "https://example.com/docs/x?y"));
        assert!(!matches(
            "example.com/docs*",
            "https://example.com/api/docs"
        ));
        assert!(matches(
            "example.com/*/edit",
            "https://example.com/doc/42/edit"
        ));
    }

    #[test]
    fn scheme_patterns() {
        assert!(matches("http*://example.com/*", "http://example.com/"));
        assert!(matches("http*://example.com/*", "https://example.com/"));
        assert!(!matches("ftp://example.com/*", "https://example.com/"));
        assert!(!matches("mailto:*", "https://example.com/"));
    }

    #[test]
    fn ports_stay_with_the_host() {
        assert!(matches("example.com:8080/*", "http://example.com:8080/x"));
        assert!(!matches("example.com/*", "http://example.com:8080/x"));
        assert!(matches("example.com*/*", "http://example.com:8080/x"));
    }

    fn folders(_browser: &str, profile: &str) -> Result<String, String> {
        match profile {
            "Work" => Ok("Profile 2".into()),
            "Personal" => Ok("Default".into()),
            _ => Err(format!("no profile {profile:?}")),
        }
    }

    fn extension_config() -> Config {
        config(
            r#"
            browser = "Brave Browser"
            default = "Personal"
            [[rule]]
            profile = "Work"
            match = ["*.work.example/*"]
            [[rule]]
            browser = "Safari"
            match = ["apple.com/*"]
            [[rule]]
            profile = "Gone"
            match = ["gone.example/*"]
            "#,
        )
    }

    #[test]
    fn extension_moves_matching_links_only() {
        let cfg = extension_config();
        let brave = |profile| Here {
            browser: "Brave Browser",
            profile,
        };
        let moves = |url, here: Here| should_move(&cfg, url, &here, folders);
        // A work link clicked in the personal profile moves, and stays in the work one.
        assert!(moves("https://jira.work.example/x", brave("Default")));
        assert!(!moves("https://jira.work.example/x", brave("Profile 2")));
        // A link that only matches `default` stays where it was clicked.
        assert!(!moves("https://news.example/", brave("Profile 2")));
        // A rule for another browser moves the link there.
        assert!(moves("https://apple.com/", brave("Default")));
        // An unknown profile leaves the link alone.
        assert!(!moves("https://gone.example/", brave("Default")));
    }

    fn frame(json: &str) -> Vec<u8> {
        let mut out = u32::try_from(json.len()).unwrap().to_ne_bytes().to_vec();
        out.extend_from_slice(json.as_bytes());
        out
    }

    fn unframe(mut bytes: &[u8]) -> Vec<serde_json::Value> {
        let mut out = Vec::new();
        while bytes.len() >= 4 {
            let len = u32::from_ne_bytes(bytes[..4].try_into().unwrap()) as usize;
            out.push(serde_json::from_slice(&bytes[4..4 + len]).unwrap());
            bytes = &bytes[4 + len..];
        }
        out
    }

    #[test]
    fn native_messages_round_trip() {
        let mut input =
            frame(r#"{"type":"route","url":"https://a.work.example/","profile":"Default"}"#);
        input.extend(frame("not json"));
        input.extend(frame(r#"{"type":"nope"}"#));
        let mut output = Vec::new();
        serve(input.as_slice(), &mut output, |msg| {
            if msg["type"] == "route" {
                serde_json::json!({ "move": should_move(&extension_config(), msg["url"].as_str().unwrap(), &Here { browser: "Brave Browser", profile: msg["profile"].as_str().unwrap() }, folders) })
            } else {
                handle(Ok(extension_config()), msg)
            }
        });
        let replies = unframe(&output);
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0]["move"], true);
        assert!(replies[1]["error"].is_string());
        assert_eq!(replies[2]["error"], "unknown message");
    }

    #[test]
    fn native_host_stops_on_bad_input() {
        let mut output = Vec::new();
        // A truncated message, then a length far too big.
        serve(&[5, 0, 0, 0, b'{'][..], &mut output, |_| {
            serde_json::Value::Null
        });
        serve(&u32::MAX.to_ne_bytes()[..], &mut output, |_| {
            serde_json::Value::Null
        });
        assert!(output.is_empty());
    }

    #[test]
    fn config_error_reaches_the_extension() {
        let reply = handle(
            Err("broken".into()),
            &serde_json::json!({ "type": "route" }),
        );
        assert_eq!(reply["error"], "broken");
        let reply = handle(
            Err("broken".into()),
            &serde_json::json!({ "type": "whoami", "token": "not a uuid" }),
        );
        assert!(reply["error"].is_null(), "{reply}");
        assert!(reply["profile"].is_null());
    }

    #[test]
    fn extension_only_handles_web_links() {
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "",
            "httpx://a.b/",
        ] {
            for kind in ["route", "open"] {
                let reply = handle(
                    Ok(extension_config()),
                    &serde_json::json!({ "type": kind, "url": url }),
                );
                assert_eq!(reply["error"], "only http and https links", "{kind} {url}");
            }
        }
        let reply = handle(
            Ok(extension_config()),
            &serde_json::json!({ "type": "route", "url": "HTTPS://news.example/", "profile": "Default" }),
        );
        assert_eq!(reply["move"], false);
    }

    const TOKEN: &str = "3f2b8c1e-7d4a-4b6e-9f10-2a5c8e7d1b34";

    fn browser_folder(files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "turlupin-data-{}-{}",
            std::process::id(),
            files.len() * 7 + files.iter().map(|(p, _)| p.len()).sum::<usize>()
        ));
        let _ = fs::remove_dir_all(&dir);
        for (path, content) in files {
            let file = dir.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, content).unwrap();
        }
        dir
    }

    #[test]
    fn finds_the_profile_that_saved_the_token() {
        let store = format!("Local Extension Settings/{EXTENSION_ID}");
        let data = browser_folder(&[
            (&format!("Default/{store}/000003.log"), "other bytes"),
            (
                &format!("Profile 4/{store}/000003.log"),
                &format!("..token\"{TOKEN}\".."),
            ),
        ]);
        assert_eq!(find_token(&data, TOKEN), Some("Profile 4".into()));
    }

    #[test]
    fn reads_only_its_own_storage() {
        let data = browser_folder(&[
            (
                "Default/Local Extension Settings/someotherextensionid/000003.log",
                TOKEN,
            ),
            ("Default/History", TOKEN),
            ("Default/Local Extension Settings/000003.log", TOKEN),
        ]);
        assert_eq!(find_token(&data, TOKEN), None);
    }

    #[test]
    fn rejects_tokens_that_are_not_uuids() {
        let store = format!("Local Extension Settings/{EXTENSION_ID}");
        let data = browser_folder(&[(&format!("Default/{store}/000003.log"), "abc")]);
        assert_eq!(find_token(&data, ""), None);
        assert_eq!(find_token(&data, "abc"), None);
        assert_eq!(find_token(&data, &"a".repeat(36).replace('a', "z")), None);
        assert_eq!(find_token(Path::new("/nonexistent"), TOKEN), None);
    }

    #[test]
    fn extension_in_a_second_browser() {
        let cfg = extension_config();
        let chrome = |profile| Here {
            browser: "Google Chrome",
            profile,
        };
        let safari = Here {
            browser: "Safari",
            profile: "",
        };
        let moves = |url, here: &Here| should_move(&cfg, url, here, folders);
        // A work link clicked in Chrome goes to the main browser's work profile.
        assert!(moves("https://jira.work.example/x", &chrome("Default")));
        // Same folder name, other browser: it still moves.
        assert!(moves("https://jira.work.example/x", &chrome("Profile 2")));
        // A link that only matches `default` stays in Chrome.
        assert!(!moves("https://news.example/", &chrome("Default")));
        // A Safari rule moves the link from Chrome, and leaves it in Safari.
        assert!(moves("https://apple.com/", &chrome("Default")));
        assert!(!moves("https://apple.com/", &safari));
    }

    const JIRA: &str = "https://jira.work.example/browse/X-1?a=1&b=2";

    fn encoded(url: &str) -> String {
        url.bytes()
            .map(|b| match b {
                b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                    (b as char).to_string()
                }
                _ => format!("%{b:02X}"),
            })
            .collect()
    }

    #[test]
    fn unwraps_known_wrappers() {
        let e = encoded(JIRA);
        for wrapped in [
            format!(
                "https://eur01.safelinks.protection.outlook.com/?url={e}&data=05%7C02&reserved=0"
            ),
            format!(
                "https://statics.teams.cdn.office.net/evergreen-assets/safelinks/1/atp-safelinks.html?url={e}&locale=fr-fr"
            ),
            format!(
                "https://teams.public.onecdn.static.microsoft/evergreen-assets/safelinks/2/atp-safelinks.html?url={e}&locale=fr-fr"
            ),
            format!("https://www.google.com/url?sa=t&q={e}&usg=x"),
            format!("https://www.google.fr/url?url={e}"),
            format!("https://l.facebook.com/l.php?u={e}&h=x"),
            format!("https://slack-redir.net/link?url={e}"),
        ] {
            assert_eq!(unwrap(&wrapped), JIRA, "{wrapped}");
        }
    }

    #[test]
    fn unwraps_nested_wrappers() {
        let google = format!("https://www.google.com/url?q={}", encoded(JIRA));
        let outlook = format!(
            "https://eur01.safelinks.protection.outlook.com/?url={}",
            encoded(&google)
        );
        assert_eq!(unwrap(&outlook), JIRA);
    }

    #[test]
    fn leaves_other_links_alone() {
        let e = encoded(JIRA);
        for url in [
            format!("https://evil.example/?url={e}"),
            format!("https://safelinks.protection.outlook.com.evil.example/?url={e}"),
            format!("https://teams.public.onecdn.static.microsoft/other.html?url={e}"),
            format!("https://www.google.com/search?q={e}"),
            "https://eur01.safelinks.protection.outlook.com/?url=javascript%3Aalert(1)".to_string(),
            "https://eur01.safelinks.protection.outlook.com/?other=1".to_string(),
        ] {
            assert_eq!(unwrap(&url), url, "{url}");
        }
    }

    #[test]
    fn google_lookalikes_are_not_unwrapped() {
        let e = encoded(JIRA);
        for host in [
            "google.evil.site",
            "www.google.evil.site",
            "google.co.evil.site",
        ] {
            let url = format!("https://{host}/url?q={e}");
            assert_eq!(unwrap(&url), url, "{url}");
        }
        for host in [
            "google.com",
            "www.google.co.uk",
            "google.fr",
            "www.google.com:443",
        ] {
            assert_eq!(unwrap(&format!("https://{host}/url?q={e}")), JIRA, "{host}");
        }
    }

    #[test]
    fn backslash_ends_the_host() {
        assert!(!matches(
            "*.example.com/*",
            "https://evil.site\\@a.example.com/"
        ));
        assert!(matches("evil.site/*", "https://evil.site\\@a.example.com/"));
        let wrapped = format!(
            "https://eur01.safelinks.protection.outlook.com/?url={}",
            encoded("https://evil.site\\@jira.work.example/")
        );
        assert!(pick(&extension_config(), &wrapped).profile != Some("Work"));
    }

    #[test]
    fn rules_on_the_wrapper_still_apply() {
        let cfg = config(
            r#"
            [[rule]]
            profile = "Work"
            match = ["*.work.example/*"]
            [[rule]]
            profile = "Mail"
            match = ["*.safelinks.protection.outlook.com/*"]
            "#,
        );
        let safe = |inner: &str| {
            format!(
                "https://eur01.safelinks.protection.outlook.com/?url={}",
                encoded(inner)
            )
        };
        assert_eq!(pick(&cfg, &safe(JIRA)).profile, Some("Work"));
        assert_eq!(
            pick(&cfg, &safe("https://news.example/")).profile,
            Some("Mail")
        );
    }

    #[test]
    fn wrapped_link_matches_but_opens_wrapped() {
        let cfg = extension_config();
        let wrapped = format!(
            "https://eur01.safelinks.protection.outlook.com/?url={}",
            encoded(JIRA)
        );
        let target = pick(&cfg, &wrapped);
        assert_eq!(target.profile, Some("Work"));
        let args = open_args(&target, Some("Profile 2"), &wrapped);
        assert_eq!(args.last(), Some(&wrapped));
        let brave = Here {
            browser: "Brave Browser",
            profile: "Default",
        };
        assert!(should_move(&cfg, &wrapped, &brave, folders));
    }

    #[test]
    fn file_links_are_recognised() {
        assert!(is_file("file:///Users/me/page.html"));
        assert!(is_file("FILE:///tmp/x.html"));
        assert!(!is_file("https://example.com/"));
        assert!(!is_file("javascript:alert(1)"));
        assert!(!is_file("file:"));
    }
}
