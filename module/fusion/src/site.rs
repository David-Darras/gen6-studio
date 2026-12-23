//! The data of a fusion, read from its page on Pokémon Infinite Fusion: name, stats, types, abilities, size and texts.

use serde_json::Value;

/// The names of the stats on the page, in the order of the data of a species.
const STATS: &[&str] = &["HP", "Attack", "Defense", "Speed", "Sp. Atk", "Sp. Def"];

/// The names of the types, in the order of the game.
const TYPES: &[&str] = &["normal", "fighting", "flying", "poison", "ground", "rock", "bug", "ghost", "steel", "fire", "water", "grass", "electric", "psychic", "ice", "dragon", "dark", "fairy"];

/// What the page says about a fusion.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub name: String,
    /// HP, Attack, Defense, Speed, Sp. Atk and Sp. Def.
    pub stats: [u8; 6],
    pub types: [u8; 2],
    pub abilities: Vec<String>,
    pub hidden_abilities: Vec<String>,
    pub category: String,
    /// In centimetres.
    pub height: u16,
    /// In hectograms.
    pub weight: u16,
    pub entry: String,
    /// The people who drew the picture of the page.
    pub artists: Vec<String>,
}

/// The address of the page of a fusion: the species that gives the head, then the one that gives the body.
pub fn address(first: u16, second: u16) -> String {
    format!("https://www.infinite-fusion.net/sprites/{first}.{second}")
}

/// Asks for the page and reads it.
pub fn fetch(first: u16, second: u16) -> Result<Sheet, String> {
    parse(&gen6_core::online::page(&address(first, second))?)
}

/// The page sends its content as pieces of text in scripts: this puts them together.
fn payload(page: &str) -> String {
    const START: &str = "self.__next_f.push([1,";
    let mut out = String::new();
    for piece in page.split(START).skip(1) {
        let mut reader = serde_json::Deserializer::from_str(piece).into_iter::<String>();
        if let Some(Ok(text)) = reader.next() {
            out.push_str(&text);
        }
    }
    out
}

/// The first JSON value after `"children":` that follows the label.
fn value_after(text: &str, label: &str) -> Option<Value> {
    let label = format!("\"children\":\"{label}\"");
    let rest = &text[text.find(&label)? + label.len()..];
    let rest = &rest[rest.find("\"children\":")? + "\"children\":".len()..];
    serde_json::Deserializer::from_str(rest).into_iter::<Value>().next()?.ok()
}

/// The values of all the `"name"` fields of a piece of the page.
fn names(piece: &str) -> Vec<String> {
    piece
        .split("\"name\":")
        .skip(1)
        .filter_map(|rest| serde_json::Deserializer::from_str(rest).into_iter::<String>().next()?.ok())
        .collect()
}

/// The first number of a text like "23.4 kg", times ten or a hundred.
fn measure(value: Option<Value>, factor: f64) -> Option<u16> {
    let number: f64 = value?.as_str()?.split_whitespace().next()?.parse().ok()?;
    Some((number * factor).round() as u16)
}

