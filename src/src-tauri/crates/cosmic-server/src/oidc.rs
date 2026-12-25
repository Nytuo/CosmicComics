//! Signing in with an OpenID Connect provider, such as Authelia, Authentik or
//! Keycloak: authorization code, with state, nonce and PKCE.
//!
//! A sign-in is prepared by the client, happens in a browser, and comes back
//! there. The app waits for the result on its side.

use crate::error::{Error, Result};
use crate::random_hex;
use anyhow::{bail, Context};
use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
use chrono::Utc;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Url;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const FLOW_LIFE: Duration = Duration::from_secs(10 * 60);
const MAX_FLOWS: usize = 500;
/// Clocks of two machines are never quite the same.
const LEEWAY: i64 = 60;

#[derive(Debug, Clone)]
pub struct Settings {
    pub issuer: String,
    pub client_id: String,
    pub client_secret: Option<String>,
    /// On the sign-in button.
    pub name: String,
    /// Whether whoever the provider knows gets an account here.
    pub signup: bool,
}

impl Settings {
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> anyhow::Result<Option<Self>> {
        let (issuer, client_id) = match (get("COSMIC_OIDC_ISSUER"), get("COSMIC_OIDC_CLIENT_ID")) {
            (None, None) => return Ok(None),
            (Some(issuer), Some(id)) => (issuer.trim().to_string(), id.trim().to_string()),
            _ => bail!("Set both COSMIC_OIDC_ISSUER and COSMIC_OIDC_CLIENT_ID, or neither"),
        };
        trusted(&issuer).context("COSMIC_OIDC_ISSUER")?;
        if get("COSMIC_PUBLIC_URL").is_none() {
            bail!("Signing in with a provider needs COSMIC_PUBLIC_URL, the address of this server");
        }
        Ok(Some(Self {
            issuer,
            client_id,
            client_secret: get("COSMIC_OIDC_CLIENT_SECRET").map(|s| s.trim().into()),
            name: get("COSMIC_OIDC_NAME").unwrap_or_else(|| "OpenID".into()),
            signup: get("COSMIC_OIDC_SIGNUP").is_some_and(|v| crate::config::is_yes(&v)),
        }))
    }
}

/// The identity comes straight from the provider: what proves it is the
/// certificate of the connection, so there has to be one.
fn trusted(address: &str) -> anyhow::Result<Url> {
    let url = Url::parse(address).context("not a web address")?;
    let here = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if url.scheme() != "https" && !here {
        bail!("{address} must start with https://");
    }
    Ok(url)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// Of this browser.
    Browser,
    /// Of an app that waits, once its user has compared the code.
    App { device: String },
    /// The identity becomes a way into this account.
    Link { user: String },
}

/// Someone, as the provider knows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub subject: String,
    pub name: String,
}

struct Flow {
    purpose: Purpose,
    nonce: String,
    verifier: String,
    /// Shown by the app and by the browser.
    code: String,
    /// Held by the browser that started, so that no other can finish.
    browser: Option<String>,
    /// What the app asks with.
    poll: String,
    /// The answer waits for a click on a page that has this.
    confirm: Option<(String, Identity)>,
    /// The user the app may sign in.
    done: Option<String>,
    started: Instant,
}

/// What the client that begins gets.
pub struct Started {
    pub id: String,
    pub code: String,
    pub poll: String,
}

struct Provider {
    issuer: String,
    authorize: Url,
    token: Url,
    basic: bool,
}

pub struct Oidc {
    pub settings: Settings,
    redirect: String,
    http: reqwest::Client,
    provider: tokio::sync::Mutex<Option<(std::sync::Arc<Provider>, Instant)>>,
    flows: Mutex<HashMap<String, Flow>>,
}

fn expired() -> Error {
    Error::invalid("This sign-in has expired. Start again from the app")
}

impl Oidc {
    pub fn new(settings: Settings, public_url: &str) -> Result<Self> {
        Ok(Self {
            settings,
            redirect: format!(
                "{public_url}{}/auth/oidc/callback",
                cosmic_protocol::API_ROOT
            ),
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .redirect(reqwest::redirect::Policy::none())
                .build()?,
            provider: Default::default(),
            flows: Mutex::default(),
        })
    }

