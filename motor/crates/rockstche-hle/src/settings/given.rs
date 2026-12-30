//! What the ROCKSTCHE launcher chose, put into the settings file before a
//! run (`rockstche play`).
//!
//! A choice goes into the file only where the launcher's value is another
//! than the one it gave last (kept in a small file of its own): what the
//! player changes in F10 after that stays, until the launcher's value
//! changes again. Nothing is given by an environment variable, which would
//! fix the option in F10.

use std::collections::BTreeMap;
use std::path::Path;

/// The launcher's choices given last, beside the settings file.
pub const MEMORY: &str = "launcher-escolhas.txt";

use super::{Pick, definitions, file, parse, read_ini, save_ini};

/// The option's value in the settings file at `path`, `None` at its default
/// or with no file.
pub fn value(path: &Path, key: &str) -> Option<String> {
    let text = read_ini(path).ok()??;
    let def = definitions().find(|d| d.key == key)?;
    let file = file::File::parse(&text);
    let last = file.entries().filter(|e| e.key == key).last()?.value.to_owned();
    parse(def, &last)?.map(|i| def.choices[i].text.to_owned())
}

/// Puts `choices` (an option's key and its value's text) into the settings
/// file at `path`, those the launcher has not given before (`given`), and
/// `always` whatever was given. One the launcher gave before and has no
/// longer goes back to its default. Says what went in, for the log.
pub fn give(
    path: &Path,
    given: &Path,
    choices: &[(String, String)],
    always: &[(String, String)],
) -> std::io::Result<Vec<String>> {
    let before: BTreeMap<String, String> = std::fs::read_to_string(given)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned()))
        .collect();
    let previous = read_ini(path)?;
    let text = previous.clone().unwrap_or_else(file::default_text);
    let mut file = file::File::parse(&text);
    let mut said = Vec::new();
    let mut now = before.clone();
    let new = choices.iter().filter(|(k, v)| before.get(k) != Some(v));
    let gone: Vec<(String, String)> = before
        .keys()
        .filter(|key| !choices.iter().any(|(k, _)| k == *key))
        .map(|key| (key.clone(), "default".to_owned()))
        .collect();
    for (key, _) in &gone {
        now.remove(key);
    }
    for (key, value) in gone.iter().chain(new).chain(always) {
        let Some(def) = definitions().find(|d| d.key == *key && !d.at_launch()) else { continue };
        let pick: Pick = match parse(def, value) {
            Some(pick) => pick,
            None => {
                said.push(format!("{key}: \"{value}\" is not a value of it, left as it is"));
                continue;
            }
        };
        let text = pick.map_or("default", |i| def.choices[i].text);
        file.set(key, text, def.page);
        said.push(format!("{key}={text}"));
        if choices.iter().any(|(k, _)| k == key) {
            now.insert(key.clone(), value.clone());
        }
    }
    let text = file.text();
    if previous.as_deref() != Some(text.as_str()) {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        save_ini(path, previous.as_deref(), &text)?;
    }
    if now != before {
        let lines: String = now.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
        std::fs::write(given, lines)?;
    }
    Ok(said)
}

