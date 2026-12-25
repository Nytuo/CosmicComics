//! Users, passwords and sessions.

use crate::error::{Error, Result};
use crate::koreader::md5_hex;
use crate::random_hex;
use argon2::password_hash::{rand_core::OsRng, PasswordHash, SaltString};
use argon2::{Argon2, PasswordHasher, PasswordVerifier};
use chrono::{DateTime, Duration, Utc};
use cosmic_protocol::account::{AppKey, NewKey, NewUser, Role, User, UserUpdate};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;
use surrealdb::engine::local::Db;
use surrealdb::Surreal;
use tokio::sync::{Mutex as AsyncMutex, Semaphore};

const MIN_PASSWORD: usize = 8;
const MAX_PASSWORD: usize = 512;
const MAX_NAME: usize = 64;
/// A session ends when it has not been used for this long.
pub const SESSION_DAYS: i64 = 90;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct UserRecord {
    uid: String,
    name: String,
    name_key: String,
    password: String,
    role: Role,
    can_edit: bool,
    #[serde(default)]
    libraries: Option<Vec<String>>,
    created_at: String,
    /// Who this is at the sign-in service.
    #[serde(default)]
    subject: Option<String>,
}

impl From<UserRecord> for User {
    fn from(r: UserRecord) -> Self {
        User {
            id: r.uid,
            can_edit: r.can_edit || r.role == Role::Admin,
            // An administrator sees everything, whatever was stored before.
            libraries: if r.role == Role::Admin {
                None
            } else {
                r.libraries
            },
            name: r.name,
            role: r.role,
            created_at: r.created_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SessionRecord {
    user: String,
    device: String,
    created_at: String,
    used_at: String,
}

/// A password of its own for an app or a device, which can be taken back.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct KeyRecord {
    uid: String,
    user: String,
    name: String,
    /// KOReader only ever shows the MD5 of the key.
    reader: String,
    created_at: String,
    #[serde(default)]
    used_at: Option<String>,
}

impl From<KeyRecord> for AppKey {
    fn from(r: KeyRecord) -> Self {
        AppKey {
            id: r.uid,
            name: r.name,
            created_at: r.created_at,
            used_at: r.used_at,
        }
    }
}

/// Whose key it is, and which one.
pub struct KeyOwner {
    pub user: User,
    pub key: String,
}

const MAX_KEYS: usize = 50;
/// Without the letters and digits that look alike: keys get typed on e-readers.
const KEY_LETTERS: &[u8; 31] = b"abcdefghjkmnpqrstuvwxyz23456789";

fn new_key() -> String {
    let letters: Vec<char> = rand::random::<[u8; 20]>()
        .iter()
        .map(|b| KEY_LETTERS[usize::from(b % 31)] as char)
        .collect();
    let groups: Vec<String> = letters.chunks(5).map(|g| g.iter().collect()).collect();
    groups.join("-")
}

pub fn is_key(text: &str) -> bool {
    text.len() == 23 && text.split('-').count() == 4
}

pub struct Accounts {
    db: Surreal<Db>,
    attempts: Attempts,
    /// Hashing is slow and memory hungry on purpose: a burst of sign-ins must
    /// not take the whole machine.
    hashing: Semaphore,
    /// Checked when the user does not exist, so that the answer takes as long.
    decoy: String,
    /// Changes to accounts run one at a time: "is this the last administrator?"
    /// must still be true when the change is written.
    changes: AsyncMutex<()>,
    /// Passwords that were right a moment ago: apps repeat them with every
    /// request, and checking one is slow on purpose.
    recent: Mutex<HashMap<String, (String, Instant)>>,
}

impl Accounts {
    pub async fn open(db: Surreal<Db>) -> Result<Self> {
        db.query(
            "DEFINE TABLE IF NOT EXISTS server_user SCHEMALESS;
             DEFINE INDEX IF NOT EXISTS idx_server_user_name ON TABLE server_user COLUMNS name_key UNIQUE;
             DEFINE TABLE IF NOT EXISTS server_session SCHEMALESS;
             DEFINE TABLE IF NOT EXISTS server_key SCHEMALESS;
             DEFINE INDEX IF NOT EXISTS idx_server_session_user ON TABLE server_session COLUMNS user;",
        )
        .await?
        .check()?;
        let accounts = Self {
            db,
            attempts: Attempts::default(),
            hashing: Semaphore::new(2),
            decoy: hash_password(&random_hex::<16>())?,
            changes: AsyncMutex::new(()),
            recent: Mutex::default(),
        };
        accounts.forget_old_sessions().await?;
        Ok(accounts)
    }

    pub async fn is_empty(&self) -> Result<bool> {
        Ok(self.records().await?.is_empty())
    }

    pub async fn list(&self) -> Result<Vec<User>> {
        Ok(self.records().await?.into_iter().map(User::from).collect())
    }

    async fn records(&self) -> Result<Vec<UserRecord>> {
        Ok(self
            .db
            .query("SELECT * OMIT id FROM server_user ORDER BY name_key")
            .await?
            .check()?
            .take(0)?)
    }

    async fn record(&self, uid: &str) -> Result<Option<UserRecord>> {
        let found: Vec<UserRecord> = self
            .db
            .query("SELECT * OMIT id FROM type::thing('server_user', $uid)")
            .bind(("uid", uid.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(found.into_iter().next())
    }

    async fn save(&self, record: UserRecord) -> Result<()> {
        self.forget_recent();
        self.db
            .query("UPSERT type::thing('server_user', $uid) CONTENT $record")
            .bind(("uid", record.uid.clone()))
            .bind(("record", record))
            .await?
            .check()?;
        Ok(())
    }

    /// Creates the first administrator. Fails once anyone exists.
    pub async fn create_first_admin(&self, name: &str, password: &str) -> Result<User> {
        let _guard = self.changes.lock().await;
        if !self.is_empty().await? {
            return Err(Error::Forbidden);
        }
        self.insert(NewUser {
            name: name.into(),
            password: password.into(),
            role: Role::Admin,
            can_edit: true,
            libraries: None,
        })
        .await
    }

    pub async fn create(&self, new: NewUser) -> Result<User> {
        let _guard = self.changes.lock().await;
        self.insert(new).await
    }

    async fn insert(&self, new: NewUser) -> Result<User> {
        let name = self.free_name(&new.name, None).await?;
        let record = UserRecord {
            uid: random_hex::<10>(),
            name_key: name.to_lowercase(),
            name,
            password: self.hash(&new.password).await?,
            role: new.role,
            can_edit: new.can_edit,
            libraries: new.libraries,
            created_at: Utc::now().to_rfc3339(),
            subject: None,
        };
        self.save(record.clone()).await?;
        Ok(record.into())
    }

    pub async fn update(&self, uid: &str, update: UserUpdate) -> Result<User> {
        let _guard = self.changes.lock().await;
        let mut record = self.record(uid).await?.ok_or(Error::NotFound("User"))?;
        if record.role == Role::Admin && update.role != Role::Admin {
            self.ensure_other_admin(uid).await?;
        }
        record.name = self.free_name(&update.name, Some(uid)).await?;
        record.name_key = record.name.to_lowercase();
        record.role = update.role;
        record.can_edit = update.can_edit;
        record.libraries = update.libraries;
        let new_password = update.password.filter(|p| !p.is_empty());
        if let Some(password) = &new_password {
            record.password = self.hash(password).await?;
            // Whoever got in before no longer does, whatever the way.
            record.subject = None;
        }
        self.save(record.clone()).await?;
        if new_password.is_some() {
            self.end_sessions(uid, None).await?;
            self.delete_keys(uid).await?;
        }
        Ok(record.into())
    }

    pub async fn delete(&self, uid: &str) -> Result<()> {
        let _guard = self.changes.lock().await;
        let record = self.record(uid).await?.ok_or(Error::NotFound("User"))?;
        if record.role == Role::Admin {
            self.ensure_other_admin(uid).await?;
        }
        self.end_sessions(uid, None).await?;
        self.delete_keys(uid).await?;
        self.forget_recent();
        self.db
            .query("DELETE type::thing('server_user', $uid)")
            .bind(("uid", uid.to_string()))
            .await?
            .check()?;
        Ok(())
    }

    pub async fn get(&self, uid: &str) -> Result<User> {
        let found = self.record(uid).await?;
        found.map(User::from).ok_or(Error::NotFound("User"))
    }

    pub async fn is_linked(&self, uid: &str) -> Result<bool> {
        Ok(self.record(uid).await?.is_some_and(|r| r.subject.is_some()))
    }

    /// The user someone of the sign-in service is here.
    pub async fn linked_to(&self, subject: &str) -> Result<Option<String>> {
        let mut records = self.records().await?.into_iter();
        let found = records.find(|r| r.subject.as_deref() == Some(subject));
        Ok(found.map(|r| r.uid))
    }

    pub async fn link(&self, uid: &str, subject: &str) -> Result<()> {
        let _guard = self.changes.lock().await;
        if self.linked_to(subject).await?.is_some_and(|u| u != uid) {
            return Err(Error::invalid("Another account is already linked to this"));
        }
        let mut record = self.record(uid).await?.ok_or(Error::NotFound("User"))?;
        record.subject = Some(subject.into());
        self.save(record).await
    }

    /// An account for someone of the sign-in service. Nobody knows its
    /// password, until an administrator sets one.
    pub async fn create_linked(&self, name: &str, subject: &str) -> Result<User> {
        let _guard = self.changes.lock().await;
        if let Some(uid) = self.linked_to(subject).await? {
            return self.get(&uid).await;
        }
        let name: String = name.chars().filter(|c| !c.is_control()).take(50).collect();
        let mut free = name.clone();
        for n in 2..100 {
            if self.free_name(&free, None).await.is_ok() {
                break;
            }
            free = format!("{name} {n}");
        }
        let user = self
            .insert(NewUser {
                name: free,
                password: random_hex::<32>(),
                role: Role::User,
                can_edit: false,
                libraries: None,
            })
            .await?;
        let mut record = self
            .record(&user.id)
            .await?
            .ok_or(Error::NotFound("User"))?;
        record.subject = Some(subject.into());
        self.save(record).await?;
        Ok(user)
    }

    /// Changes the user's own password and signs out their other devices.
    pub async fn change_password(
        &self,
        uid: &str,
        current: &str,
        new: &str,
        session: &str,
    ) -> Result<()> {
        let key = format!("password:{uid}");
        self.attempts.check(&key)?;
        let _guard = self.changes.lock().await;
        let mut record = self.record(uid).await?.ok_or(Error::NotFound("User"))?;
        if !self.verify(current, &record.password).await? {
            self.attempts.failed(&key);
            return Err(Error::invalid("The current password is not right"));
        }
        self.attempts.succeeded(&key);
        record.password = self.hash(new).await?;
        self.save(record).await?;
        self.end_sessions(uid, Some(session)).await
    }

    async fn ensure_other_admin(&self, uid: &str) -> Result<()> {
        let others = self
            .records()
            .await?
            .iter()
            .any(|u| u.role == Role::Admin && u.uid != uid);
        if others {
            Ok(())
        } else {
            Err(Error::invalid(
                "The server needs at least one administrator",
            ))
        }
    }

    async fn free_name(&self, name: &str, own: Option<&str>) -> Result<String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME || name.chars().any(char::is_control)
        {
            return Err(Error::invalid(format!(
                "Choose a user name of 1 to {MAX_NAME} characters"
            )));
        }
        let key = name.to_lowercase();
        let taken = self
            .records()
            .await?
            .iter()
            .any(|u| u.name_key == key && Some(u.uid.as_str()) != own);
        if taken {
            return Err(Error::invalid("This user name is already taken"));
        }
        Ok(name.to_string())
    }

    pub async fn create_key(&self, uid: &str, name: &str) -> Result<NewKey> {
        let name: String = name.trim().chars().take(MAX_NAME).collect();
        if name.is_empty() {
            return Err(Error::invalid("Name the app or the device this key is for"));
        }
        if self.keys(uid).await?.len() >= MAX_KEYS {
            return Err(Error::invalid("Delete the keys you no longer use first"));
        }
        let secret = new_key();
        let record = KeyRecord {
            uid: random_hex::<8>(),
            user: uid.into(),
            name,
            reader: token_key(&md5_hex(&secret)),
            created_at: Utc::now().to_rfc3339(),
            used_at: None,
        };
        self.db
            .query("CREATE type::thing('server_key', $key) CONTENT $record")
            .bind(("key", token_key(&secret)))
            .bind(("record", record.clone()))
            .await?
            .check()?;
        Ok(NewKey {
            key: record.into(),
            secret,
        })
    }

    pub async fn keys(&self, uid: &str) -> Result<Vec<AppKey>> {
        let found: Vec<KeyRecord> = self
            .db
            .query("SELECT * OMIT id FROM server_key WHERE user = $uid ORDER BY created_at")
            .bind(("uid", uid.to_string()))
            .await?
            .check()?
            .take(0)?;
        Ok(found.into_iter().map(AppKey::from).collect())
    }

    pub async fn delete_key(&self, uid: &str, key: &str) -> Result<()> {
        self.db
            .query("DELETE server_key WHERE user = $uid AND uid = $key")
            .bind(("uid", uid.to_string()))
            .bind(("key", key.to_string()))
            .await?
            .check()?;
        Ok(())
    }

    async fn delete_keys(&self, uid: &str) -> Result<()> {
        self.db
            .query("DELETE server_key WHERE user = $uid")
            .bind(("uid", uid.to_string()))
            .await?
            .check()?;
        Ok(())
    }

    async fn use_key(&self, found: Vec<KeyRecord>) -> Result<KeyOwner> {
        let key = found.into_iter().next().ok_or(Error::Unauthorized)?;
        let used = key.used_at.as_deref().unwrap_or_default();
        let used = DateTime::parse_from_rfc3339(used).unwrap_or_default();
        if Utc::now() - used.to_utc() > Duration::hours(1) {
            self.db
                .query("UPDATE server_key SET used_at = $now WHERE uid = $uid")
                .bind(("now", Utc::now().to_rfc3339()))
                .bind(("uid", key.uid.clone()))
                .await?
                .check()?;
        }
        let user = self.record(&key.user).await?.ok_or(Error::Unauthorized)?;
        Ok(KeyOwner {
            user: user.into(),
            key: key.uid,
        })
    }

    /// Who an app key belongs to. Keys are too long to be guessed, so wrong
    /// ones are not counted.
    pub async fn owner_of(&self, secret: &str) -> Result<KeyOwner> {
        let found: Vec<KeyRecord> = self
            .db
            .query("SELECT * OMIT id FROM type::thing('server_key', $key)")
            .bind(("key", token_key(&secret.trim().to_lowercase())))
            .await?
            .check()?
            .take(0)?;
        self.use_key(found).await
    }

    /// The reader behind a user name and the MD5 of one of their keys.
    pub async fn authenticate_reader(&self, name: &str, digest: &str) -> Result<User> {
        let found: Vec<KeyRecord> = self
            .db
            .query("SELECT * OMIT id FROM server_key WHERE reader = $digest")
            .bind(("digest", token_key(&digest.to_lowercase())))
            .await?
            .check()?
            .take(0)?;
        let user = self.use_key(found).await?.user;
        if user.name.to_lowercase() != name.trim().to_lowercase() {
            return Err(Error::Unauthorized);
        }
        Ok(user)
    }

    fn forget_recent(&self) {
        let mut recent = self.recent.lock().unwrap_or_else(|e| e.into_inner());
        recent.clear();
    }

    /// Accepts the password of an account, or one of its app keys.
    pub async fn basic(&self, name: &str, password: &str, from: &str) -> Result<User> {
        const RECENT: u64 = 10 * 60;
        if is_key(password.trim()) {
            if let Ok(owner) = self.owner_of(password).await {
                let same = owner.user.name.to_lowercase() == name.trim().to_lowercase();
                return same.then_some(owner.user).ok_or(Error::Unauthorized);
            }
        }
        let key = token_key(&format!("{name}\n{password}"));
        let known = {
            let mut recent = self.recent.lock().unwrap_or_else(|e| e.into_inner());
            recent.retain(|_, (_, at)| at.elapsed().as_secs() < RECENT);
            recent.get(&key).map(|(uid, _)| uid.clone())
        };
        if let Some(uid) = known {
            let user = self.record(&uid).await?;
            return user.map(User::from).ok_or(Error::Unauthorized);
        }
        let user: User = match self.check_password(name, password, from).await {
            Ok(record) => record.into(),
            Err(Error::Invalid(_)) => return Err(Error::Unauthorized),
            Err(e) => return Err(e),
        };
        let mut recent = self.recent.lock().unwrap_or_else(|e| e.into_inner());
        recent.insert(key, (user.id.clone(), Instant::now()));
        Ok(user)
    }

    /// Checks a name and password, and opens a session. Returns its token, which
    /// is not stored anywhere on the server.
    pub async fn login(
        &self,
        name: &str,
        password: &str,
        device: &str,
        from: &str,
    ) -> Result<(User, String)> {
        let record = self.check_password(name, password, from).await?;
        let token = self.open_session(&record.uid, device).await?;
        Ok((record.into(), token))
    }

    async fn check_password(&self, name: &str, password: &str, from: &str) -> Result<UserRecord> {
        let name_key = name.trim().to_lowercase();
        let key = format!("login:{from}:{name_key}");
        self.attempts.check(&key)?;
        let record = self
            .records()
            .await?
            .into_iter()
            .find(|u| u.name_key == name_key);
        let stored = record.as_ref().map_or(&self.decoy, |r| &r.password);
        let valid = self.verify(password, stored).await?;
        match record.filter(|_| valid) {
            Some(record) => {
                self.attempts.succeeded(&key);
                Ok(record)
            }
            None => {
                self.attempts.failed(&key);
                tracing::warn!("Refused sign-in from {from}");
                Err(Error::invalid("The user name or password is not right"))
            }
        }
    }

    pub fn check_attempts(&self, key: &str) -> Result<()> {
        self.attempts.check(key)
    }

    pub fn failed_attempt(&self, key: &str) {
        self.attempts.failed(key);
    }

    pub async fn open_session(&self, uid: &str, device: &str) -> Result<String> {
        let token = random_hex::<32>();
        let now = Utc::now().to_rfc3339();
        self.db
            .query("CREATE type::thing('server_session', $key) CONTENT $record")
            .bind(("key", token_key(&token)))
            .bind((
                "record",
                SessionRecord {
                    user: uid.into(),
                    device: device.chars().take(100).collect(),
                    created_at: now.clone(),
                    used_at: now,
                },
            ))
            .await?
            .check()?;
        Ok(token)
    }

    /// The user behind a session token.
    pub async fn authenticate(&self, token: &str) -> Result<User> {
        let key = token_key(token);
        let found: Vec<SessionRecord> = self
            .db
            .query("SELECT * OMIT id FROM type::thing('server_session', $key)")
            .bind(("key", key.clone()))
            .await?
            .check()?
            .take(0)?;
        let session = found.into_iter().next().ok_or(Error::Unauthorized)?;
        let used = DateTime::parse_from_rfc3339(&session.used_at)?.with_timezone(&Utc);
        let idle = Utc::now() - used;
        if idle > Duration::days(SESSION_DAYS) {
            self.logout(token).await?;
            return Err(Error::Unauthorized);
        }
        if idle > Duration::hours(1) {
            self.db
                .query("UPDATE type::thing('server_session', $key) SET used_at = $now")
                .bind(("key", key))
                .bind(("now", Utc::now().to_rfc3339()))
                .await?
                .check()?;
        }
        let user = self.record(&session.user).await?;
        user.map(User::from).ok_or(Error::Unauthorized)
    }

    pub async fn logout(&self, token: &str) -> Result<()> {
        self.db
            .query("DELETE type::thing('server_session', $key)")
            .bind(("key", token_key(token)))
            .await?
            .check()?;
        Ok(())
    }

    async fn end_sessions(&self, uid: &str, except: Option<&str>) -> Result<()> {
        let keep = except.map(token_key);
        let query = match keep {
            Some(_) => "DELETE server_session WHERE user = $uid AND id != type::thing('server_session', $keep)",
            None => "DELETE server_session WHERE user = $uid",
        };
        self.db
            .query(query)
            .bind(("uid", uid.to_string()))
            .bind(("keep", keep))
            .await?
            .check()?;
        Ok(())
    }

    async fn forget_old_sessions(&self) -> Result<()> {
        // RFC 3339 dates in UTC compare like text.
        let limit = (Utc::now() - Duration::days(SESSION_DAYS)).to_rfc3339();
        self.db
            .query("DELETE server_session WHERE used_at < $limit")
            .bind(("limit", limit))
            .await?
            .check()?;
        Ok(())
    }

    async fn hash(&self, password: &str) -> Result<String> {
        let length = password.chars().count();
        if !(MIN_PASSWORD..=MAX_PASSWORD).contains(&length) {
            return Err(Error::invalid(format!(
                "Choose a password of at least {MIN_PASSWORD} characters"
            )));
        }
        let password = password.to_string();
        let _permit = self.hashing.acquire().await?;
        tokio::task::spawn_blocking(move || hash_password(&password)).await?
    }

    async fn verify(&self, password: &str, stored: &str) -> Result<bool> {
        if password.chars().count() > MAX_PASSWORD {
            return Ok(false);
        }
        let (password, stored) = (password.to_string(), stored.to_string());
        let _permit = self.hashing.acquire().await?;
        Ok(tokio::task::spawn_blocking(move || {
            PasswordHash::new(&stored).is_ok_and(|hash| {
                Argon2::default()
                    .verify_password(password.as_bytes(), &hash)
                    .is_ok()
            })
        })
        .await?)
    }
}

fn hash_password(password: &str) -> Result<String> {
    Argon2::default()
        .hash_password(password.as_bytes(), &SaltString::generate(&mut OsRng))
        .map(|hash| hash.to_string())
        .map_err(|e| Error::Internal(anyhow::anyhow!("Password hashing failed: {e}")))
}

/// Tokens are random enough that a plain hash protects them if the database
/// leaks.
fn token_key(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Slows down guessing: after a few failures, each new one doubles the wait.
#[derive(Default)]
struct Attempts(Mutex<HashMap<String, (u32, Instant)>>);

impl Attempts {
    const FREE: u32 = 5;
    const MAX_WAIT: u64 = 15 * 60;
    const MAX_TRACKED: usize = 10_000;

    fn wait(failures: u32) -> u64 {
        match failures.checked_sub(Self::FREE) {
            None => 0,
            Some(extra) => (15u64 << extra.min(10)).min(Self::MAX_WAIT),
        }
    }

    fn check(&self, key: &str) -> Result<()> {
        let attempts = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((failures, at)) = attempts.get(key) {
            let left = Self::wait(*failures).saturating_sub(at.elapsed().as_secs());
            if left > 0 {
                return Err(Error::TooManyAttempts { seconds: left });
            }
        }
        Ok(())
    }

    fn failed(&self, key: &str) {
        let mut attempts = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if attempts.len() >= Self::MAX_TRACKED {
            attempts.retain(|_, (_, at)| at.elapsed().as_secs() < Self::MAX_WAIT);
        }
        let entry = attempts
            .entry(key.to_string())
            .or_insert((0, Instant::now()));
        if entry.1.elapsed().as_secs() > Self::MAX_WAIT * 2 {
            entry.0 = 0;
        }
        *entry = (entry.0 + 1, Instant::now());
    }

    fn succeeded(&self, key: &str) {
        let mut attempts = self.0.lock().unwrap_or_else(|e| e.into_inner());
        attempts.remove(key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guessing_gets_slower() {
        let attempts = Attempts::default();
        for _ in 0..4 {
            attempts.failed("a");
        }
        assert!(attempts.check("a").is_ok());
        attempts.failed("a");
        assert!(matches!(
            attempts.check("a"),
            Err(Error::TooManyAttempts { .. })
        ));
        assert!(attempts.check("b").is_ok());
        attempts.succeeded("a");
        assert!(attempts.check("a").is_ok());
        assert_eq!(Attempts::wait(500), Attempts::MAX_WAIT);
    }
}
