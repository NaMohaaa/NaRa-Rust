//! Prints what "Burn it" would offer for the apps of this PC, and changes nothing on it: `uninstall_plan <folder for the scan> [name]`.

use nara_core::catalog::{CatalogService, ScanOptions};
use nara_core::chars::contains_ignoring_case;
use nara_core::language::Language;
use nara_core::model::EntryKind;
use nara_core::own_name;
use nara_core::storage::Paths;
use nara_core::uninstalling::{Leftovers, Plan};
use nara_windows::discovery::{DiskProbe, sources};
use nara_windows::uninstalling::Uninstaller;
use std::sync::Arc;

fn main() {
    let mut arguments = std::env::args().skip(1);
    let Some(folder) = arguments.next() else {
        println!("uninstall_plan <folder for the scan> [name]");
        return;
    };
    let name = arguments.next();
    let paths = Paths::new(&folder, format!(r"{folder}\desktop"));
    let probe = Box::new(|| Arc::new(DiskProbe::default()) as _);
    let service = CatalogService::new(&paths, sources(), probe);
    service.rescan(ScanOptions::default());
    let catalog = service.current();
    let is_meant = |text: &str| {
        name.as_ref()
            .is_none_or(|name| contains_ignoring_case(text, name))
    };
    let which = catalog.entries.iter().filter(|entry| is_meant(&entry.name));
    let which: Vec<_> = which.map(|entry| (entry, entry.name.as_str())).collect();
    let mut refused = 0;
    for (plan, leftovers) in Uninstaller::new(&paths).previews(&which, &catalog.entries) {
        let Some(refusal) = plan.refusal else {
            print(&plan, &leftovers);
            continue;
        };
        refused += 1;
        let is_plain = !plan.entry.kind.is_helper() && plan.entry.kind != EntryKind::SystemTool;
        if name.is_some() || is_plain {
            let program = plan.entry.target_path.as_deref().unwrap_or("");
            let own = match own_name::is_program(program) {
                true => " (NaRa itself)",
                false => "",
            };
            let why = refusal.text(Language::English);
            println!("{}\n    not offered: {why}{own}\n", plan.name);
        }
    }
    println!(
        "{} apps, {refused} not offered. Nothing was changed.",
        which.len()
    );
}

fn print(plan: &Plan, leftovers: &Leftovers) {
    let mark = |is_so, text| if is_so { text } else { "" };
    println!("{}", plan.name);
    println!(
        "    program      {}{}{}",
        plan.program.as_deref().unwrap_or("-"),
        mark(plan.is_loose, "  (single file)"),
        mark(plan.is_hosted, "  (runs inside another program)")
    );
    match (&plan.package_family, &plan.command) {
        (Some(family), _) => {
            println!("    uninstaller  Windows removes the Store app {family}");
        }
        (None, Some(command)) => {
            let arguments = command.arguments.as_deref().unwrap_or("");
            println!("    uninstaller  {} {arguments}", command.target);
        }
        (None, None) => println!("    uninstaller  none"),
    }
    for record in &plan.records {
        let name = record.name.as_deref().unwrap_or("");
        println!("    record       {name}  {}", record.key);
    }
    if let Some(name) = &plan.namesake {
        println!("    same name    {name}");
    }
    if !plan.together.is_empty() {
        println!("    also         {}", plan.together.join(", "));
    }
    for item in &leftovers.items {
        let name = item.value_name.as_ref();
        println!(
            "    {} {:<15} {}{}{}",
            if item.is_ticked { "[x]" } else { "[ ]" },
            format!("{:?}", item.kind),
            item.path,
            name.map(|name| format!("  value {name}"))
                .unwrap_or_default(),
            mark(item.may_hold_user_data, "  (may hold user data)")
        );
    }
    for note in &leftovers.notes {
        println!("    note         {}", note.text(Language::English));
    }
    println!();
}
