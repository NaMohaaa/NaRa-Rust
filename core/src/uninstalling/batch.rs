use super::{Plan, Refusal};
use crate::chars::same_ignoring_case;
use crate::discovery::same_path;
use crate::language::{Language, Value};

/// An app that stays, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptApp {
    pub name: String,
    pub why: WhyKept,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WhyKept {
    Refused(Refusal),
    /// Windows lists an app of this name, which may be it.
    SeenElsewhere(String),
    NoUninstaller,
}

impl WhyKept {
    pub fn text(&self, language: Language) -> String {
        match self {
            Self::Refused(refusal) => refusal.text(language).to_owned(),
            Self::SeenElsewhere(name) => language.fill(
                "Windows also lists “{0}”, which may be this app. Try to uninstall it in Windows Settings under Apps first.",
                &[Value::Text(name)],
            ),
            Self::NoUninstaller => language
                .text("It has no working uninstaller. “Burn” can look for its files.")
                .to_owned(),
        }
    }
}

/// Several apps that were chosen together: each program once, and what NaRa leaves alone.
#[derive(Debug, Default)]
pub struct Batch<'a> {
    pub plans: Vec<&'a Plan>,
    pub kept: Vec<KeptApp>,
}

impl<'a> Batch<'a> {
    /// To burn means that leftovers are looked for as well, so an app without an uninstaller is no reason to stop.
    pub fn new(chosen: &'a [Plan], is_burning: bool) -> Self {
        let mut batch = Self::default();
        for plan in chosen {
            let has_uninstaller = plan.package_family.is_some() || plan.command.is_some();
            let why = match plan.refusal {
                Some(refusal) => Some(WhyKept::Refused(refusal)),
                None if is_burning || has_uninstaller => None,
                None => Some(seen_elsewhere(plan).unwrap_or(WhyKept::NoUninstaller)),
            };
            if let Some(why) = why {
                let name = plan.name.clone();
                batch.kept.push(KeptApp { name, why });
            } else if let Some(same) = batch.plans.iter_mut().find(|p| is_same_program(p, plan)) {
                // Word and Excel are one program. Asked twice, its uninstaller would say that there is nothing left to do.
                if same.command.is_none() {
                    *same = plan;
                }
            } else {
                batch.plans.push(plan);
            }
        }
        batch
    }
}

/// What to try first when no uninstaller is certain to be the one of this app. `None` when there is nothing to say.
pub fn seen_elsewhere(plan: &Plan) -> Option<WhyKept> {
    let namesake = plan.namesake.as_ref().filter(|_| plan.command.is_none())?;
    Some(WhyKept::SeenElsewhere(namesake.clone()))
}

pub fn is_same_program(a: &Plan, b: &Plan) -> bool {
    match (&a.package_family, &b.package_family) {
        (Some(a), Some(b)) => return same_ignoring_case(a, b),
        (None, None) => {}
        _ => return false,
    }
    let shares_record = || {
        a.records
            .iter()
            .any(|r| b.records.iter().any(|o| same_ignoring_case(&o.key, &r.key)))
    };
    let programs = || a.program.as_ref().zip(b.program.as_ref());
    shares_record()
        || a.command.is_some() && a.command == b.command
        // What a browser or a launcher starts is not the browser, and two of those are not each other.
        || !a.is_hosted
            && !b.is_hosted
            && programs().is_some_and(|(one, other)| same_path(one, other))
}
