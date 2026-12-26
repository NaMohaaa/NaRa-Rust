//! The single rules and whole PCs, answered as the C# version did. `compare/csharp` records the questions and answers;
//! `NARA_RECORDED_RULES` and `NARA_RECORDED_PCS` name other recordings than the ones kept here.

#![allow(clippy::unwrap_used)]

use nara_core::categories::categorize;
use nara_core::discovery::*;
use nara_core::model::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};

fn recorded(variable: &str, file: &str) -> String {
    let kept_here = format!("{}/tests/recorded/{file}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(std::env::var(variable).unwrap_or(kept_here)).unwrap()
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn owned(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn facts(exe: &Value) -> ExeFacts {
    ExeFacts {
        path: text(&exe[0]).into(),
        size: exe[1].as_u64().unwrap(),
        is_gui: exe[2].as_bool().unwrap(),
        has_icon: exe[3].as_bool().unwrap(),
        product_name: owned(&exe[4]),
        file_description: owned(&exe[5]),
        company_name: owned(&exe[6]),
        version: None,
    }
}

fn enum_value<T: for<'de> Deserialize<'de>>(name: &Value) -> T {
    serde_json::from_value(name.clone()).unwrap()
}

fn answer(rule: &str, q: &Value) -> Value {
    let (a, b) = (q[0].as_str(), q[1].as_str());
    let first = a.unwrap_or("");
    let second = b.unwrap_or("");
    match rule {
        "strip" => json!(strip_decorations(first)),
        "clean" => json!(clean(first)),
        "cleanAll" => json!(clean_all_versions(first)),
        "key" => {
            let key = NameKey::of(first);
            json!([key.base, key.version, key.architecture])
        }
        "fold" => json!(fold(first)),
        "acronym" => json!(is_acronym(first, second)),
        "conflict" => json!(versions_conflict(a, b)),
        "normalize" => json!(normalize(first)),
        "under" => json!(is_under(first, second)),
        "windows" => json!(is_windows_path(first)),
        "root" => json!(install_root(first)),
        "product" => json!(product_folder(first)),
        "versioned" => json!(is_versioned(first)),
        "publisher" => json!(clean_publisher(a)),
        "samePublisher" => json!(same_publisher(a, b)),
        "arguments" => json!(meaningful_arguments(a, b)),
        "exeKeys" => json!(exe_keys(first, b)),
        "classify" => {
            let found = classify(ClassifierInput {
                name: first,
                target: b,
                arguments: q[2].as_str(),
                aumid: q[3].as_str(),
                target_is_folder: q[4].as_bool().unwrap(),
            });
            json!([found.kind, found.reason])
        }
        "neverAnApp" => json!(is_never_an_app(first)),
        "score" => {
            let folders: Vec<String> = enum_value(&q[1]);
            json!(score(&facts(&q[0]), &folders))
        }
        "displayName" => json!(display_name(&facts(&q[0]), b)),
        "best" => {
            let programs: Vec<ExeFacts> = q[0].as_array().unwrap().iter().map(facts).collect();
            let files = programs.iter().map(|p| ProgramFile {
                path: p.path.clone(),
                size: p.size,
                folders: vec![second.into()],
            });
            let read = |path: &str| programs.iter().find(|p| p.path == path).cloned();
            let best = pick_best(files, read, q[2].as_f64().unwrap(), q[3].as_bool().unwrap());
            json!(best.map(|b| b.path))
        }
        "shortId" => json!(short_id(first)),
        "digest" => {
            let digest = Digest::default()
                .text(a)
                .text(None)
                .number(q[1].as_i64().unwrap());
            json!(digest.finish())
        }
        "steam" => json!(steam_game(first).map(|g| json!([
            g.id,
            g.name,
            g.install_folder,
            g.launch_uri,
            g.kind
        ]))),
        "libraries" => json!(steam_libraries(first)),
        "epic" => json!(epic_game(first).map(|g| json!([
            g.id,
            g.name,
            g.install_folder,
            g.launch_uri,
            g.kind,
            g.executable
        ]))),
        "category" => {
            let launch = LaunchSpec::new(enum_value(&q[2]), text(&q[3]));
            json!(categorize(&AppEntry {
                target_path: owned(&q[1]),
                arguments: owned(&q[4]),
                aumid: owned(&q[5]),
                package_family_name: owned(&q[6]),
                publisher: owned(&q[7]),
                install_location: owned(&q[8]),
                description: owned(&q[9]),
                kind: enum_value(&q[10]),
                ..AppEntry::new("x", first, launch)
            }))
        }
        _ => panic!("no rule {rule}"),
    }
}

fn is_same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-12,
        _ => a == b,
    }
}

#[test]
fn rules_answer_like_the_csharp_version() {
    let mut asked: BTreeMap<String, (usize, usize, HashSet<String>)> = BTreeMap::new();
    let mut examples = Vec::new();
    for line in recorded("NARA_RECORDED_RULES", "rules.jsonl").lines() {
        let (rule, question, expected): (String, Value, Value) =
            serde_json::from_str(line).unwrap();
        let found = answer(&rule, &question);
        let (count, different, answers) = asked.entry(rule.clone()).or_default();
        *count += 1;
        answers.insert(expected.to_string());
        if !is_same(&found, &expected) {
            *different += 1;
            if *different <= 4 {
                examples.push(format!(
                    "{rule} {question}\n  C#:   {expected}\n  Rust: {found}"
                ));
            }
        }
    }
    for (rule, (count, different, answers)) in &asked {
        println!(
            "{rule}: {count} compared, {} different answers, {different} wrong",
            answers.len()
        );
    }
    assert!(
        asked.len() == 28 && asked.values().all(|(_, _, answers)| answers.len() > 1),
        "the recording holds too little"
    );
    assert!(examples.is_empty(), "{}", examples.join("\n"));
}

#[derive(Deserialize)]
struct Setup {
    missing: HashSet<String>,
    away: HashSet<String>,
    extra: Vec<String>,
}

impl PathProbe for Setup {
    fn check(&self, path: &str) -> PathState {
        match () {
            () if self.missing.contains(path) => PathState::Missing,
            () if self.away.contains(path) => PathState::Away,
            () => PathState::Exists,
        }
    }
}

#[derive(Deserialize)]
struct ScanCache {
    snapshots: Vec<Snapshot>,
}

#[derive(Deserialize)]
struct Snapshot {
    candidates: Vec<AppCandidate>,
}

#[test]
fn whole_pcs_come_out_like_in_the_csharp_version() {
    let (mut merges, mut apps, mut joined, mut known, mut different) = (0, 0, 0, 0, Vec::new());
    for line in recorded("NARA_RECORDED_PCS", "pcs.jsonl").lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        let setup: Setup = serde_json::from_str(parts[0]).unwrap();
        let candidates: ScanCache = serde_json::from_str(parts[1]).unwrap();
        let previous: Catalog = serde_json::from_str(parts[2]).unwrap();
        let expected: Catalog = serde_json::from_str(parts[3]).unwrap();
        let context = Context {
            now: expected.last_scan,
            extra_folders: &setup.extra,
            paths: Some(&setup),
            categorize: Some(&categorize),
        };
        let candidates = candidates
            .snapshots
            .into_iter()
            .flat_map(|s| s.candidates)
            .collect();
        let entries = merge(candidates, &previous, &context);

        merges += 1;
        apps += expected.entries.len();
        joined += expected
            .entries
            .iter()
            .filter(|e| e.origin_paths.len() > 1)
            .count();
        known += expected
            .entries
            .iter()
            .filter(|e| e.first_seen < expected.last_scan)
            .count();
        let written = |e: &AppEntry| serde_json::to_string(e).unwrap();
        // As text, so that the way it is written has to be the same too.
        let in_csharp: Value = serde_json::from_str(parts[3]).unwrap();
        let in_csharp: Vec<String> = in_csharp["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(Value::to_string)
            .collect();
        let in_rust: Vec<String> = entries
            .iter()
            .map(|e| serde_json::to_value(e).unwrap().to_string())
            .collect();
        if in_csharp != in_rust || expected.entries != entries {
            let only = |a: &[String], b: &[String]| {
                a.iter()
                    .filter(|x| !b.contains(x))
                    .take(3)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n        ")
            };
            let (a, b): (Vec<_>, Vec<_>) = (
                expected.entries.iter().map(written).collect(),
                entries.iter().map(written).collect(),
            );
            different.push(format!(
                "merge {merges}, {} and {} apps\n  C#:   {}\n  Rust: {}",
                a.len(),
                b.len(),
                only(&a, &b),
                only(&b, &a)
            ));
        }
    }
    println!(
        "{merges} merges, {apps} apps, {joined} of them from several places, {known} known from before, {} different",
        different.len()
    );
    assert!(
        merges > 100 && joined > merges && known > merges,
        "the recording holds too little"
    );
    let examples = &different[..different.len().min(3)];
    assert!(
        different.is_empty(),
        "{} of {merges} differ, for example:\n{}",
        different.len(),
        examples.join("\n")
    );
}
