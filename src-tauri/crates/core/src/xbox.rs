//! Xbox PC games may have a playable folder, a Windows package registration, or both.

use crate::installed::InstalledGame;
use quick_xml::{events::Event, Reader, XmlVersion};
use std::{collections::HashMap, path::Path};
use winreg::{enums::HKEY_CURRENT_USER, RegKey};

const PACKAGE_REGISTRY: &str =
    r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

fn game_config(text: &str) -> Option<(String, String)> {
    let mut reader = Reader::from_str(text);
    let mut identity = None;
    let mut title = None;
    let mut playable = false;
    loop {
        match reader.read_event().ok()? {
            Event::Start(element) | Event::Empty(element) => {
                let name = element.local_name();
                let key = match name.as_ref() {
                    "Identity" | "Executable" => "Name",
                    "ShellVisuals" => "DefaultDisplayName",
                    _ => continue,
                };
                if let Some(value) = element.try_get_attribute(key).ok()? {
                    let value = value.normalized_value(XmlVersion::Implicit1_0).ok()?;
                    match name.as_ref() {
                        "Identity" => identity = Some(value.to_ascii_lowercase()),
                        "ShellVisuals" => title = Some(value.into_owned()),
                        // Add-ons have metadata and a directory but no game executable.
                        "Executable" => playable |= value.to_ascii_lowercase().ends_with(".exe"),
                        _ => {}
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    playable.then_some((identity?, title?))
}

fn config_dir(folder: &Path) -> Option<std::path::PathBuf> {
    [folder.join("Content"), folder.to_path_buf()]
        .into_iter()
        .find(|dir| dir.join("MicrosoftGame.config").is_file())
}

pub(crate) fn has_config(folder: &Path) -> bool {
    config_dir(folder).is_some()
}

fn package_family(full_name: &str) -> Option<String> {
    // Name_Version_Architecture_ResourceId_PublisherId, including an empty ResourceId.
    let [name, _, _, _, publisher] = full_name.split('_').collect::<Vec<_>>().try_into().ok()?;
    (!name.is_empty() && !publisher.is_empty())
        .then(|| format!("{name}_{publisher}").to_ascii_lowercase())
}

pub(crate) fn discover(roots: &[crate::detect::InstallRoot]) -> Vec<InstalledGame> {
    let registry = RegKey::predef(HKEY_CURRENT_USER).open_subkey(PACKAGE_REGISTRY);
    let mut packages: HashMap<String, Vec<InstalledGame>> = HashMap::new();
    if let Ok(registry) = registry {
        for full_name in registry.enum_keys().flatten() {
            let Some(family) = package_family(&full_name) else { continue; };
            let Ok(key) = registry.open_subkey(&full_name) else { continue; };
            let Ok(path) = key.get_value::<String, _>("PackageRootFolder") else { continue; };
            if !Path::new(&path).is_absolute() {
                continue;
            }
            let title = key.get_value::<String, _>("DisplayName").unwrap_or_default();
            // Unidentified packages are hidden unless a known game references this exact family.
            let game = InstalledGame {
                path,
                title,
                platform: "Xbox".into(),
                package_family: Some(family),
                catalog_only: true,
                ..Default::default()
            };
            if let Some((identity, _)) = full_name.split_once('_') {
                packages.entry(identity.to_ascii_lowercase()).or_default().push(game);
            }
        }
    }
    let mut games = Vec::new();
    for root in roots.iter().filter(|root| root.platform == "Xbox") {
        let Ok(folders) = std::fs::read_dir(&root.path) else { continue; };
        for folder in folders.flatten() {
            let Some(dir) = config_dir(&folder.path()) else { continue; };
            let Ok(text) = std::fs::read_to_string(dir.join("MicrosoftGame.config")) else { continue; };
            let Some((identity, title)) = game_config(&text) else { continue; };
            if let Some(registered) = packages.remove(&identity) {
                for mut game in registered {
                    game.path = dir.to_string_lossy().into_owned();
                    game.title = title.clone();
                    game.catalog_only = false;
                    game.product_type = Some("game".into());
                    games.push(game);
                }
            }
        }
    }
    for package in packages.into_values().flatten() {
        // Some Store installs have a protected manifest. Current-user registration
        // and a live directory suffice here; the catalog still has to identify a game.
        if Path::new(&package.path).is_dir() {
            games.push(package);
        }
    }
    games
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_config_reads_identity_and_requires_a_playable_executable() {
        let config = r#"<Game><Identity Name="SEGAofAmericaInc.ScarletPen" />
            <ShellVisuals DefaultDisplayName="Soul Hackers &amp; Friends" />
            <ExecutableList><Executable Name="Game.exe"/></ExecutableList></Game>"#;
        assert_eq!(game_config(config), Some(("segaofamericainc.scarletpen".into(), "Soul Hackers & Friends".into())));
        let dlc = config.replace(r#"<Executable Name="Game.exe"/>"#, "");
        assert!(game_config(&dlc).is_none());
        assert_eq!(package_family("Microsoft.MinecraftUWP_1.0.0.0_x64__8wekyb3d8bbwe"),
            Some("microsoft.minecraftuwp_8wekyb3d8bbwe".into()));
    }
}
