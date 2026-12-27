use std::fmt::Write;

use crate::graph::Via;
use crate::report::{Change, Kind, Report, State};

pub fn safe(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_control() || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}') {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

fn code(s: &str) -> String {
    let mut out = String::from("<code>");
    for c in safe(s).chars() {
        if c.is_ascii_punctuation() && !matches!(c, '-' | '_' | '.') {
            write!(out, "&#{};", u32::from(c)).unwrap();
        } else {
            out.push(c);
        }
    }
    out.push_str("</code>");
    out
}

fn mark(k: Kind) -> &'static str {
    match k {
        Kind::Added => "+",
        Kind::Removed => "-",
        Kind::Changed => "~",
        Kind::Present => "=",
    }
}

fn via(k: Via) -> &'static str {
    match k {
        Via::Dev => "dev",
        Via::OptionalPeer => "optional peer",
        Via::Peer => "peer",
        Via::Dependency => "dependency",
        Via::Optional => "optional",
        Via::Link => "local link",
    }
}

fn label(alias: &str, state: State<'_>) -> String {
    let name = if alias == state.name {
        alias.to_string()
    } else {
        format!("{alias} ({})", state.name)
    };
    match state.version {
        Some(v) => format!("{name}@{v}"),
        None => name,
    }
}

fn describe(e: &Change<'_>) -> String {
    let state = e.after.or(e.before).unwrap();
    let mut s = label(e.alias, state);
    if let (Some(old), Some(new)) = (e.before, e.after)
        && (old.version != new.version || old.name != new.name)
    {
        s = format!("{} → {s}", label(e.alias, old));
    }
    for (active, tag) in [
        (state.install_script, "install script"),
        (state.optional, "optional"),
        (state.dev, "dev"),
        (state.dev_optional, "devOptional"),
        (state.link, "link"),
    ] {
        if active {
            write!(s, " [{tag}]").unwrap();
        }
    }
    s
}

fn path(e: &Change<'_>) -> String {
    if e.chain.is_empty() {
        return "No path from a known root".into();
    }
    let mut s = "root".to_string();
    for hop in &e.chain {
        write!(s, " → {} ({})", hop.name, via(hop.via)).unwrap();
    }
    s
}

fn quantity(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

fn summary(r: &Report) -> String {
    let s = &r.summary;
    if let Some(name) = &r.query {
        format!(
            "{} · {} · {}",
            safe(name),
            quantity(r.entries.len(), "matching location"),
            quantity(s.scripts, "script marker")
        )
    } else {
        format!(
            "{} → {} · +{} added · {} changed · −{} removed\n{} · {} · {} unexplained",
            s.before.unwrap_or_default(),
            quantity(s.after, "location"),
            s.added,
            s.changed,
            s.removed,
            quantity(s.optional_added, "optional addition"),
            quantity(s.scripts, "install script marker"),
            s.unexplained
        )
    }
}

pub fn text(r: &Report) -> String {
    let mut out = String::from("locksprout  /  npm lockfile\n\n");
    for line in summary(r).lines() {
        writeln!(out, "{}", safe(line)).unwrap();
    }
    for msg in &r.violations {
        writeln!(out, "FAIL  {}", safe(msg)).unwrap();
    }
    if !r.direct.is_empty() {
        out.push_str("\nDirect requirements\n");
        for root in &r.direct {
            writeln!(
                out,
                "  {} {} ({})",
                mark(root.kind),
                safe(root.name),
                via(root.after.or(root.before).unwrap())
            )
            .unwrap();
        }
    }
    if r.entries.is_empty() {
        out.push_str("\nNo installation locations changed.\n");
    }
    for e in &r.entries {
        writeln!(out, "\n{} {}", mark(e.kind), safe(&describe(e))).unwrap();
        writeln!(out, "  {}", safe(&path(e))).unwrap();
        writeln!(out, "  {}", safe(e.location)).unwrap();
        if !e.fields.is_empty() {
            writeln!(out, "  Changed fields · {}", e.fields.join(", ")).unwrap();
        }
    }
    out
}

pub fn markdown(r: &Report) -> String {
    let mut out = String::from("### locksprout · npm lockfile\n\n");
    for line in summary(r).lines() {
        writeln!(out, "{}\n", code(line)).unwrap();
    }
    for msg in &r.violations {
        writeln!(out, "> **FAIL** {}\n", code(msg)).unwrap();
    }
    if !r.direct.is_empty() {
        out.push_str("**Direct requirements**\n\n");
        for d in r.direct.iter().take(50) {
            writeln!(out, "- {:?} {}", d.kind, code(d.name)).unwrap();
        }
        if r.direct.len() > 50 {
            writeln!(out, "- {} more", r.direct.len() - 50).unwrap();
        }
        out.push('\n');
    }
    if !r.entries.is_empty() {
        out.push_str(
            "| Change | Package | Dependency path | Location |\n| --- | --- | --- | --- |\n",
        );
        for e in r.entries.iter().take(100) {
            let detail = if e.fields.is_empty() {
                String::new()
            } else {
                format!("<br>{}", code(&e.fields.join(", ")))
            };
            writeln!(
                out,
                "| {:?}{} | {} | {} | {} |",
                e.kind,
                detail,
                code(&describe(e)),
                code(&path(e)),
                code(e.location)
            )
            .unwrap();
        }
        if r.entries.len() > 100 {
            writeln!(
                out,
                "\nShowing 100 of {} entries. See the full JSON or HTML report.",
                r.entries.len()
            )
            .unwrap();
        }
    }
    out
}

pub fn html(r: &Report) -> anyhow::Result<String> {
    let json = serde_json::to_string(r)?.replace('<', "\\u003c");
    Ok(include_str!("review.html").replacen("__LOCK__", &json, 1))
}
