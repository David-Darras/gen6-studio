// Copyright (C) 2026  David Darras
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

//! The two online helpers of the text editors: the official texts of an ability (PokéAPI, no key) and the translation of a text into the
//! other languages (DeepL, with the key of the user). Nothing is sent without a click of the user.
//!
//! The requests go through `curl`, which Windows 10 and later has: the studio needs no network library. The request, with the key, goes to
//! `curl` on its standard input, so the key is not in the list of processes.

use crate::text::LANGUAGES;
use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};

/// The code that PokéAPI gives each language of [`LANGUAGES`]: Japanese (kana), Japanese (kanji), English, French, Italian, German, Spanish, Korean.
const POKEAPI_CODES: [&str; 8] = ["ja-hrkt", "ja", "en", "fr", "it", "de", "es", "ko"];
/// The version group of the games that the studio edits: its descriptions are the ones of the game.
const GAME_VERSION: &str = "omega-ruby-alpha-sapphire";

/// The texts of an ability, in the eight languages of [`LANGUAGES`]. A language that the source does not have is `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Official {
    pub names: [Option<String>; 8],
    pub descriptions: [Option<String>; 8],
}

/// The answer of a server.
struct Reply {
    status: u32,
    body: String,
}

/// A text in the form of a quoted value of a `curl` configuration.
fn quote(value: &str) -> String {
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The configuration that `curl` reads on its standard input. A form makes a POST request, else the request is a GET.
fn config(url: &str, headers: &[String], form: &[(String, String)]) -> String {
    let mut text = String::from("silent\nshow-error\nmax-time = 30\n");
    text.push_str(&format!("url = {}\n", quote(url)));
    for header in headers {
        text.push_str(&format!("header = {}\n", quote(header)));
    }
    for (name, value) in form {
        text.push_str(&format!("data-urlencode = {}\n", quote(&format!("{name}={value}"))));
    }
    text.push_str("write-out = \"\\n%{http_code}\"\n");
    text
}

/// Splits the output of `curl`: the body, then the code of the status on the last line.
fn split_reply(output: &str) -> Option<Reply> {
    let (body, status) = output.rsplit_once('\n')?;
    Some(Reply { status: status.trim().parse().ok()?, body: body.to_string() })
}

fn request(url: &str, headers: &[String], form: &[(String, String)]) -> Result<Reply, String> {
    let mut command = Command::new("curl");
    command.args(["-K", "-"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|_| "The program curl was not found. Windows 10 and later have it.".to_string())?;
    {
        let mut stdin = child.stdin.take().ok_or("curl did not start.")?;
        stdin.write_all(config(url, headers, form).as_bytes()).map_err(|e| format!("curl did not start: {e}"))?;
    }
    let output = child.wait_with_output().map_err(|e| format!("curl failed: {e}"))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(if message.is_empty() { "No answer from the server. Is the computer online?".to_string() } else { format!("No answer from the server: {message}") });
    }
    split_reply(&String::from_utf8_lossy(&output.stdout)).ok_or_else(|| "The answer of the server is not right.".to_string())
}

/// The text of a web page.
pub fn page(url: &str) -> Result<String, String> {
    let reply = request(url, &["User-Agent: Gen6Studio".to_string()], &[])?;
    match reply.status {
        200 => Ok(reply.body),
        404 => Err("The server has no such page.".to_string()),
        status => Err(format!("The server answered with the error {status}.")),
    }
}

/// The name of an ability in the address of PokéAPI: small letters, a dash between the words, no other sign.
pub fn ability_slug(english: &str) -> String {
    english.trim().to_lowercase().chars().filter_map(|c| if c == ' ' { Some('-') } else if c.is_ascii_alphanumeric() || c == '-' { Some(c) } else { None }).collect()
}

fn language_of(entry: &Value) -> Option<&str> {
    entry.get("language")?.get("name")?.as_str()
}

/// Reads the answer of PokéAPI for an ability.
pub fn parse_official(json: &str) -> Result<Official, String> {
    let value: Value = serde_json::from_str(json).map_err(|_| "The answer of PokéAPI is not right.".to_string())?;
    let mut official = Official::default();
    for (place, code) in POKEAPI_CODES.iter().enumerate() {
        if let Some(name) = value["names"].as_array().and_then(|names| names.iter().find(|n| language_of(n) == Some(code))).and_then(|n| n["name"].as_str()) {
            official.names[place] = Some(name.trim().to_string());
        }
        let texts: Vec<&Value> = value["flavor_text_entries"].as_array().map(|list| list.iter().filter(|e| language_of(e) == Some(code)).collect()).unwrap_or_default();
        // The text of the games of the studio, else the newest one.
        let found = texts.iter().find(|e| e["version_group"]["name"].as_str() == Some(GAME_VERSION)).or(texts.last());
        if let Some(text) = found.and_then(|e| e["flavor_text"].as_str()) {
            official.descriptions[place] = Some(text.replace('\u{c}', " ").trim().to_string());
        }
    }
    // A new ability may have only the short English effect.
    if official.descriptions[2].is_none() {
        let effect = value["effect_entries"].as_array().and_then(|list| list.iter().find(|e| language_of(e) == Some("en"))).and_then(|e| e["short_effect"].as_str());
        official.descriptions[2] = effect.map(|text| text.trim().to_string());
    }
    Ok(official)
}

/// Asks PokéAPI for the official texts of an ability from its English name. None: PokéAPI does not know this name.
pub fn official_ability(english: &str) -> Result<Option<Official>, String> {
    let slug = ability_slug(english);
    if slug.is_empty() {
        return Err("Write the English name first.".to_string());
    }
    let reply = request(&format!("https://pokeapi.co/api/v2/ability/{slug}/"), &[], &[])?;
    match reply.status {
        200 => parse_official(&reply.body).map(Some),
        404 => Ok(None),
        status => Err(format!("PokéAPI answered with the code {status}.")),
    }
}

/// The code that DeepL gives a language of [`LANGUAGES`] as the source of a text.
fn deepl_source(language: usize) -> &'static str {
    ["JA", "JA", "EN", "FR", "IT", "DE", "ES", "KO"][language.min(7)]
}

