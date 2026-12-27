use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};
use tempfile::tempdir;

fn cli() -> Command {
    Command::new(env!("CARGO_BIN_EXE_locksprout"))
}

fn lock(packages: Value) -> Value {
    json!({"lockfileVersion":3,"packages":packages})
}

fn empty() -> Value {
    lock(json!({"":{}}))
}

fn run(old: &Value, new: &Value, args: &[&str]) -> Output {
    let dir = tempdir().unwrap();
    let left = dir.path().join("old.json");
    let right = dir.path().join("new.json");
    fs::write(&left, old.to_string()).unwrap();
    fs::write(&right, new.to_string()).unwrap();
    let output = cli().arg(&left).arg(&right).args(args).output().unwrap();
    assert_eq!(fs::read_to_string(left).unwrap(), old.to_string());
    assert_eq!(fs::read_to_string(right).unwrap(), new.to_string());
    output
}

fn from_stdin(input: &str, args: &[&str]) -> Output {
    let mut c = cli()
        .arg("-")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    c.wait_with_output().unwrap()
}

fn parsed(out: Output, code: i32) -> Value {
    assert_eq!(out.status.code(), Some(code), "{out:?}");
    assert!(out.stderr.is_empty());
    serde_json::from_slice(&out.stdout).unwrap()
}

fn reject(out: Output) -> String {
    assert_eq!(out.status.code(), Some(2), "{out:?}");
    assert!(out.stdout.is_empty());
    String::from_utf8(out.stderr).unwrap()
}

fn entry<'a>(data: &'a Value, path: &str) -> &'a Value {
    data["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["location"] == path)
        .unwrap()
}

fn chain(data: &Value, path: &str) -> Vec<String> {
    entry(data, path)["chain"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["name"].as_str().unwrap().into())
        .collect()
}

#[test]
fn real_lock_report_matches_the_builtin_demo() {
    let v = parsed(
        cli().args(["--demo", "--format", "json"]).output().unwrap(),
        0,
    );
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/after.json");
    let input = include_str!("../examples/before.json");
    assert_eq!(
        v,
        parsed(
            from_stdin(input, &[path.to_str().unwrap(), "--format", "json"]),
            0
        )
    );
    assert_eq!(
        v["summary"],
        json!({
            "before":0,"after":64,"added":64,"changed":0,"removed":0,
            "scripts":2,"optional_added":53,"unexplained":0
        })
    );
    assert_eq!(
        v["direct"],
        json!([{"kind":"added","name":"vite","before":null,"after":"dev"}])
    );
    assert_eq!(
        chain(&v, "node_modules/@esbuild/linux-x64"),
        ["vite", "esbuild", "@esbuild/linux-x64"]
    );
    let e = entry(&v, "node_modules/@esbuild/linux-x64");
    assert_eq!(e["chain"][2]["via"], "optional");
    assert_eq!(e["chain"][1]["location"], "node_modules/esbuild");
    assert!(!v.to_string().contains("registry.npmjs.org"));
    assert!(!v.to_string().contains("sha512-"));
}

#[test]
fn prefers_the_nearest_copy_even_inside_a_scoped_package() {
    let mut data = lock(json!({
        "":{"dependencies":{"@a/b":"1","other":"2"}},
        "node_modules/@a/b":{"dependencies":{"dep":"2"}},
        "node_modules/@a/b/node_modules/dep":{"version":"2","dependencies":{"shared":"1"}},
        "node_modules/other":{"dependencies":{"dep":"1"}},
        "node_modules/dep":{"version":"1"},
        "node_modules/shared":{"version":"1"}
    }));
    data["lockfileVersion"] = 2.into();
    let v = parsed(run(&empty(), &data, &["--format", "json"]), 0);
    assert_eq!(
        chain(&v, "node_modules/@a/b/node_modules/dep"),
        ["@a/b", "dep"]
    );
    assert_eq!(chain(&v, "node_modules/dep"), ["other", "dep"]);
    assert_eq!(chain(&v, "node_modules/shared"), ["@a/b", "dep", "shared"]);
    let q = parsed(
        from_stdin(&data.to_string(), &["--why", "dep", "--format", "json"]),
        0,
    );
    assert_eq!(q["entries"].as_array().unwrap().len(), 2);
    assert_eq!(q["summary"]["added"], 0);
    assert_eq!(q["entries"][0]["kind"], "present");
    assert!(q["summary"]["before"].is_null());
}

