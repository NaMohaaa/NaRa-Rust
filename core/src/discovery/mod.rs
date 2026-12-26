//! Turns what Windows reports into one clean list of apps. Asks neither the disk nor the registry.

mod classifier;
mod difference;
mod digest;
mod keys;
mod manifests;
mod merge;
mod names;
mod paths;
mod programs;
mod publishers;
mod steam;

pub use classifier::{Classification, ClassifierInput, classify, is_uninstaller_file};
pub use difference::{Difference, compare, identical, looks_same};
pub use digest::{Digest, short_id};
pub use keys::{exe_keys, identity_keys, meaningful_arguments};
pub(crate) use keys::{is_hosted_app, uri_key, web_app_id};
pub use manifests::{GameManifest, epic_game, steam_game, steam_libraries};
pub(crate) use merge::sort_entries;
pub use merge::{Context, PathProbe, PathState, merge};
pub use names::{
    NameKey, clean, clean_all_versions, fold, is_acronym, strip_decorations, versions_conflict,
};
pub(crate) use paths::{
    extension, file_name, file_stem, folder, install_root_of_folder, is_structural_folder,
};
pub use paths::{
    file_name_without_extension, install_root, is_on_server, is_under, is_versioned,
    is_windows_path, normalize, product_folder, same_path,
};
pub use programs::{
    APP_DATA_THRESHOLD, EXTRA_FOLDER_THRESHOLD, ExeFacts, PROGRAM_FILES_THRESHOLD, ProgramFile,
    display_name, is_never_an_app, pick_best, score,
};
pub use publishers::{clean as clean_publisher, same as same_publisher};

#[cfg(test)]
mod tests {
    #[test]
    fn all_patterns_compile() {
        let lists = [
            super::classifier::PATTERNS,
            super::keys::PATTERNS,
            super::manifests::PATTERNS,
            super::names::PATTERNS,
            super::paths::PATTERNS,
            super::programs::PATTERNS,
            super::publishers::PATTERNS,
        ];
        assert!(lists.concat().iter().all(|p| p.compiles()));
    }
}
