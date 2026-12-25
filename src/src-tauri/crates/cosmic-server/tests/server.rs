//! Drives a real server over HTTP with the client the app uses.

use cosmic_client::{ClientError, ServerClient};
use cosmic_protocol::account::{LoginRequest, SetupRequest};
use cosmic_protocol::path::VirtualPath;
use cosmic_server::api::router;
use cosmic_server::config::Config;
use cosmic_server::state::{AppState, Shared};
use serde_json::{json, Value};
use std::io::Write;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

const PASSWORD: &str = "correct horse";

struct Server {
    dir: tempfile::TempDir,
    state: Shared,
    base: String,
}

impl Server {
    async fn start() -> Self {
        Self::start_with(&[]).await
    }

    async fn start_with(settings: &[(&str, String)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("data").to_string_lossy().to_string();
        let web = dir.path().join("web");
        std::fs::create_dir_all(web.join("assets")).unwrap();
        std::fs::write(web.join("index.html"), "<title>client</title>").unwrap();
        std::fs::write(web.join("assets/app-1.js"), "1").unwrap();
        let web = web.to_string_lossy().to_string();
        let config = Config::from_lookup(|key| match key {
            "COSMIC_DATA_DIR" => Some(data.clone()),
            "COSMIC_WEB_DIR" => Some(web.clone()),
            _ => settings
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.clone()),
        })
        .unwrap();
        let state = AppState::open(config).await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let app = router(state.clone()).into_make_service_with_connect_info::<SocketAddr>();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Self { dir, state, base }
    }

    fn client(&self, token: Option<String>) -> ServerClient {
        ServerClient::new(reqwest::Client::new(), &self.base, token)
    }

    async fn admin(&self) -> ServerClient {
        let request = SetupRequest {
            code: self.state.setup_code.clone(),
            login: login("Boss", PASSWORD),
        };
        self.client(self.client(None).setup(&request).await.unwrap().token)
    }

    async fn sign_in(&self, name: &str) -> ServerClient {
        let session = self.client(None).login(&login(name, PASSWORD)).await;
        self.client(session.unwrap().token)
    }

    fn library(&self, name: &str) -> PathBuf {
        let root = self.dir.path().join(name);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::canonicalize(root).unwrap()
    }

    /// Adds a library that never contacts the providers, and scans it.
    async fn add_library(&self, admin: &ServerClient, root: &Path) {
        let name = root.file_name().unwrap().to_string_lossy();
        let args = json!({ "name": name, "path": root, "localOnly": true });
        admin.call("create_scan_path", args).await.unwrap();
        self.state.scanner.run().await;
    }
}

fn login(name: &str, password: &str) -> LoginRequest {
    LoginRequest {
        username: name.into(),
        password: password.into(),
        device: "test".into(),
        cookie: false,
    }
}

