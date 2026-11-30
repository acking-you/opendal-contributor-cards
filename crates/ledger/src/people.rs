use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

use cards_model::{
    Act, ActKind, Card, CardId, Detail, FORMAT, Kind, LATEST, Line, PLACES, Role, Shipped, Totals,
    World,
};
use cards_project::{Area, Project};
use cards_source::{Author, Who, time};
use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use crate::commit::{Headline, parse_headline};
use crate::releases::Releases;
use crate::{Inputs, Ledger};

/// When someone first showed up: (unix seconds, position on the default
/// branch, position among the commit's authors). A contribution that is not
/// a commit comes after every commit of the same second.
type First = (i64, u64, u32);
const NOT_A_COMMIT: u64 = u64::MAX;
const NEVER: First = (i64::MAX, u64::MAX, 0);

static NOT_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^\p{L}\p{N}]+").expect("a fixed pattern"));
static JUNK_LABEL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(invalid|spam|duplicate)$").expect("a fixed pattern"));

/// A name with everything but letters and digits taken out, for matching.
fn norm(s: &str) -> String {
    NOT_WORD.replace_all(&s.to_lowercase(), "").into_owned()
}

/// A name as a path segment: lower case, decomposed, runs of anything but
/// letters and digits as one dash.
fn slug(s: &str) -> String {
    let decomposed: String = s.to_lowercase().nfkd().collect();
    NOT_WORD
        .replace_all(&decomposed, "-")
        .trim_matches('-')
        .to_owned()
}

struct PCommit {
    order: usize,
    oid: String,
    when: i64,
    shipped: Option<u16>,
    head: Headline,
    area: Area,
}

struct PAct {
    kind: ActKind,
    number: u32,
    title: String,
    at: i64,
    shipped: Shipped,
}

struct Person {
    id: String,
    login: String,
    linked: bool,
    /// Their GitHub profile name, newest first seen.
    name: Option<String>,
    /// The names they commit under, with how often, in the order first seen.
    names: Vec<(String, u32)>,
    avatar: Option<String>,
    first: First,
    commits: Vec<PCommit>,
    acts: Vec<PAct>,
}

#[derive(Default)]
struct People {
    list: Vec<Person>,
    by_id: HashMap<String, usize>,
}

impl People {
    fn get(&mut self, id: &str, login: &str, linked: bool) -> &mut Person {
        let i = *self.by_id.entry(id.to_owned()).or_insert_with(|| {
            self.list.push(Person {
                id: id.to_owned(),
                login: login.to_owned(),
                linked,
                name: None,
                names: Vec::new(),
                avatar: None,
                first: NEVER,
                commits: Vec::new(),
                acts: Vec::new(),
            });
            self.list.len() - 1
        });
        self.list.get_mut(i).expect("by_id holds indices into list")
    }
}

/// Who a commit author is.
enum Identity {
    Account(String),
    Name(String),
}

struct Resolver<'a> {
    project: &'a Project,
    /// Every account a normalised name, login or profile name is used by.
    known: HashMap<String, HashSet<String>>,
}

impl Resolver<'_> {
    fn who(&self, a: &Author) -> Option<Identity> {
        let p = self.project;
        if let Some(login) = a.login.as_deref().filter(|l| !l.is_empty()) {
            return (!p.is_bot(login)).then(|| Identity::Account(login.to_owned()));
        }
        let name = a.name.as_deref().filter(|n| !n.is_empty())?;
        let email = a.email.as_deref().unwrap_or_default();
        if p.is_bot(name) || p.is_junk_name(name.trim()) || p.is_junk_email(email) {
            return None;
        }
        if let Some(login) = p.noreply_login(email) {
            return Some(Identity::Account(login.to_owned()));
        }
        if let Some(same) = self.known.get(&norm(name))
            && same.len() == 1
            && let Some(login) = same.iter().next()
        {
            return Some(Identity::Account(login.clone()));
        }
        let name = match name.split_once('@') {
            Some((before, _)) => before,
            None => name.trim(),
        };
        Some(Identity::Name(name.to_owned()))
    }
}

