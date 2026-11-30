//! Everything about Apache OpenDAL that the build needs to know. The other
//! crates know nothing of OpenDAL beyond this one: which tags are releases,
//! which commit authors are not people, how a commit's scope maps to a part
//! of the project, what each part makes its contributors, and the copy.

use cards_model::{Facet, Site};
use regex::Regex;

/// The parts of OpenDAL a change lands in, read from its conventional-commit
/// scope, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Area {
    Service,
    Binding,
    Core,
    Layer,
    Integration,
    Docs,
    Infra,
}

impl Area {
    pub const ALL: [Area; 7] = [
        Area::Service,
        Area::Binding,
        Area::Core,
        Area::Layer,
        Area::Integration,
        Area::Docs,
        Area::Infra,
    ];

    /// The position in [`Site::areas`].
    pub fn index(self) -> u8 {
        match self {
            Area::Service => 0,
            Area::Binding => 1,
            Area::Core => 2,
            Area::Layer => 3,
            Area::Integration => 4,
            Area::Docs => 5,
            Area::Infra => 6,
        }
    }

    fn facet(self) -> Facet {
        let (key, label, role, color) = match self {
            Area::Service => (
                "service",
                "Services",
                "Storage Cartographer",
                [0x85, 0xa9, 0xff],
            ),
            Area::Binding => ("binding", "Bindings", "Polyglot Binder", [0x67, 0xd4, 0xf5]),
            Area::Core => ("core", "Core", "Core Machinist", [0xe7, 0xeb, 0xf0]),
            Area::Layer => ("layer", "Layers", "Layer Weaver", [0xa5, 0x94, 0xff]),
            Area::Integration => (
                "integration",
                "Integrations",
                "Bridge Builder",
                [0x5f, 0xd6, 0xc0],
            ),
            Area::Docs => ("docs", "Docs", "Lorekeeper", [0xf2, 0xc2, 0x7b]),
            Area::Infra => ("infra", "Tooling", "Toolsmith", [0x9a, 0xa6, 0xb3]),
        };
        facet(key, label, role, color)
    }
}

fn facet(key: &str, label: &str, role: &str, color: [u8; 3]) -> Facet {
    Facet {
        key: key.into(),
        label: label.into(),
        role: role.into(),
        color,
    }
}

/// The words on the front page.
#[derive(Debug, Clone)]
pub struct Copy {
    pub title: &'static str,
    pub accent: &'static str,
    /// The lede, where `[words](action)` makes the words a button: `lit-…`
    /// lights up who did that, `layout:…` arranges everyone, `tour-…` opens
    /// a card worth seeing.
    pub lede: &'static str,
    pub contribute: &'static str,
}

#[derive(Debug, Clone)]
pub struct Project {
    pub name: &'static str,
    pub short: &'static str,
    pub owner: &'static str,
    pub repo: &'static str,
    pub github: &'static str,
    pub website: &'static str,
    /// Where these cards live.
    pub cards: &'static str,
    /// How anyone can ask for their card to be taken down.
    pub removal: &'static str,
    /// People who asked not to have a card: GitHub logins, or the card id
    /// for someone without an account. They are left out entirely and
    /// everyone else keeps their number, so links to cards never change.
    pub exclude: &'static [&'static str],
    /// As part of opendal.apache.org (logo, navigation), with the PMC's
    /// blessing; otherwise an unofficial page that names the project in
    /// plain type and links to it. ASF policy:
    /// <https://www.apache.org/foundation/marks/>
    pub official: bool,
    pub copy: Copy,
    release_tag: Regex,
    bots: Regex,
    junk_name: Regex,
    junk_email: Regex,
    noreply: Regex,
    patterns: Patterns,
}

#[derive(Debug, Clone)]
struct Patterns {
    service: Regex,
    binding: Regex,
    integration: Regex,
    layer: Regex,
    core: Regex,
    docs: Regex,
    infra: Regex,
    generic: Regex,
    placed: Regex,
    service_subject: Regex,
}