fn png(shade: u8) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(4, 4, image::Rgb([shade; 3]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

fn cbz(path: &Path, shades: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for (index, shade) in shades.iter().enumerate() {
        zip.start_file(format!("{index}.png"), options).unwrap();
        zip.write_all(&png(*shade)).unwrap();
    }
    zip.finish().unwrap();
}

fn cbt(path: &Path, shades: &[u8]) {
    let mut tar = tar::Builder::new(std::fs::File::create(path).unwrap());
    for (index, shade) in shades.iter().enumerate() {
        let data = png(*shade);
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        tar.append_data(&mut header, format!("{index}.png"), data.as_slice())
            .unwrap();
    }
    tar.finish().unwrap();
}

async fn books(client: &ServerClient) -> Vec<Value> {
    let books = client.call("get_all_books", Value::Null).await.unwrap();
    books.as_array().unwrap().clone()
}

async fn book(client: &ServerClient, title: &str) -> Value {
    let found = books(client)
        .await
        .into_iter()
        .find(|b| b["title"] == title);
    found.unwrap_or_else(|| panic!("{title} should be in the library"))
}

fn refused(result: Result<Value, ClientError>, code: &str) {
    match result {
        Err(ClientError::Refused(body)) => assert_eq!(body.code, code, "{}", body.message),
        other => panic!("expected {code}, got {other:?}"),
    }
}

#[tokio::test]
async fn the_first_account_needs_the_setup_code() {
    let server = Server::start().await;
    let guest = server.client(None);
    assert!(guest.info().await.unwrap().setup_required);
    let attempt = |code: &str| SetupRequest {
        code: code.into(),
        login: login("Boss", PASSWORD),
    };
    assert!(guest.setup(&attempt("nope")).await.is_err());
    let admin = server.admin().await;
    assert!(admin.me().await.unwrap().is_admin());
    assert!(!guest.info().await.unwrap().setup_required);
    let again = guest.setup(&attempt(&server.state.setup_code)).await;
    assert!(matches!(again, Err(ClientError::Refused(b)) if b.code == "forbidden"));

    let unsigned = guest.call("get_all_books", Value::Null).await;
    assert_eq!(unsigned, Err(ClientError::Unauthorized));
    admin.logout().await.unwrap();
    assert_eq!(admin.me().await, Err(ClientError::Unauthorized));
}

#[tokio::test]
async fn passwords_cannot_be_guessed_forever() {
    let server = Server::start().await;
    server.admin().await;
    let guest = server.client(None);
    let mut last = None;
    for _ in 0..6 {
        last = guest.login(&login("boss", "wrong password")).await.err();
    }
    assert!(matches!(last, Some(ClientError::Refused(b)) if b.code == "too_many_attempts"));
    assert!(guest.login(&login("boss", PASSWORD)).await.is_err());
}

#[tokio::test]
async fn books_are_found_and_read_page_by_page() {
    let server = Server::start().await;
    let root = server.library("Comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[10, 20, 30]);
    cbt(&root.join("Saga/Saga 02.cbt"), &[40, 50]);
    cbz(&root.join("One Shot.cbz"), &[60]);
    let admin = server.admin().await;
    server.add_library(&admin, &root).await;

    let series = admin.call("get_all_series", Value::Null).await.unwrap();
    assert_eq!(series.as_array().unwrap().len(), 1);
    assert_eq!(series[0]["title"], "Saga");
    assert_eq!(series[0]["book_count"], 2);
    let libraries = admin.call("get_all_scan_paths", Value::Null).await.unwrap();
    let library_path = libraries[0]["path"].as_str().unwrap();
    assert!(series[0]["path"]
        .as_str()
        .unwrap()
        .starts_with(library_path));

    let text = serde_json::to_string(&books(&admin).await).unwrap() + &series.to_string();
    let real = server.dir.path().to_string_lossy().to_string();
    assert!(!text.contains(&real), "no real path leaves the server");

    for (title, shades) in [("Saga 01", vec![10, 20, 30]), ("Saga 02", vec![40, 50])] {
        let found = book(&admin, title).await;
        assert_eq!(found["page_count"], shades.len());
        let path = found["path"].as_str().unwrap();
        let args = json!({ "path": path });
        assert_eq!(admin.call("is_directory", args).await.unwrap(), true);
        let args = json!({ "path": format!("{path}/") });
        let pages = admin.call("list_images_in_directory", args).await.unwrap();
        assert_eq!(pages.as_array().unwrap().len(), shades.len());
        for (page, shade) in pages.as_array().unwrap().iter().zip(shades) {
            let path = format!("{path}/{}", page.as_str().unwrap());
            let path = VirtualPath::parse(&path).unwrap();
            let media = admin.media(&path, None).await.unwrap();
            assert_eq!(media.bytes, png(shade));
            assert_eq!(media.content_type, "image/png");
            let again = admin.media(&path, media.etag.as_deref()).await.unwrap();
            assert_eq!(again.status, 304);
        }
        let cover = VirtualPath::parse(found["cover_url"].as_str().unwrap()).unwrap();
        assert!(!admin.media(&cover, None).await.unwrap().bytes.is_empty());
        assert!(server.client(None).media(&cover, None).await.is_err());
    }

    // Whole file, and a part of it.
    let path = book(&admin, "One Shot").await["path"].clone();
    let path = VirtualPath::parse(path.as_str().unwrap()).unwrap();
    let whole = admin.media(&path, None).await.unwrap().bytes;
    assert_eq!(whole, std::fs::read(root.join("One Shot.cbz")).unwrap());
}

#[tokio::test]
async fn progress_belongs_to_each_reader() {
    let server = Server::start().await;
    let root = server.library("Comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1, 2, 3, 4]);
    let admin = server.admin().await;
    server.add_library(&admin, &root).await;
    let new = json!({ "user": { "name": "Ada", "password": PASSWORD } });
    admin.call("server_create_user", new).await.unwrap();
    let ada = server.sign_in("ada").await;

    let id = book(&ada, "Saga 01").await["id"].clone();
    let args = json!({ "bookId": id, "pageNumber": 2 });
    ada.call("update_reading_progress", args).await.unwrap();
    let args = json!({ "itemType": "book", "id": id });
    assert_eq!(ada.call("toggle_favorite", args).await.unwrap(), true);
    let args = json!({ "bookId": id, "page": 3 });
    ada.call("create_bookmark", args).await.unwrap();
    let preferences = json!({ "config": { "theme": "dark", "nested": { "a": [1, null] } } });
    ada.call("write_user_config", preferences.clone())
        .await
        .unwrap();

    let hers = book(&ada, "Saga 01").await;
    assert_eq!(hers["reading"], true);
    assert_eq!(hers["favorite"], true);
    assert_eq!(hers["reading_progress"]["last_page"], 2);
    assert_eq!(hers["reading_progress"]["percentage"], 50.0);
    let config = ada.call("get_user_config", Value::Null).await.unwrap();
    assert_eq!(config["theme"], "dark");
    assert_eq!(config["nested"], preferences["config"]["nested"]);
    assert_eq!(config["Page_Counter"], true);

    let theirs = book(&admin, "Saga 01").await;
    assert_eq!(theirs["unread"], true);
    assert_eq!(theirs["favorite"], false);
    assert_eq!(theirs["reading_progress"]["last_page"], 0);
    let args = json!({ "bookId": id });
    let marks = admin.call("get_bookmarks", args.clone()).await.unwrap();
    assert_eq!(marks, json!([]));

    let marks = ada.call("get_bookmarks", args).await.unwrap();
    assert_eq!(marks[0]["page"], 3);
    let args = json!({ "bookmarkId": marks[0]["id"] });
    admin.call("delete_bookmark", args.clone()).await.unwrap();
    let left = ada
        .call("get_bookmarks", json!({ "bookId": id }))
        .await
        .unwrap();
    assert_eq!(
        left.as_array().unwrap().len(),
        1,
        "only their owner removes them"
    );
    ada.call("delete_bookmark", args).await.unwrap();

    let args = json!({ "setTo": "read", "bookId": id });
    ada.call("update_book_status_one", args).await.unwrap();
    let series = ada.call("get_all_series", Value::Null).await.unwrap();
    assert_eq!(series[0]["read_count"], 1);

    let session = json!({ "session": {
        "session_id": "s-1", "source": "local", "book_ref": id, "title": "Saga 01",
        "started_at": "2026-09-20T10:00:00Z", "ended_at": "2026-09-20T10:10:00Z",
        "duration_secs": 600, "pages_read": 4, "page_count": 4, "completed": true
    }});
    ada.call("stats_record_session", session).await.unwrap();
    let args = json!({ "offsetMinutes": 0 });
    let hers = ada.call("stats_get_overview", args.clone()).await.unwrap();
    assert_eq!(hers["reading"]["total_secs"], 600);
    assert_eq!(hers["totals"]["read"], 1);
    assert!(hers["totals"]["size_bytes"].as_i64().unwrap() > 0);
    let theirs = admin.call("stats_get_overview", args).await.unwrap();
    assert_eq!(theirs["reading"]["total_secs"], 0);
}

#[tokio::test]
async fn changes_made_at_once_are_all_kept() {
    let server = Server::start().await;
    let root = server.library("Comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1, 2, 3, 4]);
    let admin = server.admin().await;
    server.add_library(&admin, &root).await;
    let id = book(&admin, "Saga 01").await["id"].clone();

    // What the viewer does when it opens a book.
    let status = json!({ "setTo": "reading", "bookId": id });
    let page = json!({ "bookId": id, "pageNumber": 2, "pageCount": 4 });
    let fields = json!({ "note": 4, "provider_id": 2 });
    let edit = json!({ "payload": { "item_type": "book", "id": id, "fields": fields } });
    for _ in 0..5 {
        let (a, b, c) = tokio::join!(
            admin.call("update_book_status_one", status.clone()),
            admin.call("update_reading_progress", page.clone()),
            admin.call("update_fields", edit.clone()),
        );
        a.and(b).and(c).unwrap();
    }
    let saga = book(&admin, "Saga 01").await;
    assert_eq!(saga["reading"], true);
    assert_eq!(saga["note"], 4);
    assert_eq!(saga["reading_progress"]["last_page"], 2);
    assert_eq!(saga["provider_name"], "Anilist");
}

#[tokio::test]
async fn rights_are_enforced() {
    let server = Server::start().await;
    let (kids, adults) = (server.library("Kids"), server.library("Adults"));
    cbz(&kids.join("Asterix/Asterix 01.cbz"), &[1, 2]);
    cbz(&adults.join("Preacher/Preacher 01.cbz"), &[3, 4]);
    let admin = server.admin().await;
    server.add_library(&admin, &kids).await;
    server.add_library(&admin, &adults).await;
    let libraries = admin.call("get_all_scan_paths", Value::Null).await.unwrap();
    let kids_library = libraries
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["name"] == "Kids")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .trim_start_matches("scan_path:")
        .to_string();
    let new =
        json!({ "user": { "name": "Kid", "password": PASSWORD, "libraries": [kids_library] } });
    admin.call("server_create_user", new).await.unwrap();
    let kid = server.sign_in("Kid").await;

    assert_eq!(books(&kid).await.len(), 1);
    let libraries = kid.call("get_all_scan_paths", Value::Null).await.unwrap();
    assert_eq!(libraries.as_array().unwrap().len(), 1);
    assert!(libraries[0].get("folder").is_none());

    let hidden = book(&admin, "Preacher 01").await;
    let args = json!({ "bookId": hidden["id"] });
    refused(kid.call("get_book_by_id", args.clone()).await, "not_found");
    let page = format!("{}/00000.jpg", hidden["path"].as_str().unwrap());
    let page = VirtualPath::parse(&page).unwrap();
    assert!(admin.media(&page, None).await.is_ok());
    assert!(kid.media(&page, None).await.is_err());

    let own = book(&kid, "Asterix 01").await["id"].clone();
    for (command, args) in [
        ("delete_book", json!({ "bookId": own })),
        ("scan_all_libraries", json!({})),
        ("server_list_users", json!({})),
        ("server_browse_folders", json!({ "path": "/" })),
        ("get_api_credentials", json!({})),
        (
            "update_fields",
            json!({ "payload": { "item_type": "book", "id": own, "fields": { "title": "x" } } }),
        ),
    ] {
        refused(kid.call(command, args).await, "forbidden");
    }
    // Their own fields go through the same command.
    let fields =
        json!({ "payload": { "item_type": "book", "id": own, "fields": { "favorite": true } } });
    kid.call("update_fields", fields).await.unwrap();
    assert_eq!(book(&kid, "Asterix 01").await["favorite"], true);

    let me = admin.me().await.unwrap();
    let args = json!({ "userId": me.id });
    refused(admin.call("server_delete_user", args).await, "invalid");
}

#[tokio::test]
async fn editing_cannot_break_or_escape_the_library() {
    let server = Server::start().await;
    let root = server.library("Comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1, 2]);
    let admin = server.admin().await;
    server.add_library(&admin, &root).await;
    let saga = book(&admin, "Saga 01").await;
    let update = |fields: Value| {
        let args =
            json!({ "payload": { "item_type": "book", "id": saga["id"], "fields": fields } });
        admin.call("update_fields", args)
    };

    // The editor sends everything back, changed or not.
    update(json!({
        "title": "Saga One", "path": "/etc/passwd", "cover_url": saga["cover_url"],
        "extra.publisher": "Image"
    }))
    .await
    .unwrap();
    let edited = book(&admin, "Saga One").await;
    assert_eq!(edited["path"], saga["path"]);
    assert_eq!(edited["cover_url"], saga["cover_url"]);
    assert_eq!(edited["extra"]["publisher"], "Image");

    refused(update(json!({ "title": 12 })).await, "invalid");
    refused(
        update(json!({ "cover_url": "/etc/passwd" })).await,
        "invalid",
    );
    assert!(update(json!({ "title = 'x'; DELETE book; --": 1 }))
        .await
        .is_err());
    assert_eq!(books(&admin).await.len(), 1);
    refused(
        admin
            .call("read_text_file", json!({ "path": "/etc/passwd" }))
            .await,
        "invalid",
    );

    let raw = reqwest::Client::new();
    for name in ["..%2Fserver-id", "%2e%2e%2fserver-id", ".hidden"] {
        let url = format!("{}/api/v1/media/cover/{name}", server.base);
        let token = server.sign_in_token().await;
        let status = raw
            .get(url)
            .bearer_auth(token)
            .send()
            .await
            .unwrap()
            .status();
        assert_eq!(status, 404, "{name}");
    }
}

impl Server {
    async fn sign_in_token(&self) -> String {
        let session = self.client(None).login(&login("Boss", PASSWORD)).await;
        session.unwrap().token.unwrap()
    }
}

#[tokio::test]
async fn files_that_move_or_vanish_keep_their_history() {
    let server = Server::start().await;
    let root = server.library("Comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1, 2, 3]);
    cbz(&root.join("Saga/Saga 02.cbz"), &[4, 5]);
    let admin = server.admin().await;
    server.add_library(&admin, &root).await;
    let id = book(&admin, "Saga 01").await["id"].clone();
    let args = json!({ "bookId": id, "pageNumber": 1 });
    admin.call("update_reading_progress", args).await.unwrap();

    // Renamed folder: same series, same progress.
    std::fs::rename(root.join("Saga"), root.join("Saga (2012)")).unwrap();
    server.state.scanner.run().await;
    let moved = book(&admin, "Saga 01").await;
    assert_eq!(moved["id"], id);
    assert_eq!(moved["reading_progress"]["last_page"], 1);
    let series = admin.call("get_all_series", Value::Null).await.unwrap();
    assert_eq!(series.as_array().unwrap().len(), 1);
    assert_eq!(series[0]["book_count"], 2);

    // Gone, then back.
    let aside = server.dir.path().join("aside.cbz");
    let file = root.join("Saga (2012)/Saga 01.cbz");
    std::fs::rename(&file, &aside).unwrap();
    server.state.scanner.run().await;
    assert_eq!(books(&admin).await.len(), 1);
    assert_eq!(server.state.scanner.status().missing_books, 1);
    std::fs::rename(&aside, &file).unwrap();
    server.state.scanner.run().await;
    assert_eq!(book(&admin, "Saga 01").await["reading"], true);

    // A disk that is not mounted looks like an empty folder.
    let away = server.dir.path().join("away");
    std::fs::rename(root.join("Saga (2012)"), &away).unwrap();
    server.state.scanner.run().await;
    assert_eq!(books(&admin).await.len(), 2, "nothing is hidden");
    assert!(!server.state.scanner.status().errors.is_empty());
    std::fs::rename(&away, root.join("Saga (2012)")).unwrap();

    // Removed on purpose: the next scan leaves it out.
    admin
        .call("delete_book", json!({ "bookId": id }))
        .await
        .unwrap();
    server.state.scanner.run().await;
    assert_eq!(books(&admin).await.len(), 1);
    assert!(file.exists(), "the file itself is never touched");
}

#[tokio::test]
async fn browsers_get_a_cookie_that_other_sites_cannot_use() {
    let server = Server::start().await;
    server.admin().await;
    let http = reqwest::Client::new();
    let url = |route: &str| format!("{}{route}", server.base);
    let mut request = serde_json::to_value(login("Boss", PASSWORD)).unwrap();
    request["cookie"] = json!(true);
    let answer = http
        .post(url("/api/v1/auth/login"))
        .header("content-type", "application/json")
        .body(request.to_string())
        .send()
        .await
        .unwrap();
    let cookie = answer.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"));
    let body: Value = serde_json::from_str(&answer.text().await.unwrap()).unwrap();
    assert!(body.get("token").is_none());

    let cookie = cookie.split(';').next().unwrap();
    let command = |marked: bool| {
        let mut request = http
            .post(url("/api/v1/command"))
            .header("cookie", cookie)
            .header("content-type", "application/json")
            .body(json!({ "command": "get_all_books", "args": {} }).to_string());
        if marked {
            request = request.header("x-cosmic-client", "1");
        }
        request.send()
    };
    assert_eq!(command(true).await.unwrap().status(), 200);
    assert_eq!(command(false).await.unwrap().status(), 403);

    // The client itself: any address of a screen, and long-lived assets.
    let screen = http.get(url("/viewer")).send().await.unwrap();
    assert_eq!(screen.status(), 200);
    assert!(screen.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .contains("wasm-unsafe-eval"));
    assert_eq!(screen.text().await.unwrap(), "<title>client</title>");
    let asset = http.get(url("/assets/app-1.js")).send().await.unwrap();
    assert!(asset.headers()["cache-control"]
        .to_str()
        .unwrap()
        .contains("immutable"));
    let unknown = http.get(url("/api/v1/nothing")).send().await.unwrap();
    assert_eq!(unknown.status(), 404);
}

#[tokio::test]
async fn accounts_can_be_managed() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let new = json!({ "user": { "name": "Ada", "password": PASSWORD } });
    let ada = admin.call("server_create_user", new.clone()).await.unwrap();
    refused(admin.call("server_create_user", new).await, "invalid");
    let short = json!({ "user": { "name": "Bob", "password": "short" } });
    refused(admin.call("server_create_user", short).await, "invalid");
    let list = admin.call("server_list_users", Value::Null).await.unwrap();
    assert_eq!(list.as_array().unwrap().len(), 2);
    assert!(!list.to_string().contains("argon2"));

    let (one, two) = (server.sign_in("Ada").await, server.sign_in("Ada").await);
    let args = json!({ "current": "not this one", "new": "another password" });
    refused(one.call("server_change_password", args).await, "invalid");
    let args = json!({ "current": PASSWORD, "new": "another password" });
    one.call("server_change_password", args).await.unwrap();
    assert!(one.me().await.is_ok());
    assert_eq!(two.me().await, Err(ClientError::Unauthorized));

    let args = json!({ "userId": ada["id"] });
    admin.call("server_delete_user", args).await.unwrap();
    assert_eq!(one.me().await, Err(ClientError::Unauthorized));
}

#[tokio::test]
async fn changes_made_offline_lose_to_newer_ones() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1, 2, 3, 4, 5]);
    server.add_library(&admin, &root).await;
    let id = book(&admin, "Saga 01").await["id"].clone();
    let progress = |page: i64, at: Option<&str>| json!({ "bookId": id, "pageNumber": page, "pageCount": 5, "at": at });
    let last_page = || async {
        let found = book(&admin, "Saga 01").await;
        found["reading_progress"]["last_page"].as_i64().unwrap()
    };

    let call = |args| admin.call("update_reading_progress", args);
    call(progress(1, Some("2020-01-01T00:00:00Z")))
        .await
        .unwrap();
    assert_eq!(last_page().await, 1, "nothing newer: the change is kept");
    call(progress(3, None)).await.unwrap();
    call(progress(2, Some("2021-01-01T00:00:00Z")))
        .await
        .unwrap();
    assert_eq!(last_page().await, 3, "an older change is ignored");
    let old = json!({ "bookId": id, "setTo": "read", "at": "2021-01-01T00:00:00Z" });
    admin.call("update_book_status_one", old).await.unwrap();
    assert_eq!(book(&admin, "Saga 01").await["read"], false);

    // A clock running ahead does not block what follows.
    call(progress(4, Some("2999-01-01T00:00:00Z")))
        .await
        .unwrap();
    call(progress(0, None)).await.unwrap();
    assert_eq!(last_page().await, 0);
}

#[tokio::test]
async fn new_files_are_noticed() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1]);
    server.add_library(&admin, &root).await;
    tokio::spawn(cosmic_server::schedule::keep_in_step(server.state.clone()));
    // Watching starts after the first scan.
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    cbz(&root.join("Saga/Saga 02.cbz"), &[1]);
    let mut waited = 0;
    while books(&admin).await.len() < 2 {
        waited += 1;
        assert!(waited < 100, "the new book was not noticed");
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }

    let settings = json!({ "settings": { "interval_minutes": 0, "watch": false } });
    let save = |settings| admin.call("server_save_scan_settings", settings);
    save(settings.clone()).await.unwrap();
    let saved = admin.call("server_get_scan_settings", json!({})).await;
    assert_eq!(saved.unwrap(), settings["settings"]);
    let absurd = json!({ "settings": { "interval_minutes": 999_999_999, "watch": false } });
    assert!(save(absurd).await.is_err());
}

