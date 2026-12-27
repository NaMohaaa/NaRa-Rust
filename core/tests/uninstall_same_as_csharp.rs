//! Store, updates and uninstalling, answered as the C# version did. `compare/csharp` records the questions and answers;
//! `NARA_RECORDED_UNINSTALL` names another recording than the one kept here.

#![allow(clippy::unwrap_used)]

mod pc;

use nara_core::language::Language;
use nara_core::model::{AppEntry, LaunchKind, LaunchSpec, Sources};
use nara_core::store::*;
use nara_core::uninstalling::*;
use nara_core::updates::*;
use pc::*;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

const ENGLISH: Language = Language::English;
const FEED: Feed = Feed {
    repository: "NaMohaaa/NEXUS",
    setups: &["NaRa-Setup-", "NEXUS-Setup-"],
};

fn read<T: for<'de> Deserialize<'de>>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap_or_else(|e| panic!("{e}: {value}"))
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn number(value: &Value) -> u32 {
    read(value)
}

fn command(command: Option<&Command>) -> Value {
    json!(command.map(|c| json!([c.target, c.arguments, c.is_address])))
}

fn is_file(path: &str) -> bool {
    path.encode_utf16().count() % 3 != 0 || path.to_ascii_lowercase().contains("system32")
}

fn leftover(kind: &Value, path: &Value, value_name: &Value) -> Leftover {
    let kinds = [
        LeftoverKind::InstallFolder,
        LeftoverKind::ProgramFile,
        LeftoverKind::Shortcut,
        LeftoverKind::UninstallRecord,
        LeftoverKind::AppPath,
        LeftoverKind::RunEntry,
        LeftoverKind::DataFolder,
        LeftoverKind::SoftwareKey,
    ];
    let kind = kinds.into_iter().find(|k| format!("{k:?}") == text(kind));
    Leftover {
        value_name: read(value_name),
        ..Leftover::new(kind.unwrap(), text(path))
    }
}

fn answer(rule: &str, q: &Value) -> Value {
    match rule {
        "storeError" => {
            let (error, installer) = (number(&q[1]), number(&q[2]));
            let explained = StoreError::explain(text(&q[0]), error, installer);
            json!([explained.text(ENGLISH), is_restart(error, installer)])
        }
        "canonical" => json!(canonical(text(q))),
        "refuse" => {
            let path = text(&q[0]);
            let mut pc = FakePc::new();
            pc.add(path);
            pc.links = read(&q[1]);
            if q[2] == 1 {
                pc.long = vec![(r"C:\PROGRA~1".into(), FILES.into())];
            }
            let (places, pc) = (&places(), &pc);
            let (names, vendors) = (["app".into(), "superapp".into()], ["maker".into()]);
            let reasons = [
                refuse(path, places, pc),
                refuse_install_folder(path, places, pc),
                refuse_gone_folder(path, places, pc),
                refuse_program_file(path, places, pc),
                refuse_data_folder(path, &names, &vendors, places, pc),
            ];
            json!(reasons.map(|r| r.map(|r| r.text(ENGLISH))))
        }
        "command" => {
            let parsed = Command::parse(text(q), SYSTEM, &is_file);
            json!([
                command(parsed.as_ref()),
                product_code(text(q)),
                program_of(text(q))
            ])
        }
        "quiet" => {
            let visible = Command {
                target: read(&q[0][0]),
                arguments: read(&q[0][1]),
                is_address: read(&q[0][2]),
            };
            let record = UninstallRecord {
                key: read(&q[1]),
                quiet_uninstall_string: read(&q[2]),
                ..Default::default()
            };
            command(Some(&visible.quiet(&record, SYSTEM, &is_file)))
        }
        "ownNames" => json!(own_names([text(&q[0]), text(&q[1])])),
        "vendors" => json!(vendor_names([text(&q[0]), text(&q[1])])),
        "windowsPackage" => json!(is_windows_package(text(q))),
        "allows" => json!(allows_key(&leftover(&q[0], &q[1], &q[2]), &registry())),
        "regValue" => {
            let is_expandable = q[3].as_bool().unwrap();
            json!(value_file(
                text(&q[0]),
                text(&q[1]),
                text(&q[2]),
                is_expandable
            ))
        }
        "removal" => json!(removal_file(&[
            leftover(&q[0], &q[1], &q[2]),
            leftover(&q[0], &q[1], &q[3]),
        ])),
        "sentence" => {
            let (total, in_bin) = (read(&q[0]), read(&q[1]));
            json!(Reclaimed { total, in_bin }.sentence(ENGLISH))
        }
        "reclaimed" => {
            let places = q[0].as_array().unwrap().iter().map(|p| MeasuredPlace {
                path: read(&p[0]),
                before: read(&p[1]),
                after: read(&p[2]),
            });
            let binned = q[1].as_array().unwrap().iter().map(|p| BinnedItem {
                path: read(&p[0]),
                bytes: read(&p[1]),
            });
            let (places, binned): (Vec<_>, Vec<_>) = (places.collect(), binned.collect());
            json!(Reclaimed::measure(&places, &binned).map(|r| json!([r.total, r.in_bin])))
        }
        "ranking" => {
            let apps = q[0].as_array().unwrap().iter().map(|a| StoreApp {
                id: read(&a[0]),
                name: read(&a[1]),
                installed: None,
            });
            let most = q[2].as_u64().unwrap() as usize;
            let ordered = order(apps.collect(), text(&q[1]), most);
            json!(ordered.iter().map(|a| [&a.id, &a.name]).collect::<Vec<_>>())
        }
        "shelf" => json!(on_shelf(text(q))),
        "forWinget" => json!(for_winget(text(q))),
        "notes" => json!(notes_to_text(text(q))),
        "version" => json!(Version::parse(text(q)).map(|v| v.to_string())),
        "fileVersion" => json!(FEED.version_of_file(text(q)).map(|v| v.to_string())),
        "release" => match FEED.parse(text(q).as_bytes(), Version(1, 1, 0)) {
            Err(_) => json!("error"),
            Ok(found) => json!(found.map(|u| json!([
                u.version.to_string(),
                u.notes,
                u.file_name,
                u.address.as_str(),
                u.size,
                u.sha256
            ]))),
        },
        "pc" => whole(q),
        other => panic!("{other}"),
    }
}

