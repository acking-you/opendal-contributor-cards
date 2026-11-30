use cards_model::display::{month_year as month, plural, thousands};
use cards_model::{ATLAS_COLUMNS, ATLAS_TILE, ActKind, Card, Detail, Role, Shipped, World};

use crate::Options;

/// The words on the front page.
#[derive(Debug, Clone, Copy)]
pub struct Copy<'a> {
    pub title: &'a str,
    pub accent: &'a str,
    /// `[words](action)` makes the words a button (see [`rich`]).
    pub lede: &'a str,
    pub contribute: &'a str,
}

pub struct Pages<'a> {
    pub world: &'a World,
    pub opts: &'a Options<'a>,
    pub version: &'a str,
}

pub fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// Text where `[words](action)` becomes a button that does `action`:
/// `layout:<key>` arranges everyone, anything else is a `data-act`.
pub fn rich(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(open) = rest.find('[') {
        let (head, tail) = rest.split_at(open);
        let parsed = tail.find("](").and_then(|mid| {
            let close = tail[mid..].find(')')? + mid;
            Some((&tail[1..mid], &tail[mid + 2..close], close))
        });
        let Some((words, act, close)) = parsed else {
            break;
        };
        out.push_str(&esc(head));
        let attr = match act.strip_prefix("layout:") {
            Some(layout) => format!(r#"data-layout="{}""#, esc(layout)),
            None => format!(r#"data-act="{}" aria-pressed="false""#, esc(act)),
        };
        // a link rather than a button, so a long phrase wraps with the
        // sentence around it instead of breaking out as one block
        out.push_str(&format!(
            r##"<a class="hl" href="#" role="button" {attr}>{}</a>"##,
            esc(words)
        ));
        rest = &tail[close + 1..];
    }
    out.push_str(&esc(rest));
    out
}

/// A path segment for a URL.
fn seg(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn role<'a>(w: &'a World, c: &Card) -> &'a str {
    w.facet(c.role).map_or("Contributor", |f| f.role.as_str())
}

fn color(w: &World, r: Role) -> String {
    let [a, b, c] = match r {
        Role::Polymath => [0x85, 0xa9, 0xff],
        _ => w.facet(r).map_or([0x85, 0xa9, 0xff], |f| f.color),
    };
    format!("#{a:02x}{b:02x}{c:02x}")
}

/// "Landed 255 commits, reviewed 314 pull requests and opened 43 issues;
/// credited in 46 releases since v0.29.0"
pub fn summary(w: &World, c: &Card) -> String {
    let did: Vec<String> = [
        (c.commits, "landed", "commit"),
        (c.reviews, "reviewed", "pull request"),
        (c.issues, "opened", "issue"),
        (c.discussions, "took part in", "discussion"),
    ]
    .into_iter()
    .filter(|(n, _, _)| *n > 0)
    .map(|(n, v, noun)| format!("{v} {}", plural(n, noun)))
    .collect();
    let list = match did.as_slice() {
        [] => "showed up".to_owned(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    };
    let since = c
        .since_release
        .map(|s| w.shipped_label(s).to_owned())
        .filter(|s| !s.is_empty());
    let n = u32::try_from(c.releases.len()).unwrap_or(0);
    let tail = match (n, since) {
        (n, Some(v)) if n > 0 => format!("credited in {} since {v}", plural(n, "release")),
        _ => format!("since {}", month(c.since)),
    };
    let s = format!("{list}; {tail}");
    let mut chars = s.chars();
    chars
        .next()
        .map(|f| f.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

fn pic(root: &str, c: &Card, size: u32) -> String {
    match &c.avatar {
        Some(a) => {
            let k = size as f32 / ATLAS_TILE as f32;
            format!(
                r#" style="background-image:url({root}avatars/atlas.jpg);background-size:{}px auto;background-position:-{}px -{}px""#,
                (ATLAS_COLUMNS * ATLAS_TILE) as f32 * k,
                (a.tile % ATLAS_COLUMNS) * size,
                (a.tile / ATLAS_COLUMNS) * size
            )
        }
        None => String::new(),
    }
}

const I_GALAXY: &str = r#"<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M10 10c0-2.2 1.8-4 4-4 2.5 0 4.2 2.3 3.5 4.9M10 10c0 2.2-1.8 4-4 4-2.5 0-4.2-2.3-3.5-4.9M10 10c2.2 0 4 1.8 4 4 0 2.5-2.3 4.2-4.9 3.5M10 10c-2.2 0-4-1.8-4-4 0-2.5 2.3-4.2 4.9-3.5" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><circle cx="10" cy="10" r="1.6" fill="currentColor"/></svg>"#;
const I_HELIX: &str = r#"<svg viewBox="0 0 20 20" aria-hidden="true"><ellipse cx="10" cy="5" rx="6.5" ry="2.2" fill="none" stroke="currentColor" stroke-width="1.4"/><ellipse cx="10" cy="10" rx="6.5" ry="2.2" fill="none" stroke="currentColor" stroke-width="1.4" opacity=".7"/><ellipse cx="10" cy="15" rx="6.5" ry="2.2" fill="none" stroke="currentColor" stroke-width="1.4" opacity=".45"/></svg>"#;
const I_GLOBE: &str = r#"<svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="10" cy="10" r="7" fill="none" stroke="currentColor" stroke-width="1.4"/><ellipse cx="10" cy="10" rx="3" ry="7" fill="none" stroke="currentColor" stroke-width="1.2" opacity=".7"/><path d="M3 10h14" stroke="currentColor" stroke-width="1.2" opacity=".7"/></svg>"#;
const I_TITLES: &str = r#"<svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="6" cy="7" r="3" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="14.5" cy="6.5" r="2" fill="none" stroke="currentColor" stroke-width="1.4"/><circle cx="12" cy="14" r="3.5" fill="none" stroke="currentColor" stroke-width="1.4"/></svg>"#;
const I_WALL: &str = r#"<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M3 5.5q7-2 14 0v9q-7-2-14 0z" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/><path d="M7.7 4.5v10M12.3 4.5v10M3 10q7-2 14 0" stroke="currentColor" stroke-width="1.1" opacity=".7"/></svg>"#;
const I_LIST: &str = r#"<svg viewBox="0 0 20 20" aria-hidden="true"><path d="M7 5.5h10M7 10h10M7 14.5h10" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/><circle cx="3.6" cy="5.5" r="1.1" fill="currentColor"/><circle cx="3.6" cy="10" r="1.1" fill="currentColor"/><circle cx="3.6" cy="14.5" r="1.1" fill="currentColor"/></svg>"#;

const GH: &str = r#"<svg viewBox="0 0 24 24" aria-hidden="true"><path fill="currentColor" d="M12 .3a12 12 0 0 0-3.8 23.4c.6.1.8-.3.8-.6v-2c-3.3.7-4-1.6-4-1.6-.6-1.4-1.4-1.8-1.4-1.8-1-.7.1-.7.1-.7 1.2.1 1.8 1.2 1.8 1.2 1.1 1.8 2.8 1.3 3.5 1 0-.8.4-1.3.7-1.6-2.7-.3-5.5-1.3-5.5-5.9 0-1.3.5-2.4 1.2-3.2 0-.3-.5-1.5.2-3.2 0 0 1-.3 3.3 1.2a11.5 11.5 0 0 1 6 0C17.3 4.7 18.3 5 18.3 5c.7 1.7.2 2.9.1 3.2.8.8 1.2 1.9 1.2 3.2 0 4.6-2.8 5.6-5.5 5.9.4.4.8 1.1.8 2.2v3.3c0 .3.2.7.8.6A12 12 0 0 0 12 .3"/></svg>"#;

impl Pages<'_> {
    fn head(
        &self,
        root: &str,
        title: &str,
        desc: &str,
        url: &str,
        image: &str,
        card: bool,
    ) -> String {
        let v = self.version;
        format!(
            r##"<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>{t}</title>
<meta name="description" content="{d}">
<meta name="color-scheme" content="dark">
<meta name="theme-color" content="#06080b">
<link rel="canonical" href="{u}">
<meta property="og:type" content="{kind}">
<meta property="og:site_name" content="{site} contributors">
<meta property="og:title" content="{t}">
<meta property="og:description" content="{d}">
<meta property="og:url" content="{u}">
<meta property="og:image" content="{i}">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="{t}">
<meta name="twitter:card" content="summary_large_image">
<meta name="twitter:title" content="{t}">
<meta name="twitter:description" content="{d}">
<meta name="twitter:image" content="{i}">
<link rel="icon" href="{root}assets/icon.svg" type="image/svg+xml">
<link rel="manifest" href="{root}manifest.webmanifest">
<link rel="stylesheet" href="{root}assets/app.css?v={v}">
<link rel="preload" href="{root}data/world.bin?v={v}" as="fetch" crossorigin>
<link rel="preload" href="{root}avatars/atlas.jpg?v={v}" as="image">
<link rel="modulepreload" href="{root}assets/cards_web.js?v={v}">"##,
            t = esc(title),
            d = esc(desc),
            u = esc(url),
            i = esc(image),
            site = esc(&self.world.site.short),
            kind = if card { "profile" } else { "website" },
        )
    }

    fn chrome(&self, root: &str) -> String {
        let w = self.world;
        let site = &w.site;
        format!(
            r##"<div class="world" aria-hidden="true"><canvas id="gl"></canvas><div id="labels" class="labels"></div></div>
<div id="loader" class="loader" role="status"><span class="mark" aria-hidden="true"></span><p>Starting the world…</p><div class="track"><i></i></div></div>
<header id="top" class="top">
  <a class="brand" href="{root}" data-act="home"><span class="hallmark" aria-hidden="true"></span><span class="name">{name}</span><span class="tag">Contributors{unofficial}</span></a>
  <div class="search" role="search">
    <svg viewBox="0 0 16 16" aria-hidden="true"><circle cx="7" cy="7" r="4.6" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="m10.5 10.5 3 3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
    <input id="q" type="search" placeholder="Find anyone: xuanwo, s3, python, Reviewer…" aria-label="Find a contributor" aria-controls="results" aria-expanded="false" autocomplete="off" spellcheck="false" enterkeyhint="go">
    <kbd aria-hidden="true">/</kbd>
    <ol id="results" class="results" role="listbox" hidden></ol>
  </div>
  <a class="icon" href="{gh}" aria-label="{name} on GitHub">{GH}</a>
</header>
<div id="lit" class="lit" role="status" aria-live="polite" hidden></div>
<nav id="dock" class="dock" aria-label="Arrange everyone">
  <button type="button" data-layout="galaxy" aria-pressed="true">{I_GALAXY}<span>Galaxy</span></button>
  <button type="button" data-layout="helix" aria-pressed="false">{I_HELIX}<span>Helix</span></button>
  <button type="button" data-layout="globe" aria-pressed="false">{I_GLOBE}<span>Globe</span></button>
  <button type="button" data-layout="clusters" aria-pressed="false">{I_TITLES}<span>Titles</span></button>
  <button type="button" data-layout="wall" aria-pressed="false">{I_WALL}<span>Wall</span></button>
  <i aria-hidden="true"></i>
  <button type="button" data-act="list" aria-pressed="false">{I_LIST}<span>List</span></button>
</nav>
<p id="hint" class="hint" aria-live="polite"></p>
<aside id="panel" class="panel" hidden aria-label="The card in focus"></aside>
<div id="tip" class="tip" hidden></div>
<div id="toast" class="toast" role="status" aria-live="polite"></div>
<p id="notice" class="notice" hidden></p>
<div id="sheet" class="sheet" hidden>
  <div class="sheet-bg" data-act="sheet-close"></div>
  <section class="sheet-box" role="dialog" aria-modal="true" aria-labelledby="sheet-title">
    <button class="close" data-act="sheet-close" aria-label="Close"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="m3.5 3.5 9 9m0-9-9 9" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg></button>
    <p class="eyebrow" id="sheet-title">Share this card</p>
    <div id="holo" class="holo" role="button" tabindex="0" aria-label="The card: move over it to catch the light, press it to turn it over">
      <div class="holo-card">
        <div class="face front"><i class="foil"></i><i class="glare"></i></div>
        <div class="face back"><i class="foil"></i><i class="glare"></i></div>
      </div>
    </div>
    <p class="sheet-hint">Move over the card to catch the light · press it to turn it over</p>
    <div class="sheet-acts">
      <button class="act primary" type="button" data-act="copy-link">Copy link</button>
      <a class="act" id="sheet-x" href="{gh}" target="_blank" rel="noopener">Post on X</a>
      <button class="act" type="button" data-act="save">Download PNG</button>
      <button class="act" type="button" data-act="native-share">Share…</button>
    </div>
    <p class="sheet-url"><code id="sheet-url"></code></p>
  </section>
</div>"##,
            name = esc(&site.name),
            gh = esc(&site.github),
            unofficial = if site.official { "" } else { " · unofficial" },
        )
    }

    fn foot(&self) -> String {
        let w = self.world;
        let t = w.totals;
        let site = &w.site;
        let (y, m) = {
            let s = month(t.built);
            (s.clone(), s)
        };
        let _ = y;
        format!(
            r#"<footer class="foot">
  <p>Drawn from the public history of <a href="{gh}">{repo}</a>: {commits}, {reviews}, {issues} and {releases}, as of {m}.{unofficial}</p>
  <p>Don't want a card here? <a href="{removal}">Ask to have yours removed</a>; it goes in the next build. Source: <a href="{cards}">contributor cards</a>, in Rust and WebAssembly.</p>
  <p>{name}, {short}, Apache, the Apache feather and the {name} project logo are either registered trademarks or trademarks of the Apache Software Foundation.</p>
</footer>"#,
            gh = esc(&site.github),
            repo = esc(site.github.trim_start_matches("https://github.com/")),
            commits = plural(t.commits, "commit"),
            reviews = plural(t.reviews, "review"),
            issues = plural(t.issues, "issue"),
            releases = plural(t.releases, "release"),
            unofficial = if site.official {
                String::new()
            } else {
                format!(
                    " An unofficial community page, not affiliated with or endorsed by the Apache Software Foundation or the {} project.",
                    esc(&site.name)
                )
            },
            removal = esc(&site.removal),
            cards = esc(self.opts.cards_repo),
            name = esc(&site.name),
            short = esc(&site.short),
        )
    }

    fn script(&self, root: &str) -> String {
        let v = self.version;
        format!(
            r#"<script type="module">import init, * as cards from "{root}assets/cards_web.js?v={v}"; init({{ module_or_path: "{root}assets/cards_web_bg.wasm?v={v}" }}).then(() => {{ window.cards = cards; }}, (e) => {{ document.documentElement.classList.add("flat"); console.error(e); }});</script>
<noscript><style>.loader{{display:none}}</style></noscript>"#
        )
    }

    fn roster(&self, root: &str) -> String {
        let w = self.world;
        let mut s = String::new();
        for c in &w.cards {
            let fig = [
                (c.commits, "commit"),
                (c.reviews, "review"),
                (c.issues, "issue"),
                (c.discussions, "discussion"),
            ]
            .into_iter()
            .filter(|(n, _)| *n > 0)
            .take(2)
            .map(|(n, k)| plural(n, k))
            .collect::<Vec<_>>()
            .join(" · ");
            s.push_str(&format!(
                r#"<li style="--role:{col}"><a href="{root}c/{id}/"><span class="no">{no:04}</span><span class="pic"{pic}>{ini}</span><span class="nm"><b>{name}</b><small>{handle}</small></span><span class="rl">{role}</span><span class="fg">{fig}</span></a></li>"#,
                col = color(w, c.role),
                id = seg(c.id.as_str()),
                no = c.no,
                pic = pic(root, c, 40),
                ini = if c.avatar.is_some() { String::new() } else { esc(&c.name.chars().next().map(|x| x.to_uppercase().collect::<String>()).unwrap_or_default()) },
                name = esc(&c.name),
                handle = if c.github { format!("@{}", esc(&c.login)) } else { "no GitHub account".to_owned() },
                role = esc(role(w, c)),
            ));
        }
        s
    }

    pub fn index(&self) -> String {
        let w = self.world;
        let t = w.totals;
        let copy = self.opts.copy;
        let title = format!("Contributors · {}", w.site.name);
        let desc = format!(
            "{} {} Everyone who has contributed to {}, as a 3D world: {}, {}, {}, {}.",
            copy.title,
            copy.accent,
            w.site.name,
            plural(t.people, "person"),
            plural(t.commits, "commit"),
            plural(t.reviews, "review"),
            plural(t.releases, "release")
        );
        let base = self.opts.base_url;
        let image = format!("{base}preview.jpg");
        format!(
            r#"<!doctype html>
<html lang="en" data-root="./" data-v="{v}">
<head>
{head}
</head>
<body>
{chrome}
<section id="intro" class="intro" aria-labelledby="intro-title">
  <p class="eyebrow"><a href="{website}" target="_blank" rel="noopener" data-tip="{name} · the project's own site ↗">{name}</a> · <button type="button" data-act="list" data-tip="Contributors · everyone as a list">Contributors</button></p>
  <h1 id="intro-title"><button type="button" class="title" data-act="replay" data-tip="Replay the big bang · everyone gathers at the heart and bursts out again">{ct} <span>{ca}</span></button></h1>
  <p class="lede">{lede}</p>
  <div class="totals">
    <button type="button" data-act="list" data-tip="Everyone · see them all as a list"><b data-count="{people_n}">{people}</b><span>Contributors</span></button>
    <button type="button" data-act="lit-commits" aria-pressed="false" data-tip="Light up · everyone who landed a change"><b data-count="{commits_n}">{commits}</b><span>Commits</span></button>
    <button type="button" data-act="lit-reviews" aria-pressed="false" data-tip="Light up · everyone who reviewed a pull request"><b data-count="{reviews_n}">{reviews}</b><span>Reviews</span></button>
    <button type="button" data-layout="helix" data-tip="A helix through time · everyone by when they arrived"><b data-count="{releases_n}">{releases}</b><span>Releases</span></button>
  </div>
  <p class="cta"><a href="{contribute}">Become a contributor →</a></p>
</section>
<main id="main" class="record">
  <h2>Everyone, in the order they arrived.</h2>
  <ol class="roster">{roster}</ol>
  {foot}
</main>
{script}
</body>
</html>
"#,
            v = self.version,
            head = self.head("./", &title, &desc, base, &image, false),
            chrome = self.chrome("./"),
            name = esc(&w.site.name),
            website = esc(&w.site.website),
            ct = esc(copy.title),
            ca = esc(copy.accent),
            lede = rich(copy.lede),
            people = thousands(t.people),
            commits = thousands(t.commits),
            reviews = thousands(t.reviews),
            releases = thousands(t.releases),
            people_n = t.people,
            commits_n = t.commits,
            reviews_n = t.reviews,
            releases_n = t.releases,
            contribute = esc(copy.contribute),
            roster = self.roster("./"),
            foot = self.foot(),
            script = self.script("./"),
        )
    }

    pub fn card(&self, c: &Card, d: &Detail) -> String {
        let w = self.world;
        let root = "../../";
        let base = self.opts.base_url;
        let title = format!("{} · {} contributor No. {:04}", c.name, w.site.name, c.no);
        let desc = format!("{}. {}.", role(w, c), summary(w, c));
        let url = format!("{base}c/{}/", seg(c.id.as_str()));
        let image = format!("{url}card.jpg");
        let gh = &w.site.github;
        let mut lines = String::new();
        for l in d.lines.iter().take(60) {
            let v = match l.shipped {
                Shipped::Next => "next".to_owned(),
                s => w.shipped_label(s).to_owned(),
            };
            let link = match l.pr {
                Some(pr) => format!(r#"<a href="{gh}/pull/{pr}">#{pr}</a>"#, gh = esc(gh)),
                None => format!(
                    r#"<a href="{gh}/commit/{h}">{h}</a>"#,
                    gh = esc(gh),
                    h = esc(&l.hash)
                ),
            };
            let scope = if l.scope.is_empty() {
                &l.kind
            } else {
                &l.scope
            };
            lines.push_str(&format!(
                "<li><code>{}</code> {}{} {link}</li>",
                esc(&v),
                if scope.is_empty() {
                    String::new()
                } else {
                    format!("{}: ", esc(scope))
                },
                esc(&l.subject)
            ));
        }
        let mut acts = String::new();
        for a in d.acts.iter().take(40) {
            let (tag, path) = match a.kind {
                ActKind::Review => ("reviewed", "pull"),
                ActKind::Issue => ("opened", "issues"),
                ActKind::Discussion => ("started", "discussions"),
                ActKind::Answer => ("answered", "discussions"),
            };
            acts.push_str(&format!(
                r#"<li>{tag} <a href="{gh}/{path}/{n}">#{n}</a> {t}</li>"#,
                gh = esc(gh),
                n = a.number,
                t = esc(&a.title)
            ));
        }
        let places = c
            .places
            .iter()
            .map(|(p, n)| format!("<li>{} <small>{n}</small></li>", esc(p)))
            .collect::<String>();
        format!(
            r#"<!doctype html>
<html lang="en" data-root="{root}" data-v="{v}">
<head>
{head}
</head>
<body data-focus="{id}">
{chrome}
<main id="main" class="record" style="--role:{col}">
  <p class="eyebrow">Contributor No. {no:04}</p>
  <h1>{name}</h1>
  <p class="lede"><b>{role}.</b> {summary}.</p>
  <dl class="totals"><div><dt>Commits</dt><dd>{commits}</dd></div><div><dt>Reviews</dt><dd>{reviews}</dd></div><div><dt>Issues</dt><dd>{issues}</dd></div><div><dt>Releases</dt><dd>{releases}</dd></div></dl>
  {places}
  {lines}
  {acts}
  <p class="cta"><a href="{root}">See everyone →</a>{ghlink}</p>
  {foot}
</main>
{script}
</body>
</html>
"#,
            v = self.version,
            head = self.head(root, &title, &desc, &url, &image, true),
            id = esc(c.id.as_str()),
            chrome = self.chrome(root),
            col = color(w, c.role),
            no = c.no,
            name = esc(&c.name),
            role = esc(role(w, c)),
            summary = esc(&summary(w, c)),
            commits = thousands(c.commits),
            reviews = thousands(c.reviews),
            issues = thousands(c.issues),
            releases = c.releases.len(),
            places = if places.is_empty() {
                String::new()
            } else {
                format!(r#"<h2>Shaped</h2><ul class="places">{places}</ul>"#)
            },
            lines = if lines.is_empty() {
                String::new()
            } else {
                format!(r#"<h2>Latest changes</h2><ul class="log">{lines}</ul>"#)
            },
            acts = if acts.is_empty() {
                String::new()
            } else {
                format!(r#"<h2>Reviews, issues and discussions</h2><ul class="log">{acts}</ul>"#)
            },
            ghlink = if c.github {
                format!(
                    r#" <a href="https://github.com/{}">@{} on GitHub →</a>"#,
                    seg(&c.login),
                    esc(&c.login)
                )
            } else {
                String::new()
            },
            foot = self.foot(),
            script = self.script(root),
        )
    }

    pub fn missing(&self) -> String {
        let base = self.opts.base_url;
        format!(
            r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Not here · {name} contributors</title>
<style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#06080b;color:#e7ebf0;font:16px/1.6 system-ui,sans-serif}}a{{color:#85a9ff}}</style>
</head>
<body><main><p>No card lives at this address.</p><p><a href="{base}">See everyone →</a></p></main></body>
</html>
"#,
            name = esc(&self.world.site.short),
        )
    }

    pub fn manifest(&self) -> String {
        format!(
            r##"{{"name":"{n} contributors","short_name":"{s} cards","start_url":"./","display":"standalone","background_color":"#06080b","theme_color":"#06080b","icons":[{{"src":"assets/icon.svg","sizes":"any","type":"image/svg+xml"}}]}}"##,
            n = self.world.site.name.replace('"', ""),
            s = self.world.site.short.replace('"', ""),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_and_encodes() {
        assert_eq!(
            esc(r#"<a href="x">&'"#),
            "&lt;a href=&quot;x&quot;&gt;&amp;&#39;"
        );
        assert_eq!(seg("张三"), "%E5%BC%A0%E4%B8%89");
        assert_eq!(seg("a-b_c.d"), "a-b_c.d");
    }

    #[test]
    fn rich_text_makes_buttons_of_its_marked_words() {
        let s = "Who [landed a change](lit-commits), in [order](layout:wall) & more [unclosed";
        let html = rich(s);
        assert!(html.contains(r##"<a class="hl" href="#" role="button" data-act="lit-commits" aria-pressed="false">landed a change</a>"##), "{html}");
        assert!(html.contains(r#"data-layout="wall">order</a>"#), "{html}");
        assert!(html.ends_with("&amp; more [unclosed"), "{html}");
        assert_eq!(rich("<b>"), "&lt;b&gt;");
    }
}
