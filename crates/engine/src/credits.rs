//! Who made BoxCraft: every contributor by GitHub username, with a display or real name only when that
//! person chose one, and the AI models named in `Co-Authored-By` trailers. The build script bakes the
//! tables in from `contributors/contributors.json` and `contributors/people.toml`. Nothing is read
//! from disk or the network at run time.
use std::cmp::Ordering;

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Contributor {
    pub login: &'static str,
    pub display_name: Option<&'static str>,
    pub real_name: Option<&'static str>,
    pub prs: u64,
    pub commits: u64,
    pub lines_added: u64,
    pub lines_deleted: u64,
    pub binary_added: u64,
    pub binary_deleted: u64,
    /// ISO 8601 UTC. Empty for someone credited only through a merged pull request.
    pub first_commit: &'static str,
    pub last_commit: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Model {
    pub company: &'static str,
    pub model: &'static str,
    pub version: &'static str,
    pub commits: u64,
    pub lines_added: u64,
    pub lines_deleted: u64,
}

include!(concat!(env!("OUT_DIR"), "/credits.rs"));

/// Everything built into this copy, as the CLI prints it.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Credits {
    pub commits: u64,
    pub contributors: &'static [Contributor],
    pub models: &'static [Model],
}

pub fn credits() -> Credits {
    Credits { commits: TOTAL_COMMITS, contributors: CONTRIBUTORS, models: MODELS }
}

/// Which name to show. A display or real name that was not given falls back to the `@username`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NameMode {
    #[default]
    Username,
    DisplayName,
    RealName,
}

impl NameMode {
    pub const ALL: [Self; 3] = [Self::Username, Self::DisplayName, Self::RealName];

    pub fn label(self) -> &'static str {
        match self {
            Self::Username => "Username",
            Self::DisplayName => "Display name",
            Self::RealName => "Real name",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SortKey {
    Name,
    Prs,
    Commits,
    LinesAdded,
    LinesDeleted,
    #[default]
    FirstCommit,
    LastCommit,
}

impl SortKey {
    pub const ALL: [Self; 7] = [
        Self::Name,
        Self::Prs,
        Self::Commits,
        Self::LinesAdded,
        Self::LinesDeleted,
        Self::FirstCommit,
        Self::LastCommit,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Prs => "Merged PRs",
            Self::Commits => "Commits",
            Self::LinesAdded => "Lines added",
            Self::LinesDeleted => "Lines deleted",
            Self::FirstCommit => "First commit",
            Self::LastCommit => "Last commit",
        }
    }

    /// Names and dates read naturally from A or the oldest. Counts read from the largest.
    pub fn default_ascending(self) -> bool {
        matches!(self, Self::Name | Self::FirstCommit | Self::LastCommit)
    }
}

impl Contributor {
    pub fn name(&self, mode: NameMode) -> String {
        let chosen = match mode {
            NameMode::Username => None,
            NameMode::DisplayName => self.display_name,
            NameMode::RealName => self.real_name,
        };
        chosen.map_or_else(|| format!("@{}", self.login), str::to_owned)
    }

    pub fn profile_url(&self) -> String {
        format!("https://github.com/{}", self.login)
    }

