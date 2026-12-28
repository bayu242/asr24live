//! Language options for Settings ▸ Language.
//!
//! Every model speaks a different set — this reads the **real catalog
//! data** (`catalog.json`, generated from transcribe.cpp's `catalog/`)
//! for the model currently selected in the form:
//!
//! | model | languages |
//! |---|---|
//! | `whisper-large-v3-turbo` | 100 |
//! | `qwen3-asr-0.6b` | 30 |
//! | `nemotron-3.5-asr-streaming-0.6b` | 32 regional BCP-47 codes |
//! | `parakeet-tdt-0.6b-v2` | English only |
//!
//! The config keeps the bare code (`id`, `en-US`); the field shows the
//! English name. Regional variants are collapsed to the plain name
//! unless the model lists more than one region of that language — so
//! nemotron shows `English (United States)` / `English (United
//! Kingdom)` while `ja-JP` reads as `Japanese` and upstream's odd
//! `ar-AR` as `Arabic` instead of `Arabic (Argentina)`.
//!
//! With no model selected (fresh install) or a model carrying no
//! language metadata (`sava`, `silero-vad`), the union of the whole
//! catalog stands in so the pick-list is never empty.

use std::fmt;
use std::path::Path;

/// The daemon auto-detects when the config value is `auto` (or null).
pub const AUTO: &str = crate::form::LANGUAGE_AUTO;

/// One pick-list entry: the BCP-47 code written to `config.json` plus
/// the English name shown in the field and the menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lang {
    pub code: String,
    pub label: String,
}

impl Lang {
    /// A lone entry — no list to compare regions against, so a regional
    /// code collapses to its language name.
    pub fn new(code: impl Into<String>) -> Lang {
        let code = code.into();
        let label = label_for(&code, &[]);
        Lang { code, label }
    }

    fn auto() -> Lang {
        Lang {
            code: AUTO.to_string(),
            label: "Auto-detect".to_string(),
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// `auto` first, then exactly the languages the selected model
/// advertises, sorted by name.
pub fn options(model: &str) -> Vec<Lang> {
    let mut codes = languages_of(model);
    codes.sort();
    codes.dedup();

    let mut list: Vec<Lang> = codes
        .iter()
        .map(|code| Lang {
            code: code.clone(),
            label: label_for(code, &codes),
        })
        .collect();
    list.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.code.cmp(&b.code)));
    list.insert(0, Lang::auto());
    list
}

/// The config's current `language` as the option to preselect. A code
/// the model does not advertise stays visible (with a warning under the
/// field) instead of silently turning into `auto`.
pub fn selected(options: &[Lang], code: &str) -> Option<Lang> {
    let code = code.trim();
    let code = if code.is_empty() { AUTO } else { code };
    options
        .iter()
        .find(|l| l.code == code)
        .cloned()
        .or_else(|| Some(Lang::new(code)))
}

/// Whether the selected model can transcribe `code`.
///
/// `auto`/empty always pass; a model with no catalog entry or no
/// language metadata (VAD tools) cannot contradict anything, so it
/// passes too.
pub fn supported(model: &str, code: &str) -> bool {
    let code = code.trim();
    if code.is_empty() || code == AUTO {
        return true;
    }
    match asr24live_models::variant_for_file(Path::new(model.trim())) {
        Some(v) if v.is_asr() && !v.languages.is_empty() => v.languages.iter().any(|l| l == code),
        _ => true,
    }
}

/// The English name of a language code (`id` → `Indonesian`); unknown
/// codes come back verbatim.
pub fn name(code: &str) -> String {
    label_for(code, &[])
}

/// The base language of a code: `en-US` → `en`, `pt-BR` → `pt`.
pub fn base(code: &str) -> &str {
    code.split('-').next().unwrap_or(code)
}

/// The exact entry with `code`, when `options` has it.
pub fn find(options: &[Lang], code: &str) -> Option<Lang> {
    options.iter().find(|l| l.code == code).cloned()
}

/// The Model-library language filter: `Any language` (empty code) plus
/// every **base** language the catalog advertises, name-sorted.
///
/// Base languages, not the exact BCP-47 codes: the question is "does
/// this model speak Indonesian?", and a model advertising `en-US` does
/// answer English. It also keeps the labels short enough for the filter
/// pill.
pub fn filter_options() -> Vec<Lang> {
    let mut codes: Vec<String> = asr24live_models::all_languages()
        .iter()
        .map(|code| base(code).to_string())
        .collect();
    codes.sort();
    codes.dedup();

    let mut list: Vec<Lang> = codes.iter().map(Lang::new).collect();
    list.sort_by(|a, b| a.label.cmp(&b.label).then_with(|| a.code.cmp(&b.code)));
    list.insert(
        0,
        Lang {
            code: String::new(),
            label: "Any language".to_string(),
        },
    );
    list
}

/// The model's advertised codes, or the catalog union when nothing
/// usable is selected (no file yet, a non-ASR tool, no metadata).
fn languages_of(model: &str) -> Vec<String> {
    match asr24live_models::variant_for_file(Path::new(model.trim())) {
        Some(v) if v.is_asr() && !v.languages.is_empty() => v.languages.clone(),
        _ => asr24live_models::all_languages(),
    }
}

/// Resolve a code to its display label. `siblings` is the list it lives
/// in — it decides whether the region is worth showing.
fn label_for(code: &str, siblings: &[String]) -> String {
    if code == AUTO {
        return "Auto-detect".to_string();
    }
    let base = code.split('-').next().unwrap_or(code).to_ascii_lowercase();
    let Some(name) = base_name(&base) else {
        return code.to_string();
    };
    let Some(region) = code.split_once('-').map(|(_, region)| region) else {
        return name.to_string();
    };

    // Only disambiguate when the model lists several regions of this
    // language; otherwise the region is noise ("Japanese (Japan)") or
    // an upstream quirk ("Arabic (Argentina)" for `ar-AR`).
    let regions = siblings
        .iter()
        .filter(|c| c.starts_with(&format!("{base}-")))
        .count();
    match (regions > 1, region_name(region)) {
        (true, Some(region)) => format!("{name} ({region})"),
        _ => name.to_string(),
    }
}

fn base_name(base: &str) -> Option<&'static str> {
    NAMES
        .iter()
        .find(|(code, _)| *code == base)
        .map(|(_, name)| *name)
}