#[tokio::test]
async fn lists_are_shared_without_revealing_books() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let (all, kids) = (server.library("comics"), server.library("kids"));
    cbz(&all.join("Saga/Saga 01.cbz"), &[1]);
    cbz(&kids.join("Bone/Bone 01.cbz"), &[1]);
    server.add_library(&admin, &all).await;
    server.add_library(&admin, &kids).await;
    let paths = admin.call("get_all_scan_paths", json!({})).await.unwrap();
    let kids_id = paths
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "kids")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .replace("scan_path:", "");
    let user = json!({ "user": { "name": "Kid", "password": PASSWORD, "libraries": [kids_id] } });
    admin.call("server_create_user", user).await.unwrap();
    let kid = server.sign_in("Kid").await;

    let cbl = r#"<ReadingList><Name>Mix</Name><Books>
        <Book Series="Saga" Number="1" /><Book Series="Bone" Number="1" />
        <Book Series="Akira" Number="1" /></Books></ReadingList>"#;
    let list = admin
        .call("import_cbl", json!({ "content": cbl }))
        .await
        .unwrap();
    let found: Vec<bool> = list["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["item"].is_string())
        .collect();
    assert_eq!(found, [true, true, false]);

    assert_eq!(kid.call("get_lists", json!({})).await.unwrap(), json!([]));
    let mut shared = list.clone();
    shared["public"] = json!(true);
    admin
        .call("save_list", json!({ "list": shared }))
        .await
        .unwrap();
    let seen = kid.call("get_lists", json!({})).await.unwrap();
    let names: Vec<&str> = seen[0]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["series"].as_str())
        .collect();
    assert!(!names.contains(&"Saga"), "{names:?}");
    assert!(kid
        .call("save_list", json!({ "list": shared }))
        .await
        .is_err());
    let args = json!({ "listId": list["id"] });
    assert!(kid.call("delete_list", args.clone()).await.is_err());
    let cbl = admin.call("export_cbl", args.clone()).await.unwrap();
    assert!(cbl.as_str().unwrap().contains("Akira"));
    admin.call("delete_list", args).await.unwrap();
}

