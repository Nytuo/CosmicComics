//! Runs a plugin: one JavaScript module, in an engine of its own.
//!
//! It can compute and ask for pages of the sites it named, and that is all:
//! no files, no commands of the app, no other address. Every call starts from
//! nothing, with a limit on time and memory.

use rquickjs::prelude::Func;
use rquickjs::{CatchResultExt, Context, Ctx, Function, Module, Runtime, Value as JsValue};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::io::Read;
use std::time::{Duration, Instant};
use url::Url;

const PRELUDE: &str = include_str!("prelude.js");
const MEMORY: usize = 128 * 1024 * 1024;
const STACK: usize = 512 * 1024;
const MAX_TIME: Duration = Duration::from_secs(if cfg!(test) { 6 } else { 120 });
const MAX_ANSWER: u64 = 20 * 1024 * 1024;
const MAX_SOURCE: usize = 1024 * 1024;
const MAX_REDIRECTS: usize = 5;
pub const AGENT: &str = concat!("CosmicComics/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Setting {
    pub key: String,
    pub label: String,
    /// Shown as dots, like a password.
    #[serde(default)]
    pub secret: bool,
    #[serde(default)]
    pub default: String,
}

/// What a plugin says of itself.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub homepage: String,
    /// Sites it may reach: `example.com`, or `*.example.com`.
    pub hosts: Vec<String>,
    #[serde(default)]
    pub settings: Vec<Setting>,
}

impl Manifest {
    fn check(&self) -> Result<(), String> {
        let id = &self.id;
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        if !(2..=40).contains(&id.len()) || !id.chars().all(plain) || id.starts_with('-') {
            return Err("The plugin has no valid id".into());
        }
        if self.name.trim().is_empty() || self.name.len() > 80 || self.version.len() > 30 {
            return Err("The plugin has no valid name or version".into());
        }
        if self.hosts.is_empty() || self.hosts.len() > 20 {
            return Err("The plugin does not say which sites it uses".into());
        }
        for host in &self.hosts {
            let name = host.strip_prefix("*.").unwrap_or(host);
            let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '.';
            // Not a whole ending like `*.com`.
            let enough = name.contains('.') || (name == host && name == "localhost");
            if !enough || !name.chars().all(plain) || name.starts_with('.') {
                return Err(format!("'{host}' is not the name of a site"));
            }
        }
        Ok(())
    }
}

/// Whether an address is on one of the sites. On this machine, HTTP will do.
pub fn allowed(url: &Url, hosts: &[String]) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let near = matches!(host, "localhost" | "127.0.0.1");
    if url.scheme() != "https" && !(near && url.scheme() == "http") {
        return false;
    }
    let host = host.to_ascii_lowercase();
    hosts.iter().any(|h| {
        let h = h.to_ascii_lowercase();
        match h.strip_prefix('*') {
            Some(end) => host.ends_with(end),
            None => host == h,
        }
    })
}

/// Follows a redirection only where the plugin may go.
pub fn redirects(hosts: &[String]) -> reqwest::redirect::Policy {
    let hosts = hosts.to_vec();
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > MAX_REDIRECTS {
            attempt.error("too many redirections")
        } else if allowed(attempt.url(), &hosts) {
            attempt.follow()
        } else {
            attempt.error("redirected to a site the plugin may not use")
        }
    })
}

/// What went wrong with a request, down to the cause.
pub fn why(error: reqwest::Error) -> String {
    let error = error.without_url();
    let mut text = error.to_string();
    let mut cause = std::error::Error::source(&error);
    while let Some(inner) = cause {
        text = format!("{text}: {inner}");
        cause = inner.source();
    }
    text
}

#[derive(Deserialize)]
struct Ask {
    url: String,
    method: String,
    headers: Map<String, Value>,
    body: Option<String>,
}