const BINDINGS: &[&str] = &[
    "python", "nodejs", "java", "go", "c", "cpp", "dotnet", "ruby", "php", "haskell", "lua",
    "ocaml", "swift", "zig", "dart", "d", "kotlin",
];
const DOC_TYPES: &[&str] = &["docs", "doc", "website", "rfc"];
const INFRA_TYPES: &[&str] = &[
    "ci", "build", "chore", "test", "tests", "deps", "benches", "bench", "release", "style",
];

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the project's patterns are fixed and tested")
}

impl Project {
    pub fn opendal(official: bool) -> Self {
        Self {
            name: "Apache OpenDAL",
            short: "OpenDAL",
            owner: "apache",
            repo: "opendal",
            github: "https://github.com/apache/opendal",
            website: "https://opendal.apache.org",
            cards: "https://github.com/acking-you/opendal-contributor-cards",
            removal: "https://github.com/acking-you/opendal-contributor-cards/issues/new?title=Please+remove+my+card&body=GitHub+login%3A+",
            exclude: &[],
            official,
            copy: Copy {
                title: "One Layer,",
                accent: "Many Hands.",
                lede: "Everyone who has [landed a change](lit-commits), [reviewed a pull request](lit-reviews), [filed an issue](lit-issues) or [answered a question](lit-discussions) in OpenDAL, [numbered in the order they first showed up](layout:wall). Every card is cut from its owner's work: [a landscape whose summits are the services and bindings they shaped](tour-land), and [a bar for every release they are in](tour-releases).",
                contribute: "https://github.com/apache/opendal/blob/main/CONTRIBUTING.md",
            },
            // final releases of the core line; release candidates and
            // previews are not releases
            release_tag: re(r"^v[0-9]+\.[0-9]+\.[0-9]+$"),
            bots: re(
                r"(?i)(\[bot\]$|^dependabot|^github-actions|^renovate|^copilot|^claude$|^devin-ai|^cursoragent|^codex)",
            ),
            junk_name: re(r"(?i)^(root|admin|ubuntu|user|unknown|od-[A-Za-z0-9_-]+-[0-9]{6})$"),
            junk_email: re(
                r"(?i)(example\.com|opendal\.apache\.org|slock\.local|noreply@anthropic|\[bot\]|bot@)",
            ),
            noreply: re(r"(?i)^(?:[0-9]+\+)?([^@]+)@users\.noreply\.github\.com$"),
            patterns: Patterns {
                service: re(r"^services?(/|$)"),
                binding: re(r"^bindings?(/|$)"),
                integration: re(
                    r"^(integrations?|bin|oli|oay|ofs|ovfs|object_store|object-store|unftp-sbe|dav-server|fuse|parquet|spring|cloud_filter|cloudfilter|virtiofs|fuse3|compat)(?-u:\b)",
                ),
                layer: re(
                    r"^(layers?|observability|metrics|tracing|retry|logging|prometheus|otel|opentelemetry|timeout|concurrent_limit|blocking|chaos|throttle|madsim|minitrace|fastrace|await_tree|async_backtrace|dtrace|capability_check|mime_guess|hotpath)(?-u:\b)",
                ),
                core: re(
                    r"^(core|raw|types|io_util|http_util|ops|operator|capability|reader|writer|lister|services_?common|executor|buffer|context|error|path|api|scheme|config)(?-u:\b)",
                ),
                docs: re(
                    r"^(docs?|website|rfc|blog|readme|site|book|examples?|community|governance)(?-u:\b)",
                ),
                infra: re(
                    r"^(ci|release|deps|deps-dev|dev|github|tests?|behavior(_test)?|fuzz|benches?|bench|build|cargo|edge|odev|actions?|license|asf|asf.yaml|chore|scripts|makefile|msrv|clippy|fmt|typos|codecov|nix|docker)(?-u:\b)",
                ),
                generic: re(
                    r"^(ci|deps|deps-dev|release|dev|github|tests?|docs?|website|chore|build|services?|bindings?|layers?|integrations?|license|readme|all|\*|misc|general|io|asf|typo|deps-[A-Za-z0-9_]+)$",
                ),
                placed: re(r"^(?:services?|bindings?|layers?|integrations?|bin)/([A-Za-z0-9_.-]+)"),
                service_subject: re(
                    r"(?i)(?-u:\b)(service|backend|storage support|support for)(?-u:\b)",
                ),
            },
        }
    }

