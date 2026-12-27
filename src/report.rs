use std::collections::BTreeSet;

use anyhow::{Result, ensure};
use serde::Serialize;

use crate::Options;
use crate::graph::{Graph, Hop, Lock, Node, Via};

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Added,
    Changed,
    Removed,
    Present,
}

#[derive(Serialize)]
pub struct Direct<'a> {
    pub name: &'a str,
    pub kind: Kind,
    pub before: Option<Via>,
    pub after: Option<Via>,
}

#[derive(Serialize, Clone, Copy)]
pub struct State<'a> {
    pub name: &'a str,
    pub version: Option<&'a str>,
    pub dev: bool,
    pub optional: bool,
    pub dev_optional: bool,
    pub install_script: bool,
    pub link: bool,
}

impl<'a> State<'a> {
    fn from(n: Node<'a>) -> Self {
        Self {
            name: n.package.name.as_deref().unwrap_or(n.alias),
            version: n.package.version.as_deref(),
            dev: n.raw.dev,
            optional: n.raw.optional,
            dev_optional: n.raw.dev_optional,
            install_script: n.package.has_install_script || n.raw.has_install_script,
            link: n.raw.link,
        }
    }
}

#[derive(Serialize)]
pub struct Change<'a> {
    pub kind: Kind,
    pub location: &'a str,
    pub alias: &'a str,
    pub before: Option<State<'a>>,
    pub after: Option<State<'a>>,
    pub fields: Vec<&'static str>,
    pub chain: Vec<Hop<'a>>,
}

impl Change<'_> {
    pub fn script(&self) -> bool {
        self.after.is_some_and(|s| s.install_script)
    }
}

#[derive(Default, Serialize)]
pub struct Summary {
    pub before: Option<usize>,
    pub after: usize,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub optional_added: usize,
    pub scripts: usize,
    pub unexplained: usize,
}

#[derive(Serialize)]
pub struct Report<'a> {
    pub version: u8,
    pub query: Option<String>,
    pub summary: Summary,
    pub direct: Vec<Direct<'a>>,
    pub entries: Vec<Change<'a>>,
    pub violations: Vec<String>,
}

fn fields(old: Node<'_>, new: Node<'_>) -> Vec<&'static str> {
    let a = State::from(old);
    let b = State::from(new);
    [
        ("name", a.name != b.name),
        ("version", a.version != b.version),
        (
            "source",
            old.raw.resolved != new.raw.resolved || old.package.resolved != new.package.resolved,
        ),
        ("integrity", old.package.integrity != new.package.integrity),
        ("dev", a.dev != b.dev),
        ("optional", a.optional != b.optional),
        ("dev_optional", a.dev_optional != b.dev_optional),
        ("install_script", a.install_script != b.install_script),
        ("link", a.link != b.link),
        (
            "dependencies",
            !old.package.same_edges(new.package, a.link || b.link),
        ),
    ]
    .into_iter()
    .filter_map(|(key, changed)| changed.then_some(key))
    .collect()
}

fn direct<'a>(old: &Graph<'a>, new: &Graph<'a>) -> Vec<Direct<'a>> {
    let mut changes = Vec::new();
    for name in old
        .roots
        .keys()
        .chain(new.roots.keys())
        .copied()
        .collect::<BTreeSet<_>>()
    {
        let from = old.roots.get(name);
        let to = new.roots.get(name);
        let kind = match (from, to) {
            (None, Some(_)) => Kind::Added,
            (Some(_), None) => Kind::Removed,
            _ if from != to => Kind::Changed,
            _ => continue,
        };
        changes.push(Direct {
            name,
            kind,
            before: from.map(|v| v.0),
            after: to.map(|v| v.0),
        });
    }
    changes
}

// Match by logical install location, not package name. A hoist can move a copy,
// so a removal and an addition remain visible rather than guessing a rename.
pub fn analyze<'a>(old: Option<&'a Lock>, new: &'a Lock, opts: &Options) -> Result<Report<'a>> {
    let before = old.map(Graph::build).transpose()?;
    let after = Graph::build(new)?;
    let mut locations: BTreeSet<_> = after.nodes.keys().copied().collect();
    let mut summary = Summary {
        after: locations.len(),
        ..Default::default()
    };
    let mut roots = Vec::new();
    if let Some(ref a) = before {
        summary.before = Some(a.nodes.len());
        locations.extend(a.nodes.keys().copied());
        roots = direct(a, &after);
    }
    let mut entries = Vec::new();
    let mut denied = BTreeSet::new();
    let deny: BTreeSet<_> = opts.deny.iter().map(String::as_str).collect();
    let mut budget = 64 * 1024 * 1024;
    for location in locations {
        let a = before.as_ref().and_then(|g| g.nodes.get(location)).copied();
        let b = after.nodes.get(location).copied();
        let alias = b.or(a).unwrap().alias;
        let left = a.map(State::from);
        let right = b.map(State::from);
        let mut changes = Vec::new();
        let kind = match (a, b) {
            (_, Some(_)) if opts.why.is_some() => {
                let query = opts.why.as_deref().unwrap();
                if alias != query && right.unwrap().name != query {
                    continue;
                }
                Kind::Present
            }
            (Some(x), Some(y)) => {
                changes = fields(x, y);
                if changes.is_empty() {
                    continue;
                }
                summary.changed += 1;
                Kind::Changed
            }
            (None, Some(_)) => {
                summary.added += 1;
                summary.optional_added += usize::from(right.unwrap().optional);
                Kind::Added
            }
            (Some(_), None) => {
                summary.removed += 1;
                Kind::Removed
            }
            (None, None) => unreachable!(),
        };
        let graph = if b.is_some() {
            &after
        } else {
            before.as_ref().unwrap()
        };
        let chain = graph.chain(location, &mut budget)?;
        summary.unexplained += usize::from(chain.is_empty());
        if let Some(state) = right {
            summary.scripts += usize::from(state.install_script);
            for name in [alias, state.name] {
                if deny.contains(name) {
                    denied.insert(name);
                }
            }
        }
        entries.push(Change {
            kind,
            location,
            alias,
            before: left,
            after: right,
            fields: changes,
            chain,
        });
    }
    ensure!(
        opts.why.is_none() || !entries.is_empty(),
        "no matching install locations in the lockfile"
    );
    entries.sort_unstable_by_key(|c| {
        (
            c.kind,
            !c.script(),
            c.after.or(c.before).unwrap().optional,
            c.alias,
            c.location,
        )
    });

    let mut violations = Vec::new();
    if let Some(n) = opts.max_added
        && summary.added > n
    {
        violations.push(format!(
            "{} added locations exceed the limit of {n}",
            summary.added
        ));
    }
    if opts.fail_on_scripts && summary.scripts > 0 {
        violations.push(format!(
            "Install script markers at {} added or changed locations",
            summary.scripts
        ));
    }
    for name in denied {
        violations.push(format!("Blocked package {name} was added or changed"));
    }
    Ok(Report {
        version: 1,
        query: opts.why.clone(),
        summary,
        direct: roots,
        entries,
        violations,
    })
}
