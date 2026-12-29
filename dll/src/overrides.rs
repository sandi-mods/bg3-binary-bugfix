//! Where mods are installed, and their files in folders of the game or of another mod.
//!
//! The game opens every `.pak` in the Mods folder. What a mod has in its own folder is only used while the mod
//! is active, but what it has in a folder like `Public/Shared` replaces the game's files in any case.

use crate::package_file;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::read_dir;
use std::path::{Path, PathBuf};

const PLACES: [&str; 3] = ["Mods", "Public", "Generated/Public"];
/// These belong to no mod.
const SHARED_PLACES: [&str; 2] = ["Scripts", "Localization"];
/// The game's own modules, and `Game`. Its dice sets are not here, as there may be more of those.
const GAME_FOLDERS: [&str; 13] = [
    "Shared", "SharedDev", "Gustav", "GustavDev", "GustavX", "Honour", "HonourX", "Engine", "Game", "MainUI", "ModBrowser",
    "PhotoMode", "CrossplayUI",
];
/// The toolkit puts files of its editor in this folder of `Data`.
const EDITOR_FILES: &str = "generated/public/engine/";
/// The toolkit puts these in `Data` for each of the game's modules. No package has them.
const STORY_HEADERS: [&str; 2] = ["/story/rawfiles/story_header.div", "/story/rawfiles/story_definitions.div"];
/// Goals that the toolkit puts in `Data` in an older version than the packed one (Patch 8, Hotfix 11), and their sizes.
const OLDER_GOALS_OF_TOOLKIT: [(&str, u64); 4] = [
    ("mods/shared/story/rawfiles/goals/glo_camp.txt", 107_061),
    ("mods/gustav/story/rawfiles/goals/bg3_savegamepatches.txt", 494_751),
    ("mods/gustavdev/story/rawfiles/goals/bg3_act2b_savegamepatches.txt", 23_554),
    ("mods/gustavdev/story/rawfiles/goals/bg3_savegamepatchhelpers.txt", 14_577),
];
const MOST_LOOSE_FILES_COUNTED: usize = 10_000;

/// Every mod that is installed, active or not.
pub struct InstalledMods {
    packages: Vec<Package>,
    game_data: PathBuf,
}

struct Package {
    file_name: String,
    /// Those of the mods in it, usually one.
    own_folders: Vec<String>,
    /// The line about it in the report, if there is something to say.
    overrides: Option<String>,
}

struct LooseFile {
    /// The path in `Data`, in lower case and with `/`.
    name: String,
    size: u64,
}

impl InstalledMods {
    pub fn find(game_data: PathBuf) -> Self {
        let settings = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        let packages = settings.map(|folder| packages_in(&folder.join(r"Larian Studios\Baldur's Gate 3\Mods")));
        Self { packages: packages.unwrap_or_default(), game_data }
    }

    /// The `.pak` with this mod, or several, or `loose files`.
    pub fn source_of(&self, mod_folder: &str) -> Option<String> {
        let has_mod = |package: &&Package| package.own_folders.iter().any(|own| own.eq_ignore_ascii_case(mod_folder));
        let mut sources: Vec<_> = self.packages.iter().filter(has_mod).map(|package| package.file_name.as_str()).collect();
        if has_loose_meta(&self.game_data, mod_folder) {
            sources.push("loose files");
        }
        (!sources.is_empty()).then(|| sources.join(", "))
    }

    /// One line for each `.pak` with overrides, and one for each folder of loose files.
    pub fn overrides(&self) -> Vec<String> {
        let in_packages = self.packages.iter().filter_map(|package| package.overrides.clone());
        in_packages.chain(loose_files(&self.game_data)).collect()
    }
}

fn has_loose_meta(data: &Path, mod_folder: &str) -> bool {
    data.join("Mods").join(mod_folder).join("meta.lsx").exists()
}

fn packages_in(folder: &Path) -> Vec<Package> {
    entries(folder).iter().filter(|path| is_package(path)).map(|path| read_package(path)).collect()
}

fn is_package(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("pak"))
}

fn read_package(path: &Path) -> Package {
    let file_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let Some(files) = package_file::files(path) else {
        let overrides = Some(format!("{file_name}: could not be read"));
        return Package { file_name, own_folders: Vec::new(), overrides };
    };
    let files: Vec<String> = files.into_iter().map(|file| file.name).collect();
    let own_folders: Vec<String> = files.iter().filter_map(|file| own_folder(file)).map(str::to_owned).collect();
    let overrides = overrides_line(&file_name, &files, &own_folders);
    Package { file_name, own_folders, overrides }
}

fn overrides_line(package: &str, files: &[String], own_folders: &[String]) -> Option<String> {
    let mut counts = BTreeMap::new();
    for place in files.iter().filter_map(|file| place_of(file)) {
        let folder = place.rsplit('/').next().unwrap_or_default();
        if is_foreign(folder, own_folders.iter().any(|own| own.eq_ignore_ascii_case(folder))) {
            *counts.entry(place).or_insert(0) += 1;
        }
    }
    let counts: Vec<_> = counts.iter().map(|(place, count)| format!("{place} {count}")).collect();
    (!counts.is_empty()).then(|| format!("{package}: {}", counts.join(", ")))
}

