use super::{Pack, PackApp};
use crate::chars::same_ignoring_case;
use crate::library::LibraryService;

/// Puts the apps of a pack into a collection with its name. The library finds a new app only some seconds after it was installed, so
/// this is asked again until all are there.
pub struct PackCollector {
    name: String,
    glyph: String,
    color: String,
    left: Vec<PackApp>,
    collection_id: Option<String>,
}

impl PackCollector {
    /// `apps` are those of the pack that are wanted.
    pub fn new(pack: &Pack, apps: Vec<PackApp>) -> Self {
        Self {
            name: pack.name.clone(),
            glyph: pack.glyph.clone(),
            color: pack.color.clone(),
            left: apps,
            collection_id: None,
        }
    }

    /// The collection, once there is something to put into it.
    pub fn collection_id(&self) -> Option<&str> {
        self.collection_id.as_deref()
    }

    /// True when nothing is left to wait for. `id_of` gives the id of an app in the library, or `None` as long as it is not known
    /// there.
    pub fn collect(
        &mut self,
        library: &LibraryService,
        id_of: impl Fn(&PackApp) -> Option<String>,
    ) -> bool {
        let mut found = Vec::new();
        self.left.retain(|app| {
            let id = id_of(app);
            let is_left = id.is_none();
            found.extend(id);
            is_left
        });
        if !found.is_empty() {
            let id = self.collection_id.get_or_insert_with(|| {
                let data = library.data();
                let mut collections = data.collections.iter();
                match collections.find(|c| same_ignoring_case(&c.name, &self.name)) {
                    Some(collection) => collection.id.clone(),
                    None => {
                        let (glyph, color) = (Some(&*self.glyph), Some(&*self.color));
                        library.create_collection(&self.name, glyph, color).id
                    }
                }
            });
            library.add_to_collection(id, &found);
        }
        self.left.is_empty()
    }
}