pub fn parse(page: &str) -> Result<Sheet, String> {
    let text = payload(page);
    let missing = |what: &str| format!("The page of the fusion has no {what}: the site changed, or this fusion does not exist.");
    let data = text.find("\"pokemonData\":").ok_or_else(|| missing("data"))?;
    let data: Value = serde_json::Deserializer::from_str(&text[data + "\"pokemonData\":".len()..]).into_iter().next().and_then(Result::ok).ok_or_else(|| missing("data"))?;
    let name = data["name"].as_str().ok_or_else(|| missing("name"))?.to_string();
    let artists = data["image"]["artists"].as_array().map(|list| list.iter().filter_map(|a| a.as_str().map(str::to_string)).collect()).unwrap_or_default();

    let mut stats = [0; 6];
    for (stat, label) in stats.iter_mut().zip(STATS) {
        *stat = value_after(&text, label).and_then(|v| v.as_u64()).and_then(|v| u8::try_from(v).ok()).ok_or_else(|| missing(label))?;
    }

    let at = text.find("\"/types/").ok_or_else(|| missing("type"))? + "\"/types/".len();
    let found: Vec<u8> = text[at..]
        .split('"')
        .next()
        .unwrap_or("")
        .split('-')
        .filter_map(|word| TYPES.iter().position(|t| *t == word).map(|place| place as u8))
        .collect();
    let types = match found.as_slice() {
        [only] => [*only, *only],
        [first, second, ..] => [*first, *second],
        [] => return Err(missing("type")),
    };

    let abilities_at = text.find("\"children\":\"Abilities\"").ok_or_else(|| missing("ability"))?;
    let rest = &text[abilities_at..];
    let line = &rest[..rest.find('\n').unwrap_or(rest.len())];
    let (abilities, hidden_abilities) = match line.find("\"children\":\"Hidden Abilities\"") {
        Some(hidden) => (names(&line[..hidden]), names(&line[hidden..])),
        None => (names(line), Vec::new()),
    };
    if abilities.is_empty() {
        return Err(missing("ability"));
    }

    // The text of the entry stands before the name of its author.
    let entry = text
        .find("\"href\":\"/dex/")
        .and_then(|at| {
            let before = &text[..at];
            let end = before.rfind("\"}],[\"$\",\"div\",null,{\"className\":\"mt-2\"")?;
            let start = before[..end].rfind("\"children\":\"")? + "\"children\":".len();
            serde_json::Deserializer::from_str(&before[start..=end]).into_iter::<String>().next()?.ok()
        })
        .unwrap_or_default();

    let category = value_after(&text, "Category").and_then(|v| v.as_str().map(|s| s.trim_end_matches(" Pokémon").to_string())).unwrap_or_default();
    let height = measure(value_after(&text, "Height"), 100.0).ok_or_else(|| missing("height"))?;
    let weight = measure(value_after(&text, "Weight"), 10.0).ok_or_else(|| missing("weight"))?;
    Ok(Sheet { name, stats, types, abilities, hidden_abilities, category, height, weight, entry, artists })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small page in the form of the site, with made-up content.
    fn page() -> String {
        let mut lines = String::from(r#"{"pokemonData":{"name":"Testmon","image":{"artists":["someone"]}}}"#);
        lines.push_str(r#"["by",{"children":"A made up text."}],["$","div",null,{"className":"mt-2","href":"/dex/someone"}]"#);
        for (place, stat) in STATS.iter().enumerate() {
            lines.push_str(&format!(r#"{{"children":"{stat}"}},{{"children":{}}}"#, 10 + place));
        }
        lines.push_str(r#"{"href":"/types/dark-fire"}"#);
        lines.push('\n');
        lines.push_str(r#"{"children":"Abilities"},{"name":"One"},{"name":"Two"},{"children":"Hidden Abilities"},{"name":"Three"}"#);
        lines.push('\n');
        lines.push_str(r#"{"children":"Category"},{"children":"Test Pokémon"},{"children":"Height"},{"children":"1.2 m"},{"children":"Weight"},{"children":"23.4 kg"}"#);
        format!("<script>self.__next_f.push([1,{}])</script>", Value::String(lines))
    }

    #[test]
    fn a_page_is_read() {
        let sheet = parse(&page()).unwrap();
        assert_eq!(sheet.name, "Testmon");
        assert_eq!(sheet.stats, [10, 11, 12, 13, 14, 15]);
        assert_eq!(sheet.types, [16, 9]);
        assert_eq!(sheet.abilities, ["One", "Two"]);
        assert_eq!(sheet.hidden_abilities, ["Three"]);
        assert_eq!((sheet.category.as_str(), sheet.height, sheet.weight), ("Test", 120, 234));
        assert_eq!(sheet.entry, "A made up text.");
        assert_eq!(sheet.artists, ["someone"]);
    }

    #[test]
    fn a_page_without_data_is_an_error() {
        assert!(parse("<html></html>").is_err());
    }
}