/// Leaves out the files that Steam installs with the toolkit, which are copies of the game's packed files.
fn loose_files(data: &Path) -> Vec<String> {
    let places: Vec<_> = loose_places(data).into_iter().map(|place| (files_below(data, &place), place)).collect();
    let sizes: HashMap<&str, u64> = places.iter().flat_map(|(files, _)| files).map(|file| (&*file.name, file.size)).collect();
    let copies = copies_of_packed_files(data, &sizes);
    let is_listed = |file: &&LooseFile| !copies.contains(&file.name) && !is_only_in_toolkit(file);
    let line = |(files, place): &(Vec<LooseFile>, String)| {
        let count = files.iter().filter(is_listed).count();
        let more = if files.len() == MOST_LOOSE_FILES_COUNTED { " or more" } else { "" };
        (count > 0).then(|| format!("loose files: {place} {count}{more}"))
    };
    places.iter().filter_map(line).collect()
}

fn loose_places(data: &Path) -> Vec<String> {
    let mut places = Vec::new();
    for place in PLACES {
        for path in entries(&data.join(place)) {
            let folder = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if path.is_dir() && is_foreign(&folder, has_loose_meta(data, &folder)) {
                places.push(format!("{place}/{folder}"));
            }
        }
    }
    places.extend(SHARED_PLACES.map(str::to_owned));
    places
}

/// The names of the loose files that have the same size as a packed copy.
fn copies_of_packed_files(data: &Path, loose_sizes: &HashMap<&str, u64>) -> HashSet<String> {
    let mut copies = HashSet::new();
    if loose_sizes.is_empty() {
        return copies;
    }
    for package in entries(data).into_iter().filter(|path| is_package(path)) {
        for packed in package_file::files(&package).unwrap_or_default() {
            let name = packed.name.to_ascii_lowercase();
            if loose_sizes.get(&*name) == Some(&packed.size.into()) {
                copies.insert(name);
            }
        }
    }
    copies
}

fn is_only_in_toolkit(file: &LooseFile) -> bool {
    file.name.starts_with(EDITOR_FILES)
        || STORY_HEADERS.iter().any(|header| file.name.ends_with(header))
        || OLDER_GOALS_OF_TOOLKIT.contains(&(&*file.name, file.size))
}

/// `A` for `Mods/A/meta.lsx`, which every mod has.
fn own_folder(file: &str) -> Option<&str> {
    let (folder, name) = file.strip_prefix("Mods/")?.split_once('/')?;
    name.eq_ignore_ascii_case("meta.lsx").then_some(folder)
}

/// `Public/Shared` for `Public/Shared/Stats/x.txt`.
fn place_of(file: &str) -> Option<&str> {
    let first_folder = file.split('/').next()?;
    if SHARED_PLACES.contains(&first_folder) {
        return Some(first_folder);
    }
    PLACES.iter().find_map(|place| {
        let folder_start = file.strip_prefix(place)?.strip_prefix('/').map(|_| place.len() + 1)?;
        let folder_length = file[folder_start..].find('/')?;
        Some(&file[..folder_start + folder_length])
    })
}

/// The game's folders count even if someone has added a `meta.lsx`.
fn is_foreign(folder: &str, has_meta: bool) -> bool {
    !has_meta || is_game_folder(folder)
}

pub fn is_game_folder(folder: &str) -> bool {
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|letter| letter.is_ascii_digit());
    folder.strip_prefix("DiceSet_").is_some_and(is_number)
        || GAME_FOLDERS.iter().any(|game_folder| game_folder.eq_ignore_ascii_case(folder))
}

fn files_below(data: &Path, place: &str) -> Vec<LooseFile> {
    let mut files = Vec::new();
    let mut folders = vec![data.join(place)];
    while let Some(folder) = folders.pop() {
        for entry in read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            match entry.metadata() {
                Ok(details) if details.is_dir() => folders.push(path),
                _ if is_language_file_of_game(&path) => {}
                details => files.push(LooseFile { name: name_in(data, &path), size: details.map_or(0, |details| details.len()) }),
            }
            if files.len() == MOST_LOOSE_FILES_COUNTED {
                return files;
            }
        }
    }
    files
}

fn name_in(data: &Path, path: &Path) -> String {
    path.strip_prefix(data).unwrap_or(path).to_string_lossy().replace('\\', "/").to_ascii_lowercase()
}