/// The code that DeepL gives a language of [`LANGUAGES`] as the target of a text.
fn deepl_target(language: usize) -> &'static str {
    ["JA", "JA", "EN-US", "FR", "IT", "DE", "ES", "KO"][language.min(7)]
}

/// The server of DeepL for a key: the keys of the free plan end with `:fx`.
fn deepl_host(key: &str) -> &'static str {
    if key.trim().ends_with(":fx") { "https://api-free.deepl.com" } else { "https://api.deepl.com" }
}

/// Makes a text safe for DeepL: the signs of XML are written as entities, and each tag of the game in square brackets (a color, a size, a
/// pause...) is put in an element that DeepL leaves as it is.
pub fn protect_tags(text: &str) -> String {
    let escaped = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut out = String::new();
    let mut rest = escaped.as_str();
    while let Some(start) = rest.find('[') {
        let Some(length) = rest[start..].find(']') else { break };
        out.push_str(&rest[..start]);
        out.push_str("<x>");
        out.push_str(&rest[start..=start + length]);
        out.push_str("</x>");
        rest = &rest[start + length + 1..];
    }
    out.push_str(rest);
    out
}

/// The opposite of [`protect_tags`].
pub fn restore_tags(text: &str) -> String {
    text.replace("<x>", "").replace("</x>", "").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")
}

/// Reads the answer of DeepL: the translated texts, in the order of the request.
pub fn parse_translation(json: &str) -> Result<Vec<String>, String> {
    let value: Value = serde_json::from_str(json).map_err(|_| "The answer of DeepL is not right.".to_string())?;
    let list = value["translations"].as_array().ok_or("The answer of DeepL has no translation.")?;
    Ok(list.iter().map(|t| restore_tags(t["text"].as_str().unwrap_or(""))).collect())
}

/// Translates texts from a language of [`LANGUAGES`] to another with DeepL. The tags of the game stay as they are. The answer has one text
/// for each text.
pub fn translate(key: &str, from: usize, to: usize, texts: &[String]) -> Result<Vec<String>, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Write the DeepL key first.".to_string());
    }
    let mut form: Vec<(String, String)> = texts.iter().map(|t| ("text".to_string(), protect_tags(t))).collect();
    form.push(("source_lang".into(), deepl_source(from).into()));
    form.push(("target_lang".into(), deepl_target(to).into()));
    form.push(("tag_handling".into(), "xml".into()));
    form.push(("ignore_tags".into(), "x".into()));
    form.push(("preserve_formatting".into(), "1".into()));
    let reply = request(&format!("{}/v2/translate", deepl_host(key)), &[format!("Authorization: DeepL-Auth-Key {key}")], &form)?;
    match reply.status {
        200 => {
            let translated = parse_translation(&reply.body)?;
            if translated.len() != texts.len() {
                return Err("DeepL gave a wrong number of texts.".to_string());
            }
            Ok(translated)
        }
        403 => Err("DeepL does not accept this key.".to_string()),
        456 => Err("The quota of the DeepL key is used.".to_string()),
        status => Err(format!("DeepL answered with the code {status}.")),
    }
}

