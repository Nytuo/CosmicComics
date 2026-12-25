use anyhow::{Context, Result};
use cosmic_server::analysis::keep_analyzing;
use cosmic_server::api::router;
use cosmic_server::config::Config;
use cosmic_server::schedule::keep_in_step;
use cosmic_server::state::AppState;
use cosmic_server::track::keep_telling;
use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tracing_subscriber::EnvFilter;

const HELP: &str = "\
Cosmic Comics server

Usage: cosmic-server [healthcheck]

  healthcheck   Exit with 0 if the server of this machine answers

Settings are environment variables: COSMIC_DATA_DIR, COSMIC_PORT, COSMIC_HOST,
COSMIC_NAME, COSMIC_LIBRARIES, COSMIC_SCAN_INTERVAL, COSMIC_WATCH,
COSMIC_ADMIN_USER, COSMIC_ADMIN_PASSWORD, COSMIC_WEB_DIR, COSMIC_PDFIUM_DIR, COSMIC_TRUST_PROXY,
COSMIC_PUBLIC_URL, COSMIC_OIDC_ISSUER, COSMIC_OIDC_CLIENT_ID,
COSMIC_OIDC_CLIENT_SECRET, COSMIC_OIDC_NAME, COSMIC_OIDC_SIGNUP.
SERVER.md describes them.
";

#[tokio::main]
async fn main() -> Result<()> {
    match std::env::args().nth(1).as_deref() {
        None => {}
        Some("healthcheck") => return healthcheck(&Config::from_env()?).await,
        Some("--version" | "-V") => {
            println!("cosmic-server {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some(_) => {
            print!("{HELP}");
            return Ok(());
        }
    }

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("warn,cosmic_server=info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let config = Config::from_env()?;
    let address = config.address;
    let state = AppState::open(config)
        .await
        .map_err(|e| anyhow::anyhow!("The server cannot start: {e:?}"))?;
    if state.accounts.is_empty().await.unwrap_or(false) {
        tracing::info!(
            "No account yet. Open the server from the app or a browser and enter the setup code {}",
            state.setup_code
        );
    }
    tokio::spawn(keep_analyzing(state.clone()));
    tokio::spawn(keep_in_step(state.clone()));
    tokio::spawn(keep_telling(state.clone()));

    let listener = tokio::net::TcpListener::bind(address)
        .await
        .with_context(|| format!("Cannot listen on {address}"))?;
    tracing::info!("Listening on http://{}", listener.local_addr()?);
    axum::serve(
        listener,
        router(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(stop_signal())
    .await?;
    Ok(())
}

async fn stop_signal() {
    let interrupt = tokio::signal::ctrl_c();
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut terminate) => {
                tokio::select! {
                    _ = interrupt => {}
                    _ = terminate.recv() => {}
                }
            }
            Err(_) => {
                let _ = interrupt.await;
            }
        }
    }
    #[cfg(not(unix))]
    let _ = interrupt.await;
    tracing::info!("Stopping");
    // Open connections get a moment to finish, not a veto.
    tokio::spawn(async {
        tokio::time::sleep(Duration::from_secs(5)).await;
        std::process::exit(0);
    });
}

/// Used by containers, whose image has no HTTP client.
async fn healthcheck(config: &Config) -> Result<()> {
    let address = ("127.0.0.1", config.address.port());
    let answer = tokio::time::timeout(Duration::from_secs(5), async {
        let mut stream = tokio::net::TcpStream::connect(address).await?;
        stream
            .write_all(b"GET /api/v1/info HTTP/1.0\r\nHost: localhost\r\n\r\n")
            .await?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await?;
        std::io::Result::Ok(answer)
    })
    .await
    .context("The server does not answer")??;
    anyhow::ensure!(
        answer.split_whitespace().nth(1) == Some("200"),
        "The server is not healthy"
    );
    Ok(())
}