/// The game keeps these in `Data/Localization`.
fn is_language_file_of_game(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "pak") || path.ends_with("Localization/language.lsx")
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package_file::tests::{package_with, package_with_sizes};

    struct TestFolder(PathBuf);

    impl TestFolder {
        fn with(name: &str, files: &[(&str, &[u8])]) -> Self {
            let folder = std::env::temp_dir().join(format!("binary-bugfix-{}-{name}", std::process::id()));
            for (file, contents) in files {
                let path = folder.join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, contents).unwrap();
            }
            Self(folder)
        }
    }

    impl Drop for TestFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn overrides_in(folder: &TestFolder) -> Vec<String> {
        packages_in(&folder.0).into_iter().filter_map(|package| package.overrides).collect()
    }

    #[test]
    fn a_package_is_listed_for_files_outside_its_own_folder() {
        let own_files_only = package_with(&["Mods/A/meta.lsx", "Mods/A/x.lsx", "Public/A/y.txt", "Mods/A/Localization/English/a.xml"]);
        let others_too = package_with(&[
            "Mods/B/meta.lsx", "Public/Shared/1.txt", "Public/Shared/Stats/2.txt", "Generated/Public/Gustav/3.gr2", "Mods/A/x.lsx",
            "Scripts/thoth/helpers/x.khn", "Localization/English/b.xml",
        ]);
        let folder = TestFolder::with("packages", &[
            ("a.pak", &own_files_only), ("b.PAK", &others_too), ("broken.pak", b"LSPK"), ("info.json", b"{}"),
        ]);
        assert_eq!(overrides_in(&folder), [
            "b.PAK: Generated/Public/Gustav 1, Localization 1, Mods/A 1, Public/Shared 2, Scripts 1",
            "broken.pak: could not be read",
        ]);
    }

    #[test]
    fn a_package_that_replaces_the_games_meta_file_is_listed() {
        let folder = TestFolder::with("meta", &[("c.pak", &package_with(&["Mods/GustavX/meta.lsx"]))]);
        assert_eq!(overrides_in(&folder), ["c.pak: Mods/GustavX 1"]);
    }

    #[test]
    fn every_place_with_a_mod_is_named() {
        let package = package_with(&["Mods/A/meta.lsx", "Mods/B/x.lsx"]);
        let folder = TestFolder::with("sources", &[("new.pak", &package), ("old.pak", &package), ("Mods/C/meta.lsx", b"")]);
        let installed = InstalledMods { packages: packages_in(&folder.0), game_data: folder.0.clone() };
        assert_eq!(installed.source_of("a").as_deref(), Some("new.pak, old.pak"));
        assert_eq!(installed.source_of("C").as_deref(), Some("loose files"));
        assert_eq!(installed.source_of("B"), None);
    }

    #[test]
    fn loose_files_are_listed_outside_the_folders_of_loose_mods() {
        let files = [
            "Mods/Own/meta.lsx", "Public/Own/1.txt", "Mods/Gustav/Story/1.txt", "Mods/Gustav/2.txt", "Public/Packed/1.txt",
            "Generated/Public/Engine/Assets/Editor/Gizmo_Rotate.GR2",
        ];
        let folder = TestFolder::with("loose", &files.map(|file| (file, &b""[..])));
        assert_eq!(loose_files(&folder.0), ["loose files: Mods/Gustav 2", "loose files: Public/Packed 1"]);
    }

    #[test]
    fn loose_files_of_the_toolkit_are_not_listed() {
        let shared = package_with_sizes(&[("Public/Shared/same.lsx", 2, 4), ("Public/Shared/changed.lsx", 4, 0)]);
        let folder = TestFolder::with("toolkit", &[
            ("Shared.pak", &shared), ("Public/Shared/Same.lsx", b"1234"), ("Public/Shared/changed.lsx", b"12345"),
            ("Public/Shared/added.lsx", b"1234"), ("Mods/Shared/Story/RawFiles/story_header.div", b"1"),
            ("Mods/Shared/Story/RawFiles/story_definitions.div", b""),
        ]);
        assert_eq!(loose_files(&folder.0), ["loose files: Public/Shared 2"]);
    }

    #[test]
    fn an_older_goal_of_the_toolkit_is_listed_once_it_is_changed() {
        let goal = "Mods/GustavDev/Story/RawFiles/Goals/BG3_SavegamePatchHelpers.txt";
        let folder = TestFolder::with("goals", &[(goal, &[b' '; 14_577])]);
        assert!(loose_files(&folder.0).is_empty());

        std::fs::write(folder.0.join(goal), [b' '; 14_578]).unwrap();
        assert_eq!(loose_files(&folder.0), ["loose files: Mods/GustavDev 1"]);
    }

    #[test]
    fn loose_localization_is_listed_without_the_games_own_files() {
        let of_game = ["Localization/English.pak", "Localization/language.lsx", "Localization/French/French.pak"];
        let folder = TestFolder::with("languages", &of_game.map(|file| (file, &b""[..])));
        assert!(loose_files(&folder.0).is_empty());

        std::fs::write(folder.0.join("Localization/French/mod.xml"), "").unwrap();
        assert_eq!(loose_files(&folder.0), ["loose files: Localization 1"]);
    }

    #[test]
    fn missing_folders_give_nothing() {
        assert!(packages_in(Path::new("no such folder")).is_empty());
        assert!(loose_files(Path::new("no such folder")).is_empty());
    }
}