    /// Whether a tag is a release of the core line.
    pub fn is_release(&self, tag: &str) -> bool {
        self.release_tag.is_match(tag)
    }

    /// Whether a login or name belongs to a bot.
    pub fn is_bot(&self, who: &str) -> bool {
        self.bots.is_match(who)
    }

    /// Whether a commit author's name says nothing about who they are.
    pub fn is_junk_name(&self, name: &str) -> bool {
        self.junk_name.is_match(name)
    }

    /// Whether a commit author's address belongs to no person.
    pub fn is_junk_email(&self, email: &str) -> bool {
        self.junk_email.is_match(email)
    }

    /// The account a GitHub noreply address names.
    pub fn noreply_login<'a>(&self, email: &'a str) -> Option<&'a str> {
        self.noreply
            .captures(email)
            .and_then(|c| c.get(1))
            .map(|m| m.as_str())
    }

    /// The part of OpenDAL a change lands in, from its conventional-commit
    /// type ("feat"), scope ("services/s3") and subject.
    pub fn area(&self, kind: Option<&str>, scope: Option<&str>, subject: &str) -> Area {
        let p = &self.patterns;
        let t = kind.unwrap_or_default().to_lowercase();
        let s = first_token(scope);
        let s = s.as_str();
        if p.service.is_match(s) {
            Area::Service
        } else if p.binding.is_match(s) || BINDINGS.contains(&s) {
            Area::Binding
        } else if p.layer.is_match(s) {
            Area::Layer
        } else if p.integration.is_match(s) {
            Area::Integration
        } else if p.docs.is_match(s) || DOC_TYPES.contains(&t.as_str()) {
            Area::Docs
        } else if p.infra.is_match(s) || INFRA_TYPES.contains(&t.as_str()) {
            Area::Infra
        } else if p.core.is_match(s) {
            Area::Core
        } else if !s.is_empty() && !s.contains('/') {
            // a bare service name: s3, gcs, hdfs ...
            Area::Service
        } else if s.is_empty() && p.service_subject.is_match(subject) {
            Area::Service
        } else {
            Area::Core
        }
    }

    /// Where in OpenDAL a scope points, for the summits on a card:
    /// "services/s3" is "s3", "bindings/python" is "python".
    pub fn place(&self, scope: Option<&str>) -> Option<String> {
        scope?;
        let s = first_token(scope);
        if let Some(m) = self.patterns.placed.captures(&s).and_then(|c| c.get(1)) {
            return Some(m.as_str().to_owned());
        }
        if s.is_empty() || self.patterns.generic.is_match(&s) {
            return None;
        }
        let last = s.rsplit('/').next().unwrap_or_default();
        (!last.is_empty()).then(|| last.to_owned())
    }

    pub fn excluded(&self, id: &str, login: &str) -> bool {
        let login = login.to_lowercase();
        self.exclude.iter().any(|x| {
            let x = x.to_lowercase();
            x == id || x == login
        })
    }

    /// What the browser is told about the project.
    pub fn site(&self) -> Site {
        Site {
            name: self.name.into(),
            short: self.short.into(),
            github: self.github.into(),
            website: self.website.into(),
            removal: self.removal.into(),
            official: self.official,
            areas: Area::ALL.iter().map(|a| a.facet()).collect(),
            kinds: vec![
                facet("review", "Reviews", "Reviewer", [0xff, 0x9f, 0xb8]),
                facet("issue", "Issues", "Pathfinder", [0xff, 0xb8, 0x6b]),
                facet("discussion", "Discussions", "Guide", [0xb7, 0xe2, 0x7a]),
            ],
            // someone whose changes spread across four or more areas, none dominant
            polymath: facet(
                "polymath",
                "Everywhere",
                "All-Layer Polymath",
                [0xff, 0xff, 0xff],
            ),
        }
    }
}

