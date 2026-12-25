//! Translation of what is said on a page, by the service the user chose.
//!
//! LibreTranslate can run at home, so it goes first: nothing leaves the house.

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::time::Duration;

const MAX_TEXTS: usize = 100;
const MAX_LENGTH: usize = 10_000;

pub struct Translator {
    libre_url: String,
    libre_key: String,
    deepl_key: String,
    deepl_url: String,
}

impl Translator {
    /// With the keys saved in the settings, or `LIBRETRANSLATE_URL`...
    pub fn from_stored(stored: &HashMap<String, String>) -> Self {
        let read = |key: &str| {
            stored
                .get(key)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
                .or_else(|| std::env::var(key.to_uppercase()).ok())
                .unwrap_or_default()
        };
        let deepl_key = read("deepl_api_key");
        // Free keys have their own address.
        let host = if deepl_key.ends_with(":fx") {
            "api-free"
        } else {
            "api"
        };
        Self {
            libre_url: read("libretranslate_url"),
            libre_key: read("libretranslate_api_key"),
            deepl_url: format!("https://{host}.deepl.com/v2/translate"),
            deepl_key,
        }
    }

    /// `to` is a language like `fr`. The one it is in is found out.
    pub async fn translate(&self, texts: &[String], to: &str) -> Result<Vec<String>> {
        if texts.len() > MAX_TEXTS || texts.iter().map(String::len).sum::<usize>() > MAX_LENGTH {
            bail!("This is too much text to translate at once");
        }
        if !(2..=8).contains(&to.len()) || !to.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
        {
            bail!("Unknown language");
        }
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()?;
        let (request, name) = if !self.libre_url.is_empty() {
            let url = format!("{}/translate", self.libre_url.trim_end_matches('/'));
            let mut body = json!({ "q": texts, "source": "auto", "target": to, "format": "text" });
            if !self.libre_key.is_empty() {
                body["api_key"] = json!(self.libre_key);
            }
            (client.post(url).json(&body), "LibreTranslate")
        } else if !self.deepl_key.is_empty() {
            let target = match to.to_uppercase().as_str() {
                "EN" => "EN-US".to_string(),
                "PT" => "PT-PT".to_string(),
                other => other.to_string(),
            };
            let request = client
                .post(&self.deepl_url)
                .header(
                    "Authorization",
                    format!("DeepL-Auth-Key {}", self.deepl_key),
                )
                .json(&json!({ "text": texts, "target_lang": target }));
            (request, "DeepL")
        } else {
            bail!("No translation service is set. Add LibreTranslate or DeepL to the API keys");
        };

        let response = request
            .send()
            .await
            .map_err(|e| anyhow!("{name} cannot be reached: {}", e.without_url()))?;
        let status = response.status();
        let answer: Value = response.json().await.unwrap_or_default();
        if !status.is_success() {
            let reason = answer["error"].as_str().or(answer["message"].as_str());
            bail!("{name} refused: {}", reason.unwrap_or(status.as_str()));
        }
        let found: Option<Vec<String>> = if name == "DeepL" {
            let all = answer["translations"].as_array();
            all.and_then(|all| {
                all.iter()
                    .map(|t| Some(t["text"].as_str()?.into()))
                    .collect()
            })
        } else {
            let all = answer["translatedText"].as_array();
            all.and_then(|all| all.iter().map(|t| Some(t.as_str()?.into())).collect())
        };
        found
            .filter(|found| found.len() == texts.len())
            .with_context(|| format!("{name} gave an answer that cannot be read"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wiremock::matchers::{body_partial_json, header, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn said() -> Vec<String> {
        vec!["Bonjour".into()]
    }

    #[tokio::test]
    async fn the_service_at_home_goes_first() {
        let web = MockServer::start().await;
        Mock::given(path("/translate"))
            .and(body_partial_json(
                json!({ "q": ["Bonjour"], "target": "en" }),
            ))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "translatedText": ["Hello"] })),
            )
            .mount(&web)
            .await;
        let mut stored = HashMap::from([
            ("libretranslate_url".to_string(), format!("{}/", web.uri())),
            ("deepl_api_key".to_string(), "abc:fx".to_string()),
        ]);
        let translator = Translator::from_stored(&stored);
        assert_eq!(
            translator.translate(&said(), "en").await.unwrap(),
            ["Hello"]
        );
        assert!(translator.translate(&said(), "e/n").await.is_err());

        Mock::given(header("Authorization", "DeepL-Auth-Key abc:fx"))
            .and(body_partial_json(json!({ "target_lang": "EN-US" })))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!({ "translations": [{ "text": "Hi" }] })),
            )
            .mount(&web)
            .await;
        stored.remove("libretranslate_url");
        let mut translator = Translator::from_stored(&stored);
        assert!(translator.deepl_url.contains("api-free"));
        translator.deepl_url = format!("{}/v2/translate", web.uri());
        assert_eq!(translator.translate(&said(), "en").await.unwrap(), ["Hi"]);
    }

    #[tokio::test]
    async fn a_refusal_is_told_in_the_words_of_the_service() {
        let web = MockServer::start().await;
        Mock::given(path("/translate"))
            .respond_with(
                ResponseTemplate::new(403).set_body_json(json!({ "error": "Invalid API key" })),
            )
            .mount(&web)
            .await;
        let stored = HashMap::from([("libretranslate_url".to_string(), web.uri())]);
        let translator = Translator::from_stored(&stored);
        let refused = translator.translate(&said(), "en").await.unwrap_err();
        assert!(refused.to_string().contains("Invalid API key"));
    }
}
