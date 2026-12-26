use super::{Pack, rules};
use crate::chars::is_blank;
use crate::language::Language;
use crate::library::rules::unique_by;
use crate::storage::{Document, new_id};
use crate::sync::{Listeners, Shared, lock};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

const MOST_PACKS: usize = 200;
const SCHEMA: i32 = 1;

/// packs.json: the user's own packs. Read when somebody asks for them, not when NaRa starts.
pub struct PackLibrary {
    path: PathBuf,
    language: Language,
    opened: OnceLock<Opened>,
    listeners: Listeners<PackData>,
}

struct Opened {
    file: Document<PackData>,
    data: Shared<PackData>,
    changing: Mutex<()>,
}

#[derive(Serialize)]
pub struct PackData {
    schema: i32,
    pub packs: Vec<Pack>,
}

impl PackLibrary {
    pub fn new(path: PathBuf, language: Language) -> Self {
        Self {
            path,
            language,
            opened: OnceLock::new(),
            listeners: Listeners::new("packs"),
        }
    }

    pub fn data(&self) -> Arc<PackData> {
        self.opened().data.get()
    }

    /// Called on the thread that changed something.
    pub fn on_change(&self, listener: impl Fn(&Arc<PackData>) + Send + Sync + 'static) {
        self.listeners.add(listener);
    }

    /// Adds it, or replaces the one with the same id. Returns it the way it is kept.
    pub fn save(&self, pack: Pack) -> Pack {
        let mut kept = rules::sanitize(pack, self.language);
        if kept.id.is_empty() {
            kept.id = format!("pack_{}", new_id());
        }
        self.change(|packs| {
            let mut packs = packs.to_vec();
            match packs.iter_mut().find(|p| p.id == kept.id) {
                Some(old) => old.clone_from(&kept),
                None => packs.push(kept.clone()),
            }
            packs
        });
        kept
    }

    pub fn delete(&self, id: &str) {
        self.change(|packs| packs.iter().filter(|p| p.id != id).cloned().collect());
    }

    /// With those of a backup.
    pub fn replace(&self, packs: Vec<Pack>) {
        self.change(|_| sanitize(packs, self.language));
    }

    pub fn flush(&self) {
        if let Some(opened) = self.opened.get() {
            opened.file.flush();
        }
    }

    fn change(&self, change: impl FnOnce(&[Pack]) -> Vec<Pack>) {
        let opened = self.opened();
        {
            let _changing = lock(&opened.changing);
            let packs = change(&opened.data.get().packs);
            let data = Arc::new(PackData {
                schema: SCHEMA,
                packs,
            });
            opened.data.set(Arc::clone(&data));
            opened.file.save(data);
        }
        self.listeners.tell(|| opened.data.get());
    }

    fn opened(&self) -> &Opened {
        self.opened.get_or_init(|| {
            let (file, found) =
                Document::open(self.path.clone(), SCHEMA, |reader, root| PackData {
                    schema: reader.schema(root, SCHEMA),
                    packs: reader.packs(root).unwrap_or_default(),
                });
            let packs = found.map_or_else(Vec::new, |data| data.packs);
            Opened {
                file,
                data: Shared::new(PackData {
                    schema: SCHEMA,
                    packs: sanitize(packs, self.language),
                }),
                changing: Mutex::default(),
            }
        })
    }
}

fn sanitize(packs: Vec<Pack>, language: Language) -> Vec<Pack> {
    let packs = packs.into_iter().filter(|p| !is_blank(Some(&p.id)));
    unique_by(packs, |p| p.id.clone())
        .take(MOST_PACKS)
        .map(|pack| rules::sanitize(pack, language))
        .collect()
}
