//! The language of what the player reads. The program's own words are English;
//! a language's file (`locales/`) has others for a setting's key
//! (`setting.<key>.label`) or for the English words themselves. What it lacks
//! stays in English. The log and the settings file are always English.

use std::borrow::Cow;
use std::fmt::Display;
use std::sync::atomic::{AtomicUsize, Ordering};

pub const LANGUAGE: &str = "ROCKSTCHE_LANGUAGE";

struct Catalog {
    tag: &'static str,
    name: &'static str,
    aliases: &'static [&'static str],
    /// Sorted by the key.
    messages: &'static [(&'static str, &'static str)],
}

include!(concat!(env!("OUT_DIR"), "/locales.rs"));

/// The language chosen: its place in [`CATALOGS`], and past them English.
static SELECTED: AtomicUsize = AtomicUsize::new(usize::MAX);

/// The one shown while none is chosen, the same way.
static HOME: AtomicUsize = AtomicUsize::new(usize::MAX);

fn find(tag: &str) -> Option<usize> {
    let tag = tag.trim().split(['.', '@']).next().unwrap_or_default().replace('_', "-");
    let mut candidate = tag.as_str();
    loop {
        let found = CATALOGS.iter().position(|c| {
            c.tag.eq_ignore_ascii_case(candidate) || c.aliases.iter().any(|a| a.eq_ignore_ascii_case(candidate))
        });
        if found.is_some() {
            return found;
        }
        (candidate, _) = candidate.rsplit_once('-')?;
    }
}

/// The languages there are besides English: the tag and the name.
pub fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    CATALOGS.iter().map(|c| (c.tag, c.name))
}

/// Shows the player's texts in `tag` from now on; in English for no language,
/// or for one there is not.
pub fn set_language(tag: Option<&str>) {
    SELECTED.store(tag.and_then(find).unwrap_or(usize::MAX), Ordering::Release);
}

/// The language while none is chosen: the one asked for in [`LANGUAGE`], else
/// [`start_in`]'s.
pub fn initialize() {
    match std::env::var(LANGUAGE) {
        Ok(tag) => set_language(Some(&tag)),
        Err(_) => SELECTED.store(HOME.load(Ordering::Acquire), Ordering::Release),
    }
}

/// Shows the player's texts in `tag` while no other language is chosen.
/// English without it.
pub fn start_in(tag: &str) {
    HOME.store(find(tag).unwrap_or(usize::MAX), Ordering::Release);
    initialize();
}

/// [`start_in`]'s language.
pub fn home() -> &'static str {
    CATALOGS.get(HOME.load(Ordering::Acquire)).map_or("en", |c| c.tag)
}

fn current() -> Option<&'static Catalog> {
    CATALOGS.get(SELECTED.load(Ordering::Acquire))
}

pub fn language() -> &'static str {
    current().map_or("en", |c| c.tag)
}

fn message(catalog: &Catalog, key: &str) -> Option<&'static str> {
    catalog.messages.binary_search_by_key(&key, |&(k, _)| k).ok().map(|i| catalog.messages[i].1)
}

/// What the language chosen has for `key`. `None` in English.
pub fn lookup(key: &str) -> Option<&'static str> {
    message(current()?, key)
}

/// `text`, English, in the language chosen.
pub fn say(text: &str) -> &str {
    match lookup(text) {
        Some(other) => other,
        None => text,
    }
}

/// [`say`] for a text that may have been put together already: with figures in
/// it, which the language's file has as `{0}`, `{1}`..., or of several
/// sentences, each of which it may have.
pub fn say_any<'a>(text: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    let text = text.into();
    let said = current().and_then(|catalog| {
        message(catalog, &text).map(Cow::Borrowed).or_else(|| put_together(catalog, &text).map(Cow::Owned))
    });
    said.unwrap_or(text)
}

fn put_together(catalog: &Catalog, text: &str) -> Option<String> {
    let sentence = |one: &str| {
        let whole = |one: &str| message(catalog, one).map(str::to_owned).or_else(|| counted(catalog, one));
        // A few words and a colon before what it is about: `Not there: ...`.
        let known = |one: &str| {
            whole(one).or_else(|| {
                let (head, about) = one.split_once(": ")?;
                let head = message(catalog, &format!("{head}:"))?;
                let said = whole(about).or_else(|| Some(whole(about.strip_suffix('.')?)? + "."));
                Some(format!("{head} {}", said.unwrap_or_else(|| about.to_owned())))
            })
        };
        known(one).or_else(|| Some(known(one.strip_suffix('.')?)? + "."))
    };
    if !text.contains(". ") {
        return sentence(text);
    }
    let last = text.matches(". ").count();
    let mut found = false;
    let said: Vec<String> = text.split(". ").enumerate().map(|(i, part)| {
        let part = if i < last { format!("{part}.") } else { part.to_owned() };
        let other = sentence(&part);
        found |= other.is_some();
        other.unwrap_or(part)
    }).collect();
    found.then(|| said.join(" "))
}