#[test]
fn chooses_one_shortest_path_and_terminates_on_cycles() {
    let data = lock(json!({
        "":{"dependencies":{"a":"1","b":"1","z":"1"}},
        "node_modules/a":{"dependencies":{"b":"1","c":"1","d":"1"}},
        "node_modules/b":{"dependencies":{"d":"1"}},
        "node_modules/c":{"dependencies":{"e":"1","a":"1"}},
        "node_modules/d":{"dependencies":{"d":"1"}},
        "node_modules/z":{"dependencies":{"e":"1"}},
        "node_modules/e":{"dependencies":{"z":"1"}},
        "node_modules/unreachable":{"dependencies":{"unreachable":"1"}}
    }));
    let v = parsed(run(&empty(), &data, &["--format", "json"]), 0);
    assert_eq!(chain(&v, "node_modules/b"), ["b"]);
    assert_eq!(chain(&v, "node_modules/d"), ["a", "d"]);
    assert_eq!(chain(&v, "node_modules/e"), ["z", "e"]);
    assert!(chain(&v, "node_modules/unreachable").is_empty());
    assert_eq!(v["summary"]["unexplained"], 1);
}

#[test]
fn workspace_links_use_their_targets_and_local_development_edges() {
    let data = lock(json!({
        "":{"workspaces":["packages/*"]},
        "node_modules/@demo/web":{"link":true,"resolved":"packages/web"},
        "packages/web":{"name":"@demo/web","version":"1.2.3","devDependencies":{"ts":"5"},"dependencies":{"dep":"2"}},
        "packages/web/node_modules/dep":{"version":"2","devDependencies":{"ignored":"1"}},
        "node_modules/dep":{"version":"1"},
        "node_modules/ignored":{"version":"1"},
        "node_modules/ts":{"version":"5"}
    }));
    let v = parsed(run(&empty(), &data, &["--format", "json"]), 0);
    assert_eq!(v["summary"]["added"], 5);
    assert_eq!(v["summary"]["unexplained"], 2);
    let e = entry(&v, "node_modules/ts");
    assert_eq!(
        e["chain"][0],
        json!({"name":"@demo/web","location":"node_modules/@demo/web","version":"1.2.3","via":"link"})
    );
    assert_eq!(e["chain"][1]["via"], "dev");
    assert_eq!(
        chain(&v, "packages/web/node_modules/dep"),
        ["@demo/web", "dep"]
    );
    assert!(chain(&v, "node_modules/ignored").is_empty());
}

#[test]
fn detects_optional_peers_and_distinguishes_optional_from_dev_optional() {
    let data = lock(json!({
        "":{"dependencies":{"x":"*"}},
        "node_modules/x":{"optionalDependencies":{"f":"1"},"peerDependencies":{"p":"1","q":"2","absent":"1"},"peerDependenciesMeta":{"q":{"optional":true},"absent":{"optional":true}}},
        "node_modules/f":{"optional":true},
        "node_modules/p":{},
        "node_modules/q":{"devOptional":true}
    }));
    let v = parsed(run(&empty(), &data, &["--format", "json"]), 0);
    assert_eq!(entry(&v, "node_modules/p")["chain"][1]["via"], "peer");
    assert_eq!(
        entry(&v, "node_modules/q")["chain"][1]["via"],
        "optional_peer"
    );
    assert_eq!(entry(&v, "node_modules/q")["after"]["dev_optional"], true);
    assert_eq!(v["summary"]["optional_added"], 1);
    assert_eq!(v["summary"]["after"], 4);
}

#[test]
fn removals_keep_old_paths_and_dont_trigger_addition_policies() {
    let before = lock(json!({
        "":{"dependencies":{"a":"*"}},
        "node_modules/a":{"dependencies":{"b":"*"}},
        "node_modules/b":{"hasInstallScript":true}
    }));
    let v = parsed(
        run(
            &before,
            &empty(),
            &[
                "--max-added",
                "0",
                "--deny",
                "b",
                "--fail-on-scripts",
                "--format",
                "json",
            ],
        ),
        0,
    );
    assert_eq!(v["summary"]["removed"], 2);
    assert_eq!(v["summary"]["scripts"], 0);
    assert_eq!(chain(&v, "node_modules/b"), ["a", "b"]);
    assert_eq!(
        entry(&v, "node_modules/b")["before"]["install_script"],
        true
    );
    assert_eq!(v["direct"][0]["kind"], "removed");
}

#[test]
fn distinguishes_root_spec_changes_from_install_changes_without_exposing_specs() {
    let a = lock(json!({
        "":{"dependencies":{"x":"^1.0.0"}},
        "node_modules/x":{"version":"1.0.0","resolved":"https://example.invalid/artifact","integrity":"old-value"}
    }));
    let mut b = a.clone();
    b["packages"][""]["dependencies"]["x"] = "hidden-spec".into();
    let v = parsed(run(&a, &b, &["--format", "json"]), 0);
    assert_eq!(v["direct"][0]["kind"], "changed");
    assert_eq!(v["entries"], json!([]));
    b["packages"]["node_modules/x"]["resolved"] = "https://example.invalid/hidden-source".into();
    b["packages"]["node_modules/x"]["integrity"] = "hidden-integrity".into();
    let v = parsed(run(&a, &b, &["--format", "json"]), 0);
    assert_eq!(v["entries"][0]["fields"], json!(["source", "integrity"]));
    for f in ["json", "html", "text", "markdown"] {
        let o = run(&a, &b, &["--format", f]);
        assert!(o.status.success());
        let txt = String::from_utf8(o.stdout).unwrap();
        assert!(
            !txt.contains("hidden-")
                && !txt.contains("example.invalid")
                && !txt.contains("old-value")
        );
    }
}