fn send(client: &reqwest::blocking::Client, hosts: &[String], ask: &str) -> Result<Value, String> {
    let ask: Ask = serde_json::from_str(ask).map_err(|e| e.to_string())?;
    let url = Url::parse(&ask.url).map_err(|_| format!("'{}' is not an address", ask.url))?;
    if !allowed(&url, hosts) {
        let site = url.host_str().unwrap_or_default();
        return Err(format!("This plugin may not use {site}"));
    }
    let method = match ask.method.to_uppercase().as_str() {
        "GET" => reqwest::Method::GET,
        "POST" => reqwest::Method::POST,
        other => return Err(format!("{other} is not available")),
    };
    let mut request = client.request(method, url);
    for (name, value) in &ask.headers {
        request = request.header(name, value.as_str().unwrap_or_default());
    }
    if let Some(body) = ask.body {
        request = request.body(body);
    }
    let response = request.send().map_err(why)?;
    let headers: Map<String, Value> = response
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), json!(v.to_str().unwrap_or_default())))
        .collect();
    let (status, url) = (response.status().as_u16(), response.url().to_string());
    let mut body = Vec::new();
    response
        .take(MAX_ANSWER + 1)
        .read_to_end(&mut body)
        .map_err(|e| e.to_string())?;
    if body.len() as u64 > MAX_ANSWER {
        return Err("The answer is too large".into());
    }
    let body = String::from_utf8_lossy(&body);
    Ok(json!({ "status": status, "url": url, "headers": headers, "body": body }))
}

fn select(html: &str, css: &str) -> Result<Value, String> {
    let css = scraper::Selector::parse(css).map_err(|_| format!("'{css}' is not a selector"))?;
    let page = scraper::Html::parse_document(html);
    let found: Vec<Value> = page
        .select(&css)
        .map(|e| {
            let attributes: Map<String, Value> = e
                .value()
                .attrs()
                .map(|(k, v)| (k.into(), json!(v)))
                .collect();
            let text: String = e.text().collect();
            json!({ "text": text.trim(), "html": e.inner_html(), "attributes": attributes })
        })
        .collect();
    Ok(json!({ "found": found }))
}

fn or_error(result: Result<Value, String>) -> String {
    result.unwrap_or_else(|e| json!({ "error": e })).to_string()
}

/// Starts the plugin and hands it to `run`, which gets its module.
fn with_module<T>(
    source: &str,
    hosts: Vec<String>,
    settings: &Map<String, Value>,
    run: impl for<'js> FnOnce(&Ctx<'js>, &Module<'js, rquickjs::module::Evaluated>) -> Result<T, String>,
) -> Result<T, String> {
    if source.len() > MAX_SOURCE {
        return Err("The plugin is too large".into());
    }
    let text = |e: rquickjs::Error| e.to_string();
    let end = Instant::now() + MAX_TIME;
    let runtime = Runtime::new().map_err(text)?;
    runtime.set_memory_limit(MEMORY);
    runtime.set_max_stack_size(STACK);
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() > end)));
    let context = Context::full(&runtime).map_err(text)?;
    let client = reqwest::blocking::Client::builder()
        .use_rustls_tls()
        .user_agent(AGENT)
        .timeout(Duration::from_secs(30))
        .redirect(redirects(&hosts))
        .build()
        .map_err(|e| e.to_string())?;

    context.with(|ctx| {
        let told = |e: rquickjs::CaughtError| match e {
            rquickjs::CaughtError::Exception(e) => e.message().unwrap_or_default(),
            other => other.to_string(),
        };
        let globals = ctx.globals();
        let ask = move |ask: String| {
            if Instant::now() > end {
                return or_error(Err("The plugin took too long".into()));
            }
            or_error(send(&client, &hosts, &ask))
        };
        let find = |html: String, css: String| or_error(select(&html, &css));
        let log = |line: String| {
            tracing::info!("[plugin] {}", line.chars().take(2000).collect::<String>())
        };
        globals
            .set("__send", Func::from(ask))
            .catch(&ctx)
            .map_err(told)?;
        globals
            .set("__select", Func::from(find))
            .catch(&ctx)
            .map_err(told)?;
        globals
            .set("__log", Func::from(log))
            .catch(&ctx)
            .map_err(told)?;
        ctx.eval::<(), _>(PRELUDE).catch(&ctx).map_err(told)?;
        let settings = Value::Object(settings.clone()).to_string();
        let settings = ctx.json_parse(settings).catch(&ctx).map_err(told)?;
        globals
            .set("settings", settings)
            .catch(&ctx)
            .map_err(told)?;

        let module = Module::declare(ctx.clone(), "plugin", source)
            .catch(&ctx)
            .map_err(told)?;
        let (module, ready) = module.eval().catch(&ctx).map_err(told)?;
        ready.finish::<()>().catch(&ctx).map_err(told)?;
        run(&ctx, &module)
    })
}

