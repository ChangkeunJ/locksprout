use std::collections::{BTreeMap, HashMap, VecDeque};

use anyhow::{Result, anyhow, ensure};
use serde::{Deserialize, Serialize};

type Requirements = BTreeMap<String, String>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lock {
    lockfile_version: u32,
    packages: BTreeMap<String, Package>,
}

impl Lock {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        // Do not echo malformed values. Registry URLs and specs can contain credentials.
        let lock: Self = serde_json::from_slice(
            bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes),
        )
        .map_err(|e| {
            anyhow!(
                "expected npm lockfile v2 or v3 with a packages map (line {}, column {})",
                e.line(),
                e.column()
            )
        })?;
        ensure!(
            matches!(lock.lockfile_version, 2 | 3),
            "expected npm lockfileVersion 2 or 3"
        );
        ensure!(
            lock.packages.contains_key(""),
            "missing root package in packages map"
        );
        ensure!(
            lock.packages.len() <= 100_001,
            "more than 100,000 package records"
        );
        Ok(lock)
    }
}

#[derive(Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
struct PeerMeta {
    optional: bool,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Package {
    pub name: Option<String>,
    pub version: Option<String>,
    pub dev: bool,
    pub optional: bool,
    pub dev_optional: bool,
    pub has_install_script: bool,
    pub link: bool,
    pub resolved: Option<String>,
    pub integrity: Option<String>,
    dependencies: Requirements,
    optional_dependencies: Requirements,
    peer_dependencies: Requirements,
    peer_dependencies_meta: BTreeMap<String, PeerMeta>,
    dev_dependencies: Requirements,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Via {
    Dependency,
    Optional,
    Peer,
    OptionalPeer,
    Dev,
    Link,
}

pub type Edges<'a> = BTreeMap<&'a str, (Via, &'a str)>;

impl Package {
    // npm resolves overlapping declarations in this order. Only project and
    // local package manifests contribute development dependencies.
    fn edges(&self, local: bool) -> Edges<'_> {
        let mut map = Edges::new();
        for (name, spec) in &self.peer_dependencies {
            let optional = self
                .peer_dependencies_meta
                .get(name)
                .is_some_and(|m| m.optional);
            map.insert(
                name,
                (
                    if optional {
                        Via::OptionalPeer
                    } else {
                        Via::Peer
                    },
                    spec,
                ),
            );
        }
        for (via, deps) in [
            (Via::Dependency, &self.dependencies),
            (Via::Optional, &self.optional_dependencies),
            (Via::Dev, &self.dev_dependencies),
        ] {
            if via != Via::Dev || local {
                for (name, spec) in deps {
                    map.insert(name, (via, spec));
                }
            }
        }
        map
    }

    pub fn same_edges(&self, other: &Package, local: bool) -> bool {
        self.dependencies == other.dependencies
            && self.optional_dependencies == other.optional_dependencies
            && self.peer_dependencies == other.peer_dependencies
            && self.peer_dependencies_meta == other.peer_dependencies_meta
            && (!local || self.dev_dependencies == other.dev_dependencies)
    }
}

// Split at the last node_modules boundary so that @scope/name stays intact.
fn split(path: &str) -> Option<(&str, &str)> {
    path.rsplit_once("/node_modules/")
        .or_else(|| path.strip_prefix("node_modules/").map(|name| ("", name)))
}

#[derive(Clone, Copy)]
pub struct Node<'a> {
    pub alias: &'a str,
    pub raw: &'a Package,
    pub package: &'a Package,
    directory: &'a str,
}

#[derive(Debug, Serialize)]
pub struct Hop<'a> {
    pub name: &'a str,
    pub location: &'a str,
    pub version: Option<&'a str>,
    pub via: Via,
}

#[derive(Clone, Copy)]
struct Parent<'a> {
    source: Option<&'a str>,
    via: Via,
}

pub struct Graph<'a> {
    pub nodes: BTreeMap<&'a str, Node<'a>>,
    pub roots: Edges<'a>,
    parents: HashMap<&'a str, Parent<'a>>,
}

