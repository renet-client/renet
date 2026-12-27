//! Chat message translation: Google & LibreTranslate POST request builders and parsers.

use renet_engine::parse_json;
use renet_engine::serde_json::{Value, json};

pub const TRANSLATE_PROVIDER_GOOGLE: i32 = 0;
pub const TRANSLATE_PROVIDER_LIBRE: i32 = 1;

pub const DEFAULT_GOOGLE_TRANSLATE_URL: &str = "https://translate.googleapis.com/translate_a/single";
pub const DEFAULT_LIBRE_TRANSLATE_URL: &str = "https://libretranslate.com/translate";
pub const DEFAULT_TRANSLATE_TARGET: &str = "auto";
pub const DEFAULT_TRANSLATE_CMD: &str = "!t";

/// Parsed `<cmd> <lang> <message>` command typed into the chat input box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranslateInputCommand<'a> {
    pub lang: &'a str,
    pub text: &'a str,
}

/// Parses `<cmd> <lang> <message>` from trimmed chat input.
pub fn parse_translate_input_command<'a>(
    input: &'a str,
    cmd: &str,
) -> Option<TranslateInputCommand<'a>> {
    let prefix = cmd.trim();
    let trimmed = input.trim();
    if prefix.is_empty() || !trimmed.starts_with(prefix) {
        return None;
    }
    let after_cmd = &trimmed[prefix.len()..];
    let first_ws = after_cmd.chars().next()?;
    if !first_ws.is_whitespace() {
        return None;
    }
    let rest = after_cmd.trim_start();
    let mut split = rest.splitn(2, char::is_whitespace);
    let lang = split.next()?.trim();
    let text = split.next()?.trim_start();
    if lang.is_empty() || text.is_empty() {
        return None;
    }
    Some(TranslateInputCommand { lang, text })
}

/// Language choice entry exposed to the QoL translation settings dropdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLanguageOption {
    pub label: String,
    pub code: String,
}

/// Live translation state attached to a single `ChatLine`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatTranslationState {
    Pending { status: String },
    Ready { text: String, language: String },
    Error(String),
}

/// Parsed translation payload from Google or LibreTranslate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TranslatedMessage {
    pub text: String,
    pub language: String,
}