    /// One line with everything known about this person.
    pub fn summary(&self) -> String {
        format!(
            "@{}: {} merged PRs, {} commits, +{} and −{} lines, {} to {}",
            self.login,
            grouped(self.prs),
            grouped(self.commits),
            grouped(self.lines_added),
            grouped(self.lines_deleted),
            day(self.first_commit),
            day(self.last_commit),
        )
    }
}

impl Model {
    /// The share of all commits this model is credited on, in whole percent.
    pub fn share(&self, total_commits: u64) -> u64 {
        (self.commits * 100).checked_div(total_commits.max(self.commits)).unwrap_or(0)
    }
}

fn compare(a: &Contributor, b: &Contributor, mode: NameMode, key: SortKey) -> Ordering {
    // Alphabetical order ignores case and the `@` of a username.
    let name = |c: &Contributor| c.name(mode).trim_start_matches('@').to_lowercase();
    // Someone with no commit date sorts after everyone who has one.
    let dated = |date: &'static str| (date.is_empty(), date);
    match key {
        SortKey::Name => name(a).cmp(&name(b)),
        SortKey::Prs => a.prs.cmp(&b.prs),
        SortKey::Commits => a.commits.cmp(&b.commits),
        SortKey::LinesAdded => a.lines_added.cmp(&b.lines_added),
        SortKey::LinesDeleted => a.lines_deleted.cmp(&b.lines_deleted),
        SortKey::FirstCommit => dated(a.first_commit).cmp(&dated(b.first_commit)),
        SortKey::LastCommit => dated(a.last_commit).cmp(&dated(b.last_commit)),
    }
}

/// Contributors in display order. Ties fall back to the name and then the username, so the order is stable.
pub fn sorted(list: &[Contributor], mode: NameMode, key: SortKey, ascending: bool) -> Vec<&Contributor> {
    let mut sorted: Vec<&Contributor> = list.iter().collect();
    sorted.sort_by(|a, b| {
        let order = compare(a, b, mode, key);
        let order = if ascending { order } else { order.reverse() };
        order.then_with(|| compare(a, b, mode, SortKey::Name)).then_with(|| a.login.cmp(b.login))
    });
    sorted
}

/// A count with thousands separators.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// The date of an ISO 8601 time, or a dash when there is none.
pub fn day(iso: &str) -> &str {
    if iso.is_empty() { "–" } else { iso.get(..10).unwrap_or(iso) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(
        login: &'static str,
        display_name: Option<&'static str>,
        real_name: Option<&'static str>,
        commits: u64,
        first_commit: &'static str,
    ) -> Contributor {
        Contributor {
            login,
            display_name,
            real_name,
            prs: 0,
            commits,
            lines_added: 0,
            lines_deleted: 0,
            binary_added: 0,
            binary_deleted: 0,
            first_commit,
            last_commit: first_commit,
        }
    }

    fn people() -> [Contributor; 4] {
        [
            person("zed", None, None, 5, "2026-01-02T00:00:00Z"),
            person("Bob", Some("Ann"), None, 10, "2026-01-01T00:00:00Z"),
            person("alice", None, None, 7, ""),
            person("carol", None, Some("Dana"), 1, "2026-01-03T00:00:00Z"),
        ]
    }

    fn logins(list: &[&Contributor]) -> Vec<&'static str> {
        list.iter().map(|c| c.login).collect()
    }

    #[test]
    fn a_name_that_was_not_given_falls_back_to_the_username() {
        let bob = person("bob", Some("Bobby"), None, 1, "");
        assert_eq!(bob.name(NameMode::Username), "@bob");
        assert_eq!(bob.name(NameMode::DisplayName), "Bobby");
        assert_eq!(bob.name(NameMode::RealName), "@bob");
        assert_eq!(bob.profile_url(), "https://github.com/bob");
    }

    #[test]
    fn names_sort_without_case_or_the_at_sign_and_undated_people_come_last() {
        let all = people();
        assert_eq!(logins(&sorted(&all, NameMode::Username, SortKey::Name, true)), ["alice", "Bob", "carol", "zed"]);
        // "Ann" and "Dana" sort among the usernames.
        assert_eq!(logins(&sorted(&all, NameMode::DisplayName, SortKey::Name, true)), ["alice", "Bob", "carol", "zed"]);
        assert_eq!(logins(&sorted(&all, NameMode::RealName, SortKey::Name, false)), ["zed", "carol", "Bob", "alice"]);
        assert_eq!(
            logins(&sorted(&all, NameMode::Username, SortKey::FirstCommit, true)),
            ["Bob", "zed", "carol", "alice"]
        );
        assert_eq!(
            logins(&sorted(&all, NameMode::Username, SortKey::Commits, false)),
            ["Bob", "alice", "zed", "carol"]
        );
    }

    #[test]
    fn counts_dates_and_shares_are_formatted() {
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(grouped(12), "12");
        assert_eq!(day("2026-10-07T18:45:23Z"), "2026-10-07");
        assert_eq!(day(""), "–");
        let model = Model { company: "A", model: "B", version: "1", commits: 5, lines_added: 0, lines_deleted: 0 };
        assert_eq!(model.share(20), 25);
        assert_eq!(model.share(0), 100);
        assert_eq!(Model { commits: 0, ..model }.share(0), 0);
    }

    #[test]
    fn the_built_in_tables_credit_people_and_never_an_agent_account() {
        assert!(!CONTRIBUTORS.is_empty(), "contributors/contributors.json was not built in");
        assert!(TOTAL_COMMITS >= CONTRIBUTORS.iter().map(|c| c.commits).max().unwrap_or(0));
        for c in CONTRIBUTORS {
            assert!(!c.login.is_empty() && !c.login.ends_with("[bot]"), "{}", c.login);
            // A name is shown only from that person's own verified entry, and none is committed yet.
            assert!(c.summary().starts_with(&format!("@{}", c.login)));
        }
        assert_eq!(credits().contributors.len(), CONTRIBUTORS.len());
    }
}
