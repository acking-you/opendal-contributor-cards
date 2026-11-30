//! The page around the world: the panel for the card in focus, the search
//! results, the floating labels, the hints and the tooltips, written as HTML
//! from the data (escaped), so they stay readable and selectable. Whatever
//! the reader can see says what it does when pressed: `data-act` names the
//! action, `data-tip` what a hover tells.

pub use cards_model::display::{month_year as month, plural, thousands, year};
use cards_model::{ATLAS_COLUMNS, ATLAS_TILE, ActKind, Card, Detail, Role, Shipped, World};
use cards_paint::Part;
use cards_scene::{Label, LabelKind, Mode};
use glam::Vec2;
use web_sys::Element;

use crate::dom::{self, enc, esc};

pub fn role_of<'a>(world: &'a World, c: &Card) -> &'a str {
    world
        .facet(c.role)
        .map_or("Contributor", |f| f.role.as_str())
}

pub fn color_of(world: &World, role: Role) -> String {
    let [r, g, b] = match role {
        Role::Polymath => [0x85, 0xa9, 0xff],
        _ => world.facet(role).map_or([0x85, 0xa9, 0xff], |f| f.color),
    };
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// What someone did, in words ("Landed 255 commits, reviewed 314 pull
/// requests and opened 43 issues; credited in 46 releases since v0.29.0"),
/// every figure in it a button: to their changes, their reviews, issues and
/// discussions, their releases and who arrived with them.
pub fn summary_html(world: &World, c: &Card) -> String {
    let did: Vec<String> = [
        (c.commits, "landed", "commit", "tab-changes"),
        (c.reviews, "reviewed", "pull request", "acts-0"),
        (c.issues, "opened", "issue", "acts-1"),
        (c.discussions, "took part in", "discussion", "acts-2"),
    ]
    .into_iter()
    .filter(|(n, ..)| *n > 0)
    .map(|(n, verb, noun, act)| {
        format!(
            r#"{verb} <button type="button" class="hl" data-act="{act}">{}</button>"#,
            esc(&plural(n, noun))
        )
    })
    .collect();
    let list = match did.as_slice() {
        [] => String::from("showed up"),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    };
    let since = c
        .since_release
        .map(|s| world.shipped_label(s).to_owned())
        .filter(|s| !s.is_empty());
    let n = u32::try_from(c.releases.len()).unwrap_or(0);
    let tail = match (n, since) {
        (n, Some(v)) if n > 0 => format!(
            r#"credited in <button type="button" class="hl" data-act="flip">{}</button> since <button type="button" class="hl" data-act="lit-year">{}</button>"#,
            esc(&plural(n, "release")),
            esc(&v)
        ),
        _ => format!(
            r#"since <button type="button" class="hl" data-act="lit-year">{}</button>"#,
            esc(&month(c.since))
        ),
    };
    let s = format!("{list}; {tail}");
    // the first word takes a capital
    let mut chars = s.chars();
    chars
        .next()
        .map(|f| f.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

/// The card's picture as a CSS background cut from the atlas.
pub fn avatar_style(root: &str, c: &Card, size: u32) -> String {
    match &c.avatar {
        Some(a) => {
            let k = size as f32 / ATLAS_TILE as f32;
            let (x, y) = (
                (a.tile % ATLAS_COLUMNS) as f32 * size as f32,
                (a.tile / ATLAS_COLUMNS) as f32 * size as f32,
            );
            format!(
                "background-image:url({root}avatars/atlas.jpg);background-size:{}px auto;background-position:-{x}px -{y}px",
                (ATLAS_COLUMNS * ATLAS_TILE) as f32 * k
            )
        }
        None => String::new(),
    }
}

fn initial(name: &str) -> String {
    name.chars()
        .next()
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_default()
}

/// How the panel for the card in focus stands.
pub struct PanelView<'a> {
    pub back: bool,
    pub unfolded: bool,
    /// Their whole record, once it has arrived.
    pub detail: Option<&'a Detail>,
    /// How many entries of the list are shown.
    pub shown: usize,
    pub tab: Tab,
    /// The list keeps one area (changes) or one kind (the rest), or all.
    pub filter: Option<u8>,
    /// And, narrower still, one place, month or release.
    pub narrow: Option<&'a Narrow>,
}

/// A narrower view of the list than its tab and chips give.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Narrow {
    /// The changes that touched a place ("s3").
    Place(String),
    /// What they did in one month (months since year 0).
    Month(i64),
    /// What shipped in one release.
    Release(u16),
}

impl Narrow {
    fn keeps_line(&self, l: &cards_model::Line) -> bool {
        match self {
            // the same count as the place's figure on the card and its chip
            Narrow::Place(p) => l.place == *p,
            Narrow::Month(m) => month_index(l.at) == *m,
            Narrow::Release(r) => l.shipped == Shipped::In(*r),
        }
    }

    fn keeps_act(&self, a: &cards_model::Act) -> bool {
        match self {
            Narrow::Place(_) => false,
            Narrow::Month(m) => month_index(a.at) == *m,
            Narrow::Release(r) => a.shipped == Shipped::In(*r),
        }
    }

    fn words(&self, world: &World) -> String {
        match self {
            Narrow::Place(p) => format!("in <b>{}</b>", esc(p)),
            Narrow::Month(m) => format!(
                "in <b>{}</b>",
                esc(&month(
                    cards_model::display::year_start(m.div_euclid(12))
                        + m.rem_euclid(12) * 31 * 86_400
                ))
            ),
            Narrow::Release(r) => format!(
                "shipped in <b>{}</b>",
                esc(world
                    .releases
                    .get(usize::from(*r))
                    .map_or("", |x| x.tag.as_str()))
            ),
        }
    }
}

fn keep_line(l: &cards_model::Line, filter: Option<u8>, narrow: Option<&Narrow>) -> bool {
    filter.is_none_or(|a| l.area == a) && narrow.is_none_or(|n| n.keeps_line(l))
}

fn keep_act(a: &cards_model::Act, filter: Option<u8>, narrow: Option<&Narrow>) -> bool {
    filter.is_none_or(|k| a.kind.kind().index() == usize::from(k))
        && narrow.is_none_or(|n| n.keeps_act(a))
}

/// The panel for the card in focus.
pub fn panel(world: &World, root: &str, i: usize, view: &PanelView<'_>) -> String {
    let &PanelView {
        back,
        unfolded,
        detail,
        shown,
        tab,
        filter,
        narrow,
    } = view;
    let Some(c) = world.cards.get(i) else {
        return String::new();
    };
    let n = world.cards.len();
    let prev = world.cards.get((i + n - 1) % n.max(1));
    let next = world.cards.get((i + 1) % n.max(1));
    let role = role_of(world, c);
    let color = color_of(world, c.role);
    let profile = format!("https://github.com/{}", enc(&c.login));
    let who = if c.github {
        format!(
            r#"<a href="{profile}" target="_blank" rel="noopener">{}</a>"#,
            esc(&c.name)
        )
    } else {
        esc(&c.name)
    };
    let handle = if c.github {
        format!(
            r#"<a href="{profile}" target="_blank" rel="noopener">@{}</a>"#,
            esc(&c.login)
        )
    } else {
        "no GitHub account".to_owned()
    };
    let pic = if c.github {
        format!(
            r#"<a class="pic" href="{profile}" target="_blank" rel="noopener" style="{style}" aria-label="@{login} on GitHub">{ini}</a>"#,
            style = avatar_style(root, c, 56),
            login = esc(&c.login),
            ini = if c.avatar.is_some() {
                String::new()
            } else {
                esc(&initial(&c.name))
            },
        )
    } else {
        format!(
            r#"<span class="pic" style="{}" aria-hidden="true">{}</span>"#,
            avatar_style(root, c, 56),
            if c.avatar.is_some() {
                String::new()
            } else {
                esc(&initial(&c.name))
            }
        )
    };
    let stats = [
        ("Commits", c.commits, "tab-changes"),
        ("Reviews", c.reviews, "acts-0"),
        ("Issues", c.issues, "acts-1"),
        (
            "Releases",
            u32::try_from(c.releases.len()).unwrap_or(0),
            "flip",
        ),
    ]
    .iter()
    .map(|(k, v, act)| {
        format!(
            r#"<button type="button" data-act="{act}"{off}><b>{}</b><span>{k}</span></button>"#,
            thousands(*v),
            off = if *v == 0 { " disabled" } else { "" }
        )
    })
    .collect::<String>();
    let places = c
        .places
        .iter()
        .map(|(p, k)| {
            let on = narrow == Some(&Narrow::Place(p.clone()));
            format!(
                r#"<li><button type="button" data-act="place-{}" aria-pressed="{on}" data-tip="{} · {} · raise the land and list them"><span>{}</span><b>{k}</b></button></li>"#,
                esc(p),
                esc(p),
                esc(&plural(*k, "change")),
                esc(p)
            )
        })
        .collect::<String>();
    let acts_total = c.reviews + c.issues + c.discussions;
    let tabs = format!(
        r#"<div class="tabs" role="tablist">{}{}</div>"#,
        if c.commits > 0 {
            format!(
                r#"<button role="tab" data-act="tab-changes" aria-selected="{}">Changes <b>{}</b></button>"#,
                tab == Tab::Changes,
                thousands(c.commits)
            )
        } else {
            String::new()
        },
        if acts_total > 0 {
            format!(
                r#"<button role="tab" data-act="tab-acts" aria-selected="{}">Beyond code <b>{}</b></button>"#,
                tab == Tab::Acts,
                thousands(acts_total)
            )
        } else {
            String::new()
        }
    );
    let log = match detail {
        Some(d) => log(world, d, shown, tab, filter, narrow),
        None => r#"<li class="loading">Reading the record…</li>"#.to_owned(),
    };
    let total = match (detail, tab) {
        (Some(d), Tab::Changes) => d
            .lines
            .iter()
            .filter(|l| keep_line(l, filter, narrow))
            .count(),
        (Some(d), Tab::Acts) => d
            .acts
            .iter()
            .filter(|a| keep_act(a, filter, narrow))
            .count(),
        (None, Tab::Changes) => c.commits as usize,
        (None, Tab::Acts) => acts_total as usize,
    };
    let chips = detail
        .map(|d| chips(world, d, tab, filter))
        .unwrap_or_default();
    let wall = detail
        .map(|d| wall(world, c, d, narrow))
        .unwrap_or_default();
    let narrowed = match narrow {
        Some(n) => format!(
            r#"<p class="narrow"><span>Only what they did {} · <b>{}</b></span><button type="button" data-act="narrow-clear" aria-label="Show everything again">Show all</button></p>"#,
            n.words(world),
            thousands(u32::try_from(total).unwrap_or(u32::MAX))
        ),
        None => String::new(),
    };
    let more = if detail.is_some() && shown < total {
        format!(
            r#"<button class="more" data-act="more">Show {} more of {}</button>"#,
            (total - shown).min(120),
            thousands((total - shown) as u32)
        )
    } else {
        String::new()
    };
    format!(
        r#"<div class="grip" aria-hidden="true"></div>
<button class="close" data-act="close" aria-label="Back to everyone"><svg viewBox="0 0 16 16" aria-hidden="true"><path d="m3.5 3.5 9 9m0-9-9 9" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg></button>
<header class="who" style="--role:{color}">
  {pic}
  <div><p class="eyebrow"><span><button type="button" class="no" data-act="copy-card" data-tip="Copy the link to this card">No. {no:04}</button> · <button type="button" class="role" data-act="lit-role" data-tip="Light up everyone with this title">{role}</button></span></p><h2>{who}</h2><p class="handle">{handle}</p></div>
</header>
<p class="lede">{summary}.</p>
<div class="acts">
  <button class="act primary" data-act="unfold" aria-pressed="{unfolded}">{unfold_label}</button>
  <button class="act" data-act="flip" aria-pressed="{back}">{flip_label}</button>
  <button class="act" data-act="save">Save image</button>
  <button class="act" data-act="share">Share</button>
</div>
<div class="stats">{stats}</div>
{places_block}
{wall}
{tabs}
{chips}
{narrowed}
<ol class="log">{log}</ol>
{more}
<nav class="steps"><button data-act="prev">← No. {pno:04} {pname}</button><button data-act="next">No. {nno:04} {nname} →</button></nav>"#,
        no = c.no,
        role = esc(role),
        summary = summary_html(world, c),
        unfold_label = if unfolded { "Fold up" } else { "Unfold" },
        flip_label = if back { "Front" } else { "Turn over" },
        places_block = if places.is_empty() {
            String::new()
        } else {
            format!(
                r#"<div class="shaped"><h3><button type="button" data-act="unfold" data-tip="Raise their land">Shaped</button></h3><ul>{places}</ul></div>"#
            )
        },
        pno = prev.map_or(0, |p| p.no),
        pname = prev.map(|p| esc(&p.name)).unwrap_or_default(),
        nno = next.map_or(0, |p| p.no),
        nname = next.map(|p| esc(&p.name)).unwrap_or_default(),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Changes,
    Acts,
}

/// The list's filters: everything, then each area (or kind) present.
fn chips(world: &World, d: &Detail, tab: Tab, filter: Option<u8>) -> String {
    let mut counts: Vec<(u8, &str, usize)> = Vec::new();
    match tab {
        Tab::Changes => {
            for (i, f) in world.site.areas.iter().enumerate() {
                let n = d.lines.iter().filter(|l| usize::from(l.area) == i).count();
                if n > 0 {
                    counts.push((u8::try_from(i).unwrap_or(u8::MAX), f.label.as_str(), n));
                }
            }
        }
        Tab::Acts => {
            for (i, f) in world.site.kinds.iter().enumerate() {
                let n = d.acts.iter().filter(|a| a.kind.kind().index() == i).count();
                if n > 0 {
                    counts.push((u8::try_from(i).unwrap_or(u8::MAX), f.label.as_str(), n));
                }
            }
        }
    }
    if counts.len() < 2 {
        return String::new();
    }
    let total = match tab {
        Tab::Changes => d.lines.len(),
        Tab::Acts => d.acts.len(),
    };
    let mut out = format!(
        r#"<div class="chips" role="group" aria-label="Filter the list"><button data-act="chip-all" aria-pressed="{}">All <b>{}</b></button>"#,
        filter.is_none(),
        thousands(u32::try_from(total).unwrap_or(u32::MAX))
    );
    for (k, label, n) in counts {
        out.push_str(&format!(
            r#"<button data-act="chip-{k}" aria-pressed="{}">{} <b>{}</b></button>"#,
            filter == Some(k),
            esc(label),
            thousands(u32::try_from(n).unwrap_or(u32::MAX))
        ));
    }
    out.push_str("</div>");
    out
}

/// Months since year 0, for the wall's columns.
fn month_index(t: i64) -> i64 {
    let (y, m, _) = cards_model::display::civil(t);
    y * 12 + i64::from(m) - 1
}

/// The contribution wall: months across, the areas their code landed in
/// and then the other kinds of contribution down, each cell as dark or
/// light as how much they did there that month. A row's name lists that
/// row; a cell lists that month.
fn wall(world: &World, c: &Card, d: &Detail, narrow: Option<&Narrow>) -> String {
    let areas = world.site.areas.len();
    let things: Vec<(usize, i64)> = d
        .lines
        .iter()
        .map(|l| (usize::from(l.area), month_index(l.at)))
        .chain(
            d.acts
                .iter()
                .map(|a| (areas + a.kind.kind().index(), month_index(a.at))),
        )
        .collect();
    let Some(first) = things.iter().map(|t| t.1).min() else {
        return String::new();
    };
    let last = month_index(world.totals.last.max(c.last)).max(first);
    let cols = usize::try_from(last - first + 1).unwrap_or(1).clamp(1, 400);
    let facets: Vec<(usize, &cards_model::Facet)> = world
        .site
        .areas
        .iter()
        .chain(&world.site.kinds)
        .enumerate()
        .collect();
    let rows: Vec<(usize, &cards_model::Facet)> = facets
        .into_iter()
        .filter(|(k, _)| things.iter().any(|t| t.0 == *k))
        .collect();
    let mut cells = vec![0u32; rows.len() * cols];
    for (k, m) in &things {
        let (Some(r), Ok(col)) = (
            rows.iter().position(|(rk, _)| rk == k),
            usize::try_from(m - first),
        ) else {
            continue;
        };
        if let Some(cell) = cells.get_mut(r * cols + col.min(cols - 1)) {
            *cell += 1;
        }
    }
    let most = cells.iter().copied().max().unwrap_or(1).max(1) as f32;
    let (cw, ch) = (6.0, 8.0);
    let mut svg = String::new();
    let start_year = first.div_euclid(12);
    let picked = match narrow {
        Some(Narrow::Month(m)) => Some(*m),
        _ => None,
    };
    for (r, (k, f)) in rows.iter().enumerate() {
        let [cr, cg, cb] = f.color;
        let noun = if *k < areas {
            "change"
        } else {
            f.label.trim_end_matches('s')
        };
        for col in 0..cols {
            let n = cells.get(r * cols + col).copied().unwrap_or(0);
            let (x, y) = (col as f32 * (cw + 1.5), r as f32 * (ch + 2.0));
            if n == 0 {
                svg.push_str(&format!(
                    r#"<rect x="{x}" y="{y}" width="{cw}" height="{ch}" rx="1.2" class="e"/>"#
                ));
                continue;
            }
            let level = (4.0 * (n as f32).ln_1p() / most.ln_1p())
                .ceil()
                .clamp(1.0, 4.0);
            let alpha = [0.3, 0.5, 0.75, 1.0]
                .get(level as usize - 1)
                .copied()
                .unwrap_or(1.0);
            let m = first + col as i64;
            let when = cards_model::display::month_year(
                cards_model::display::year_start(m.div_euclid(12))
                    + (m.rem_euclid(12)) * 31 * 86_400,
            );
            svg.push_str(&format!(
                r#"<rect x="{x}" y="{y}" width="{cw}" height="{ch}" rx="1.2" fill="rgb({cr},{cg},{cb})" fill-opacity="{alpha}" class="c{on}" data-act="cell-{k}-{m}" data-tip="{label} · {when} · {n} {noun}{s} · click to list"/>"#,
                label = esc(&f.label),
                s = if n == 1 { "" } else { "s" },
                on = if picked == Some(m) { " on" } else { "" },
            ));
        }
    }
    let width = cols as f32 * (cw + 1.5);
    let height = rows.len() as f32 * (ch + 2.0);
    let labels: String = rows
        .iter()
        .map(|(k, f)| {
            format!(
                r#"<button type="button" data-act="row-{k}" data-tip="List only their {}">{}</button>"#,
                esc(&f.label.to_lowercase()),
                esc(&f.label)
            )
        })
        .collect();
    format!(
        r#"<div class="wall"><h3>Contribution wall</h3><div class="wall-body"><div class="wall-rows">{labels}</div><svg viewBox="0 0 {width} {height}" preserveAspectRatio="none" style="height:{height}px" role="img" aria-label="What they did, by month: point at a month to read it, click it to list it">{svg}</svg></div><div class="wall-axis"><span>{start_year}</span><span>{end_year}</span></div></div>"#,
        end_year = last.div_euclid(12),
    )
}

fn log(
    world: &World,
    d: &Detail,
    shown: usize,
    tab: Tab,
    filter: Option<u8>,
    narrow: Option<&Narrow>,
) -> String {
    let gh = &world.site.github;
    let mut out = String::new();
    let mut group = String::new();
    match tab {
        Tab::Changes => {
            for l in d
                .lines
                .iter()
                .filter(|l| keep_line(l, filter, narrow))
                .take(shown)
            {
                let key = match l.shipped {
                    Shipped::Next => "next".to_owned(),
                    s => world.shipped_label(s).to_owned(),
                };
                if key != group {
                    let head = if key == "next" {
                        r#"<span class="next">unreleased</span><time>on main</time>"#.to_owned()
                    } else {
                        let when = match l.shipped {
                            Shipped::In(i) => world
                                .releases
                                .get(usize::from(i))
                                .map(|r| month(r.at))
                                .unwrap_or_default(),
                            Shipped::Next | Shipped::Nowhere => String::new(),
                        };
                        format!(
                            r#"<a href="{gh}/releases/tag/{t}" target="_blank" rel="noopener">{t}</a><time>{when}</time>"#,
                            t = esc(&key)
                        )
                    };
                    out.push_str(&format!(r#"<li class="group">{head}</li>"#));
                    group = key;
                }
                let scope = if l.scope.is_empty() {
                    &l.kind
                } else {
                    &l.scope
                };
                let link = match l.pr {
                    Some(pr) => format!(
                        r#"<a class="ref" href="{gh}/pull/{pr}" target="_blank" rel="noopener">#{pr}</a>"#
                    ),
                    None => format!(
                        r#"<a class="ref" href="{gh}/commit/{h}" target="_blank" rel="noopener">{s}</a>"#,
                        h = esc(&l.hash),
                        s = esc(l.hash.get(..7).unwrap_or(&l.hash))
                    ),
                };
                out.push_str(&format!(
                    r#"<li>{bang}{scope}<span class="t">{t}</span>{link}</li>"#,
                    bang = if l.breaking {
                        r#"<span class="bang" title="breaking">!</span>"#
                    } else {
                        ""
                    },
                    scope = if scope.is_empty() {
                        String::new()
                    } else {
                        let place = scope.rsplit('/').next().unwrap_or(scope);
                        format!(
                            r#"<button type="button" class="sc" data-act="place-{}" data-tip="List only {}">{}</button>"#,
                            esc(place),
                            esc(place),
                            esc(scope)
                        )
                    },
                    t = code(&l.subject),
                ));
            }
            if out.is_empty() {
                out.push_str(r#"<li class="loading">Nothing landed here.</li>"#);
            }
        }
        Tab::Acts => {
            for a in d
                .acts
                .iter()
                .filter(|a| keep_act(a, filter, narrow))
                .take(shown)
            {
                let key = month(a.at);
                if key != group {
                    out.push_str(&format!(
                        r#"<li class="group"><span class="next">{}</span></li>"#,
                        esc(&key)
                    ));
                    group = key;
                }
                let (tag, path) = match a.kind {
                    ActKind::Review => ("review", "pull"),
                    ActKind::Issue => ("issue", "issues"),
                    ActKind::Discussion => ("started", "discussions"),
                    ActKind::Answer => ("answered", "discussions"),
                };
                let shipped = match (a.kind, a.shipped) {
                    (ActKind::Review, Shipped::In(_)) => format!(
                        r#" <span class="sc">→ {}</span>"#,
                        esc(world.shipped_label(a.shipped))
                    ),
                    (ActKind::Review, Shipped::Next) => {
                        r#" <span class="sc">→ main</span>"#.to_owned()
                    }
                    _ => String::new(),
                };
                out.push_str(&format!(
                    r#"<li><span class="sc">{tag}</span><span class="t">{t}{shipped}</span><a class="ref" href="{gh}/{path}/{n}" target="_blank" rel="noopener">#{n}</a></li>"#,
                    t = code(&a.title),
                    n = a.number,
                ));
            }
            if out.is_empty() {
                out.push_str(r#"<li class="loading">Nothing here.</li>"#);
            }
        }
    }
    out
}

/// Escaped text with `code spans` set in monospace.
fn code(s: &str) -> String {
    let mut out = String::new();
    for (k, part) in s.split('`').enumerate() {
        if k % 2 == 1 && !part.is_empty() {
            out.push_str(&format!("<code>{}</code>", esc(part)));
        } else {
            out.push_str(&esc(part));
        }
    }
    out
}

/// One search result.
pub fn result(world: &World, root: &str, i: usize, active: bool) -> String {
    let Some(c) = world.cards.get(i) else {
        return String::new();
    };
    format!(
        r#"<li role="option" id="r-{i}" data-card="{i}" aria-selected="{active}"><span class="pic" style="{pic}">{ini}</span><span class="nm"><b>{name}</b><small>No. {no:04} · {role}</small></span></li>"#,
        pic = avatar_style(root, c, 32),
        ini = if c.avatar.is_some() {
            String::new()
        } else {
            esc(&initial(&c.name))
        },
        name = esc(&c.name),
        no = c.no,
        role = esc(role_of(world, c)),
    )
}

/// The floating words: a pool of elements moved each frame.
pub struct Labels {
    host: Element,
    pool: Vec<(Element, String)>,
}

impl Labels {
    pub fn new(host: Element) -> Self {
        Self {
            host,
            pool: Vec::new(),
        }
    }

    /// Places `labels`, with `project` giving each one's screen position in
    /// CSS pixels and its distance (or `None` when out of sight).
    pub fn place(&mut self, labels: &[Label], project: impl Fn(glam::Vec3) -> Option<(Vec2, f32)>) {
        let mut used = 0;
        // marks on the land keep clear of each other: a box that would
        // overlap one already placed moves up past it
        let mut boxes: Vec<[f32; 4]> = Vec::new();
        for l in labels {
            let Some((mut at, depth)) = project(l.pos) else {
                continue;
            };
            if matches!(
                l.kind,
                LabelKind::Summit | LabelKind::Release | LabelKind::Group
            ) {
                let chars = l.text.chars().count().max(l.note.chars().count()) as f32;
                let (w, h) = (chars * 8.4 + 36.0, 46.0);
                for _ in 0..8 {
                    let b = [at.x - w / 2.0, at.y - h, at.x + w / 2.0, at.y];
                    let Some(hit) = boxes
                        .iter()
                        .find(|o| b[0] < o[2] && b[2] > o[0] && b[1] < o[3] && b[3] > o[1])
                    else {
                        break;
                    };
                    at.y = hit[1] - 3.0;
                }
                boxes.push([at.x - w / 2.0, at.y - h, at.x + w / 2.0, at.y]);
            }
            if used >= self.pool.len() {
                let Ok(el) = crate::dom::document()
                    .and_then(|d| d.create_element("div").map_err(Into::into))
                else {
                    break;
                };
                let _ = self.host.append_child(&el);
                self.pool.push((el, String::new()));
            }
            let Some((el, key)) = self.pool.get_mut(used) else {
                break;
            };
            used += 1;
            let kind = match l.kind {
                LabelKind::Year => "year",
                LabelKind::Group => "group",
                LabelKind::Summit => "summit",
                LabelKind::Release => "release",
            };
            let want = format!("{kind}|{}|{}", l.text, l.note);
            if *key != want {
                // each word is a way in: a year lights who arrived then, a
                // title its people, a summit or a release lists its changes
                el.set_class_name(&format!("label {kind} hot"));
                dom::attr(el, "data-label", &format!("{kind}|{}", l.text));
                let note = if l.note.is_empty() {
                    String::new()
                } else {
                    format!("<small>{}</small>", esc(&l.note))
                };
                dom::html(
                    el,
                    &format!(
                        r#"<div class="box"><span>{}</span>{note}</div>"#,
                        esc(&l.text)
                    ),
                );
                *key = want;
            }
            let fade = (1.0 - (depth - 8.0) / 90.0).clamp(0.25, 1.0);
            dom::style(
                el,
                "transform",
                &format!("translate3d({:.1}px,{:.1}px,0)", at.x, at.y),
            );
            dom::style(el, "opacity", &format!("{fade:.2}"));
            dom::show(el, true);
        }
        for (el, _) in self.pool.iter().skip(used) {
            dom::show(el, false);
        }
    }
}

/// The hint along the bottom: each of its phrases does what it says.
pub fn hint(mode: Mode, touch: bool) -> String {
    let items: &[(&str, &str)] = match (mode, touch) {
        (Mode::Galaxy, false) => &[
            ("spin", "Drag to orbit"),
            ("zoom", "Scroll to zoom"),
            ("random", "Click a card"),
            ("ripple", "Click the void"),
            ("search", "/ to search"),
        ],
        (Mode::Galaxy, true) => &[
            ("spin", "Drag to orbit"),
            ("zoom", "Pinch to zoom"),
            ("random", "Tap a card"),
        ],
        (Mode::Focus, false) => &[
            ("flip", "Click or drag to turn it"),
            ("unfold", "Scroll in to unfold its land"),
            ("close", "Esc to go back"),
        ],
        (Mode::Focus, true) => &[
            ("flip", "Tap or swipe to turn it"),
            ("unfold", "Spread two fingers to unfold its land"),
        ],
        (Mode::Unfold, false) => &[
            ("spin", "Drag to walk around"),
            ("sun", "Move to steer the sun"),
            ("zoom", "Scroll to come closer"),
            ("unfold", "Esc to fold it up"),
        ],
        (Mode::Unfold, true) => &[
            ("spin", "Drag to walk around"),
            ("zoom", "Pinch to come closer"),
        ],
    };
    items
        .iter()
        .map(|(act, words)| format!(r#"<button type="button" data-act="{act}">{words}</button>"#))
        .collect::<Vec<_>>()
        .join("<i>·</i>")
}

/// What a part of the card in focus tells under the pointer: what it is,
/// and what pressing it does.
pub fn spot_tip(world: &World, c: &Card, detail: Option<&Detail>, part: &Part) -> (String, String) {
    let gh = c.github;
    let profile = || {
        if gh {
            (
                format!("@{}", c.login),
                "Open their GitHub profile ↗".to_owned(),
            )
        } else {
            (c.name.clone(), "No GitHub account to open".to_owned())
        }
    };
    let figure = |n: u32, noun: &str, what: &str| (plural(n, noun), what.to_owned());
    match part {
        Part::Project => (world.site.name.clone(), "Open the repository ↗".to_owned()),
        Part::Eyebrow => (
            "Contributors".to_owned(),
            format!("See all {} as a list", thousands(world.totals.people)),
        ),
        Part::Picture | Part::Name | Part::Handle => profile(),
        Part::Number | Part::Hallmark => (
            format!("No. {:04}", c.no),
            "Copy the link to this card".to_owned(),
        ),
        Part::Title => (
            role_of(world, c).to_owned(),
            "Light up everyone with this title".to_owned(),
        ),
        Part::Figure("Since") => (
            format!("Since {}", month(c.since)),
            format!("Light up everyone who arrived in {}", year(c.since)),
        ),
        Part::Figure("Releases") => figure(
            u32::try_from(c.releases.len()).unwrap_or(0),
            "release",
            "Turn the card over to see them",
        ),
        Part::Figure("Commits") => figure(c.commits, "commit", "List every change"),
        Part::Figure("Reviews") => figure(c.reviews, "review", "List their reviews"),
        Part::Figure("Issues") => figure(c.issues, "issue", "List their issues"),
        Part::Figure(_) => figure(c.discussions, "discussion", "List their discussions"),
        Part::Summit(p, n) => (
            format!("{p} · {}", plural(*n, "change")),
            "Raise the land and list them".to_owned(),
        ),
        Part::Place(p) => {
            let n = c.places.iter().find(|(q, _)| q == p).map_or(0, |(_, n)| *n);
            (
                format!("{p} · {}", plural(n, "change")),
                "Raise the land and list them".to_owned(),
            )
        }
        Part::Shaped => ("Shaped".to_owned(), "Raise their land".to_owned()),
        Part::Release(r) => {
            let rel = world.releases.get(usize::from(*r));
            let head = rel.map_or(String::new(), |x| format!("{} · {}", x.tag, month(x.at)));
            if c.releases.contains(r) {
                let n = detail.map(|d| {
                    d.lines
                        .iter()
                        .filter(|l| l.shipped == Shipped::In(*r))
                        .count()
                });
                let what = match n {
                    Some(n) => format!(
                        "{} of theirs · click to list",
                        plural(u32::try_from(n).unwrap_or(0), "change")
                    ),
                    None => "They are in this one · click to list".to_owned(),
                };
                (head, what)
            } else {
                (head, "Not in this one · open its notes ↗".to_owned())
            }
        }
        Part::Releases => (
            format!("{} of {} releases", c.releases.len(), world.releases.len()),
            "Unfold to see the ring of them".to_owned(),
        ),
        Part::LatestHead => {
            if c.latest.is_empty() {
                (
                    "Latest contributions".to_owned(),
                    "List them all".to_owned(),
                )
            } else {
                (
                    "Latest changes".to_owned(),
                    format!("List all {}", thousands(c.commits)),
                )
            }
        }
        Part::Latest(k) => match (c.latest.get(*k), c.latest_acts.get(*k)) {
            (Some(l), _) => (
                match l.pr {
                    Some(pr) => format!("#{pr}"),
                    None => l.hash.get(..7).unwrap_or(&l.hash).to_owned(),
                },
                format!("{} · open it ↗", l.subject),
            ),
            (None, Some(a)) => (format!("#{}", a.number), format!("{} · open it ↗", a.title)),
            _ => (String::new(), String::new()),
        },
        Part::Home => (
            world.site.github.trim_start_matches("https://").to_owned(),
            "Open the repository ↗".to_owned(),
        ),
    }
}

/// The words and the link of a post about a card.
pub fn post_link(world: &World, c: &Card, url: &str) -> String {
    let text = format!(
        "No. {:04} · {} · {} of {}",
        c.no,
        c.name,
        role_of(world, c),
        world.site.name
    );
    format!(
        "https://twitter.com/intent/tweet?text={}&url={}",
        enc(&text),
        enc(url)
    )
}