fn to_json<'js>(ctx: &Ctx<'js>, value: JsValue<'js>) -> Result<Value, String> {
    let text = ctx
        .json_stringify(value)
        .and_then(|t| t.map(|t| t.to_string()).transpose())
        .map_err(|e| e.to_string())?;
    serde_json::from_str(text.as_deref().unwrap_or("null")).map_err(|e| e.to_string())
}

/// Reads what a plugin says of itself, without letting it reach anything.
pub fn manifest(source: &str) -> Result<Manifest, String> {
    let value = with_module(source, Vec::new(), &Map::new(), |ctx, module| {
        let value: JsValue = module
            .get("plugin")
            .map_err(|_| "This file is not a Cosmic Comics plugin".to_string())?;
        to_json(ctx, value)
    })?;
    let manifest: Manifest = serde_json::from_value(value)
        .map_err(|e| format!("The plugin does not describe itself well: {e}"))?;
    manifest.check()?;
    Ok(manifest)
}

/// Calls a function of the plugin and waits for its answer. Blocks.
pub fn call(
    source: &str,
    manifest: &Manifest,
    settings: &Map<String, Value>,
    function: &str,
    argument: &str,
) -> Result<Value, String> {
    with_module(source, manifest.hosts.clone(), settings, |ctx, module| {
        let run: Function = module
            .get(function)
            .map_err(|_| format!("{} cannot do this", manifest.name))?;
        let told = |e: rquickjs::CaughtError| match e {
            rquickjs::CaughtError::Exception(e) => {
                tracing::warn!("[plugin] {}: {e}", manifest.id);
                e.message().unwrap_or_else(|| "The plugin failed".into())
            }
            other => other.to_string(),
        };
        let value: JsValue = run.call((argument,)).catch(ctx).map_err(told)?;
        let value = match value.as_promise() {
            Some(promise) => promise.finish::<JsValue>().catch(ctx).map_err(told)?,
            None => value,
        };
        to_json(ctx, value)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEAD: &str = "export const plugin = { id: 'test', name: 'Test', version: '1',
        hosts: ['127.0.0.1'], settings: [{ key: 'word', label: 'Word', default: 'hi' }] };";

    fn run(body: &str, argument: &str) -> Result<Value, String> {
        let source = format!("{HEAD}\n{body}");
        let settings = Map::from_iter([("word".to_string(), json!("hello"))]);
        call(&source, &manifest(&source)?, &settings, "go", argument)
    }

    #[test]
    fn a_plugin_describes_itself_and_answers() {
        let found = run(
            "export const go = async (a) => ({ said: `${settings.word} ${a}` });",
            "you",
        );
        assert_eq!(found.unwrap(), json!({ "said": "hello you" }));
        let failed = run(
            "export async function go() { throw new Error('No such book'); }",
            "",
        );
        assert_eq!(failed.unwrap_err(), "No such book");
        assert!(run("", "").unwrap_err().contains("Test cannot"));
        assert!(manifest("export const other = 1;").is_err());
    }

    #[test]
    fn a_plugin_reaches_nothing_but_its_sites() {
        for reach in [
            "require('fs')",
            "import('std')",
            "import('/etc/passwd')",
            "fetch('https://example.com')",
            "fetch('file:///etc/passwd')",
            "fetch('http://127.0.0.1.example.com')",
            "__send('{}')",
        ] {
            let source = format!("export async function go() {{ return await {reach}; }}");
            assert!(run(&source, "").is_err(), "{reach}");
        }
        for hosts in ["*.com", "*", "", "a b.com", "*.localhost", "x.com/y"] {
            let source = HEAD.replace("127.0.0.1", hosts);
            assert!(manifest(&source).is_err(), "{hosts}");
        }
        assert!(manifest(&HEAD.replace("id: 'test'", "id: '../x'")).is_err());
        let sites = ["*.example.com".to_string()];
        let on = |url: &str| allowed(&Url::parse(url).unwrap(), &sites);
        assert!(on("https://a.example.com/x"));
        assert!(!on("http://a.example.com/x"));
        assert!(!on("https://badexample.com/"));
    }

    #[test]
    fn a_plugin_that_eats_memory_is_stopped() {
        let hungry =
            "export function go() { const a = []; for (;;) a.push('x'.repeat(1e6) + a.length); }";
        assert!(run(hungry, "").is_err());
        assert!(run("export function go() { return go(); }", "").is_err());
    }

    #[test]
    fn a_plugin_that_never_ends_is_stopped() {
        assert!(run("export function go() { for (;;) {} }", "").is_err());
        assert!(manifest("for (;;) {}").is_err());
        assert!(run("export const go = () => new Promise(() => {});", "").is_err());
    }

    #[test]
    #[ignore = "asks the real MangaDex"]
    fn mangadex_still_answers_the_plugin() {
        let source = include_str!("../../../../plugins/mangadex.js");
        let about = manifest(source).unwrap();
        let settings = Map::from_iter([("languages".to_string(), json!("en"))]);
        let ask = |function: &str, argument: &str| {
            call(source, &about, &settings, function, argument).unwrap()
        };
        assert!(!ask("latest", "").as_array().unwrap().is_empty());
        let found = ask("search", "Yotsuba");
        assert!(found[0]["title"].is_string(), "{found}");
        let recent = ask("latest", "");
        let series = ask("details", recent[0]["id"].as_str().unwrap());
        let chapter = &series["chapters"][0];
        assert!(chapter["id"].is_string(), "{series}");
        let pages = ask("pages", chapter["id"].as_str().unwrap());
        let first = Url::parse(pages["images"][0].as_str().unwrap()).unwrap();
        assert!(allowed(&first, &about.hosts), "{first}");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn pages_are_fetched_and_searched() {
        use wiremock::matchers::{header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let web = MockServer::start().await;
        Mock::given(path("/list"))
            .and(method("POST"))
            .and(header("x-key", "k"))
            .respond_with(ResponseTemplate::new(200).set_body_string(
                "<ul><li><a href='/1'>One <b>1</b></a></li><li><a href='/2'>Two</a></li></ul>",
            ))
            .mount(&web)
            .await;
        Mock::given(path("/away"))
            .respond_with(
                ResponseTemplate::new(302).insert_header("location", "https://example.com/"),
            )
            .mount(&web)
            .await;
        let base = web.uri();
        let work = move || {
            let read = "export async function go(base) {
                const r = await fetch(`${base}/list`, { method: 'POST', headers: { 'x-key': 'k' } });
                return select(await r.text(), 'li a').map((a) => [a.text, a.attributes.href]);
            }";
            assert_eq!(
                run(read, &base).unwrap(),
                json!([["One 1", "/1"], ["Two", "/2"]])
            );
            let away = "export const go = (base) => fetch(`${base}/away`);";
            assert!(run(away, &base).is_err());
        };
        tokio::task::spawn_blocking(work).await.unwrap();
    }

    #[test]
    fn the_plugins_of_this_repository_are_valid() {
        let source = include_str!("../../../../plugins/mangadex.js");
        let found = manifest(source).unwrap();
        assert_eq!((&*found.id, found.settings.len()), ("mangadex", 1));
    }
}