    fn flows(&self) -> std::sync::MutexGuard<'_, HashMap<String, Flow>> {
        let mut flows = self.flows.lock().unwrap_or_else(|e| e.into_inner());
        flows.retain(|_, flow| flow.started.elapsed() < FLOW_LIFE);
        flows
    }

    pub fn begin(&self, purpose: Purpose) -> Result<Started> {
        let mut flows = self.flows();
        if flows.len() >= MAX_FLOWS {
            return Err(Error::TooManyAttempts { seconds: 60 });
        }
        let started = Started {
            id: random_hex::<16>(),
            code: format!("{:06}", rand::random_range(0..1_000_000)),
            poll: random_hex::<32>(),
        };
        let flow = Flow {
            purpose,
            nonce: random_hex::<16>(),
            verifier: random_hex::<32>(),
            code: started.code.clone(),
            browser: None,
            poll: started.poll.clone(),
            confirm: None,
            done: None,
            started: Instant::now(),
        };
        flows.insert(started.id.clone(), flow);
        Ok(started)
    }

    /// Takes a browser to the provider. Returns where to, and the secret that
    /// browser has to come back with.
    pub async fn leave(&self, id: &str) -> Result<(String, String)> {
        let provider = self.provider().await?;
        let mut flows = self.flows();
        let flow = flows.get_mut(id).ok_or_else(expired)?;
        if flow.browser.is_some() {
            return Err(expired());
        }
        let browser = random_hex::<32>();
        flow.browser = Some(browser.clone());
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(flow.verifier.as_bytes()));
        let mut url = provider.authorize.clone();
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.settings.client_id)
            .append_pair("redirect_uri", &self.redirect)
            .append_pair("scope", "openid profile email")
            .append_pair("state", id)
            .append_pair("nonce", &flow.nonce)
            .append_pair("code_challenge", &challenge)
            .append_pair("code_challenge_method", "S256");
        Ok((url.to_string(), browser))
    }

    /// Learns who came back from the provider.
    pub async fn arrive(&self, id: &str, browser: &str, code: &str) -> Result<(Purpose, Identity)> {
        let (purpose, nonce, verifier) = {
            let flows = self.flows();
            let flow = flows
                .get(id)
                .filter(|f| f.browser.as_deref() == Some(browser) && f.confirm.is_none())
                .ok_or_else(expired)?;
            (
                flow.purpose.clone(),
                flow.nonce.clone(),
                flow.verifier.clone(),
            )
        };
        let identity = self.redeem(code, &nonce, &verifier).await.map_err(|e| {
            tracing::warn!("Sign-in with the provider failed: {e:#}");
            Error::Failed(
                "The sign-in service gave an unusable answer. The server's log has the details"
                    .into(),
            )
        })?;
        Ok((purpose, identity))
    }

    /// Keeps the answer until its page is confirmed. Returns the code to show
    /// and the secret of the page.
    pub fn ask(&self, id: &str, identity: Identity) -> Result<(String, String)> {
        let mut flows = self.flows();
        let flow = flows.get_mut(id).ok_or_else(expired)?;
        let secret = random_hex::<32>();
        flow.confirm = Some((secret.clone(), identity));
        Ok((flow.code.clone(), secret))
    }

    pub fn confirmed(&self, id: &str, secret: &str) -> Result<(Purpose, Identity)> {
        let mut flows = self.flows();
        let flow = flows.get_mut(id).ok_or_else(expired)?;
        match flow.confirm.take() {
            Some((known, identity)) if known == secret => Ok((flow.purpose.clone(), identity)),
            _ => Err(expired()),
        }
    }

    pub fn finish(&self, id: &str, user: String) {
        if let Some(flow) = self.flows().get_mut(id) {
            flow.done = Some(user);
        }
    }

    pub fn end(&self, id: &str) {
        self.flows().remove(id);
    }

    /// The user and the device of an app's sign-in, once it is done.
    pub fn poll(&self, poll: &str) -> Result<Option<(String, String)>> {
        let mut flows = self.flows();
        let found = flows.iter().find(|(_, flow)| flow.poll == poll);
        let (id, flow) = found.ok_or_else(expired)?;
        let Purpose::App { device } = &flow.purpose else {
            return Err(expired());
        };
        let Some(user) = flow.done.clone() else {
            return Ok(None);
        };
        let (id, device) = (id.clone(), device.clone());
        flows.remove(&id);
        Ok(Some((user, device)))
    }

    async fn provider(&self) -> Result<std::sync::Arc<Provider>> {
        let mut known = self.provider.lock().await;
        if let Some((provider, at)) = &*known {
            if at.elapsed() < Duration::from_secs(3600) {
                return Ok(provider.clone());
            }
        }
        let found = self.discover().await.map_err(|e| {
            tracing::error!("The sign-in service cannot be used: {e:#}");
            Error::Failed("The sign-in service cannot be reached".into())
        })?;
        let found = std::sync::Arc::new(found);
        *known = Some((found.clone(), Instant::now()));
        Ok(found)
    }

    async fn discover(&self) -> anyhow::Result<Provider> {
        let issuer = self.settings.issuer.trim_end_matches('/');
        let address = format!("{issuer}/.well-known/openid-configuration");
        let answer = self.http.get(address).send().await?.error_for_status()?;
        let answer: Value = serde_json::from_slice(&answer.bytes().await?)?;
        let text = |key: &str| {
            let value = answer[key].as_str();
            value.with_context(|| format!("the provider does not give its {key}"))
        };
        let named = text("issuer")?;
        if named.trim_end_matches('/') != issuer {
            bail!("the provider calls itself {named}: set COSMIC_OIDC_ISSUER to that");
        }
        let methods = answer["token_endpoint_auth_methods_supported"].as_array();
        Ok(Provider {
            issuer: named.to_string(),
            authorize: trusted(text("authorization_endpoint")?)?,
            token: trusted(text("token_endpoint")?)?,
            // The default when the provider does not say.
            basic: methods.is_none_or(|m| m.iter().any(|m| m == "client_secret_basic")),
        })
    }

    async fn redeem(&self, code: &str, nonce: &str, verifier: &str) -> anyhow::Result<Identity> {
        let provider = self
            .provider()
            .await
            .map_err(|e| anyhow::anyhow!("{e:?}"))?;
        let encode = |text: &str| utf8_percent_encode(text, NON_ALPHANUMERIC).to_string();
        let mut fields = vec![
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &self.redirect),
            ("code_verifier", verifier),
        ];
        let mut request = self.http.post(provider.token.clone());
        let id = &self.settings.client_id;
        match &self.settings.client_secret {
            Some(secret) if provider.basic => {
                request = request.basic_auth(encode(id), Some(encode(secret)));
            }
            Some(secret) => fields.extend([("client_id", id.as_str()), ("client_secret", secret)]),
            None => fields.push(("client_id", id)),
        }
        let answer = request.form(&fields).send().await?;
        let status = answer.status();
        let bytes = answer.bytes().await?;
        if !status.is_success() {
            let reason: String = String::from_utf8_lossy(&bytes).chars().take(300).collect();
            bail!("the token was refused ({status}): {reason}");
        }
        let answer: Value = serde_json::from_slice(&bytes)?;
        let token = answer["id_token"].as_str().context("no id_token")?;
        let claims = token.split('.').nth(1).context("the id_token is damaged")?;
        let claims = BASE64_URL_SAFE_NO_PAD.decode(claims.trim_end_matches('='))?;
        let claims = serde_json::from_slice(&claims)?;
        identity(&claims, &provider.issuer, id, nonce, Utc::now().timestamp())
    }
}