// ---- Whole PCs ----------------------------------------------------------------------------------

fn list<T>(value: &Value, read: impl Fn(&Value) -> T) -> Vec<T> {
    value.as_array().unwrap().iter().map(read).collect()
}

fn entry(e: &Value) -> AppEntry {
    // The numbers of the sources are those of the C# version, as in its files.
    AppEntry {
        publisher: read(&e["publisher"]),
        target_path: read(&e["target"]),
        arguments: read(&e["arguments"]),
        sources: read::<Sources>(&e["sources"]),
        origin_paths: read(&e["origins"]),
        keys: read(&e["keys"]),
        kind: read(&e["kind"]),
        install_location: read(&e["location"]),
        package_family_name: read(&e["family"]),
        ..AppEntry::new(
            text(&e["id"]),
            text(&e["name"]),
            LaunchSpec::new(LaunchKind::ShellItem, "x"),
        )
    }
}

fn facts(f: &Value) -> PcFacts {
    let program = |p: &Value| RegisteredProgram {
        key: read(&p[0]),
        value_name: read(&p[1]),
        program: read(&p[2]),
    };
    PcFacts {
        entries: list(&f["entries"], entry),
        records: list(&f["records"], |r| UninstallRecord {
            key: read(&r[0]),
            name: read(&r[1]),
            publisher: read(&r[2]),
            install_location: read(&r[3]),
            icon: read(&r[4]),
            uninstall_string: read(&r[5]),
            quiet_uninstall_string: None,
            is_hidden: read(&r[6]),
            no_remove: read(&r[7]),
        }),
        app_paths: list(&f["appPaths"], program),
        run_entries: list(&f["runEntries"], program),
        shortcuts: list(&f["shortcuts"], |s| ShortcutFact {
            path: read(&s[0]),
            target: read(&s[1]),
            arguments: read(&s[2]),
            product_code: read(&s[3]),
        }),
    }
}