struct Raw<'a> {
    server: &'a Server,
    key: String,
}

impl Raw<'_> {
    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.server.base)
    }

    async fn opds(&self, path: &str) -> String {
        let request = reqwest::Client::new().get(self.url(path));
        let response = request.basic_auth("Boss", Some(&self.key)).send().await;
        let response = response.unwrap();
        assert_eq!(response.status(), 200, "{path}");
        response.text().await.unwrap()
    }
}

async fn with_key<'a>(server: &'a Server, admin: &ServerClient) -> Raw<'a> {
    let args = json!({ "name": "Reader" });
    let made = admin.call("server_create_key", args).await.unwrap();
    let key = made["secret"].as_str().unwrap().to_string();
    Raw { server, key }
}

#[tokio::test]
async fn other_apps_read_the_library_over_opds() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    for n in 1..=12 {
        cbz(
            &root.join(format!("Saga & Co/Saga & Co {n:02}.cbz")),
            &[1, 2, 3],
        );
    }
    server.add_library(&admin, &root).await;
    let raw = with_key(&server, &admin).await;

    let http = reqwest::Client::new();
    let asked = http.get(raw.url("/opds/v1")).send().await.unwrap();
    assert_eq!(asked.status(), 401);
    assert!(asked.headers().contains_key("www-authenticate"));
    let asked = http.get(raw.url("/opds/v2")).send().await.unwrap();
    let kind = asked.headers()["content-type"]
        .to_str()
        .unwrap()
        .to_string();
    assert_eq!(kind, "application/opds-authentication+json");
    // The account's own password works as well, a wrong one does not.
    for (password, status) in [(PASSWORD, 200), ("wrong password", 401)] {
        let request = http
            .get(raw.url("/opds/v1"))
            .basic_auth("boss", Some(password));
        assert_eq!(request.send().await.unwrap().status(), status);
    }

    assert!(raw.opds("/opds").await.contains("/opds/v1/series"));
    let series = raw.opds("/opds/v1/series").await;
    assert!(series.contains("Saga &amp; Co"), "{series}");
    let at = series.find("/opds/v1/series/").unwrap();
    let link: String = series[at..].chars().take_while(|c| *c != '"').collect();
    let feed = raw.opds(&link).await;
    let titles: Vec<&str> = feed.matches("<entry>").collect();
    assert_eq!(titles.len(), 12);
    assert!(feed.contains("pse:count=\"3\""));
    let at = feed.find("/opds/media/book/").unwrap();
    let id: String = feed[at + 17..].chars().take_while(|c| *c != '/').collect();
    let page = format!("/opds/media/book/{id}/page/1");
    for query in ["", "?w=", "?w={maxWidth}", "?w=800"] {
        let request = http.get(raw.url(&format!("{page}{query}")));
        let answer = request
            .basic_auth("Boss", Some(&raw.key))
            .send()
            .await
            .unwrap();
        assert_eq!(answer.status(), 200, "{query}");
    }

    let json: Value = serde_json::from_str(&raw.opds(&link.replace("v1", "v2")).await).unwrap();
    let first = &json["publications"][0];
    assert_eq!(first["metadata"]["belongsTo"]["series"][0]["position"], 1.0);
    let file = first["links"][1]["href"].as_str().unwrap();
    let request = http.get(raw.url(file)).basic_auth("Boss", Some(&raw.key));
    let bytes = request.send().await.unwrap().bytes().await.unwrap();
    assert!(bytes.starts_with(b"PK"));
    let own = first["links"][0]["href"].as_str().unwrap();
    let manifest: Value = serde_json::from_str(&raw.opds(own).await).unwrap();
    assert_eq!(manifest["readingOrder"].as_array().unwrap().len(), 3);
    let found = raw.opds("/opds/v2/search?query=saga").await;
    assert!(found.contains("publications") && found.contains("navigation"));
}