/// A scope's first part, lower-cased: "services/s3, core" is "services/s3".
fn first_token(scope: Option<&str>) -> String {
    let s = scope.unwrap_or_default().to_lowercase();
    s.split(|c: char| c == ',' || c.is_whitespace())
        .next()
        .unwrap_or_default()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p() -> Project {
        Project::opendal(false)
    }

    #[test]
    fn areas_follow_the_scope() {
        let p = p();
        let a = |t: &str, s: &str, subj: &str| p.area(Some(t), (!s.is_empty()).then_some(s), subj);
        assert_eq!(a("feat", "services/s3", ""), Area::Service);
        assert_eq!(a("fix", "s3", ""), Area::Service);
        assert_eq!(a("feat", "bindings/python", ""), Area::Binding);
        assert_eq!(a("feat", "python", ""), Area::Binding);
        assert_eq!(a("feat", "layers/retry", ""), Area::Layer);
        assert_eq!(a("feat", "retry", ""), Area::Layer);
        assert_eq!(a("feat", "retrying", ""), Area::Service);
        assert_eq!(a("feat", "oli", ""), Area::Integration);
        assert_eq!(a("docs", "", "explain"), Area::Docs);
        assert_eq!(a("chore", "", "bump"), Area::Infra);
        assert_eq!(a("ci", "", ""), Area::Infra);
        assert_eq!(a("refactor", "core", ""), Area::Core);
        assert_eq!(a("refactor", "raw/http", ""), Area::Core);
        assert_eq!(a("feat", "", "Add backend for foo"), Area::Service);
        assert_eq!(a("feat", "", "Add stuff"), Area::Core);
        assert_eq!(a("feat", "a/b", ""), Area::Core);
        assert_eq!(a("feat", "Services/S3, core", ""), Area::Service);
    }

    #[test]
    fn places_name_where_a_change_landed() {
        let p = p();
        assert_eq!(p.place(Some("services/s3")).as_deref(), Some("s3"));
        assert_eq!(p.place(Some("bindings/python")).as_deref(), Some("python"));
        assert_eq!(p.place(Some("gcs")).as_deref(), Some("gcs"));
        assert_eq!(p.place(Some("core/raw")).as_deref(), Some("raw"));
        assert_eq!(p.place(Some("ci")), None);
        assert_eq!(p.place(Some("deps-dev")), None);
        assert_eq!(p.place(Some("deps-rust")), None);
        assert_eq!(p.place(Some("services")), None);
        assert_eq!(p.place(Some(",x")), None);
        assert_eq!(p.place(None), None);
    }

    #[test]
    fn people_and_bots() {
        let p = p();
        assert!(p.is_bot("dependabot[bot]"));
        assert!(p.is_bot("github-actions"));
        assert!(p.is_bot("Claude"));
        assert!(!p.is_bot("claudette"));
        assert!(!p.is_bot("Xuanwo"));
        assert!(p.is_junk_name("root"));
        assert!(p.is_junk_name("od-agent-x-123456"));
        assert!(!p.is_junk_name("rootless"));
        assert!(p.is_junk_email("someone@example.com"));
        assert_eq!(
            p.noreply_login("12345+xuanwo@users.noreply.github.com"),
            Some("xuanwo")
        );
        assert_eq!(
            p.noreply_login("tison@users.noreply.github.com"),
            Some("tison")
        );
        assert_eq!(p.noreply_login("tison@apache.org"), None);
        assert!(p.is_release("v0.53.2"));
        assert!(!p.is_release("v0.53.2-rc.1"));
        assert!(!p.is_release("bindings/python/v0.1.0"));
    }

    #[test]
    fn site_lists_every_area_in_index_order() {
        let site = p().site();
        for a in Area::ALL {
            assert!(site.areas.get(usize::from(a.index())).is_some());
        }
        assert_eq!(site.kinds.len(), cards_model::Kind::ALL.len());
    }
}
