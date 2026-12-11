use std::{
    collections::HashMap,
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{pairing::Access, windows::create_user_file};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GrantRecord {
    pub id: String,
    pub name: String,
    pub executable: String,
    pub access: Access,
    pub paired_at: u64,
    pub last_used: u64,
}

impl GrantRecord {
    pub fn remaining(&self, now: u64, idle: Duration) -> Duration {
        Duration::from_secs(
            now.checked_sub(self.last_used)
                .map_or(0, |age| idle.as_secs().saturating_sub(age)),
        )
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Document {
    version: u32,
    grants: HashMap<String, GrantRecord>,
}

pub struct GrantStore {
    path: PathBuf,
    document: Document,
}

pub fn token_hash(token: &str) -> String {
    format!("{:x}", Sha256::digest(token.as_bytes()))
}

pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

impl GrantStore {
    pub fn open(profile: &Path) -> io::Result<Self> {
        let path = profile.join("jaal-ai").join("pairing-grants.json");
        let document: Document = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)?,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Document {
                version: 1,
                grants: HashMap::new(),
            },
            Err(error) => return Err(error),
        };
        if document.version != 1
            || document.grants.iter().any(|(hash, record)| {
                hash.len() != 64
                    || !hash
                        .bytes()
                        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
                    || record.name.is_empty()
                    || record.executable.is_empty()
                    || record.paired_at == 0
                    || record.last_used < record.paired_at
            })
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid pairing grants",
            ));
        }
        Ok(Self { path, document })
    }

    pub fn records(&self) -> &HashMap<String, GrantRecord> {
        &self.document.grants
    }

    pub fn put(&mut self, hash: String, record: GrantRecord) -> io::Result<()> {
        let mut document = self.document.clone();
        document.grants.insert(hash, record);
        self.save(document)
    }

    pub fn touch(&mut self, hash: &str, now: u64) -> io::Result<()> {
        let mut document = self.document.clone();
        let record = document
            .grants
            .get_mut(hash)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "Pairing grant is missing"))?;
        if record.last_used == now {
            return Ok(());
        }
        record.last_used = record.last_used.max(now);
        self.save(document)
    }

    pub fn revoke(&mut self, hash: &str) -> io::Result<()> {
        let mut document = self.document.clone();
        document.grants.remove(hash);
        self.save(document)
    }

    fn save(&mut self, document: Document) -> io::Result<()> {
        let dir = self.path.parent().expect("grant file directory");
        fs::create_dir_all(dir)?;
        let temp = dir.join(format!("grants-{}.tmp", uuid::Uuid::new_v4()));
        let mut file = create_user_file(&temp)?;
        let result = (|| {
            serde_json::to_writer(&mut file, &document)?;
            file.flush()?;
            file.sync_all()
        })();
        drop(file);
        if let Err(error) = result.and_then(|()| fs::rename(&temp, &self.path)) {
            let _ = fs::remove_file(&temp);
            return Err(error);
        }
        self.document = document;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Request,
        pairing::{Authorization, Pairing},
    };

    #[test]
    fn restores_revokes_and_refuses_corrupt_pairings() {
        let profile = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/profiles")
            .join(format!("grants-{}", uuid::Uuid::new_v4()));
        let token = uuid::Uuid::new_v4().to_string();
        let hash = token_hash(&token);
        let mut store = GrantStore::open(&profile).unwrap();
        store
            .put(
                hash.clone(),
                GrantRecord {
                    id: "fixture".into(),
                    name: "Fixture agent".into(),
                    executable: "fixture.exe".into(),
                    access: Access::Read,
                    paired_at: 10,
                    last_used: 12,
                },
            )
            .unwrap();
        let bytes = fs::read_to_string(&store.path).unwrap();
        assert!(!bytes.contains(&token));
        drop(store);
        let mut reopened = GrantStore::open(&profile).unwrap();
        let grant = &reopened.records()[&hash];
        assert_eq!(grant.access, Access::Read);
        assert_eq!(
            grant.remaining(15, Duration::from_secs(10)),
            Duration::from_secs(7)
        );
        let now = std::time::Instant::now();
        let idle = Duration::from_secs(10);
        let mut pairing = Pairing::default();
        pairing.restore(now, grant.access, idle, grant.remaining(15, idle));
        assert_eq!(
            pairing.authorize(now, &Request::Status {}),
            Authorization::Allowed
        );
        assert_eq!(
            pairing.authorize(
                now,
                &Request::Exec {
                    task: "fixture".into(),
                    session: None,
                    wait_secs: None,
                }
            ),
            Authorization::TaskApprovalRequired
        );
        reopened.revoke(&hash).unwrap();
        assert!(
            !GrantStore::open(&profile)
                .unwrap()
                .records()
                .contains_key(&hash)
        );
        fs::write(&reopened.path, b"{").unwrap();
        assert!(GrantStore::open(&profile).is_err());
    }
}
