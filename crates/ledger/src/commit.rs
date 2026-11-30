use std::sync::LazyLock;

use regex::Regex;

/// A conventional-commit headline: `type(scope)!: subject (#123)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Headline {
    pub kind: Option<String>,
    pub scope: Option<String>,
    pub subject: String,
    pub pr: Option<u32>,
    pub breaking: bool,
}

static PR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*\(#([0-9]+)\)\s*$").expect("a fixed pattern"));
static CONVENTIONAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^([A-Za-z]+)(?:\(([^)]*)\))?(!)?:\s*(.*)$").expect("a fixed pattern")
});

pub fn parse_headline(head: &str) -> Headline {
    let mut h = head.trim();
    let mut pr = None;
    if let Some(c) = PR.captures(h) {
        pr = c.get(1).and_then(|m| m.as_str().parse().ok());
        if let Some(m) = c.get(0) {
            h = h.get(..m.start()).unwrap_or(h);
        }
    }
    match CONVENTIONAL.captures(h) {
        Some(c) => Headline {
            kind: c.get(1).map(|m| m.as_str().to_owned()),
            scope: c
                .get(2)
                .map(|m| m.as_str().trim())
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            subject: c.get(4).map_or("", |m| m.as_str()).to_owned(),
            pr,
            breaking: c.get(3).is_some(),
        },
        None => Headline {
            kind: None,
            scope: None,
            subject: h.to_owned(),
            pr,
            breaking: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_conventional_headlines() {
        let h = parse_headline("feat(services/s3)!: support conditional writes (#4321)");
        assert_eq!(h.kind.as_deref(), Some("feat"));
        assert_eq!(h.scope.as_deref(), Some("services/s3"));
        assert_eq!(h.subject, "support conditional writes");
        assert_eq!(h.pr, Some(4321));
        assert!(h.breaking);

        let h = parse_headline("Bump version to 0.1.0");
        assert_eq!(
            h,
            Headline {
                kind: None,
                scope: None,
                subject: "Bump version to 0.1.0".into(),
                pr: None,
                breaking: false
            }
        );

        let h = parse_headline("docs: explain layers   (#12) ");
        assert_eq!(
            (h.kind.as_deref(), h.scope, h.subject.as_str(), h.pr),
            (Some("docs"), None, "explain layers", Some(12))
        );

        let h = parse_headline("fix( ): nothing");
        assert_eq!(h.scope, None);
    }
}