/// The name of a language, for the messages.
pub fn language_name(language: usize) -> &'static str {
    LANGUAGES.get(language).map_or("?", |l| l.name)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn the_slug_follows_pokeapi() {
        assert_eq!(ability_slug("Quick Start"), "quick-start");
        assert_eq!(ability_slug(" Soul-Heart "), "soul-heart");
        assert_eq!(ability_slug("Mind's Eye!"), "minds-eye");
    }

    #[test]
    fn the_tags_of_the_game_survive_a_translation() {
        let text = "Raises the [color #FF8800]Sp. Atk[/color] & <more>\n[page]Next";
        let safe = protect_tags(text);
        assert_eq!(safe, "Raises the <x>[color #FF8800]</x>Sp. Atk<x>[/color]</x> &amp; &lt;more&gt;\n<x>[page]</x>Next");
        assert_eq!(restore_tags(&safe), text);
    }

    #[test]
    fn the_config_keeps_the_key_and_the_texts_in_quotes() {
        let text = config("https://x.test/a", &["Authorization: K \"1\"".into()], &[("text".into(), "a\nb\\c".into())]);
        assert!(text.contains("header = \"Authorization: K \\\"1\\\"\""));
        assert!(text.contains("data-urlencode = \"text=a\\nb\\\\c\""));
        assert!(text.contains("write-out"));
    }

    #[test]
    fn the_reply_is_split_from_its_status() {
        let reply = split_reply("{\"a\":1}\n200").unwrap();
        assert_eq!((reply.status, reply.body.as_str()), (200, "{\"a\":1}"));
        assert!(split_reply("no status").is_none());
    }

    #[test]
    fn the_official_texts_come_from_the_games_of_the_studio() {
        let json = r#"{"names":[{"name":"Pression","language":{"name":"fr"}},{"name":"Pressure","language":{"name":"en"}}],
          "flavor_text_entries":[
            {"flavor_text":"Old text.","language":{"name":"en"},"version_group":{"name":"ruby-sapphire"}},
            {"flavor_text":"The Pokémon\nraises the PP.\u000cMore.","language":{"name":"en"},"version_group":{"name":"omega-ruby-alpha-sapphire"}},
            {"flavor_text":"Newest.","language":{"name":"en"},"version_group":{"name":"sword-shield"}},
            {"flavor_text":"Texte.","language":{"name":"fr"},"version_group":{"name":"sword-shield"}}]}"#;
        let official = parse_official(json).unwrap();
        assert_eq!(official.names[2].as_deref(), Some("Pressure"));
        assert_eq!(official.names[3].as_deref(), Some("Pression"));
        assert_eq!(official.names[7], None);
        assert_eq!(official.descriptions[2].as_deref(), Some("The Pokémon\nraises the PP. More."));
        assert_eq!(official.descriptions[3].as_deref(), Some("Texte."));
    }

    #[test]
    fn the_translations_are_read_in_order() {
        let json = r#"{"translations":[{"text":"<x>[page]</x>Bonjour &amp; salut"},{"text":"Deux"}]}"#;
        assert_eq!(parse_translation(json).unwrap(), vec!["[page]Bonjour & salut".to_string(), "Deux".to_string()]);
        assert!(parse_translation("{}").is_err());
    }

    #[test]
    fn the_server_follows_the_kind_of_key() {
        assert_eq!(deepl_host("abc:fx"), "https://api-free.deepl.com");
        assert_eq!(deepl_host("abc"), "https://api.deepl.com");
    }

    /// Needs the network: `cargo test -p gen6-core -- --ignored online`.
    #[test]
    #[ignore]
    fn pokeapi_knows_pressure_and_not_an_invented_name() {
        let official = official_ability("Pressure").unwrap().unwrap();
        assert_eq!(official.names[3].as_deref(), Some("Pression"));
        assert!(official.descriptions[2].as_deref().unwrap().contains("PP usage"));
        assert!(official_ability("Zzzz Invented").unwrap().is_none());
    }
}