/// Encodes text using `application/x-www-form-urlencoded` percent-encoding.
pub fn url_encode_form(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Formats a detected provider language code as a short uppercase ISO label (e.g. `"ru"` -> `"RU"`).
pub fn format_iso_lang_short(raw: &str) -> String {
    raw.trim().to_ascii_uppercase()
}

/// Maps regional localization codes to provider-supported language codes.
pub fn normalize_provider_lang_code(raw: &str, provider: i32) -> String {
    let code = raw.trim();
    if code.is_empty() || code.eq_ignore_ascii_case("auto") {
        return "en".to_owned();
    }
    if code.eq_ignore_ascii_case("zh-Hans")
        || code.eq_ignore_ascii_case("zh-CN")
        || code.eq_ignore_ascii_case("zh-SG")
    {
        return if provider == TRANSLATE_PROVIDER_GOOGLE {
            "zh-CN".to_owned()
        } else {
            "zh".to_owned()
        };
    }
    if code.eq_ignore_ascii_case("zh-Hant")
        || code.eq_ignore_ascii_case("zh-TW")
        || code.eq_ignore_ascii_case("zh-HK")
        || code.eq_ignore_ascii_case("zh-MO")
    {
        return if provider == TRANSLATE_PROVIDER_GOOGLE {
            "zh-TW".to_owned()
        } else {
            "zt".to_owned()
        };
    }
    if code.eq_ignore_ascii_case("sr-Latn") || code.eq_ignore_ascii_case("sr-Cyrl") {
        return "sr".to_owned();
    }
    if code.eq_ignore_ascii_case("bs-Latn") {
        return "bs".to_owned();
    }
    if code.eq_ignore_ascii_case("pt-BR") {
        return if provider == TRANSLATE_PROVIDER_LIBRE {
            "pt".to_owned()
        } else {
            "pt-BR".to_owned()
        };
    }
    code.to_ascii_lowercase()
}

/// Resolves `"auto"` (As in client) using the active client localization language codes.
pub fn resolve_translate_target(
    configured_target: &str,
    client_lang_codes: &[String],
    provider: i32,
) -> String {
    let trimmed = configured_target.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(DEFAULT_TRANSLATE_TARGET) {
        let client_code = client_lang_codes.first().map(String::as_str).unwrap_or("en");
        return normalize_provider_lang_code(client_code, provider);
    }
    normalize_provider_lang_code(trimmed, provider)
}

/// Builds a POST request `(url, form_urlencoded_bytes)` for Google's free translate endpoint.
pub fn build_google_translate_post(text: &str, target_lang: &str) -> (&'static str, Vec<u8>) {
    let body = format!(
        "client=gtx&sl=auto&dt=t&tl={}&q={}",
        url_encode_form(target_lang),
        url_encode_form(text),
    );
    (DEFAULT_GOOGLE_TRANSLATE_URL, body.into_bytes())
}

/// Builds a JSON POST request `(url, json_body)` for LibreTranslate.
pub fn build_libre_translate_post(
    endpoint: &str,
    api_key: &str,
    text: &str,
    target_lang: &str,
) -> (String, String) {
    let trimmed = endpoint.trim();
    let url = if trimmed.is_empty() {
        DEFAULT_LIBRE_TRANSLATE_URL.to_owned()
    } else {
        trimmed.to_owned()
    };
    let mut payload = json!({
        "q": text,
        "source": "auto",
        "target": target_lang,
        "format": "text",
    });
    if !api_key.trim().is_empty()
        && let Some(obj) = payload.as_object_mut()
    {
        obj.insert("api_key".to_owned(), Value::String(api_key.trim().to_owned()));
    }
    (url, payload.to_string())
}

/// Parses Google's nested array JSON response into translated text + detected language.
pub fn parse_google_translate_response(bytes: &[u8]) -> Result<TranslatedMessage, String> {
    let val = parse_json(bytes).map_err(|_| "Response is not JSON".to_owned())?;
    let Some(arr) = val.as_array() else {
        return Err("Unexpected response format".to_owned());
    };
    if arr.len() < 3 {
        return Err("Unexpected response format".to_owned());
    }
    let Some(sentences) = arr[0].as_array() else {
        return Err("No translated sentences".to_owned());
    };
    let mut text = String::new();
    for item in sentences {
        if let Some(chunk) = item.as_array().and_then(|s| s.first()).and_then(Value::as_str) {
            text.push_str(chunk);
        }
    }
    if text.is_empty() {
        return Err("Empty translation".to_owned());
    }
    let language = arr[2].as_str().unwrap_or("").to_owned();
    Ok(TranslatedMessage { text, language })
}

/// Parses LibreTranslate's JSON response (`translatedText` + `detectedLanguage` or `error`).
pub fn parse_libre_translate_response(bytes: &[u8]) -> Result<TranslatedMessage, String> {
    let val = parse_json(bytes).map_err(|_| "Response is not JSON".to_owned())?;
    let Some(obj) = val.as_object() else {
        return Err("Response is not object".to_owned());
    };
    if let Some(err) = obj.get("error") {
        let msg = err.as_str().unwrap_or("Translation error");
        return Err(msg.to_owned());
    }
    let text = obj
        .get("translatedText")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "No translatedText".to_owned())?
        .to_owned();
    let language = obj
        .get("detectedLanguage")
        .and_then(Value::as_object)
        .and_then(|d| d.get("language"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    Ok(TranslatedMessage { text, language })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_post_uses_form_urlencoded_body_and_parses_segments() {
        let (url, body) = build_google_translate_post("Привет мир & 100%", "en");
        assert_eq!(url, DEFAULT_GOOGLE_TRANSLATE_URL);
        let body_str = String::from_utf8(body).unwrap();
        assert!(body_str.starts_with("client=gtx&sl=auto&dt=t&tl=en&q="));
        assert!(body_str.contains("%26"));
        assert!(!url.contains('?'));

        let resp = r#"[
            [["Hello ", "Привет "], ["world", "мир"]],
            null,
            "ru"
        ]"#
        .as_bytes();
        let parsed = parse_google_translate_response(resp).unwrap();
        assert_eq!(parsed.text, "Hello world");
        assert_eq!(parsed.language, "ru");
    }

    #[test]
    fn libre_post_and_error_parsing_work() {
        let (url, json_str) = build_libre_translate_post("", "secret", "bonjour", "ru");
        assert_eq!(url, DEFAULT_LIBRE_TRANSLATE_URL);
        assert!(json_str.contains("\"target\":\"ru\""));
        assert!(json_str.contains("\"api_key\":\"secret\""));

        let ok = r#"{"translatedText":"привет","detectedLanguage":{"confidence":92.0,"language":"fr"}}"#.as_bytes();
        let parsed = parse_libre_translate_response(ok).unwrap();
        assert_eq!(parsed.text, "привет");
        assert_eq!(parsed.language, "fr");

        let err = br#"{"error":"Invalid API key"}"#;
        assert_eq!(parse_libre_translate_response(err), Err("Invalid API key".to_owned()));
    }

    #[test]
    fn resolves_client_language_and_regional_codes() {
        let ru = vec!["ru".to_owned()];
        assert_eq!(resolve_translate_target("auto", &ru, TRANSLATE_PROVIDER_GOOGLE), "ru");
        assert_eq!(resolve_translate_target("zh-Hans", &ru, TRANSLATE_PROVIDER_GOOGLE), "zh-CN");
        assert_eq!(resolve_translate_target("zh-Hans", &ru, TRANSLATE_PROVIDER_LIBRE), "zh");
        assert_eq!(resolve_translate_target("sr-Cyrl", &ru, TRANSLATE_PROVIDER_GOOGLE), "sr");
        assert_eq!(normalize_provider_lang_code("EN", TRANSLATE_PROVIDER_GOOGLE), "en");
        assert_eq!(format_iso_lang_short("ru"), "RU");
        assert_eq!(format_iso_lang_short(" zh-cn "), "ZH-CN");
    }

    #[test]
    fn parses_translate_input_command_and_trims_outer_whitespace() {
        let parsed = parse_translate_input_command("   !t   DE   hello   world  ", "!t").unwrap();
        assert_eq!(parsed.lang, "DE");
        assert_eq!(parsed.text, "hello   world");

        assert_eq!(parse_translate_input_command("!t en", "!t"), None);
        assert_eq!(parse_translate_input_command("!t", "!t"), None);
        assert_eq!(parse_translate_input_command("!translate en hi", "!t"), None);
        assert_eq!(parse_translate_input_command("!t en hi", ""), None);
    }
}