#[test]
fn budgets_check_changed_script_markers_and_aliases() {
    let a = lock(json!({
        "":{"dependencies":{"alias":"npm:real@1"}},
        "node_modules/alias":{"name":"real","version":"1","hasInstallScript":true}
    }));
    let mut b = a.clone();
    b["packages"]["node_modules/alias"]["version"] = "2".into();
    let rules = [
        "--format",
        "json",
        "--fail-on-scripts",
        "--deny",
        "real",
        "--deny",
        "alias",
        "--deny",
        "alias",
        "--max-added",
        "0",
    ];
    let v = parsed(run(&a, &b, &rules), 1);
    assert_eq!(v["violations"].as_array().unwrap().len(), 3);
    assert_eq!(v["summary"]["changed"], 1);
    assert_eq!(v["entries"][0]["fields"], json!(["version"]));
    assert_eq!(parsed(run(&a, &a, &rules), 0)["entries"], json!([]));
    for name in ["alias", "real"] {
        let q = parsed(
            from_stdin(&b.to_string(), &["--why", name, "--format", "json"]),
            0,
        );
        assert_eq!(q["entries"][0]["alias"], "alias");
    }
    for (cutoff, code) in [("64", 0), ("63", 1)] {
        let out = cli()
            .args(["--demo", "--max-added", cutoff, "--format", "json"])
            .output()
            .unwrap();
        let v = parsed(out, code);
        assert_eq!(v["entries"].as_array().unwrap().len(), 64);
    }
}

#[test]
fn invalid_lockfiles_and_cli_misuse_are_rejected() {
    for s in [
        "not json",
        "{}",
        r#"{"lockfileVersion":1,"packages":{"":{}}}"#,
        r#"{"lockfileVersion":4,"packages":{"":{}}}"#,
        r#"{"lockfileVersion":3,"packages":{}}"#,
        r#"{"lockfileVersion":3,"packages":{"":{"dependencies":"nonpublic-spec"}}}"#,
    ] {
        let msg = reject(from_stdin(s, &["--why", "x"]));
        assert!(!msg.contains("nonpublic-spec"));
    }
    for args in [
        &["--demo", "--why", "no-such-entry"][..],
        &["--demo", "--why", "vite", "--fail-on-scripts"],
        &["--demo", "--why", "vite", "--max-added", "1"],
        &["-", "-"],
        &["-"],
        &["--demo", "x"],
        &["a", "b", "--why", "a"],
        &["file-absent", "file-absent"],
    ] {
        reject(cli().args(args).output().unwrap());
    }
}

#[test]
fn markdown_reports_metadata_only_changes_and_limits_long_tables() {
    let mut packages = json!({"":{}, "node_modules/r":{"integrity":"a"}});
    let old = lock(packages.clone());
    packages["node_modules/r"]["integrity"] = "b".into();
    let md = run(&old, &lock(packages.clone()), &["--format", "markdown"]);
    assert!(String::from_utf8(md.stdout).unwrap().contains("integrity"));
    for n in 0..101 {
        packages[format!("node_modules/pkg{n}")] = json!({"version":"1"});
    }
    let data = lock(packages);
    let md = run(&empty(), &data, &["--format", "markdown"]);
    assert!(
        String::from_utf8(md.stdout)
            .unwrap()
            .contains("Showing 100 of 102")
    );
    let full = parsed(run(&empty(), &data, &["--format", "json"]), 0);
    assert_eq!(full["entries"].as_array().unwrap().len(), 102);
}

#[test]
fn untrusted_names_cannot_break_report_boundaries() {
    let data = lock(json!({"":{"dependencies":{"x":"1"}},
        "node_modules/x":{"name":"</script><script>run()</script>\u{1b}\n|@test","version":"0.1.0"}
    }));
    for f in ["html", "markdown", "text", "json"] {
        let o = run(&empty(), &data, &["--format", f]);
        assert!(o.status.success());
        let body = String::from_utf8(o.stdout).unwrap();
        assert!(!body.contains('\u{1b}'));
        if f == "html" || f == "markdown" {
            assert!(!body.contains("<script>run()"));
        }
    }
}