fn region_name(region: &str) -> Option<&'static str> {
    REGIONS
        .iter()
        .find(|(code, _)| *code == region)
        .map(|(_, name)| *name)
}

/// ISO 639 base codes → English names: every base code in the catalog
/// (a unit test keeps this honest).
const NAMES: &[(&str, &str)] = &[
    ("ab", "Abkhazian"),
    ("af", "Afrikaans"),
    ("am", "Amharic"),
    ("ar", "Arabic"),
    ("as", "Assamese"),
    ("az", "Azerbaijani"),
    ("ba", "Bashkir"),
    ("be", "Belarusian"),
    ("bg", "Bulgarian"),
    ("bn", "Bengali"),
    ("bo", "Tibetan"),
    ("br", "Breton"),
    ("bs", "Bosnian"),
    ("ca", "Catalan"),
    ("ceb", "Cebuano"),
    ("cs", "Czech"),
    ("cy", "Welsh"),
    ("da", "Danish"),
    ("de", "German"),
    ("el", "Greek"),
    ("en", "English"),
    ("eo", "Esperanto"),
    ("es", "Spanish"),
    ("et", "Estonian"),
    ("eu", "Basque"),
    ("fa", "Persian"),
    ("fi", "Finnish"),
    ("fil", "Filipino"),
    ("fo", "Faroese"),
    ("fr", "French"),
    ("ga", "Irish"),
    ("gl", "Galician"),
    ("gn", "Guarani"),
    ("gu", "Gujarati"),
    ("gv", "Manx"),
    ("ha", "Hausa"),
    ("haw", "Hawaiian"),
    ("he", "Hebrew"),
    ("hi", "Hindi"),
    ("hr", "Croatian"),
    ("ht", "Haitian Creole"),
    ("hu", "Hungarian"),
    ("hy", "Armenian"),
    ("ia", "Interlingua"),
    ("id", "Indonesian"),
    ("is", "Icelandic"),
    ("it", "Italian"),
    // Legacy Whisper spellings kept by the catalog for `he` / `jv`.
    ("iw", "Hebrew"),
    ("ja", "Japanese"),
    ("jw", "Javanese"),
    ("ka", "Georgian"),
    ("kk", "Kazakh"),
    ("km", "Khmer"),
    ("kn", "Kannada"),
    ("ko", "Korean"),
    ("ky", "Kyrgyz"),
    ("la", "Latin"),
    ("lb", "Luxembourgish"),
    ("ln", "Lingala"),
    ("lo", "Lao"),
    ("lt", "Lithuanian"),
    ("lv", "Latvian"),
    ("mg", "Malagasy"),
    ("mi", "Māori"),
    ("mk", "Macedonian"),
    ("ml", "Malayalam"),
    ("mn", "Mongolian"),
    ("mr", "Marathi"),
    ("ms", "Malay"),
    ("mt", "Maltese"),
    ("my", "Burmese"),
    ("nb", "Norwegian Bokmål"),
    ("ne", "Nepali"),
    ("nl", "Dutch"),
    ("nn", "Norwegian Nynorsk"),
    ("no", "Norwegian"),
    ("oc", "Occitan"),
    ("pa", "Punjabi"),
    ("pl", "Polish"),
    ("ps", "Pashto"),
    ("pt", "Portuguese"),
    ("ro", "Romanian"),
    ("ru", "Russian"),
    ("sa", "Sanskrit"),
    ("sco", "Scots"),
    ("sd", "Sindhi"),
    ("si", "Sinhala"),
    ("sk", "Slovak"),
    ("sl", "Slovenian"),
    ("sn", "Shona"),
    ("so", "Somali"),
    ("sq", "Albanian"),
    ("sr", "Serbian"),
    ("su", "Sundanese"),
    ("sv", "Swedish"),
    ("sw", "Swahili"),
    ("ta", "Tamil"),
    ("te", "Telugu"),
    ("tg", "Tajik"),
    ("th", "Thai"),
    ("tk", "Turkmen"),
    ("tl", "Tagalog"),
    ("tr", "Turkish"),
    ("tt", "Tatar"),
    ("uk", "Ukrainian"),
    ("ur", "Urdu"),
    ("uz", "Uzbek"),
    ("vi", "Vietnamese"),
    ("war", "Waray"),
    ("yi", "Yiddish"),
    ("yo", "Yoruba"),
    ("yue", "Cantonese"),
    ("zh", "Chinese"),
];