#[tokio::test]
async fn app_keys_open_the_library_until_deleted() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let raw = with_key(&server, &admin).await;
    let by_key = server.client(Some(raw.key.clone()));
    by_key.call("get_all_books", json!({})).await.unwrap();
    let another = by_key
        .call("server_create_key", json!({ "name": "x" }))
        .await;
    refused(another, "forbidden");
    // Browsers repeat a password they know on requests of other sites.
    let request = reqwest::Client::new()
        .post(raw.url("/api/v1/command"))
        .basic_auth("Boss", Some(PASSWORD))
        .json(&json!({ "command": "get_all_books", "args": {} }));
    assert_eq!(request.send().await.unwrap().status(), 403);

    let keys = admin.call("server_list_keys", json!({})).await.unwrap();
    assert_eq!(keys.as_array().unwrap().len(), 1);
    assert!(keys[0]["used_at"].is_string() && !keys.to_string().contains(&raw.key));
    let args = json!({ "keyId": keys[0]["id"] });
    admin.call("server_delete_key", args).await.unwrap();
    let gone = by_key.call("get_all_books", json!({})).await;
    assert!(gone.is_err());
}

#[tokio::test]
async fn koreader_and_the_server_share_positions() {
    use md5::{Digest, Md5};
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    let shades: Vec<u8> = (0..11).collect();
    cbz(&root.join("Saga/Saga 01.cbz"), &shades);
    server.add_library(&admin, &root).await;
    let raw = with_key(&server, &admin).await;
    let http = reqwest::Client::new();
    let key = hex::encode(Md5::digest(raw.key.as_bytes()));
    let signed = |request: reqwest::RequestBuilder| {
        request
            .header("x-auth-user", "Boss")
            .header("x-auth-key", &key)
    };
    let auth = raw.url("/koreader/users/auth");
    assert_eq!(http.get(&auth).send().await.unwrap().status(), 401);
    assert_eq!(signed(http.get(&auth)).send().await.unwrap().status(), 200);

    let document = hex::encode(Md5::digest(b"Saga 01.cbz"));
    let update = json!({ "document": document, "progress": "5", "percentage": 0.45,
        "device": "Kindle", "device_id": "k" });
    let progress = raw.url("/koreader/syncs/progress");
    let sent = signed(http.put(&progress).json(&update))
        .send()
        .await
        .unwrap();
    assert_eq!(sent.status(), 200);
    let mut page = Value::Null;
    for _ in 0..100 {
        page = books(&admin).await[0]["reading_progress"]["last_page"].clone();
        if page == 4 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert_eq!(page, 4);

    let load = || async {
        let request = signed(http.get(format!("{progress}/{document}")));
        let text = request.send().await.unwrap().text().await.unwrap();
        serde_json::from_str::<Value>(&text).unwrap()
    };
    assert_eq!(load().await["device"], "Kindle");
    tokio::time::sleep(std::time::Duration::from_millis(3100)).await;
    let args = json!({ "bookId": books(&admin).await[0]["id"], "pageNumber": 7, "pageCount": 11 });
    admin.call("update_reading_progress", args).await.unwrap();
    let newer = load().await;
    assert_eq!(
        (&newer["progress"], &newer["percentage"]),
        (&json!("8"), &json!(0.7))
    );
}

#[tokio::test]
async fn kobos_receive_the_lists_chosen_for_them() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1, 2, 3, 4, 5]);
    cbz(&root.join("Bone/Bone 01.cbz"), &[1, 2]);
    server.add_library(&admin, &root).await;
    let raw = with_key(&server, &admin).await;
    let http = reqwest::Client::new();
    let base = raw.url(&format!("/kobo/{}", raw.key));
    let sync = |token: String| {
        let request = http.get(format!("{base}/v1/library/sync"));
        async move {
            let request = request.header("x-kobo-synctoken", token);
            let answer = request.send().await.unwrap();
            assert_eq!(answer.status(), 200);
            let token = answer.headers()["x-kobo-synctoken"]
                .to_str()
                .unwrap()
                .to_string();
            let body: Value = serde_json::from_str(&answer.text().await.unwrap()).unwrap();
            (body, token)
        }
    };
    let (nothing, token) = sync(String::new()).await;
    assert_eq!(nothing, json!([]));

    let book = book(&admin, "Saga 01").await;
    let list = json!({ "name": "Kobo", "kobo": true, "entries": [{ "item": book["id"] }] });
    let list = admin
        .call("save_list", json!({ "list": list }))
        .await
        .unwrap();
    let (new, second) = sync(token.clone()).await;
    assert_eq!(new.as_array().unwrap().len(), 1);
    let metadata = &new[0]["NewEntitlement"]["BookMetadata"];
    // The answer got lost: the device asks again from where it was.
    assert_eq!(sync(token).await.0.as_array().unwrap().len(), 1);
    let (_, token) = sync(second).await;

    let url = metadata["DownloadUrls"][0]["Url"].as_str().unwrap();
    let epub = http.get(url).send().await.unwrap().bytes().await.unwrap();
    let mut epub = zip::ZipArchive::new(std::io::Cursor::new(epub)).unwrap();
    assert_eq!(epub.by_index(0).unwrap().name(), "mimetype");
    assert!(epub.by_name("p4.xhtml").is_ok());

    let id = metadata["EntitlementId"].as_str().unwrap();
    let image = http.get(format!("{base}/{id}/300/400/false/image.jpg"));
    assert_eq!(image.send().await.unwrap().status(), 200);
    let state = json!({ "ReadingStates": [{ "CurrentBookmark": { "ProgressPercent": 50 },
        "StatusInfo": { "Status": "Reading" } }] });
    let request = http
        .put(format!("{base}/v1/library/{id}/state"))
        .json(&state);
    let answer = request.send().await.unwrap().text().await.unwrap();
    assert!(answer.contains("CurrentBookmarkResult"), "{answer}");
    let read = self::book(&admin, "Saga 01").await;
    assert_eq!(read["reading_progress"]["last_page"], 2);

    admin
        .call("delete_list", json!({ "listId": list["id"] }))
        .await
        .unwrap();
    let (removed, token) = sync(token).await;
    let removed = removed.as_array().unwrap().last().unwrap().clone();
    assert_eq!(
        removed["ChangedEntitlement"]["BookEntitlement"]["IsRemoved"],
        true
    );
    assert_eq!(sync(token).await.0, json!([]));
}