/// A card id for an account or a name; a hash of it when neither makes a
/// valid id (a name of symbols only, a login with odd characters).
fn card_id(raw: &str) -> CardId {
    CardId::new(raw).unwrap_or_else(|_| {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in raw.bytes() {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        CardId::new(format!("anon-{h:016x}")).expect("a hex digest is a valid id")
    })
}

pub(crate) fn cards(inputs: &Inputs<'_>, releases: &Releases) -> Ledger {
    let Inputs {
        project,
        repo,
        history,
        activity,
        now,
    } = *inputs;
    let commits: Vec<_> = history
        .commits
        .iter()
        .filter(|c| releases.order.contains_key(&c.oid))
        .collect();

    let mut known: HashMap<String, HashSet<String>> = HashMap::new();
    for a in commits.iter().flat_map(|c| &c.authors) {
        let Some(login) = a
            .login
            .as_deref()
            .filter(|l| !l.is_empty() && !project.is_bot(l))
        else {
            continue;
        };
        for k in [Some(login), a.name.as_deref(), a.uname.as_deref()]
            .into_iter()
            .flatten()
        {
            known.entry(norm(k)).or_default().insert(login.to_owned());
        }
    }
    let resolver = Resolver { project, known };

    let mut people = People::default();
    let mut start = i64::MAX;
    for c in &commits {
        let Some(when) = time::parse_rfc3339(&c.date) else {
            continue;
        };
        start = start.min(when);
        let order = releases.order.get(&c.oid).copied().unwrap_or_default();
        let head = parse_headline(repo.subjects.get(&c.oid).unwrap_or(&c.head));
        let area = project.area(head.kind.as_deref(), head.scope.as_deref(), &head.subject);
        let mut seen = HashSet::new();
        for (pos, a) in c.authors.iter().enumerate() {
            let Some(r) = resolver.who(a) else { continue };
            let (id, login, linked) = match r {
                Identity::Account(login) => (login.to_lowercase(), login, true),
                Identity::Name(name) => (slug(&name), name, false),
            };
            let id = card_id(&id).to_string();
            if !seen.insert(id.clone()) {
                continue;
            }
            let p = people.get(&id, &login, linked);
            if linked && !p.linked {
                p.linked = true;
                p.login = login;
            }
            if linked {
                if p.name.is_none() {
                    p.name.clone_from(&a.uname);
                }
                if p.avatar.is_none() {
                    p.avatar.clone_from(&a.avatar);
                }
            }
            if let Some(name) = a.name.as_deref().filter(|n| !n.is_empty()) {
                match p.names.iter_mut().find(|(n, _)| n == name) {
                    Some((_, k)) => *k += 1,
                    None => p.names.push((name.to_owned(), 1)),
                }
            }
            let first = (when, order as u64, u32::try_from(pos).unwrap_or(u32::MAX));
            if first < p.first {
                p.first = first;
            }
            p.commits.push(PCommit {
                order,
                oid: c.oid.clone(),
                when,
                shipped: releases.of(&c.oid),
                head: head.clone(),
                area,
            });
        }
    }

    if let Some(activity) = activity {
        // issues transferred in from another repository keep their old
        // dates; nothing counts as earlier than the first commit
        let at = |s: Option<&str>| s.and_then(time::parse_rfc3339).map(|t| t.max(start));
        let mut add = |w: Option<&Who>, act: PAct| {
            let Some(w) = w.filter(|w| !w.login.is_empty() && !project.is_bot(&w.login)) else {
                return;
            };
            let p = people.get(card_id(&w.login.to_lowercase()).as_str(), &w.login, true);
            if !p.linked {
                p.linked = true;
                p.login.clone_from(&w.login);
            }
            if p.name.is_none() {
                p.name.clone_from(&w.name);
            }
            if p.avatar.is_none() {
                p.avatar.clone_from(&w.avatar);
            }
            let first = (act.at, NOT_A_COMMIT, 0);
            if first < p.first {
                p.first = first;
            }
            p.acts.push(act);
        };
        for (n, pr) in &activity.prs {
            let shipped = releases.shipped(pr.merge.as_deref());
            for r in &pr.reviews {
                if Some(&r.who.login) == pr.author.as_ref() {
                    continue;
                }
                let Some(d) = at(r.at.as_deref().or(pr.merged.as_deref())) else {
                    continue;
                };
                add(
                    Some(&r.who),
                    PAct {
                        kind: ActKind::Review,
                        number: n.0,
                        title: pr.title.clone(),
                        at: d,
                        shipped,
                    },
                );
            }
        }
        for (n, is) in &activity.issues {
            if is.reason.as_deref() == Some("DUPLICATE")
                || is.labels.iter().any(|l| JUNK_LABEL.is_match(l))
            {
                continue;
            }
            let Some(d) = at(Some(&is.at)) else { continue };
            add(
                is.who.as_ref(),
                PAct {
                    kind: ActKind::Issue,
                    number: n.0,
                    title: is.title.clone(),
                    at: d,
                    shipped: Shipped::Nowhere,
                },
            );
        }
        for (n, d) in &activity.discussions {
            if let Some(t) = at(Some(&d.at)) {
                add(
                    d.who.as_ref(),
                    PAct {
                        kind: ActKind::Discussion,
                        number: n.0,
                        title: d.title.clone(),
                        at: t,
                        shipped: Shipped::Nowhere,
                    },
                );
            }
            if let Some(answer) = &d.answer
                && d.who.as_ref().is_none_or(|w| w.login != answer.who.login)
                && let Some(t) = at(Some(&answer.at))
            {
                add(
                    Some(&answer.who),
                    PAct {
                        kind: ActKind::Answer,
                        number: n.0,
                        title: d.title.clone(),
                        at: t,
                        shipped: Shipped::Nowhere,
                    },
                );
            }
        }
    }

    let mut list = people.list;
    // stable: equal firsts keep the order people were met in
    list.sort_by_key(|p| p.first);

    let mut cards = Vec::new();
    let mut details = Vec::new();
    let mut avatar_urls = Vec::new();
    let mut excluded = 0;
    for (i, p) in list.into_iter().enumerate() {
        let no = u32::try_from(i + 1).unwrap_or(u32::MAX);
        if project.excluded(&p.id, &p.login) {
            excluded += 1;
            continue;
        }
        let (card, detail, avatar) = card(project, p, no);
        cards.push(card);
        details.push(detail);
        avatar_urls.push(avatar);
    }

    let sum = |f: fn(&Card) -> u32| cards.iter().map(f).sum::<u32>();
    let totals = Totals {
        people: u32::try_from(cards.len()).unwrap_or(u32::MAX),
        commits: u32::try_from(commits.len()).unwrap_or(u32::MAX),
        reviews: sum(|c| c.reviews),
        issues: sum(|c| c.issues),
        discussions: sum(|c| c.discussions),
        releases: u32::try_from(releases.list.len()).unwrap_or(u32::MAX),
        first: releases.list.first().map_or(0, |r| r.at),
        last: cards.iter().map(|c| c.last).max().unwrap_or(0),
        built: now,
    };
    let world = World {
        format: FORMAT,
        site: project.site(),
        releases: releases.list.clone(),
        totals,
        cards,
    };
    Ledger {
        world,
        details,
        avatar_urls,
        excluded,
    }
}

fn card(project: &Project, mut p: Person, no: u32) -> (Card, Detail, Option<String>) {
    p.commits.sort_by_key(|c| std::cmp::Reverse(c.order));
    p.acts
        .sort_by(|a, b| b.at.cmp(&a.at).then(b.number.cmp(&a.number)));

    let releases: Vec<u16> = p
        .commits
        .iter()
        .filter_map(|c| c.shipped)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut areas: Vec<(Area, u32)> = Vec::new();
    let mut places: Vec<(String, u32)> = Vec::new();
    for c in &p.commits {
        bump(&mut areas, c.area);
        if let Some(place) = project.place(c.head.scope.as_deref()) {
            bump(&mut places, place);
        }
    }
    let mut kinds = [0u32; 3];
    for a in &p.acts {
        if let Some(k) = kinds.get_mut(a.kind.kind().index()) {
            *k += 1;
        }
    }
    let role = title(&areas, kinds);
    // stable: ties stay newest first
    areas.sort_by_key(|a| std::cmp::Reverse(a.1));
    places.sort_by_key(|p| std::cmp::Reverse(p.1));
    places.truncate(PLACES);

    let usual = p
        .names
        .iter()
        .fold(None::<&(String, u32)>, |best, n| match best {
            Some(b) if b.1 >= n.1 => Some(b),
            _ => Some(n),
        });
    let name = p
        .name
        .clone()
        .filter(|n| !n.trim().is_empty())
        .or_else(|| usual.map(|u| u.0.clone()))
        .unwrap_or_else(|| p.login.clone());
    let avatar = p.avatar.clone().or_else(|| {
        p.linked.then(|| {
            format!(
                "https://avatars.githubusercontent.com/{}",
                encode_segment(&p.login)
            )
        })
    });

    let lines: Vec<Line> = p
        .commits
        .iter()
        .map(|c| Line {
            shipped: c.shipped.map_or(Shipped::Next, Shipped::In),
            scope: c.head.scope.clone().unwrap_or_default(),
            place: project.place(c.head.scope.as_deref()).unwrap_or_default(),
            kind: c.head.kind.clone().unwrap_or_default(),
            subject: c.head.subject.clone(),
            pr: c.head.pr,
            area: c.area.index(),
            breaking: c.head.breaking,
            hash: c.oid.get(..10).unwrap_or(&c.oid).to_owned(),
            at: c.when,
        })
        .collect();
    let acts: Vec<Act> = p
        .acts
        .iter()
        .map(|a| Act {
            kind: a.kind,
            number: a.number,
            title: a.title.clone(),
            at: a.at,
            shipped: a.shipped,
        })
        .collect();

    let id = card_id(&p.id);
    let card = Card {
        id: id.clone(),
        login: p.login.clone(),
        github: p.linked,
        name,
        no,
        role,
        commits: u32::try_from(p.commits.len()).unwrap_or(u32::MAX),
        reviews: kinds[Kind::Review.index()],
        issues: kinds[Kind::Issue.index()],
        discussions: kinds[Kind::Discussion.index()],
        since: p.first.0,
        since_release: p
            .commits
            .last()
            .map(|c| c.shipped.map_or(Shipped::Next, Shipped::In)),
        last: p
            .commits
            .first()
            .map_or(0, |c| c.when)
            .max(p.acts.first().map_or(0, |a| a.at)),
        releases,
        areas: areas.iter().map(|&(a, n)| (a.index(), n)).collect(),
        places,
        avatar: None,
        latest: lines.iter().take(LATEST).cloned().collect(),
        latest_acts: acts.iter().take(LATEST).cloned().collect(),
    };
    (
        card,
        Detail {
            format: FORMAT,
            id,
            lines,
            acts,
        },
        avatar,
    )
}

fn bump<K: PartialEq>(counts: &mut Vec<(K, u32)>, key: K) {
    match counts.iter_mut().find(|(k, _)| *k == key) {
        Some((_, n)) => *n += 1,
        None => counts.push((key, 1)),
    }
}

/// A title from what they did: where their changes landed, or, when their
/// other contributions outweigh their code three to one, what those mostly
/// were. `areas` is in the order first seen, newest first.
fn title(areas: &[(Area, u32)], kinds: [u32; 3]) -> Role {
    let code: u32 = areas.iter().map(|a| a.1).sum();
    let mut other: Vec<(Kind, u32)> = Kind::ALL
        .into_iter()
        .zip(kinds)
        .filter(|&(_, n)| n > 0)
        .collect();
    other.sort_by_key(|o| std::cmp::Reverse(o.1));
    let all = code + other.iter().map(|o| o.1).sum::<u32>();
    if code == 0 || all - code >= 3 * code {
        return other
            .first()
            .map_or(Role::Area(Area::Core.index()), |&(k, _)| Role::Kind(k));
    }
    let mut ranked = areas.to_vec();
    ranked.sort_by_key(|r| std::cmp::Reverse(r.1));
    let share = |n: u32| f64::from(n) / f64::from(code);
    let broad = ranked.iter().filter(|&&(_, n)| share(n) >= 0.08).count();
    let Some(&(top, top_n)) = ranked.first() else {
        return Role::Area(Area::Core.index());
    };
    if code >= 20 && share(top_n) < 0.4 && broad >= 4 {
        Role::Polymath
    } else {
        Role::Area(top.index())
    }
}

/// A login as one URL path segment.
fn encode_segment(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use cards_source::{
        Activity, Commit, GraphCommit, History, Issue, Number, PullRequest, RepoFacts, Review, Tag,
        Unknown,
    };

    use super::*;
    use crate::{Inputs, build};

    fn author(name: &str, email: &str, login: Option<&str>) -> Author {
        Author {
            name: Some(name.into()),
            email: Some(email.into()),
            login: login.map(str::to_owned),
            uname: login.map(|l| format!("{l} Profile")),
            avatar: login.map(|l| format!("https://avatars.example/{l}")),
            x: None,
            unknown: Unknown::new(),
        }
    }

    fn commit(oid: &str, date: &str, head: &str, authors: Vec<Author>) -> Commit {
        Commit {
            oid: oid.into(),
            date: date.into(),
            head: head.into(),
            authors,
            unknown: Unknown::new(),
        }
    }

    /// c1 <- c2 <- c3 <- c4 (HEAD), v0.1.0 at c2, v0.2.0 at c3.
    fn fixture() -> (RepoFacts, History) {
        let oids = ["c1", "c2", "c3", "c4"].map(|s| format!("{s}{}", "0".repeat(38)));
        let graph = oids
            .iter()
            .enumerate()
            .rev()
            .map(|(i, o)| GraphCommit {
                oid: o.clone(),
                parents: i
                    .checked_sub(1)
                    .and_then(|p| oids.get(p))
                    .cloned()
                    .into_iter()
                    .collect(),
            })
            .collect();
        let repo = RepoFacts {
            tags: vec![
                Tag {
                    name: "v0.2.0".into(),
                    at: 1_600_200_000,
                    commit: oids[2].clone(),
                },
                Tag {
                    name: "v0.1.0".into(),
                    at: 1_600_100_000,
                    commit: oids[1].clone(),
                },
                Tag {
                    name: "v0.1.0-rc.1".into(),
                    at: 1_600_050_000,
                    commit: oids[0].clone(),
                },
            ],
            graph,
            head: oids.to_vec(),
            subjects: HashMap::from([(
                oids[3].clone(),
                "feat(services/s3): a headline GitHub cut short in full (#9)".into(),
            )]),
        };
        let history = History {
            commits: vec![
                commit(
                    &oids[3],
                    "2020-09-20T00:00:00Z",
                    "feat(services/s3): a headline GitHub cut…",
                    vec![
                        author("Second", "2+second@users.noreply.github.com", None),
                        author("bot", "x@x", Some("dependabot[bot]")),
                    ],
                ),
                commit(
                    &oids[2],
                    "2020-09-14T00:00:00Z",
                    "fix(core): third (#3)",
                    vec![author("Name Only", "n@corp.example", None)],
                ),
                commit(
                    &oids[1],
                    "2020-09-13T00:00:00Z",
                    "docs: second (#2)",
                    vec![author("First", "f@x", Some("First"))],
                ),
                commit(
                    &oids[0],
                    "2020-09-12T00:00:00Z",
                    "feat: first (#1)",
                    vec![
                        author("first", "f2@x", None),
                        author("José Müller", "j@x", None),
                    ],
                ),
                // not on the default branch any more: ignored
                commit(
                    "dead",
                    "2020-09-11T00:00:00Z",
                    "feat: gone",
                    vec![author("Ghost", "g@x", Some("ghost"))],
                ),
            ],
            fetched_at: None,
            unknown: Unknown::new(),
        };
        (repo, history)
    }

    #[test]
    fn numbers_names_and_credits_everyone() {
        let project = Project::opendal(false);
        let (repo, history) = fixture();
        let ledger = build(&Inputs {
            project: &project,
            repo: &repo,
            history: &history,
            activity: None,
            now: 1_700_000_000,
        });
        let w = &ledger.world;
        let ids: Vec<&str> = w.cards.iter().map(|c| c.id.as_str()).collect();
        // "first" (no account) is First's only name, so it is First's commit;
        // José keeps his name, slugged as the JavaScript build does
        assert_eq!(ids, vec!["first", "jose-mu-ller", "name-only", "second"]);
        assert_eq!(
            w.releases
                .iter()
                .map(|r| r.tag.as_str())
                .collect::<Vec<_>>(),
            vec!["v0.1.0", "v0.2.0"]
        );

        let first = &w.cards[0];
        assert_eq!(
            (first.no, first.commits, first.github, first.name.as_str()),
            (1, 2, true, "First Profile")
        );
        assert_eq!(first.releases, vec![0]);
        assert_eq!(first.since_release, Some(Shipped::In(0)));
        assert!(!w.cards[1].github);

        let second = &w.cards[3];
        assert_eq!(second.login, "second");
        assert_eq!(
            second.latest[0].subject,
            "a headline GitHub cut short in full"
        );
        assert_eq!(second.latest[0].shipped, Shipped::Next);
        assert_eq!(second.places, vec![("s3".to_owned(), 1)]);
        assert_eq!(second.role, Role::Area(Area::Service.index()));
        assert_eq!(w.totals.commits, 4);
        assert_eq!(ledger.details.len(), 4);
        assert_eq!(
            ledger.avatar_urls[0].as_deref(),
            Some("https://avatars.example/First")
        );
        assert_eq!(ledger.avatar_urls[2], None);
        assert_eq!(
            ledger.avatar_urls[3].as_deref(),
            Some("https://avatars.githubusercontent.com/second")
        );
    }

    #[test]
    fn activity_counts_and_orders_too() {
        let project = Project::opendal(false);
        let (repo, history) = fixture();
        let who = |l: &str| Who {
            login: l.into(),
            name: None,
            avatar: None,
        };
        let mut activity = Activity {
            complete: true,
            ..Activity::default()
        };
        activity.prs.insert(
            Number(9),
            PullRequest {
                title: "s3 things".into(),
                merged: Some("2020-09-20T00:00:00Z".into()),
                merge: Some(repo.head[2].clone()),
                author: Some("second".into()),
                reviews: vec![
                    Review {
                        at: Some("2020-09-19T00:00:00Z".into()),
                        state: "APPROVED".into(),
                        who: who("reviewer"),
                    },
                    Review {
                        at: Some("2020-09-19T00:00:00Z".into()),
                        state: "COMMENTED".into(),
                        who: who("second"),
                    },
                ],
                unknown: Unknown::new(),
            },
        );
        // transferred in, dated before the first commit: counts from it
        activity.issues.insert(
            Number(1),
            Issue {
                title: "old".into(),
                at: "2019-01-01T00:00:00Z".into(),
                state: "CLOSED".into(),
                reason: None,
                labels: vec![],
                who: Some(who("early")),
                unknown: Unknown::new(),
            },
        );
        activity.issues.insert(
            Number(2),
            Issue {
                title: "dup".into(),
                at: "2020-09-15T00:00:00Z".into(),
                state: "CLOSED".into(),
                reason: Some("DUPLICATE".into()),
                labels: vec![],
                who: Some(who("dupe")),
                unknown: Unknown::new(),
            },
        );
        let ledger = build(&Inputs {
            project: &project,
            repo: &repo,
            history: &history,
            activity: Some(&activity),
            now: 0,
        });
        let ids: Vec<&str> = ledger.world.cards.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "first",
                "jose-mu-ller",
                "early",
                "name-only",
                "reviewer",
                "second"
            ]
        );
        let reviewer = &ledger.world.cards[4];
        assert_eq!(
            (reviewer.reviews, reviewer.role),
            (1, Role::Kind(Kind::Review))
        );
        assert_eq!(ledger.details[4].acts[0].shipped, Shipped::In(1));
        assert_eq!(ledger.world.totals.reviews, 1);
        assert_eq!(ledger.world.totals.issues, 1);
    }

    #[test]
    fn titles_follow_the_work() {
        let s = Area::Service;
        assert_eq!(title(&[(s, 5)], [0, 0, 0]), Role::Area(s.index()));
        assert_eq!(title(&[(s, 1)], [3, 0, 0]), Role::Kind(Kind::Review));
        assert_eq!(title(&[(s, 1)], [1, 1, 0]), Role::Area(s.index()));
        assert_eq!(title(&[], [0, 2, 1]), Role::Kind(Kind::Issue));
        let spread = [
            (Area::Service, 7),
            (Area::Binding, 6),
            (Area::Core, 6),
            (Area::Docs, 5),
        ];
        assert_eq!(title(&spread, [0, 0, 0]), Role::Polymath);
        let narrow = [
            (Area::Service, 12),
            (Area::Binding, 6),
            (Area::Core, 1),
            (Area::Docs, 1),
        ];
        assert_eq!(title(&narrow, [0, 0, 0]), Role::Area(Area::Service.index()));
    }

    #[test]
    fn names_become_ids() {
        assert_eq!(slug("José Müller"), "jose-mu-ller");
        assert_eq!(slug("  Zhang San "), "zhang-san");
        assert_eq!(slug("张三"), "张三");
        assert!(card_id(&slug("!!!")).as_str().starts_with("anon-"));
        assert_eq!(norm("Xuan-Wo_"), "xuanwo");
        assert_eq!(encode_segment("a b"), "a%20b");
    }
}
