use anyhow::{anyhow, Result};
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const COMICVINE_BASE_URL: &str = "https://comicvine.gamespot.com/api";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComicVineVolume {
    pub id: i64,
    pub name: String,
    pub count_of_issues: Option<i64>,
    pub start_year: Option<String>,
    pub publisher: Option<ComicVinePublisher>,
    pub image: Option<ComicVineImage>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComicVinePublisher {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComicVineImage {
    pub icon_url: Option<String>,
    pub medium_url: Option<String>,
    pub screen_url: Option<String>,
    pub small_url: Option<String>,
    pub super_url: Option<String>,
    pub thumb_url: Option<String>,
    pub tiny_url: Option<String>,
    pub original_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComicVineIssue {
    pub id: i64,
    pub name: Option<String>,
    pub issue_number: String,
    pub cover_date: Option<String>,
    pub description: Option<String>,
    pub image: Option<ComicVineImage>,
    pub volume: Option<ComicVineVolumeRef>,
    pub person_credits: Option<Vec<ComicVinePersonCredit>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComicVineVolumeRef {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComicVinePersonCredit {
    pub id: i64,
    pub name: String,
    pub role: String,
}

#[derive(Debug, Deserialize)]
#[allow(dead_code)]
struct ComicVineResponse<T> {
    pub status_code: i32,
    pub error: String,
    pub number_of_total_results: i64,
    pub results: T,
}

pub struct ComicVineService {
    api_key: String,
    client: reqwest::Client,
}

impl ComicVineService {
    pub fn new(api_key: String) -> Self {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_static("CosmicComics/3.0.0 (https://github.com/Nytuo/CosmicComics)"),
        );

        let client = reqwest::Client::builder()
            .default_headers(headers)
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_default();

        Self { api_key, client }
    }

    pub async fn search_volumes(&self, query: &str) -> Result<Vec<ComicVineVolume>> {
        if self.api_key.trim().is_empty() {
            return Err(anyhow!("ComicVine API key is missing."));
        }

        let url = format!("{}/search/", COMICVINE_BASE_URL);
        let resp = self
            .client
            .get(&url)
            .query(&[
                ("api_key", self.api_key.as_str()),
                ("format", "json"),
                ("resources", "volume"),
                ("query", query),
                ("limit", "10"),
            ])
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(anyhow!("ComicVine returned status: {}", resp.status()));
        }

        let data: ComicVineResponse<Vec<ComicVineVolume>> = resp.json().await?;
        if data.status_code != 1 {
            return Err(anyhow!("ComicVine error: {}", data.error));
        }

        Ok(data.results)
    }

    pub async fn get_issue(&self, volume_id: i64, issue_number: &str) -> Result<Option<ComicVineIssue>> {
        if self.api_key.trim().is_empty() {
            return Err(anyhow!("ComicVine API key is missing."));
        }

        let filter = format!("volume:{},issue_number:{}", volume_id, issue_number);
        let url = format!("{}/issues/", COMICVINE_BASE_URL);

        let resp = self
            .client
            .get(&url)
            .query(&[
                ("api_key", self.api_key.as_str()),
                ("format", "json"),
                ("filter", &filter),
                ("limit", "1"),
            ])
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(anyhow!("ComicVine returned status: {}", resp.status()));
        }

        let data: ComicVineResponse<Vec<ComicVineIssue>> = resp.json().await?;
        Ok(data.results.into_iter().next())
    }
}