/// An OpenID provider that signs in as "Boss" whoever asks.
async fn provider() -> String {
    use axum::extract::{Form, State};
    use axum::routing::{get, post};
    use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD};
    use std::collections::HashMap;

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let issuer = format!("http://{}", listener.local_addr().unwrap());
    let about = json!({
        "issuer": issuer,
        "authorization_endpoint": format!("{issuer}/authorize"),
        "token_endpoint": format!("{issuer}/token"),
        "token_endpoint_auth_methods_supported": ["client_secret_post"],
    });
    // The code this provider gives is the nonce, to find it again.
    let token = |State(issuer): State<String>, Form(form): Form<HashMap<String, String>>| async move {
        assert_eq!(form["client_secret"], "hush");
        assert!(form["code_verifier"].len() > 42);
        let claims = json!({ "iss": issuer, "aud": "cosmic", "exp": 9_999_999_999i64,
            "nonce": form["code"], "sub": "u1", "preferred_username": "Boss" });
        let claims = BASE64_URL_SAFE_NO_PAD.encode(claims.to_string());
        axum::Json(json!({ "id_token": format!("e30.{claims}.sig") }))
    };
    let app = axum::Router::new()
        .route(
            "/.well-known/openid-configuration",
            get(move || async move { axum::Json(about) }),
        )
        .route("/token", post(token))
        .with_state(issuer.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    issuer
}

/// Goes to the provider and back, as a browser does. Returns the last answer
/// and the cookie of the visit.
async fn visit(server: &Server, start: &str) -> (reqwest::Response, String) {
    let browser = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let route = start.split_once("/api/").unwrap().1;
    let left = browser
        .get(format!("{}/api/{route}", server.base))
        .send()
        .await
        .unwrap();
    let header =
        |r: &reqwest::Response, name: &str| r.headers()[name].to_str().unwrap().to_string();
    let to = reqwest::Url::parse(&header(&left, "location")).unwrap();
    let asked: std::collections::HashMap<_, _> = to.query_pairs().into_owned().collect();
    assert_eq!(asked["code_challenge_method"], "S256");
    let cookie = header(&left, "set-cookie");
    let cookie = cookie.split(';').next().unwrap().to_string();
    let back = format!(
        "{}/api/v1/auth/oidc/callback?state={}&code={}",
        server.base, asked["state"], asked["nonce"]
    );
    let stranger = browser.get(&back).send().await.unwrap();
    assert_eq!(
        stranger.status(),
        400,
        "only the browser that left may return"
    );
    let back = browser.get(&back).header("cookie", &cookie).send().await;
    (back.unwrap(), cookie)
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    text.split_once(start).unwrap().1.split_once(end).unwrap().0
}

/// Clicks the button of a confirmation page.
async fn confirm(server: &Server, page: &str) -> reqwest::Response {
    let form = [
        ("id", between(page, "name=id value=\"", "\"")),
        ("secret", between(page, "name=secret value=\"", "\"")),
    ];
    let url = format!("{}/api/v1/auth/oidc/confirm", server.base);
    let client = reqwest::Client::new();
    client.post(url).form(&form).send().await.unwrap()
}

#[tokio::test]
async fn a_provider_signs_readers_in() {
    use cosmic_protocol::account::OidcRequest;
    let settings = |signup: &str, issuer: &str| {
        [
            ("COSMIC_OIDC_ISSUER", issuer.to_string()),
            ("COSMIC_OIDC_CLIENT_ID", "cosmic".into()),
            ("COSMIC_OIDC_CLIENT_SECRET", "hush".into()),
            ("COSMIC_OIDC_NAME", "Keys & Co".into()),
            ("COSMIC_OIDC_SIGNUP", signup.into()),
            ("COSMIC_PUBLIC_URL", "https://comics.test".into()),
        ]
    };
    let issuer = provider().await;
    let server = Server::start_with(&settings("no", &issuer)).await;
    let admin = server.admin().await;
    let nobody = server.client(None);
    assert_eq!(
        nobody.info().await.unwrap().oidc.as_deref(),
        Some("Keys & Co")
    );
    let request = |app: bool| OidcRequest {
        device: "Phone <1>".into(),
        app,
    };

    // The name is the administrator's, which must not be enough.
    let start = nobody.oidc_begin(&request(false)).await.unwrap();
    let (answer, _) = visit(&server, &start.url).await;
    assert_eq!(answer.status(), 400);
    assert!(answer.headers().get("set-cookie").is_none());

    // Linked from the account, after a click.
    let link = admin.call("server_link_oidc", Value::Null).await.unwrap();
    let (page, _) = visit(&server, link.as_str().unwrap()).await;
    let page = page.text().await.unwrap();
    let of = |v: &Value| v["linked"].as_bool().unwrap();
    assert!(!of(&admin
        .call("server_get_oidc", Value::Null)
        .await
        .unwrap()));
    assert_eq!(confirm(&server, &page).await.status(), 200);
    assert_eq!(confirm(&server, &page).await.status(), 400);
    assert!(of(&admin
        .call("server_get_oidc", Value::Null)
        .await
        .unwrap()));

    // The browser is then signed in,
    let start = nobody.oidc_begin(&request(false)).await.unwrap();
    let (answer, _) = visit(&server, &start.url).await;
    let cookie = answer.headers()["set-cookie"].to_str().unwrap();
    assert!(cookie.starts_with("cosmic_session=") && cookie.contains("; Secure"));

    // and the app too, once its code was compared.
    let start = nobody.oidc_begin(&request(true)).await.unwrap();
    let (page, _) = visit(&server, &start.url).await;
    let page = page.text().await.unwrap();
    assert!(page.contains(&format!("{} {}", &start.code[..3], &start.code[3..])));
    assert!(page.contains("Phone &lt;1&gt;"));
    assert!(nobody.oidc_poll(&start.poll).await.unwrap().is_none());
    assert_eq!(confirm(&server, &page).await.status(), 200);
    let session = nobody.oidc_poll(&start.poll).await.unwrap().unwrap();
    assert_eq!(session.user.name, "Boss");
    assert!(server.client(session.token).me().await.is_ok());
    assert!(nobody.oidc_poll(&start.poll).await.is_err());

    // Where accounts open by themselves, the names in use stay theirs.
    let open = Server::start_with(&settings("yes", &issuer)).await;
    open.admin().await;
    let start = open.client(None).oidc_begin(&request(true)).await.unwrap();
    let (page, _) = visit(&open, &start.url).await;
    confirm(&open, &page.text().await.unwrap()).await;
    let session = open.client(None).oidc_poll(&start.poll).await.unwrap();
    let user = session.unwrap().user;
    assert_eq!(user.name, "Boss 2");
    assert!(!user.is_admin());
}