/// The regions the catalog uses (BCP-47 region subtags are uppercase).
const REGIONS: &[(&str, &str)] = &[
    ("AR", "Argentina"),
    ("BG", "Bulgaria"),
    ("BR", "Brazil"),
    ("CA", "Canada"),
    ("CN", "China"),
    ("CZ", "Czechia"),
    ("DE", "Germany"),
    ("DK", "Denmark"),
    ("EE", "Estonia"),
    ("ES", "Spain"),
    ("FI", "Finland"),
    ("FR", "France"),
    ("GB", "United Kingdom"),
    ("HR", "Croatia"),
    ("HU", "Hungary"),
    ("IN", "India"),
    ("IT", "Italy"),
    ("JP", "Japan"),
    ("KR", "South Korea"),
    ("NL", "Netherlands"),
    ("NO", "Norway"),
    ("PL", "Poland"),
    ("PT", "Portugal"),
    ("RO", "Romania"),
    ("RU", "Russia"),
    ("SE", "Sweden"),
    ("SK", "Slovakia"),
    ("TR", "Türkiye"),
    ("UA", "Ukraine"),
    ("US", "United States"),
    ("VN", "Vietnam"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(list: &[Lang]) -> Vec<&str> {
        list.iter().map(|l| l.code.as_str()).collect()
    }

    #[test]
    fn options_follow_the_selected_model() {
        // whisper turbo: 100 advertised languages + auto.
        let whisper = options("whisper-large-v3-turbo-Q4_K_M.gguf");
        assert_eq!(whisper.len(), 101, "{:?}", codes(&whisper));
        assert_eq!(whisper[0].code, AUTO);
        assert_eq!(whisper[0].label, "Auto-detect");
        assert!(
            codes(&whisper).contains(&"sw"),
            "Swahili is in whisper's set"
        );

        // qwen3-asr: 30 — no Swahili, Indonesian yes.
        let qwen = options("Qwen3-ASR-0.6B-Q4_K_M.gguf");
        assert_eq!(qwen.len(), 31);
        assert!(codes(&qwen).contains(&"id"));
        assert!(!codes(&qwen).contains(&"sw"));
        assert!(qwen.iter().any(|l| l.label == "Indonesian"));

        // English-only checkpoint model: auto + English.
        let english = options("whisper-base.en-Q4_K_M.gguf");
        assert_eq!(codes(&english), [AUTO, "en"]);
    }

    #[test]
    fn regional_codes_only_show_the_region_when_ambiguous() {
        let nemotron = options("nemotron-3.5-asr-streaming-0.6b-Q4_K_M.gguf");
        let label = |code: &str| {
            nemotron
                .iter()
                .find(|l| l.code == code)
                .map(|l| l.label.clone())
                .unwrap_or_default()
        };
        // Several English/Spanish regions → disambiguated…
        assert_eq!(label("en-US"), "English (United States)");
        assert_eq!(label("en-GB"), "English (United Kingdom)");
        assert_eq!(label("es-US"), "Spanish (United States)");
        // …single-region languages read as the plain name…
        assert_eq!(label("ja-JP"), "Japanese");
        assert_eq!(label("zh-CN"), "Chinese");
        // …and upstream's `ar-AR` never reads as Argentina.
        assert_eq!(label("ar-AR"), "Arabic");
    }

    #[test]
    fn no_model_means_the_catalog_union_and_every_label_is_real() {
        let all = options("");
        assert_eq!(all[0].code, AUTO);
        assert!(all.len() > 100, "{}", all.len());
        // Every advertised code has an English name (the table covers
        // the whole catalog).
        for lang in &all[1..] {
            assert_ne!(lang.label, lang.code, "no name for {}", lang.code);
        }
        // Sorted by label after auto.
        let labels: Vec<&str> = all[1..].iter().map(|l| l.label.as_str()).collect();
        let mut sorted = labels.clone();
        sorted.sort();
        assert_eq!(labels, sorted);
    }

    #[test]
    fn models_without_language_data_do_not_break_the_field() {
        // `sava` is a VAD entry: no languages in the catalog.
        let list = options("sava-Q8_0.gguf");
        assert!(list.len() > 100, "falls back to the union");
        assert!(supported("sava-Q8_0.gguf", "sw"), "no data → no warning");
    }

    #[test]
    fn supported_matches_the_catalog() {
        let qwen = "Qwen3-ASR-0.6B-Q4_K_M.gguf";
        assert!(supported(qwen, "id"));
        assert!(supported(qwen, "en"));
        // Exact BCP-47: qwen advertises `en`, not `en-US`.
        assert!(!supported(qwen, "en-US"));
        assert!(!supported(qwen, "sw"));
        assert!(supported(qwen, AUTO));
        assert!(supported(qwen, ""));
        // Unknown file (legacy local model) → no data to contradict.
        assert!(supported("/nowhere/custom.gguf", "sw"));
    }

    #[test]
    fn selected_keeps_an_unsupported_code_visible() {
        let qwen = options("Qwen3-ASR-0.6B-Q4_K_M.gguf");
        assert_eq!(selected(&qwen, "id").unwrap().code, "id");
        assert_eq!(selected(&qwen, "").unwrap().code, AUTO);
        // Saved earlier with a model that spoke Swahili: the value stays
        // on screen (the Settings row warns), it is not rewritten.
        let stale = selected(&qwen, "sw").unwrap();
        assert_eq!(stale.code, "sw");
        assert_eq!(stale.label, "Swahili");
    }

    #[test]
    fn names_fall_back_to_the_code() {
        assert_eq!(name("id"), "Indonesian");
        assert_eq!(name("xx"), "xx");
    }

    #[test]
    fn base_codes_and_filter_options() {
        assert_eq!(base("en-US"), "en");
        assert_eq!(base("zh"), "zh");
        assert_eq!(base("pt-BR"), "pt");

        let opts = filter_options();
        assert_eq!(opts[0].code, "");
        assert_eq!(opts[0].label, "Any language");
        // Base languages only — no regional codes in the filter.
        assert!(opts[1..].iter().all(|l| !l.code.contains('-')));
        // Sorted by name, and every base has a real English name.
        let labels: Vec<&str> = opts[1..].iter().map(|l| l.label.as_str()).collect();
        let mut sorted = labels.clone();
        sorted.sort();
        assert_eq!(labels, sorted);
        for lang in &opts[1..] {
            assert_ne!(lang.label, lang.code, "no name for {}", lang.code);
        }
        assert!(opts
            .iter()
            .any(|l| l.code == "id" && l.label == "Indonesian"));
        assert!(opts
            .iter()
            .any(|l| l.code == "yue" && l.label == "Cantonese"));
        // `en` and `en-US` collapse to one English entry.
        assert_eq!(opts.iter().filter(|l| l.code == "en").count(), 1);
    }
}