fn whole(q: &Value) -> Value {
    let pc = FakePc {
        paths: read(&q["pc"]["Paths"]),
        keys: read(&q["pc"]["Keys"]),
        links: read(&q["pc"]["Links"]),
        long: read(&q["pc"]["Long"]),
        real: read(&q["pc"]["Real"]),
        ..FakePc::new()
    };
    let later_pc = FakePc {
        paths: read(&q["laterPaths"]),
        ..pc.clone()
    };
    let (facts, later) = (facts(&q["facts"]), facts(&q["later"]));
    let (places, registry) = (places(), registry());
    let planner = |pc| Planner {
        places: &places,
        registry: &registry,
        pc,
        system_folder: SYSTEM,
        names: &|a, b| a.to_lowercase().cmp(&b.to_lowercase()),
    };
    let (now, then) = (planner(&pc), planner(&later_pc));
    let left = |planner: &Planner, plan: &Plan, at: &PcFacts| {
        let left = planner.leftovers(plan, at);
        let items = left.items.iter().map(|i| {
            let refusal = planner.refuse_now(i, plan).map(|r| r.text(ENGLISH));
            let kind = format!("{:?}", i.kind);
            json!([
                kind,
                i.path,
                i.value_name,
                i.is_ticked,
                i.may_hold_user_data,
                refusal
            ])
        });
        let notes = left.notes.iter().map(|n| n.text(ENGLISH));
        json!([items.collect::<Vec<_>>(), notes.collect::<Vec<_>>()])
    };
    let plans = facts.entries.iter().map(|e| now.plan(e, &e.name, &facts));
    let plans: Vec<_> = plans.collect();
    let answers = plans.iter().map(|p| {
        let others = p
            .others
            .iter()
            .map(|o| json!([o.name, o.paths, o.names, o.vendors, o.origins]));
        let mut together = p.together.clone();
        together.sort();
        let folder_note = p.folder_note.clone().map(|n| {
            // The end of the sentence, as the C# version keeps it.
            let sentence = Note::Folder(n).text(ENGLISH);
            let end = sentence.strip_prefix("Its folder is left alone: ").unwrap();
            end.strip_suffix('.').unwrap().to_owned()
        });
        json!([
            is_offered(&p.entry),
            p.refusal.map(|r| r.text(ENGLISH)),
            p.program,
            p.records.iter().map(|r| &r.key).collect::<Vec<_>>(),
            command(p.command.as_ref()),
            p.package_family,
            p.folder,
            p.is_folder_confirmed,
            folder_note,
            [p.is_loose, p.is_hosted, p.is_web_app, p.is_game],
            p.names,
            p.vendors,
            others.collect::<Vec<_>>(),
            together,
            p.namesake,
            left(&now, p, &facts),
            left(&then, p, &later),
            then.is_still_installed(p, &later.records),
        ])
    });
    let answers: Vec<_> = answers.collect();
    let batches = [false, true].map(|is_burning| {
        let batch = Batch::new(&plans, is_burning);
        let ids: Vec<_> = batch.plans.iter().map(|p| &p.entry.id).collect();
        let kept = batch
            .kept
            .iter()
            .map(|k| json!([k.name, k.why.text(ENGLISH)]));
        json!([ids, kept.collect::<Vec<_>>()])
    });
    json!([answers, batches])
}

#[test]
fn every_answer_is_the_same() {
    let kept_here = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/recorded/uninstall.jsonl"
    );
    let file = std::env::var("NARA_RECORDED_UNINSTALL").unwrap_or(kept_here.into());
    let recording = std::fs::read_to_string(file).unwrap();
    let mut counts: BTreeMap<String, (u32, u32)> = BTreeMap::new();
    for line in recording.lines() {
        let [rule, asked, expected]: [Value; 3] = serde_json::from_str(line).unwrap();
        let rule = text(&rule);
        let count = counts.entry(rule.to_owned()).or_default();
        count.0 += 1;
        let found = answer(rule, &asked);
        if found != expected {
            count.1 += 1;
            if let Ok(file) = std::env::var("NARA_DIFFERENCES") {
                use std::io::Write;
                let mut file = std::fs::File::options()
                    .append(true)
                    .create(true)
                    .open(file)
                    .unwrap();
                writeln!(file, "{}", json!([rule, asked, expected, found])).unwrap();
            }
            if count.1 <= 5 {
                println!("{rule} {asked}\n   C# {expected}\n Rust {found}");
            }
        }
    }
    for (rule, (all, wrong)) in &counts {
        println!("{rule}: {all} compared, {wrong} wrong");
    }
    assert!(counts.len() > 15);
    assert!(counts.values().all(|(_, wrong)| *wrong == 0));
}
