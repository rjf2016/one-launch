use anyhow::Result;

use super::manifests::entries;
use crate::workspace::{self, Member, Workspace};

// In two halves, so that this file does not name it.
const SETTER: &str = concat!("disable", "_verification");
const THE_CHANNEL: &str = "crates/ol-net/src/riot.rs";
const CLIENT: &str = "ureq";
const NET: &str = "crates/ol-net";

pub fn check(workspace: &Workspace) -> Result<Vec<String>> {
    let files = workspace::files()?;
    let mut problems = Vec::new();
    for file in &files {
        let path = workspace::root().join(file);
        if file.ends_with(".rs") && path.exists() {
            problems.extend(unchecked(file, &workspace::read(file)?));
        } else if (file == "Cargo.toml" || file.ends_with("/Cargo.toml")) && path.exists() {
            problems.extend(client_dependency(file, &workspace::read(file)?));
        }
    }
    problems.extend(resolved(&workspace.members));
    Ok(problems)
}

// A read of the setting, `name()`, is no setting of it.
fn unchecked(path: &str, source: &str) -> Vec<String> {
    if path == THE_CHANNEL {
        return Vec::new();
    }
    let mut problems = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let sets = line.match_indices(SETTER).any(|(at, _)| {
            let after = line[at + SETTER.len()..].trim_start();
            !after
                .strip_prefix('(')
                .is_some_and(|rest| rest.trim_start().starts_with(')'))
        });
        if sets {
            problems.push(format!(
                "{path}:{}: certificates go unchecked in {THE_CHANNEL} alone",
                index + 1
            ));
        }
    }
    problems
}

fn client_dependency(path: &str, manifest: &str) -> Vec<String> {
    let allowed = |table: &str| match path {
        "Cargo.toml" => table == "workspace.dependencies",
        _ => path == format!("{NET}/Cargo.toml"),
    };
    let mut problems = Vec::new();
    for (number, table, line) in entries(manifest) {
        let names_it = if line.is_empty() {
            table.rsplit('.').next() == Some(CLIENT) && in_dependencies(table, true)
        } else {
            let key = line.split(['.', '=', ' ', '\t']).next().unwrap_or_default();
            (key == CLIENT && in_dependencies(table, false)) || renamed(line)
        };
        if names_it && !allowed(table) {
            problems.push(format!(
                "{path}:{number}: {CLIENT} is a dependency of {NET} alone"
            ));
        }
    }
    problems
}

fn in_dependencies(table: &str, nested: bool) -> bool {
    let mut parts: Vec<&str> = table.split('.').collect();
    if nested {
        parts.pop();
    }
    matches!(
        parts.last(),
        Some(&("dependencies" | "dev-dependencies" | "build-dependencies"))
    )
}

fn renamed(line: &str) -> bool {
    let unspaced: String = line.chars().filter(|c| !c.is_whitespace()).collect();
    unspaced.contains(&format!("package=\"{CLIENT}\""))
        || unspaced.contains(&format!("package='{CLIENT}'"))
}

// What cargo resolved, whatever way a manifest spells it.
fn resolved(members: &[Member]) -> Vec<String> {
    members
        .iter()
        .filter(|member| member.dir != NET)
        .filter(|member| member.edges.iter().any(|edge| edge.name == CLIENT))
        .map(|member| format!("{}: {CLIENT} is a dependency of {NET} alone", member.name))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::workspace::Edge;

    #[test]
    fn the_setting_is_refused_outside_the_channel_and_its_read_is_not() {
        let set = format!("        .{SETTER}(true)\n");
        assert_eq!(unchecked(THE_CHANNEL, &set), Vec::<String>::new());
        for (path, source) in [
            ("crates/ol-ui/src/net.rs", set.clone()),
            ("crates/ol-net/src/lib.rs", set.clone()),
            (
                "crates/ol-app/src/main.rs",
                format!("let builder = builder.{SETTER} (true);\n"),
            ),
            (
                "crates/ol-app/src/main.rs",
                format!("TlsConfigBuilder::{SETTER}(builder, true)\n"),
            ),
            (
                "crates/ol-app/src/main.rs",
                format!("let set = TlsConfigBuilder::{SETTER};\n"),
            ),
            ("crates/ol-app/src/main.rs", format!("// {SETTER}\n")),
        ] {
            assert_eq!(
                unchecked(path, &format!("fn x() {{}}\n{source}")),
                [format!(
                    "{path}:2: certificates go unchecked in {THE_CHANNEL} alone"
                )],
                "{source}"
            );
        }
        for read in [
            format!("assert!(!config.tls_config().{SETTER}());\n"),
            format!("let off = tls.{SETTER}( );\n"),
        ] {
            assert_eq!(
                unchecked("crates/ol-net/src/lib.rs", &read),
                Vec::<String>::new()
            );
        }
    }

    #[test]
    fn the_client_is_a_dependency_of_ol_net_alone() {
        let ol_net = format!("{NET}/Cargo.toml");
        let own = "[dependencies]\nureq.workspace = true\n";
        assert_eq!(client_dependency(&ol_net, own), Vec::<String>::new());
        let root = "[workspace.dependencies]\nureq = { version = \"=3.5.2\", default-features = false, features = [\"rustls\"] }\nureq-proto = \"=0.5.0\"\n";
        assert_eq!(client_dependency("Cargo.toml", root), Vec::<String>::new());
        assert_eq!(
            client_dependency("Cargo.toml", "[dependencies]\nureq = \"=3.5.2\"\n"),
            ["Cargo.toml:2: ureq is a dependency of crates/ol-net alone"]
        );
        for manifest in [
            own.to_owned(),
            "[dev-dependencies]\nureq.workspace = true\n".to_owned(),
            "[build-dependencies]\nureq = { workspace = true }\n".to_owned(),
            "[target.'cfg(windows)'.dependencies]\nureq.workspace = true\n".to_owned(),
            "# a table of its own\n[dependencies.ureq]\nworkspace = true\n".to_owned(),
            "[dependencies]\nhttp = { workspace = true, package = \"ureq\" }\n".to_owned(),
        ] {
            let path = "crates/ol-ui/Cargo.toml";
            assert_eq!(
                client_dependency(path, &manifest),
                [format!(
                    "{path}:2: ureq is a dependency of crates/ol-net alone"
                )],
                "{manifest}"
            );
        }
        for manifest in [
            "[dependencies]\nureq-proto.workspace = true\n",
            "[package]\nname = \"ureq\"\n",
            "[features]\nureq = []\n",
        ] {
            assert_eq!(
                client_dependency("crates/ol-ui/Cargo.toml", manifest),
                Vec::<String>::new(),
                "{manifest}"
            );
        }
    }

    #[test]
    fn what_cargo_resolved_is_checked_too() {
        let member = |name: &str, dir: &str, dependency: &str| Member {
            name: name.to_owned(),
            dir: dir.to_owned(),
            edges: vec![Edge {
                name: dependency.to_owned(),
                ..Edge::default()
            }],
            roots: Vec::new(),
            reach: BTreeSet::new(),
        };
        let members = [
            member("ol-net", NET, CLIENT),
            member("ol-ui", "crates/ol-ui", CLIENT),
            member("ol-app", "crates/ol-app", "ol-net"),
        ];
        assert_eq!(
            resolved(&members),
            ["ol-ui: ureq is a dependency of crates/ol-net alone"]
        );
    }

    #[test]
    fn the_workspace_passes() {
        let workspace = Workspace::load().unwrap();
        assert_eq!(check(&workspace).unwrap(), Vec::<String>::new());
    }
}