type Locations<'a> = HashMap<(&'a str, &'a str), &'a str>;

// Resolve the nearest installed copy, then walk outward to hoisted ancestors.
fn resolve<'a>(index: &Locations<'a>, mut dir: &str, name: &str) -> Option<&'a str> {
    loop {
        if let Some(&found) = index.get(&(dir, name)) {
            return Some(found);
        }
        if dir.is_empty() {
            return None;
        }
        dir = split(dir)
            .or_else(|| dir.rsplit_once('/'))
            .map_or("", |(parent, _)| parent);
    }
}

impl<'a> Graph<'a> {
    pub fn build(lock: &'a Lock) -> Result<Self> {
        let mut nodes = BTreeMap::new();
        let mut index = Locations::new();
        for (path, raw) in &lock.packages {
            let Some((dir, alias)) = split(path) else {
                continue;
            };
            ensure!(
                !alias.is_empty() && path.len() <= 4096 && path.matches('/').count() <= 256,
                "invalid or excessively deep install location"
            );
            let mut node = Node {
                alias,
                raw,
                package: raw,
                directory: path,
            };
            if raw.link
                && let Some(target) = raw.resolved.as_deref()
            {
                let target = target.strip_prefix("file:").unwrap_or(target);
                let target = target.strip_prefix("./").unwrap_or(target);
                if let Some((key, record)) = lock.packages.get_key_value(target)
                    && !key.is_empty()
                    && !record.link
                {
                    ensure!(
                        key.len() <= 4096 && key.matches('/').count() <= 256,
                        "link target too deep"
                    );
                    node.directory = key;
                    node.package = record;
                }
            }
            index.insert((dir, alias), path);
            nodes.insert(path.as_str(), node);
        }

        let roots = lock.packages[""].edges(true);
        let mut parents = HashMap::new();
        let mut queue = VecDeque::new();
        for (&name, &(via, _)) in &roots {
            if let Some(path) = resolve(&index, "", name) {
                parents.insert(path, Parent { source: None, via });
                queue.push_back(path);
            }
        }
        // npm can list workspace links without declaring them as root dependencies.
        for (&path, node) in &nodes {
            if node.raw.link
                && node.directory != path
                && split(path).is_some_and(|(dir, _)| dir.is_empty())
                && !parents.contains_key(path)
            {
                parents.insert(
                    path,
                    Parent {
                        source: None,
                        via: Via::Link,
                    },
                );
                queue.push_back(path);
            }
        }
        // First discovery in a FIFO traversal fixes one shortest explanation.
        // Each physical location is enqueued once, including in cyclic graphs.
        let mut visits = 0;
        while let Some(source) = queue.pop_front() {
            let node = nodes[source];
            let edges = node.package.edges(node.raw.link);
            visits += edges.len();
            ensure!(
                visits <= 2_000_000,
                "more than two million dependency references"
            );
            for (name, (via, _)) in edges {
                if let Some(path) = resolve(&index, node.directory, name)
                    && let std::collections::hash_map::Entry::Vacant(entry) = parents.entry(path)
                {
                    entry.insert(Parent {
                        source: Some(source),
                        via,
                    });
                    queue.push_back(path);
                }
            }
        }
        Ok(Self {
            nodes,
            roots,
            parents,
        })
    }

    // Never invent a path for a detached location. Bound the total expanded data.
    pub fn chain(&self, mut path: &'a str, budget: &mut usize) -> Result<Vec<Hop<'a>>> {
        let mut result = Vec::new();
        while let Some(parent) = self.parents.get(path) {
            let node = self.nodes[path];
            let version = node.package.version.as_deref();
            *budget = budget
                .checked_sub(80 + path.len() + node.alias.len() + version.map_or(0, str::len))
                .ok_or_else(|| {
                    anyhow!("dependency paths exceed 64 MiB, narrow the report with --why")
                })?;
            result.push(Hop {
                name: node.alias,
                location: path,
                version,
                via: parent.via,
            });
            let Some(source) = parent.source else {
                break;
            };
            path = source;
        }
        result.reverse();
        Ok(result)
    }
}
