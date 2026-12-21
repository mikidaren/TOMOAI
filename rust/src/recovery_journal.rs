//! Local recovery metadata, never a CAD store or commit/replay engine.
//! App-owned directory only. No actual durable TOMO3D resolver is integrated.
//! Detects torn/gapped/damaged records, not hostile deletion of a valid tail.
use crate::{
    contracts::validate_intent,
    host::CommitReceipt,
    move_contract::{validate_move, MoveIntent},
    types::*,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
};
const SCHEMA: &str = "tomoai.recovery-journal/1";
const MAX_EVENTS: u64 = 4096;
const MAX_RECORD: usize = 2 * 1024 * 1024;
const MAX_TOTAL: usize = 32 * 1024 * 1024;
fn blocked() -> Fault {
    Fault::new(
        ErrorCode::Unknown,
        "恢复日志不可验证；禁止新的宿主写入或重放。",
    )
}
fn valid_id(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 4096 && !s.chars().any(char::is_control)
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "intent",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum CanonicalIntent {
    Array(ArrayIntent),
    Move(MoveIntent),
}
impl CanonicalIntent {
    fn validate(&self) -> Result<()> {
        match self {
            Self::Array(i) => validate_intent(i),
            Self::Move(i) => validate_move(i),
        }
    }
    fn valid_effect(&self, source: &str, r: &CommitReceipt) -> bool {
        let mut ids = BTreeSet::new();
        if !r
            .created
            .iter()
            .chain(&r.updated)
            .chain(&r.removed)
            .all(|s| valid_id(s) && ids.insert(s.as_str()))
            || !r.removed.is_empty()
        {
            return false;
        }
        match self {
            Self::Array(i) => {
                r.updated.is_empty()
                    && i.total_including_source.checked_sub(1) == Some(r.created.len() as u64)
                    && r.created.iter().all(|id| id != source)
            }
            Self::Move(_) => r.created.is_empty() && r.updated.len() == 1 && r.updated[0] == source,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PendingRequest {
    pub stable_project: String,
    pub session: String,
    pub document: String,
    pub request_id: String,
    pub base_revision: u64,
    pub selected_body_id: String,
    pub intent: CanonicalIntent,
}
impl PendingRequest {
    fn validate(&self, project: &str) -> Result<()> {
        if self.stable_project != project
            || ![
                &self.stable_project,
                &self.session,
                &self.document,
                &self.request_id,
                &self.selected_body_id,
            ]
            .into_iter()
            .all(|s| valid_id(s))
            || self.base_revision >= MAX_SAFE_INTEGER
        {
            return Err(blocked());
        }
        self.intent.validate().map_err(|_| blocked())
    }
}
/// Typed data is not self-authenticating; only a trusted durable host adapter
/// may produce it. Absent request or matching geometry is not authority.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AuthoritativeDisposition {
    Committed {
        transaction_ref: String,
        receipt: CommitReceipt,
    },
    NotExecuted {
        transaction_ref: String,
    },
    Rejected {
        transaction_ref: String,
        code: ErrorCode,
    },
    Unknown,
    Unavailable,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AuthoritativeResolution {
    pub original: PendingRequest,
    pub disposition: AuthoritativeDisposition,
}
impl AuthoritativeResolution {
    fn validate(&self, p: &PendingRequest) -> Result<()> {
        if &self.original != p {
            return Err(blocked());
        }
        match &self.disposition {
            AuthoritativeDisposition::Committed {
                transaction_ref,
                receipt: r,
            } if valid_id(transaction_ref)
                && valid_id(&r.history_id)
                && r.request_id == p.request_id
                && r.session == p.session
                && r.document == p.document
                && r.base_revision == p.base_revision
                && p.base_revision.checked_add(1) == Some(r.revision)
                && p.intent.valid_effect(&p.selected_body_id, r) =>
            {
                Ok(())
            }
            AuthoritativeDisposition::NotExecuted { transaction_ref }
                if valid_id(transaction_ref) =>
            {
                Ok(())
            }
            AuthoritativeDisposition::Rejected {
                transaction_ref,
                code,
            } if valid_id(transaction_ref) && *code != ErrorCode::Unknown => Ok(()),
            _ => Err(blocked()),
        }
    }
}
/// Implementations must authenticate host durable transaction status. No
/// CLI/MCP/user/model data path invokes this trait.
pub trait DurableStatusResolver {
    fn resolve_original(&mut self, original: &PendingRequest) -> Result<AuthoritativeResolution>;
}
#[derive(Debug, Clone, PartialEq)]
pub enum JournalState {
    Ready,
    Frozen(PendingRequest),
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    schema: String,
    stable_project: String,
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Event {
    Begin { pending: PendingRequest },
    Resolve { result: AuthoritativeResolution },
}
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    seq: u64,
    prev_crc: u32,
    event: Event,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Packet<T> {
    record: T,
    crc32: u32,
}
// CRC is damage detection, not authentication or rollback detection.
fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for b in data {
        c ^= *b as u32;
        for _ in 0..8 {
            c = (c >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(c & 1));
        }
    }
    !c
}
fn encode<T: Serialize>(record: &T) -> Result<Vec<u8>> {
    let raw = serde_json::to_vec(record).map_err(|_| blocked())?;
    let bytes = serde_json::to_vec(&Packet {
        record,
        crc32: crc32(&raw),
    })
    .map_err(|_| blocked())?;
    if bytes.len() > MAX_RECORD {
        return Err(blocked());
    }
    Ok(bytes)
}
fn decode<T: Serialize + DeserializeOwned>(bytes: &[u8]) -> Result<(T, u32)> {
    let p: Packet<T> = serde_json::from_slice(bytes).map_err(|_| blocked())?;
    let raw = serde_json::to_vec(&p.record).map_err(|_| blocked())?;
    if crc32(&raw) != p.crc32 || encode(&p.record)?.as_slice() != bytes {
        return Err(blocked());
    }
    Ok((p.record, p.crc32))
}
fn read(path: &Path, total: &mut usize) -> Result<Vec<u8>> {
    let stat = fs::symlink_metadata(path).map_err(|_| blocked())?;
    if !stat.is_file() || stat.len() > MAX_RECORD as u64 {
        return Err(blocked());
    }
    let mut b = Vec::new();
    File::open(path)
        .map_err(|_| blocked())?
        .take((MAX_RECORD + 1) as u64)
        .read_to_end(&mut b)
        .map_err(|_| blocked())?;
    if b.len() > MAX_RECORD || b.len() as u64 != stat.len() {
        return Err(blocked());
    }
    *total = total
        .checked_add(b.len())
        .filter(|n| *n <= MAX_TOTAL)
        .ok_or_else(blocked)?;
    Ok(b)
}
fn directory(path: &Path) -> Result<()> {
    if !fs::symlink_metadata(path).map_err(|_| blocked())?.is_dir() {
        return Err(blocked());
    }
    Ok(())
}
fn sync_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        File::open(path)
            .and_then(|f| f.sync_all())
            .map_err(|_| blocked())?;
    }
    // No portable Windows directory fsync. No power-loss durability claim.
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
fn publish(dir: &Path, leaf: &str, bytes: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dir.join(leaf))
        .map_err(|_| blocked())?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|_| blocked())?;
    drop(f);
    sync_dir(dir)
}
fn leaf(seq: u64) -> String {
    format!("{seq:08}.json")
}
struct Scan {
    state: JournalState,
    used: BTreeSet<String>,
    last_seq: u64,
    last_crc: u32,
    total: usize,
}
pub struct RecoveryJournal {
    dir: PathBuf,
    project: String,
}
impl RecoveryJournal {
    /// Explicit provisioning for a genuinely new project; never fallback
    /// from failed open. Directory must not already exist.
    pub fn create_new(path: impl AsRef<Path>, stable_project: &str) -> Result<Self> {
        if !valid_id(stable_project) {
            return Err(blocked());
        }
        let path = path.as_ref();
        fs::create_dir(path).map_err(|_| blocked())?;
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        sync_dir(parent)?;
        publish(
            path,
            "header.json",
            &encode(&Header {
                schema: SCHEMA.into(),
                stable_project: stable_project.into(),
            })?,
        )?;
        Self::open(path, stable_project)
    }
    pub fn open(path: impl AsRef<Path>, stable_project: &str) -> Result<Self> {
        if !valid_id(stable_project) {
            return Err(blocked());
        }
        let j = Self {
            dir: path.as_ref().to_owned(),
            project: stable_project.into(),
        };
        j.scan()?;
        Ok(j)
    }
    pub fn state(&self) -> Result<JournalState> {
        Ok(self.scan()?.state)
    }
    fn scan(&self) -> Result<Scan> {
        directory(&self.dir)?;
        let mut total = 0;
        let (header, mut prev) =
            decode::<Header>(&read(&self.dir.join("header.json"), &mut total)?)?;
        if header.schema != SCHEMA || header.stable_project != self.project {
            return Err(blocked());
        }
        let mut files = BTreeMap::new();
        for item in fs::read_dir(&self.dir).map_err(|_| blocked())? {
            let item = item.map_err(|_| blocked())?;
            let name = item.file_name();
            let name = name.to_str().ok_or_else(blocked)?;
            if name == "header.json" {
                continue;
            }
            let seq = name
                .strip_suffix(".json")
                .and_then(|s| s.parse::<u64>().ok())
                .filter(|n| *n > 0 && *n <= MAX_EVENTS)
                .ok_or_else(blocked)?;
            if leaf(seq) != name || files.insert(seq, item.path()).is_some() {
                return Err(blocked());
            }
        }
        let (mut last, mut state, mut used) = (0, JournalState::Ready, BTreeSet::new());
        for (seq, path) in files {
            let (entry, crc) = decode::<Entry>(&read(&path, &mut total)?)?;
            if seq != last + 1 || entry.seq != seq || entry.prev_crc != prev {
                return Err(blocked());
            }
            state = match (state, entry.event) {
                (JournalState::Ready, Event::Begin { pending }) => {
                    pending.validate(&self.project)?;
                    if !used.insert(pending.request_id.clone()) {
                        return Err(blocked());
                    }
                    JournalState::Frozen(pending)
                }
                (JournalState::Frozen(p), Event::Resolve { result }) => {
                    result.validate(&p)?;
                    JournalState::Ready
                }
                _ => return Err(blocked()),
            };
            last = seq;
            prev = crc;
        }
        Ok(Scan {
            state,
            used,
            last_seq: last,
            last_crc: prev,
            total,
        })
    }
    fn append(&self, scan: Scan, event: Event, expected: JournalState) -> Result<()> {
        let seq = scan
            .last_seq
            .checked_add(1)
            .filter(|n| *n <= MAX_EVENTS)
            .ok_or_else(blocked)?;
        let bytes = encode(&Entry {
            seq,
            prev_crc: scan.last_crc,
            event,
        })?;
        decode::<Entry>(&bytes)?;
        if scan
            .total
            .checked_add(bytes.len())
            .is_none_or(|n| n > MAX_TOTAL)
        {
            return Err(blocked());
        }
        publish(&self.dir, &leaf(seq), &bytes)?;
        if self.state()? != expected {
            return Err(blocked());
        }
        Ok(())
    }
    /// Must return Ok before a single authorized host invocation. Not a commit.
    pub fn begin(&mut self, pending: PendingRequest) -> Result<()> {
        pending.validate(&self.project)?;
        let scan = self.scan()?;
        if scan.state != JournalState::Ready || scan.used.contains(&pending.request_id) {
            return Err(blocked());
        }
        self.append(
            scan,
            Event::Begin {
                pending: pending.clone(),
            },
            JournalState::Frozen(pending),
        )
    }
    /// Only query original request; no public data-only resolution method.
    pub fn resolve_from(&mut self, resolver: &mut impl DurableStatusResolver) -> Result<()> {
        let JournalState::Frozen(original) = self.state()? else {
            return Err(blocked());
        };
        let result = resolver.resolve_original(&original)?;
        self.resolve(result)
    }
    fn resolve(&mut self, result: AuthoritativeResolution) -> Result<()> {
        let scan = self.scan()?;
        let JournalState::Frozen(ref p) = scan.state else {
            return Err(blocked());
        };
        result.validate(p)?;
        self.append(scan, Event::Resolve { result }, JournalState::Ready)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            Self(std::env::temp_dir().join(format!(
                    "tomoai-recovery-{}-{}-{}",
                    std::process::id(),
                    std::time::SystemTime::now()
                        .duration_since(std::time::UNIX_EPOCH)
                        .unwrap()
                        .as_nanos(),
                    N.fetch_add(1, Ordering::Relaxed)
                )))
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn p(id: &str) -> PendingRequest {
        PendingRequest {
            stable_project: "project".into(),
            session: "old-session".into(),
            document: "old-doc".into(),
            request_id: id.into(),
            base_revision: 5,
            selected_body_id: "C0".into(),
            intent: CanonicalIntent::Move(MoveIntent::new([600., 0., 0.])),
        }
    }
    fn receipt(p: &PendingRequest) -> CommitReceipt {
        CommitReceipt {
            request_id: p.request_id.clone(),
            session: p.session.clone(),
            document: p.document.clone(),
            base_revision: 5,
            revision: 6,
            history_id: "history".into(),
            created: vec![],
            updated: vec!["C0".into()],
            removed: vec![],
        }
    }
    fn resolution(p: &PendingRequest, d: AuthoritativeDisposition) -> AuthoritativeResolution {
        AuthoritativeResolution {
            original: p.clone(),
            disposition: d,
        }
    }
    #[test]
    fn cold_unknown_then_authoritative_result_never_reuse() {
        let s = Scratch::new();
        assert!(RecoveryJournal::open(&s.0, "project").is_err());
        let mut j = RecoveryJournal::create_new(&s.0, "project").unwrap();
        let original = p("req-1");
        j.begin(original.clone()).unwrap();
        drop(j);
        let mut j = RecoveryJournal::open(&s.0, "project").unwrap();
        assert_eq!(j.state().unwrap(), JournalState::Frozen(original.clone()));
        assert!(j.begin(p("req-2")).is_err());
        for d in [
            AuthoritativeDisposition::Unknown,
            AuthoritativeDisposition::Unavailable,
        ] {
            assert!(j.resolve(resolution(&original, d)).is_err());
        }
        let mut wrong = receipt(&original);
        wrong.updated = vec!["D1".into()];
        assert!(j
            .resolve(resolution(
                &original,
                AuthoritativeDisposition::Committed {
                    transaction_ref: "tx".into(),
                    receipt: wrong
                }
            ))
            .is_err());
        assert_eq!(j.state().unwrap(), JournalState::Frozen(original.clone()));
        j.resolve(resolution(
            &original,
            AuthoritativeDisposition::Committed {
                transaction_ref: "tx".into(),
                receipt: receipt(&original),
            },
        ))
        .unwrap();
        drop(j);
        let mut j = RecoveryJournal::open(&s.0, "project").unwrap();
        assert_eq!(j.state().unwrap(), JournalState::Ready);
        assert!(j.begin(original).is_err());
        j.begin(p("req-2")).unwrap();
    }
    #[test]
    fn conflicting_context_or_request_never_resolves() {
        let s = Scratch::new();
        let mut j = RecoveryJournal::create_new(&s.0, "project").unwrap();
        let original = p("r");
        j.begin(original.clone()).unwrap();
        for n in 0..6 {
            let mut wrong = original.clone();
            match n {
                0 => wrong.session = "other".into(),
                1 => wrong.document = "other".into(),
                2 => wrong.base_revision += 1,
                3 => wrong.request_id = "other".into(),
                4 => wrong.selected_body_id = "D1".into(),
                _ => wrong.intent = CanonicalIntent::Move(MoveIntent::new([601., 0., 0.])),
            };
            assert!(j
                .resolve(resolution(
                    &wrong,
                    AuthoritativeDisposition::NotExecuted {
                        transaction_ref: "tx".into()
                    }
                ))
                .is_err());
        }
        assert!(RecoveryJournal::open(&s.0, "other-project").is_err());
        assert_eq!(j.state().unwrap(), JournalState::Frozen(original));
    }
    #[test]
    fn torn_unknown_gap_and_unexpected_file_block() {
        for mode in 0..4 {
            let s = Scratch::new();
            let mut j = RecoveryJournal::create_new(&s.0, "project").unwrap();
            j.begin(p("r")).unwrap();
            match mode {
                0 => fs::write(s.0.join(leaf(1)), b"{").unwrap(),
                1 => fs::rename(s.0.join(leaf(1)), s.0.join(leaf(2))).unwrap(),
                2 => fs::write(s.0.join("unexpected.json"), b"{}").unwrap(),
                _ => {
                    let path = s.0.join(leaf(1));
                    let raw = fs::read_to_string(&path).unwrap();
                    fs::write(path, raw.replace("600.0", "601.0")).unwrap();
                }
            }
            assert!(RecoveryJournal::open(&s.0, "project").is_err());
            assert!(j.begin(p("next")).is_err());
            assert!(RecoveryJournal::create_new(&s.0, "project").is_err());
        }
    }
    #[test]
    fn simultaneous_handles_observe_one_pending() {
        let s = Scratch::new();
        let mut a = RecoveryJournal::create_new(&s.0, "project").unwrap();
        let mut b = RecoveryJournal::open(&s.0, "project").unwrap();
        a.begin(p("r1")).unwrap();
        assert!(b.begin(p("r2")).is_err());
        b.resolve(resolution(
            &p("r1"),
            AuthoritativeDisposition::NotExecuted {
                transaction_ref: "proof".into(),
            },
        ))
        .unwrap();
        assert_eq!(a.state().unwrap(), JournalState::Ready);
        assert!(a.begin(p("r1")).is_err());
        a.begin(p("r2")).unwrap();
    }
    #[test]
    fn unavailable_resolver_queries_original_and_keeps_frozen() {
        struct Unavailable(usize);
        impl DurableStatusResolver for Unavailable {
            fn resolve_original(
                &mut self,
                original: &PendingRequest,
            ) -> Result<AuthoritativeResolution> {
                self.0 += 1;
                assert_eq!(original.request_id, "original");
                Ok(resolution(original, AuthoritativeDisposition::Unavailable))
            }
        }
        let s = Scratch::new();
        let mut journal = RecoveryJournal::create_new(&s.0, "project").unwrap();
        journal.begin(p("original")).unwrap();
        let mut host = Unavailable(0);
        assert!(journal.resolve_from(&mut host).is_err());
        assert_eq!(host.0, 1);
        assert_eq!(
            journal.state().unwrap(),
            JournalState::Frozen(p("original"))
        );
    }
}