#[tokio::test]
async fn annotations_belong_to_one_reader() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1]);
    server.add_library(&admin, &root).await;
    let user = json!({ "name": "Ann", "password": PASSWORD });
    let args = json!({ "user": user });
    admin.call("server_create_user", args).await.unwrap();
    let ann = server.sign_in("Ann").await;

    let id = book(&ann, "Saga 01").await["id"].clone();
    let note =
        json!({ "id": "annotation:n1", "book_id": id, "place": "epubcfi(/6/2!/4)", "quote": "Hi" });
    ann.call("save_annotation", json!({ "annotation": note }))
        .await
        .unwrap();
    let all = json!({ "bookId": id });
    let found = ann.call("get_annotations", all.clone()).await.unwrap();
    assert_eq!(found[0]["quote"], "Hi");
    let others = admin.call("get_annotations", all.clone()).await.unwrap();
    assert_eq!(others, json!([]));

    let mut stray = note.clone();
    stray["book_id"] = json!("book:nowhere");
    let stray = ann.call("save_annotation", json!({ "annotation": stray }));
    refused(stray.await, "not_found");
    ann.call(
        "delete_annotation",
        json!({ "annotationId": "annotation:n1" }),
    )
    .await
    .unwrap();
    assert_eq!(ann.call("get_annotations", all).await.unwrap(), json!([]));
}

#[tokio::test]
async fn panels_are_found_and_the_place_among_them_kept() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    let mut page = image::RgbImage::from_pixel(400, 600, image::Rgb([255; 3]));
    for (left, top, w, h) in [(20, 20, 170, 200), (210, 20, 170, 200), (20, 240, 360, 340)] {
        for (x, y) in (left..left + w).flat_map(|x| (top..top + h).map(move |y| (x, y))) {
            page.put_pixel(x, y, image::Rgb([40; 3]));
        }
    }
    let folder = root.join("Saga/Saga 01");
    std::fs::create_dir_all(&folder).unwrap();
    page.save(folder.join("1.png")).unwrap();
    page.save(folder.join("2.png")).unwrap();
    server.add_library(&admin, &root).await;

    let saga = book(&admin, "Saga 01").await;
    let ask = |rtl: bool| json!({ "path": saga["path"], "page": 0, "rtl": rtl });
    let found = admin.call("get_panels", ask(false)).await.unwrap();
    assert_eq!(found.as_array().unwrap().len(), 3, "{found}");
    assert!(found[0]["x"].as_f64().unwrap() < 0.1);
    let manga = admin.call("get_panels", ask(true)).await.unwrap();
    assert_eq!(manga[0], found[1]);
    let nowhere = json!({ "path": saga["path"], "page": 9, "rtl": false });
    refused(admin.call("get_panels", nowhere).await, "not_found");

    let place = json!({ "bookId": saga["id"], "pageNumber": 1, "panel": 2 });
    admin.call("update_reading_progress", place).await.unwrap();
    let place = &book(&admin, "Saga 01").await["reading_progress"];
    assert_eq!(
        (&place["last_page"], &place["last_panel"]),
        (&json!(1), &json!(2))
    );
    let place = json!({ "bookId": saga["id"], "pageNumber": 0 });
    admin.call("update_reading_progress", place).await.unwrap();
    let place = &book(&admin, "Saga 01").await["reading_progress"];
    assert_eq!(place["last_panel"], Value::Null);
}

#[tokio::test]
async fn dialogue_is_searched_in_the_books_one_may_open() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1, 2, 3]);
    server.add_library(&admin, &root).await;
    let saga = book(&admin, "Saga 01").await;
    let block = json!({ "x": 0.1, "y": 0.1, "w": 0.3, "h": 0.1, "text": "MY NAME\nIS HAZEL" });
    let text = json!({ "lang": "eng", "blocks": [block] });
    let args = json!({ "bookId": saga["id"], "page": 2, "text": text });
    admin.call("save_page_text", args.clone()).await.unwrap();

    let search = json!({ "query": "name is hazel" });
    let found = admin.call("search_text", search.clone()).await.unwrap();
    assert_eq!(
        (&found[0]["book_id"], &found[0]["page"]),
        (&saga["id"], &json!(2))
    );

    let ann = json!({ "name": "Ann", "password": PASSWORD, "role": "user", "can_edit": false, "libraries": [] });
    admin
        .call("server_create_user", json!({ "user": ann }))
        .await
        .unwrap();
    let ann = server.sign_in("Ann").await;
    assert_eq!(ann.call("search_text", search).await.unwrap(), json!([]));
    assert_eq!(
        ann.call("get_text_coverage", json!({})).await.unwrap(),
        json!([])
    );
    refused(ann.call("save_page_text", args).await, "forbidden");
}

#[tokio::test]
async fn reviews_belong_to_one_reader() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1]);
    server.add_library(&admin, &root).await;
    let id = book(&admin, "Saga 01").await["id"].clone();

    let review = json!({ "item": id, "text": "Great", "kind": "comic", "answers": { "art": 5 } });
    let args = json!({ "review": review });
    admin.call("save_review", args).await.unwrap();
    let mine = json!({ "item": id });
    let found = admin.call("get_reviews", mine.clone()).await.unwrap();
    assert_eq!(found[0]["text"], "Great");

    let user = json!({ "name": "Ann", "password": PASSWORD });
    let args = json!({ "user": user });
    admin.call("server_create_user", args).await.unwrap();
    let ann = server.sign_in("Ann").await;
    assert_eq!(ann.call("get_reviews", mine).await.unwrap(), json!([]));
    let stray = json!({ "review": { "item": "book:nowhere", "text": "?" } });
    refused(ann.call("save_review", stray).await, "not_found");
}

#[tokio::test]
async fn a_backup_restores_books_readers_and_accounts() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1, 2, 3]);
    server.add_library(&admin, &root).await;
    let id = book(&admin, "Saga 01").await["id"].clone();
    let progress = |page: i64| json!({ "bookId": id, "pageNumber": page });
    let read = admin.call("update_reading_progress", progress(2));
    read.await.unwrap();
    let made = admin.call("create_backup", json!({})).await.unwrap();

    admin
        .call("delete_book", json!({ "bookId": id }))
        .await
        .unwrap();
    let user = json!({ "name": "Ann", "password": PASSWORD });
    let args = json!({ "user": user });
    admin.call("server_create_user", args).await.unwrap();
    let ann = server.sign_in("Ann").await;
    refused(ann.call("list_backups", json!({})).await, "forbidden");

    let restore = json!({ "name": made["name"], "replace": true, "moved": [] });
    // The administrator's account is in the backup: they stay signed in.
    admin.call("restore_backup", restore).await.unwrap();
    let back = book(&admin, "Saga 01").await;
    assert_eq!(back["reading_progress"]["last_page"], 2);
    let gone = ann.call("get_all_books", json!({})).await;
    assert!(matches!(gone, Err(ClientError::Unauthorized)), "{gone:?}");
    let all = admin.call("list_backups", json!({})).await.unwrap();
    assert_eq!(all.as_array().unwrap().len(), 2);
    let odd = json!({ "name": "../server-id", "replace": true, "moved": [] });
    refused(admin.call("restore_backup", odd).await, "invalid");
}

