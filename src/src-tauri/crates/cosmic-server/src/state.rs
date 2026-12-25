use crate::accounts::Accounts;
use crate::analysis::Analyzer;
use crate::catalog::Catalog;
use crate::config::Config;
use crate::error::Result;
use crate::kobo::Kobo;
use crate::koreader::Koreader;
use crate::oidc::Oidc;
use crate::pages::Pages;
use crate::random_hex;
use crate::reading::Reading;
use crate::scanner::Scanner;
use crate::schedule::Schedule;
use cosmic_core::providers::ApiCredentials;
use cosmic_core::repositories::surreal_repo::SurrealRepo;
use cosmic_core::services::annotation_service::Annotations;
use cosmic_core::services::backup_service::Backups;
use cosmic_core::services::duplicate_service::DuplicateFinder;
use cosmic_core::services::list_service::Lists;
use cosmic_core::services::review_service::Reviews;
use cosmic_core::services::text_service::Texts;
use cosmic_core::services::tracker_service::Trackers;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct AppState {
    pub config: Config,
    /// Stable identifier of this server, kept with its data.
    pub id: String,
    /// Needed to create the first administrator. New at every start.
    pub setup_code: String,
    pub repo: SurrealRepo,
    pub accounts: Accounts,
    pub oidc: Option<Oidc>,
    pub reading: Arc<Reading>,
    pub lists: Lists,
    pub trackers: Arc<Trackers>,
    pub annotations: Annotations,
    pub reviews: Reviews,
    pub texts: Texts,
    pub backups: Backups,
    pub duplicates: DuplicateFinder,
    /// Books thrown away can be taken back from here for a month.
    pub trash: PathBuf,
    pub koreader: Koreader,
    pub kobo: Kobo,
    pub catalog: Catalog,
    pub pages: Arc<Pages>,
    pub scanner: Arc<Scanner>,
    pub schedule: Schedule,
    pub analysis: Analyzer,
}

pub type Shared = Arc<AppState>;

impl AppState {
    pub async fn open(config: Config) -> Result<Shared> {
        std::fs::create_dir_all(&config.data_dir)?;
        // Covers are stored by absolute path, whatever folder the server is
        // started from.
        let data_dir = std::fs::canonicalize(&config.data_dir)?;
        let repo = SurrealRepo::open(&data_dir.to_string_lossy()).await?;
        let db = repo.db().clone();
        let id = server_id(&data_dir)?;
        let accounts = Accounts::open(db.clone()).await?;
        let lists = Lists::open(db.clone()).await?;
        let annotations = Annotations::open(db.clone()).await?;
        let reviews = Reviews::open(db.clone()).await?;
        let backups = Backups::of_server(db.clone(), &data_dir);
        let texts = Texts::open(db.clone()).await?;
        let trackers = Arc::new(Trackers::open(db.clone()).await?);
        let koreader = Koreader::open(db.clone()).await?;
        let kobo = Kobo::open(db.clone()).await?;
        let reading = Arc::new(Reading::open(db, trackers.clone()).await?);
        let pages = Arc::new(Pages::new(data_dir.join("cache"), &config.pdfium_dir)?);
        let scanner = Arc::new(Scanner::open(repo.clone(), pages.clone()).await?);

        if let Some((user, password)) = &config.admin {
            if accounts.is_empty().await? {
                accounts.create_first_admin(user, password).await?;
                tracing::info!("Created the administrator '{user}'");
            }
        }
        let oidc = match &config.oidc {
            Some(settings) => Some(Oidc::new(
                settings.clone(),
                config.public_url.as_deref().unwrap_or_default(),
            )?),
            None => None,
        };
        let known = repo.get_all_scan_paths().await?;
        for library in &config.libraries {
            if !known.iter().any(|k| k.path == library.path) {
                repo.create_scan_path(&library.name, &library.path, false)
                    .await?;
            }
        }

        let analysis = Analyzer::open(
            &data_dir,
            &config.tesseract,
            &pages,
            scanner.finished.clone(),
        );

        Ok(Arc::new(Self {
            analysis,
            catalog: Catalog::new(repo.clone(), reading.clone()),
            schedule: Schedule::open(&data_dir, config.scan.clone()),
            setup_code: random_hex::<4>().to_uppercase(),
            config,
            id,
            repo,
            accounts,
            oidc,
            reading,
            lists,
            trackers,
            annotations,
            reviews,
            texts,
            backups,
            duplicates: DuplicateFinder::default(),
            trash: data_dir.join("trash"),
            koreader,
            kobo,
            pages,
            scanner,
        }))
    }

    pub async fn credentials(&self) -> Result<ApiCredentials> {
        let stored = self.repo.get_all_api_credentials().await?;
        Ok(ApiCredentials::from_stored(&stored))
    }
}

fn server_id(data_dir: &Path) -> Result<String> {
    let file = data_dir.join("server-id");
    if let Ok(id) = std::fs::read_to_string(&file) {
        let id = id.trim();
        if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Ok(id.to_string());
        }
    }
    let id = random_hex::<8>();
    std::fs::write(&file, &id)?;
    Ok(id)
}
