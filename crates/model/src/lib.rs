//! The data the site builder writes and the browser reads.
//!
//! [`World`] is everything the 3D world needs: every card (without its full
//! changelog), the project's releases, the totals and the labels. [`Detail`]
//! is one person's full changelog and their other contributions, fetched when
//! their card is opened.
//!
//! Both are encoded with postcard. The builder and the browser code are built
//! from the same commit and the files are fetched by content hash, so the
//! encoding is strict: [`FORMAT`] changes whenever these types do.

pub mod display;
mod id;

use serde::{Deserialize, Serialize};

pub use id::{CardId, CardIdError};

/// Why encoding failed (it does not, short of running out of memory).
pub type EncodeError = postcard::Error;

/// Bumped on every change to the types in this crate.
pub const FORMAT: u32 = 2;

/// The card is drawn on a 1000 × 631 unit face (a credit card's proportions).
pub const CARD_W: f32 = 1000.0;
/// See [`CARD_W`].
pub const CARD_H: f32 = 631.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct World {
    pub format: u32,
    pub site: Site,
    pub releases: Vec<Release>,
    pub totals: Totals,
    /// In number order: `cards[i].no` grows with `i`, with gaps where someone
    /// asked to be left out.
    pub cards: Vec<Card>,
}

/// What the browser needs to know about the project and the site.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Site {
    pub name: String,
    pub short: String,
    pub github: String,
    pub website: String,
    /// Where to ask for a card to be taken down.
    pub removal: String,
    /// Shown as part of the project's own website (logo, navigation), or as
    /// an unofficial community page.
    pub official: bool,
    /// The parts of the project a change can land in, in display order;
    /// [`Line::area`] and [`Role::Area`] index into this.
    pub areas: Vec<Facet>,
    /// The contributions that are not code, in the order of [`Kind`].
    pub kinds: Vec<Facet>,
    pub polymath: Facet,
}

/// One way of contributing: its label ("Services"), the title it earns
/// ("Storage Cartographer") and its colour on the cards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Facet {
    pub key: String,
    pub label: String,
    pub role: String,
    pub color: [u8; 3],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub tag: String,
    /// Unix seconds.
    pub at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Totals {
    pub people: u32,
    pub commits: u32,
    pub reviews: u32,
    pub issues: u32,
    pub discussions: u32,
    pub releases: u32,
    /// The first release, unix seconds.
    pub first: i64,
    /// The latest contribution of anyone's, unix seconds.
    pub last: i64,
    /// When the data was built, unix seconds.
    pub built: i64,
}

/// Which release a change shipped in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Shipped {
    /// An index into [`World::releases`].
    In(u16),
    /// On the default branch, not released yet.
    Next,
    /// Not on the default branch (a review of a change merged elsewhere).
    Nowhere,
}

/// What a card is titled by: where their changes landed, or, when most of
/// what they did was not code, what that mostly was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Role {
    /// An index into [`Site::areas`].
    Area(u8),
    Polymath,
    Kind(Kind),
}

/// The contributions that are not commits, as cards count them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Kind {
    Review,
    Issue,
    Discussion,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Review, Kind::Issue, Kind::Discussion];

    /// The position in [`Site::kinds`].
    pub fn index(self) -> usize {
        match self {
            Kind::Review => 0,
            Kind::Issue => 1,
            Kind::Discussion => 2,
        }
    }
}

/// One contribution that is not a commit, as listed under a card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActKind {
    /// A review of someone else's merged pull request.
    Review,
    /// An issue opened (not a duplicate, invalid or spam).
    Issue,
    /// A discussion started.
    Discussion,
    /// An accepted answer to someone else's discussion.
    Answer,
}