/// What the language has for a text with its figures taken out, with them.
fn counted(catalog: &Catalog, text: &str) -> Option<String> {
    let mut template = String::with_capacity(text.len() + 8);
    let mut figures: Vec<&str> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        let figure = &rest[start..];
        let end = figure.find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | ',' | ':')).unwrap_or(figure.len());
        // What ends the sentence is not the figure's.
        let figure = figure[..end].trim_end_matches(['.', ',', ':']);
        template.push_str(&rest[..start]);
        template.push_str(&format!("{{{}}}", figures.len()));
        figures.push(figure);
        rest = &rest[start + figure.len()..];
    }
    if figures.is_empty() {
        return None;
    }
    template.push_str(rest);
    let figures: Vec<&dyn Display> = figures.iter().map(|f| f as &dyn Display).collect();
    Some(fill(message(catalog, &template)?, &figures))
}

/// `template`, English, in the language chosen, with `args` for its `{0}`, `{1}`...
pub fn say_with(template: &str, args: &[&dyn Display]) -> String {
    fill(say(template), args)
}

fn fill(mut message: &str, args: &[&dyn Display]) -> String {
    use std::fmt::Write;

    let mut out = String::with_capacity(message.len());
    while let Some((before, rest)) = message.split_once('{') {
        out.push_str(before);
        if let Some((index, after)) = rest.split_once('}')
            && let Ok(index) = index.parse::<usize>()
            && let Some(value) = args.get(index)
        {
            write!(out, "{value}").unwrap();
            message = after;
        } else {
            out.push('{');
            message = rest;
        }
    }
    out.push_str(message);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn a_language_is_found_by_its_tag_whatever_its_form() {
        let tag = |text: &str| find(text).map(|i| CATALOGS[i].tag);
        assert_eq!(tag("pt-BR"), Some("pt-BR"));
        assert_eq!(tag("pt_BR.UTF-8"), Some("pt-BR"));
        assert_eq!(tag(" pt "), Some("pt-BR"));
        assert_eq!(tag("de-AT"), Some("de"));
        assert_eq!(tag("en"), None);
        assert_eq!(tag(""), None);
    }

    #[test]
    fn numbered_places_take_the_arguments_and_other_braces_stay() {
        assert_eq!(fill("{1} de {0} ({0})", &[&"dois", &1]), "1 de dois (dois)");
        assert_eq!(fill("sem {2}, {nome}, {", &[&"a"]), "sem {2}, {nome}, {");
    }

    #[test]
    fn a_text_put_together_is_said_with_its_figures_and_by_its_sentences() {
        const CATALOG: Catalog = Catalog {
            tag: "xx", name: "", aliases: &[],
            messages: &[
                ("Close it", "Feche"),
                ("It is full, {0} of {1} GB", "Cheio, {0} de {1} GB"),
                ("Not there:", "Falta:"),
                ("Wait.", "Espere."),
                ("{0}, this can take long", "{0}, pode demorar"),
            ],
        };
        let said = |text: &str| put_together(&CATALOG, text);
        assert_eq!(said("It is full, 7.9 of 8,0 GB").as_deref(), Some("Cheio, 7.9 de 8,0 GB"));
        assert_eq!(said("1:07, this can take long").as_deref(), Some("1:07, pode demorar"));
        assert_eq!(said("Close it.").as_deref(), Some("Feche."));
        assert_eq!(said("Wait. Not known. Close it.").as_deref(), Some("Espere. Not known. Feche."));
        assert_eq!(said("Not there: Close it.").as_deref(), Some("Falta: Feche."));
        assert_eq!(said("Not there: 0x12 of it.").as_deref(), Some("Falta: 0x12 of it."));
        assert_eq!(said("Not known"), None);
        assert_eq!(said("7 are not. Nor these"), None);
    }

    /// The places of `text`: `{0}`...
    fn places(text: &str) -> BTreeSet<&str> {
        text.split('{').skip(1).filter_map(|rest| rest.split_once('}')).map(|(place, _)| place).collect()
    }

    #[test]
    fn every_language_is_sorted_and_keeps_the_places_of_its_english() {
        assert!(CATALOGS.iter().any(|c| c.tag == "pt-BR"));
        for catalog in CATALOGS {
            for pair in catalog.messages.windows(2) {
                assert!(pair[0].0 < pair[1].0, "{}: {:?}", catalog.tag, pair[1].0);
            }
            for &(key, text) in catalog.messages {
                assert!(!text.trim().is_empty(), "{}: {key:?}", catalog.tag);
                if !key.starts_with("setting.") {
                    assert_eq!(places(key), places(text), "{}: {key:?}", catalog.tag);
                }
            }
        }
    }
}