/// With no settings file at `path` yet, starts one from the earlier
/// engine's at `old`: the picture's options whose key and value this engine
/// has too, but for `skip`. The title's own untested ones start at their
/// default. The earlier file stays as it is, for going back.
pub fn start_from(path: &Path, old: &Path, skip: &[&str]) -> std::io::Result<Vec<String>> {
    if path.exists() {
        return Ok(Vec::new());
    }
    let Some(text) = read_ini(old)? else { return Ok(Vec::new()) };
    let mut new = file::File::parse(&file::default_text());
    let mut said = Vec::new();
    for e in file::File::parse(&text).entries() {
        let Some(def) = definitions().find(|d| d.key == e.key) else { continue };
        if def.page != rockstche_game::settings::Page::Picture || def.at_launch() || skip.contains(&e.key) {
            continue;
        }
        if let Some(Some(i)) = parse(def, e.value) {
            new.set(def.key, def.choices[i].text, def.page);
            said.push(format!("{}={}", def.key, def.choices[i].text));
        }
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    save_ini(path, None, &new.text())?;
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(key: &str, value: &str) -> (String, String) {
        (key.to_owned(), value.to_owned())
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rockstche-given-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_choice_changed_in_the_menu_stays_until_the_launcher_s_changes() {
        let dir = folder("menu");
        let (ini, given) = (dir.join("settings.ini"), dir.join("given.txt"));
        let dlss = [pair("upscaler", "dlss"), pair("upscaler_mode", "quality")];
        give(&ini, &given, &dlss, &[]).unwrap();
        assert_eq!(value(&ini, "upscaler").as_deref(), Some("dlss"));
        assert_eq!(value(&ini, "upscaler_mode").as_deref(), Some("quality"));
        assert_eq!(value(&ini, "vignette"), None);
        // F10 picks another one: the launcher's same value does not take it back.
        let text = std::fs::read_to_string(&ini).unwrap().replace("upscaler = dlss", "upscaler = fsr");
        std::fs::write(&ini, text).unwrap();
        assert!(give(&ini, &given, &dlss, &[]).unwrap().is_empty());
        assert_eq!(value(&ini, "upscaler").as_deref(), Some("fsr"));
        // The launcher's own change comes through, its other choices as they were.
        give(&ini, &given, &[pair("upscaler", "off"), pair("upscaler_mode", "quality")], &[]).unwrap();
        assert_eq!(value(&ini, "upscaler").as_deref(), Some("off"));
        // Default takes the choice out, and a value there is not leaves it.
        give(&ini, &given, &[pair("upscaler", "default"), pair("upscaler_mode", "enormous")], &[]).unwrap();
        assert_eq!(value(&ini, "upscaler"), None);
        assert_eq!(value(&ini, "upscaler_mode").as_deref(), Some("quality"));
        // What is asked for at every start.
        let kept = [pair("upscaler", "default"), pair("upscaler_mode", "quality")];
        give(&ini, &given, &kept, &[pair("perf_overlay", "full")]).unwrap();
        assert_eq!(value(&ini, "perf_overlay").as_deref(), Some("full"));
        assert_eq!(value(&ini, "upscaler_mode").as_deref(), Some("quality"));
        // A choice the launcher has no longer is the default again, once: what
        // F10 picks after that stays, and what it never gave is left alone.
        give(&ini, &given, &kept[..1], &[]).unwrap();
        assert_eq!(value(&ini, "upscaler_mode"), None);
        assert_eq!(value(&ini, "perf_overlay").as_deref(), Some("full"));
        let text = std::fs::read_to_string(&ini).unwrap().replace("upscaler_mode = default", "upscaler_mode = balanced");
        std::fs::write(&ini, text).unwrap();
        assert!(give(&ini, &given, &kept[..1], &[]).unwrap().is_empty());
        assert_eq!(value(&ini, "upscaler_mode").as_deref(), Some("balanced"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_new_file_starts_from_the_earlier_engine_s_picture_options() {
        let dir = folder("start");
        let (new, old) = (dir.join("new.ini"), dir.join("old.ini"));
        std::fs::write(
            &old,
            "[picture]\nupscaler = fsr\nupscaler_sharpening = 0.4\nlanguage = pt\ntaa = 0\nresolution = 2560x1440\n\
             [untested]\nbvh_quality = high\n",
        )
        .unwrap();
        start_from(&new, &old, &["taa"]).unwrap();
        assert_eq!(value(&new, "upscaler").as_deref(), Some("fsr"));
        assert_eq!(value(&new, "upscaler_sharpening").as_deref(), Some("0.4"));
        assert_eq!(value(&new, "taa"), None);
        assert_eq!(value(&new, "bvh_quality"), None);
        // Once there, it is the player's.
        std::fs::write(&old, "[picture]\nupscaler = off\n").unwrap();
        assert!(start_from(&new, &old, &[]).unwrap().is_empty());
        assert_eq!(value(&new, "upscaler").as_deref(), Some("fsr"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