impl ActKind {
    /// How the card counts it: an answer counts as a discussion.
    pub fn kind(self) -> Kind {
        match self {
            ActKind::Review => Kind::Review,
            ActKind::Issue => Kind::Issue,
            ActKind::Discussion | ActKind::Answer => Kind::Discussion,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub id: CardId,
    /// Their GitHub login, or the name they commit under when they have no
    /// account GitHub knows of.
    pub login: String,
    pub github: bool,
    pub name: String,
    /// The order they arrived in, from 1; never reused.
    pub no: u32,
    pub role: Role,
    pub commits: u32,
    pub reviews: u32,
    pub issues: u32,
    pub discussions: u32,
    /// Their first contribution of any kind, unix seconds.
    pub since: i64,
    /// The release their first commit shipped in; `None` with no commits.
    pub since_release: Option<Shipped>,
    /// Their latest contribution of any kind, unix seconds.
    pub last: i64,
    /// Indices into [`World::releases`] of every release they are credited
    /// in, ascending.
    pub releases: Vec<u16>,
    /// Changes per area ([`Site::areas`] index), most first.
    pub areas: Vec<(u8, u32)>,
    /// The places in the code they changed most ("s3", "python"), most
    /// first, at most [`PLACES`].
    pub places: Vec<(String, u32)>,
    pub avatar: Option<Avatar>,
    /// Their latest changes, newest first, at most [`LATEST`].
    pub latest: Vec<Line>,
    /// Their latest other contributions, newest first, at most [`LATEST`];
    /// shown when they have no commits.
    pub latest_acts: Vec<Act>,
}

/// How many places a card keeps.
pub const PLACES: usize = 6;
/// How many recent changes a card carries without its detail.
pub const LATEST: usize = 4;

impl Card {
    /// Everything they did, counted.
    pub fn total(&self) -> u32 {
        self.commits + self.reviews + self.issues + self.discussions
    }
}

/// Their picture: a file of its own (`avatars/<file>`) and a tile in the
/// shared atlas (`avatars/atlas.jpg`, [`ATLAS_TILE`] pixels square,
/// [`ATLAS_COLUMNS`] to a row).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Avatar {
    pub file: String,
    pub tile: u32,
}

/// The side of an avatar in the atlas, in pixels.
pub const ATLAS_TILE: u32 = 64;
/// Avatars to a row in the atlas.
pub const ATLAS_COLUMNS: u32 = 32;
/// The side of a picture served on its own, in pixels.
pub const AVATAR_SIZE: u32 = 192;

/// A change someone landed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    pub shipped: Shipped,
    /// The conventional-commit scope ("services/s3"), or empty.
    pub scope: String,
    /// The place in the code it counts towards in [`Card::places`] ("s3"),
    /// or empty: a change is counted in one place only.
    pub place: String,
    /// The conventional-commit type ("feat"), or empty.
    pub kind: String,
    pub subject: String,
    pub pr: Option<u32>,
    /// An index into [`Site::areas`].
    pub area: u8,
    pub breaking: bool,
    /// The commit, abbreviated to ten hex digits.
    pub hash: String,
    /// Unix seconds.
    pub at: i64,
}

/// A contribution that is not a commit.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Act {
    pub kind: ActKind,
    /// The pull request, issue or discussion number.
    pub number: u32,
    pub title: String,
    /// Unix seconds.
    pub at: i64,
    /// For a review, where the change it reviewed shipped.
    pub shipped: Shipped,
}

/// One person's full record, fetched when their card is opened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Detail {
    pub format: u32,
    pub id: CardId,
    /// Every change, newest first.
    pub lines: Vec<Line>,
    /// Every other contribution, newest first.
    pub acts: Vec<Act>,
}

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error("the data is format {found}, this code reads format {FORMAT}")]
    Format { found: u32 },
    #[error("the data does not decode")]
    Postcard(#[from] postcard::Error),
}

impl World {
    pub fn encode(&self) -> Result<Vec<u8>, postcard::Error> {
        postcard::to_allocvec(self)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        check_format(bytes)?;
        Ok(postcard::from_bytes(bytes)?)
    }