/// The token came over a connection the provider's certificate protects, which
/// stands for its signature (OpenID Connect Core, 3.1.3.7). The rest still has
/// to match.
fn identity(
    claims: &Value,
    issuer: &str,
    client: &str,
    nonce: &str,
    now: i64,
) -> anyhow::Result<Identity> {
    let text = |key: &str| claims[key].as_str().filter(|v| !v.trim().is_empty());
    if text("iss") != Some(issuer) {
        bail!("the id_token is from another issuer");
    }
    let meant = match &claims["aud"] {
        Value::Array(all) => {
            all.iter().any(|a| a == client) && (all.len() == 1 || text("azp") == Some(client))
        }
        one => one == client,
    };
    if !meant {
        bail!("the id_token is for another client");
    }
    if claims["exp"].as_f64().unwrap_or(0.0) as i64 + LEEWAY < now {
        bail!("the id_token has expired: check the clocks of both servers");
    }
    if text("nonce") != Some(nonce) {
        bail!("the id_token answers another sign-in");
    }
    let subject = text("sub").context("the id_token names nobody")?;
    let name = text("preferred_username")
        .or(text("name"))
        .or(text("email").and_then(|e| e.split('@').next()))
        .unwrap_or("Reader");
    Ok(Identity {
        subject: format!("{issuer}\n{subject}"),
        name: name.trim().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tokens_for_others_are_refused() {
        let good = json!({ "iss": "https://id.test", "aud": ["me", "you"], "azp": "me", "exp": 1000,
            "nonce": "n", "sub": "42", "email": "ann@example.test" });
        let check = |claims: &Value| identity(claims, "https://id.test", "me", "n", 1000);
        assert_eq!(check(&good).unwrap().name, "ann");
        for (key, value) in [
            ("iss", json!("https://evil.test")),
            ("aud", json!("you")),
            ("azp", json!("you")),
            ("exp", json!(900)),
            ("nonce", json!("old")),
            ("sub", json!("")),
        ] {
            let mut bad = good.clone();
            bad[key] = value;
            assert!(check(&bad).is_err(), "{key}");
        }
    }

    #[test]
    fn providers_need_a_certificate() {
        assert!(trusted("https://id.test/realm").is_ok());
        assert!(trusted("http://localhost:9000").is_ok());
        assert!(trusted("http://id.test").is_err());
        assert!(trusted("http://localhost.evil.test").is_err());
    }
}