async fn duplicates(client: &ServerClient) -> Value {
    client.call("find_duplicates", json!({})).await.unwrap();
    for _ in 0..200 {
        let found = client.call("get_duplicates", json!({})).await.unwrap();
        if found["running"] == false {
            return found;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    panic!("The search does not end");
}

#[tokio::test]
async fn duplicates_and_repeated_pages_are_removed() {
    let server = Server::start().await;
    let admin = server.admin().await;
    let root = server.library("comics");
    cbz(&root.join("Saga/Saga 01.cbz"), &[1, 200, 2]);
    cbz(&root.join("Saga/Saga 01 copy.cbz"), &[1, 200, 2]);
    cbz(&root.join("Saga/Saga 02.cbz"), &[3, 200]);
    cbz(&root.join("Saga/Saga 03.cbz"), &[4, 5, 200]);
    server.add_library(&admin, &root).await;
    let kept = book(&admin, "Saga 01").await["id"].clone();
    let copy = book(&admin, "Saga 01 copy").await["id"].clone();
    let other = book(&admin, "Saga 02").await["id"].clone();
    let progress = json!({ "bookId": copy, "pageNumber": 2 });
    admin
        .call("update_reading_progress", progress)
        .await
        .unwrap();

    let found = duplicates(&admin).await;
    assert_eq!(found["groups"].as_array().unwrap().len(), 1);
    let wrong = json!({ "keep": kept, "remove": [other] });
    refused(admin.call("remove_duplicates", wrong).await, "invalid");
    let args = json!({ "keep": kept, "remove": [copy] });
    let cleaned = admin.call("remove_duplicates", args).await.unwrap();
    assert_eq!(cleaned["changed"], 1, "{cleaned}");
    assert!(!root.join("Saga/Saga 01 copy.cbz").exists());
    let left = book(&admin, "Saga 01").await;
    assert_eq!(left["reading_progress"]["last_page"], 2);

    let key = &found["pages"][0]["key"];
    let args = json!({ "keys": [key] });
    let cleaned = admin.call("remove_repeated_pages", args).await.unwrap();
    assert_eq!(cleaned["changed"], 3, "{cleaned}");
    // Page 2 is page 1 now, and the books are still the same ones.
    let left = book(&admin, "Saga 01").await;
    assert_eq!(left["id"], kept);
    assert_eq!(left["reading_progress"]["last_page"], 1);
    server.state.scanner.run().await;
    assert_eq!(books(&admin).await.len(), 3);
    let trash = std::fs::read_dir(&server.state.trash).unwrap().count();
    assert_eq!(trash, 4);
}

/// Stands in for Tesseract: it reads "HELLO" in every bubble.
#[cfg(unix)]
fn fake_tesseract(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let program = dir.join("tesseract");
    let script = "#!/bin/sh\n\
        if [ \"$1\" = --list-langs ]; then printf 'List of languages:\\neng\\nfra\\n'; exit; fi\n\
        cat > /dev/null\n\
        printf '5\\t1\\t1\\t1\\t1\\t1\\t0\\t0\\t1\\t1\\t90\\tHELLO\\n'\n";
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    program
}

/// Books whose pages each hold one speech bubble.
#[cfg(unix)]
fn talking_cbz(path: &Path, pages: usize) {
    let page = image::GrayImage::from_fn(400, 600, |x, y| {
        let (dx, dy) = ((x as f32 - 200.0) / 90.0, (y as f32 - 150.0) / 60.0);
        let letters = (160..240).contains(&x) && (140..160).contains(&y) && x % 8 < 3;
        image::Luma([match (dx * dx + dy * dy <= 1.0, letters) {
            (true, true) => 0,
            (true, false) => 255,
            _ => 140,
        }])
    });
    let mut bytes = std::io::Cursor::new(Vec::new());
    page.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for index in 0..pages {
        zip.start_file(format!("{index}.png"), options).unwrap();
        zip.write_all(bytes.get_ref()).unwrap();
    }
    zip.finish().unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn pages_are_worked_out_ahead_of_readers() {
    let tools = tempfile::tempdir().unwrap();
    let program = fake_tesseract(tools.path()).to_string_lossy().to_string();
    let server = Server::start_with(&[("COSMIC_TESSERACT", program)]).await;
    let admin = server.admin().await;
    let root = server.library("Comics");
    let file = root.join("Saga/Saga 01.cbz");
    talking_cbz(&file, 2);
    server.add_library(&admin, &root).await;

    let settings = admin
        .call("server_get_analysis_settings", json!({}))
        .await
        .unwrap();
    assert_eq!(settings["engine"], "simple");
    assert_eq!(settings["panels"], false);

    // Nothing is done until asked for.
    server.state.analysis.run(&server.state).await;
    let coverage = admin.call("get_text_coverage", json!({})).await.unwrap();
    assert_eq!(coverage, json!([]));

    let on = json!({ "settings": { "panels": true, "text": true } });
    admin
        .call("server_save_analysis_settings", on)
        .await
        .unwrap();
    server.state.analysis.run(&server.state).await;
    let status = admin
        .call("server_analysis_status", json!({}))
        .await
        .unwrap();
    assert_eq!(status["errors"], json!([]));
    assert_eq!(
        (status["done"].clone(), status["running"].clone()),
        (json!(1), json!(false))
    );
    assert_eq!(status["languages"], json!(["eng", "fra"]));
    let coverage = admin.call("get_text_coverage", json!({})).await.unwrap();
    assert_eq!(coverage[0]["pages"], json!([0, 1]));
    let found = admin
        .call("search_text", json!({ "query": "hello" }))
        .await
        .unwrap();
    assert_eq!(found.as_array().unwrap().len(), 2);
    let panels = server.dir.path().join("data/cache/panels");
    assert_eq!(std::fs::read_dir(&panels).unwrap().count(), 1);

    // A replaced file is read again, and loses the words of the old one.
    talking_cbz(&file, 1);
    server.state.analysis.run(&server.state).await;
    let coverage = admin.call("get_text_coverage", json!({})).await.unwrap();
    assert_eq!(coverage[0]["pages"], json!([0]));

    // A language Tesseract does not have is reported, not tried page by page.
    let other = json!({ "settings": { "text": true, "language": "deu" } });
    admin
        .call("server_save_analysis_settings", other)
        .await
        .unwrap();
    server.state.analysis.run(&server.state).await;
    let status = admin
        .call("server_analysis_status", json!({}))
        .await
        .unwrap();
    assert_eq!(status["errors"].as_array().unwrap().len(), 1);

    let odd = json!({ "settings": { "text": true, "language": "../eng" } });
    assert!(admin
        .call("server_save_analysis_settings", odd)
        .await
        .is_err());
}
