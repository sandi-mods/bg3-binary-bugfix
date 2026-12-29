//! The active mods, for crash reports.

use crate::loaded_mods;
use crate::overrides::{is_game_folder, InstalledMods};

#[derive(Default)]
pub struct ActiveMod {
    pub name: Option<String>,
    /// The game packs the four parts of a version into one number.
    pub version: Option<u64>,
    pub uuid: Option<String>,
    pub folder: Option<String>,
}

/// The game's main modules. Which of them there are depends on the patch.
const MAIN_GAME_FOLDERS: [&str; 6] = ["Shared", "SharedDev", "Gustav", "GustavDev", "GustavX", "MainUI"];

type Section = (&'static str, Vec<String>);

/// The sections for the report, and their lines, in load order.
///
/// `base_game` is the folder and version of each main module of the game that it has loaded.
/// `mods` is the name, version, UUID, folder and `.pak` of each mod that it has loaded. If there are none, for
/// example because it crashed too early, `modsettings` has those in modsettings.lsx, which other programs can
/// change while the game runs. The versions of the game's modules in that file are not real.
pub fn describe(installed: &InstalledMods) -> [Section; 2] {
    let source_of = |folder: &str| installed.source_of(folder);
    let loaded = loaded_mods::read_all();
    let base_game = base_game_lines(&loaded);
    let mods = lines(loaded, source_of);
    let mods = if mods.is_empty() { ("modsettings", lines(read_settings(), source_of)) } else { ("mods", mods) };
    [("base_game", base_game), mods]
}

fn base_game_lines(loaded: &[ActiveMod]) -> Vec<String> {
    let line = |module: &ActiveMod| {
        let folder = module.folder.as_deref().filter(|folder| MAIN_GAME_FOLDERS.contains(folder))?;
        Some(format!("{folder} | {}", module.version.map_or("-".to_owned(), version)))
    };
    loaded.iter().filter_map(line).collect()
}

/// Leaves out the game's own modules, such as its campaign.
fn lines(modules: Vec<ActiveMod>, source_of: impl Fn(&str) -> Option<String>) -> Vec<String> {
    let mods = modules.into_iter().filter(|module| !module.folder.as_deref().is_some_and(is_game_folder));
    mods.map(|module| {
        let source = module.folder.as_deref().and_then(&source_of);
        let parts = [module.name, module.version.map(version), module.uuid, module.folder, source];
        parts.map(|part| part.filter(|text| !text.is_empty()).unwrap_or("-".to_owned())).join(" | ")
    })
    .collect()
}

fn version(packed: u64) -> String {
    format!("{}.{}.{}.{}", packed >> 55, packed >> 47 & 0xFF, packed >> 31 & 0xFFFF, packed & 0x7FFF_FFFF)
}

/// Empty if the file cannot be read.
fn read_settings() -> Vec<ActiveMod> {
    let Some(settings) = std::env::var_os("LOCALAPPDATA") else { return Vec::new() };
    let path = std::path::Path::new(&settings)
        .join(r"Larian Studios\Baldur's Gate 3\PlayerProfiles\Public\modsettings.lsx");
    std::fs::read_to_string(path).map(|contents| modules_in(&contents)).unwrap_or_default()
}

fn modules_in(settings: &str) -> Vec<ActiveMod> {
    let modules = settings.split(r#"<node id="ModuleShortDesc">"#).skip(1);
    modules
        .map(|module| {
            let module = module.split("</node>").next().unwrap_or_default();
            ActiveMod {
                name: attribute(module, "Name"),
                version: attribute(module, "Version64").and_then(|number| number.parse().ok()),
                uuid: attribute(module, "UUID"),
                folder: attribute(module, "Folder"),
            }
        })
        .collect()
}

fn attribute(module: &str, id: &str) -> Option<String> {
    let (_, after_id) = module.split_once(&format!(r#"<attribute id="{id}""#))?;
    let (attribute, _) = after_id.split_once("/>")?;
    let (_, value) = attribute.split_once(r#"value=""#)?;
    let (value, _) = value.split_once('"')?;
    let text = value.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'");
    Some(text.replace("&amp;", "&").replace(['\r', '\n'], " "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_are_listed_in_order_without_the_games_modules() {
        let settings = r#"<node id="Mods"><children>
            <node id="ModuleShortDesc">
                <attribute id="Folder" type="LSString" value="GustavX"/>
                <attribute id="Name" type="LSString" value="GustavX"/>
                <attribute id="UUID" type="guid" value="cb555efe-2d9e-131f-8195-a89329d218ea"/>
                <attribute id="Version64" type="int64" value="36028797018963968"/>
            </node>
            <node id="ModuleShortDesc">
                <attribute id="Name" type="LSString" value="Bows &amp; &lt;Arrows&gt;"/>
                <attribute id="Version64" type="int64" value="145241946983300916"/>
            </node>
            <node id="ModuleShortDesc"><attribute id="Folder" type="LSString" value="DiceSet_06"/></node>
            <node id="ModuleShortDesc"><attribute id="Folder" type="LSString" value="DiceSet_Mine"/></node>
        </children></node>"#;
        let mods = lines(modules_in(settings), |folder| (folder == "DiceSet_Mine").then(|| "Dice.pak".to_owned()));
        assert_eq!(mods, ["Bows & <Arrows> | 4.8.400.7143220 | - | - | -", "- | - | - | DiceSet_Mine | Dice.pak"]);
    }

    #[test]
    fn the_main_modules_of_the_game_are_listed_with_their_versions() {
        let module = |folder: &str, version| ActiveMod { folder: Some(folder.to_owned()), version, ..Default::default() };
        let loaded = [
            module("Shared", Some(145241946983300916)),
            module("SharedDev", Some(145241946983300916)),
            module("Gustav", None),
            module("GustavDev", Some(145241946983300916)),
            module("Honour", Some(145241946983300916)),
            module("MainUI", Some(145241946983300916)),
            module("GustavX", Some(145241946983300916)),
            module("Gustav Fixes", Some(36028797018963968)),
        ];
        let expected = [
            "Shared | 4.8.400.7143220",
            "SharedDev | 4.8.400.7143220",
            "Gustav | -",
            "GustavDev | 4.8.400.7143220",
            "MainUI | 4.8.400.7143220",
            "GustavX | 4.8.400.7143220",
        ];
        assert_eq!(base_game_lines(&loaded), expected);
    }

    #[test]
    fn settings_without_mods_give_none() {
        for settings in ["", r#"<node id="Mods"/>"#] {
            assert!(modules_in(settings).is_empty());
        }
    }
}
