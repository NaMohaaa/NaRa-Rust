use super::super::publishers;
use super::item::Item;
use crate::model::{AppCandidate, EntryKind, Source};
use std::collections::BTreeSet;
use std::ptr;

/// Candidates that were found to describe one application. There is always at least one, and the first is the one that starts it.
pub struct Group<'a> {
    pub items: Vec<&'a Item>,
    /// The one whose name describes the app best.
    pub name_item: &'a Item,
    /// The uninstall entry that belongs to this group.
    pub registry: Option<&'a Item>,
    /// Registry names of the group's own program file; they link "LGHUB" to "Logitech G HUB".
    pub aliases: BTreeSet<&'a str>,
}

impl<'a> Group<'a> {
    pub fn new(first: &'a Item) -> Self {
        Self {
            items: vec![first],
            name_item: first,
            registry: None,
            aliases: BTreeSet::new(),
        }
    }

    pub fn absorb(&mut self, items: &[&'a Item], aliases: &BTreeSet<&'a str>) {
        self.items.extend(items);
        self.items.sort_by(|a, b| Item::compare(a, b));
        let best = self.items.iter().min_by_key(|i| i.name_rank); // the first of equals
        self.name_item = best.copied().unwrap_or(self.name_item);
        self.aliases.extend(aliases);
    }

    pub fn launch(&self) -> &'a Item {
        self.items[0]
    }

    pub fn is_weak(&self) -> bool {
        self.items.iter().all(|i| i.is_weak())
    }

    pub fn is_vendor_listed(&self) -> bool {
        self.items.iter().any(|i| i.is_vendor_listed())
    }

    pub fn is_hosted(&self) -> bool {
        self.items.iter().any(|i| i.is_hosted)
    }

    pub fn is_helper(&self) -> bool {
        self.kind().is_helper()
    }

    /// The candidate of the Store package.
    pub fn package(&self) -> Option<&'a AppCandidate> {
        self.find(|c| c.package_family_name.is_some())
    }

    /// The candidate of a game library.
    pub fn library(&self) -> Option<&'a AppCandidate> {
        self.find(|c| c.source == Source::Games)
    }

    pub fn find(&self, is_it: impl Fn(&AppCandidate) -> bool) -> Option<&'a AppCandidate> {
        self.items.iter().map(|i| &i.candidate).find(|c| is_it(c))
    }

    pub fn kind(&self) -> EntryKind {
        self.library().unwrap_or(&self.name_item.candidate).kind
    }

    /// Steam and the user give out ids that say more than any name.
    pub fn has_exact_id(&self) -> bool {
        let is_exact = |key: &String| key.starts_with("steam:") || key.starts_with("manual:");
        self.items.iter().any(|i| i.keys.iter().any(is_exact))
    }

    /// Names that may link this group to others. The name of a guess comes from version info, where Word and Excel both call
    /// themselves "Microsoft Office", so it only counts when there is nothing better.
    pub fn name_bases(&self) -> BTreeSet<&'a str> {
        let all_weak = self.is_weak();
        let own = self
            .items
            .iter()
            .filter(|i| !i.is_weak() || all_weak)
            .map(|i| i.name.base.as_str());
        own.chain(self.aliases.iter().copied())
            .filter(|base| !base.is_empty())
            .collect()
    }

    /// Uses the registry to settle which of several Start Menu names is the product's own.
    pub fn settle_name(&mut self) {
        let Some(registry) = self.registry else {
            return;
        };
        let rank = self.name_item.name_rank;
        let own = self
            .items
            .iter()
            .find(|i| i.name_rank == rank && i.name.base == registry.name.base);
        self.name_item = own.copied().unwrap_or(self.name_item);
        // The same shortcut should then also be the one that is started, if it is as good as the others.
        if self.name_item.launch_rank == self.launch().launch_rank
            && let Some(at) = self.items.iter().position(|i| ptr::eq(*i, self.name_item))
        {
            self.items[..=at].rotate_right(1);
        }
    }

    pub fn publisher(&self) -> Option<String> {
        if let Some(package) = self.package() {
            return publishers::clean(package.publisher.as_deref());
        }
        let candidates = self.registry.iter().chain(&self.items);
        candidates
            .into_iter()
            .find_map(|i| publishers::clean(i.candidate.publisher.as_deref()))
    }
}