    /// The facet a role names.
    pub fn facet(&self, role: Role) -> Option<&Facet> {
        match role {
            Role::Area(i) => self.site.areas.get(usize::from(i)),
            Role::Polymath => Some(&self.site.polymath),
            Role::Kind(k) => self.site.kinds.get(k.index()),
        }
    }

    /// "v0.53.2", "next" or "" for where a change shipped.
    pub fn shipped_label(&self, shipped: Shipped) -> &str {
        match shipped {
            Shipped::In(i) => self
                .releases
                .get(usize::from(i))
                .map_or("", |r| r.tag.as_str()),
            Shipped::Next => "next",
            Shipped::Nowhere => "",
        }
    }
}

impl Detail {
    pub fn encode(&self) -> Result<Vec<u8>, postcard::Error> {
        postcard::to_allocvec(self)
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, DecodeError> {
        check_format(bytes)?;
        Ok(postcard::from_bytes(bytes)?)
    }
}

/// Both files start with their format, a postcard varint.
fn check_format(bytes: &[u8]) -> Result<(), DecodeError> {
    let (found, _) = postcard::take_from_bytes::<u32>(bytes)?;
    if found == FORMAT {
        Ok(())
    } else {
        Err(DecodeError::Format { found })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn site() -> Site {
        let facet = |key: &str| Facet {
            key: key.into(),
            label: key.into(),
            role: key.into(),
            color: [1, 2, 3],
        };
        Site {
            name: "Apache OpenDAL".into(),
            short: "OpenDAL".into(),
            github: "https://github.com/apache/opendal".into(),
            website: "https://opendal.apache.org".into(),
            removal: "https://example.invalid/remove".into(),
            official: false,
            areas: vec![facet("service"), facet("core")],
            kinds: vec![facet("review"), facet("issue"), facet("discussion")],
            polymath: facet("polymath"),
        }
    }

    #[test]
    fn world_round_trips() {
        let line = Line {
            shipped: Shipped::In(0),
            scope: "services/s3".into(),
            place: "s3".into(),
            kind: "feat".into(),
            subject: "support conditional writes".into(),
            pr: Some(42),
            area: 0,
            breaking: false,
            hash: "0123456789".into(),
            at: 1_700_000_000,
        };
        let world = World {
            format: FORMAT,
            site: site(),
            releases: vec![Release {
                tag: "v0.1.0".into(),
                at: 1_650_000_000,
            }],
            totals: Totals {
                people: 1,
                commits: 1,
                ..Totals::default()
            },
            cards: vec![Card {
                id: CardId::new("xuanwo").expect("a login is a valid id"),
                login: "Xuanwo".into(),
                github: true,
                name: "Xuanwo".into(),
                no: 1,
                role: Role::Polymath,
                commits: 1,
                reviews: 0,
                issues: 0,
                discussions: 0,
                since: 1_650_000_000,
                since_release: Some(Shipped::In(0)),
                last: 1_700_000_000,
                releases: vec![0],
                areas: vec![(0, 1)],
                places: vec![("s3".into(), 1)],
                avatar: Some(Avatar {
                    file: "xuanwo.jpg".into(),
                    tile: 0,
                }),
                latest: vec![line],
                latest_acts: vec![],
            }],
        };
        let bytes = world.encode().expect("encodes");
        assert_eq!(World::decode(&bytes).expect("decodes"), world);
        assert_eq!(
            world.facet(Role::Area(1)).map(|f| f.key.as_str()),
            Some("core")
        );
        assert_eq!(world.shipped_label(Shipped::In(0)), "v0.1.0");
    }

    #[test]
    fn other_formats_are_refused() {
        let bytes = postcard::to_allocvec(&(FORMAT + 1, 0u8)).expect("encodes");
        assert!(
            matches!(World::decode(&bytes), Err(DecodeError::Format { found }) if found == FORMAT + 1)
        );
    }
}
