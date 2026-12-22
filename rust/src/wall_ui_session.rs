//! Host-owned single-process active pointer for an isolated native wall archive.
//! Serve only behind an authenticated seat; preview tickets are not credentials.
use crate::{
    associated_wall::{advance, NativeWallCli, WallAction, WallArchiveClaim},
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};
const CAP: usize = 129 * 1024 * 1024;
const LIFETIME: Duration = Duration::from_secs(120);
fn err(code: ErrorCode, msg: &'static str) -> Fault {
    Fault::new(code, msg)
}
fn stale() -> Fault {
    err(ErrorCode::Stale, "wall head or preview is stale")
}
fn io() -> Fault {
    err(ErrorCode::Unknown, "wall session storage unavailable")
}
fn busy() -> Fault {
    err(
        ErrorCode::InvalidIntent,
        "one preview already exists; cancel it first",
    )
}
fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn read_verified(path: &Path, claim: &WallArchiveClaim) -> Result<Vec<u8>> {
    let m = fs::symlink_metadata(path).map_err(|_| io())?;
    if !m.is_file() || m.len() == 0 || m.len() > CAP as u64 {
        return Err(stale());
    }
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|_| io())?
        .take((CAP + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| io())?;
    if bytes.len() > CAP || sha(&bytes) != claim.archive_sha256 {
        return Err(stale());
    }
    Ok(bytes)
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallUiTicket {
    session: [u8; 16],
    serial: u64,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WallUiPreview {
    pub ticket: WallUiTicket,
    pub predecessor: WallArchiveClaim,
    pub successor: WallArchiveClaim,
    pub action: WallAction,
}
struct Head {
    path: PathBuf,
    claim: WallArchiveClaim,
}
struct Draft {
    ticket: WallUiTicket,
    head: Head,
    expires: Instant,
}
enum Pending {
    Building(WallUiTicket),
    Ready(Draft),
}
struct State {
    head: Head,
    serial: u64,
    pending: Option<Pending>,
    garbage: Option<PathBuf>,
}
/// Seed/claim must be from trusted same-run seal. This is only an in-process active pointer,
/// not a crash-persistent active-document database or a live desktop transaction.
pub struct WallUiSession {
    root: PathBuf,
    native: NativeWallCli,
    session: [u8; 16],
    state: Mutex<State>,
}
fn collect(s: &mut State) -> Result<()> {
    let Some(p) = &s.garbage else { return Ok(()) };
    match fs::remove_file(p) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(_) => return Err(io()),
    }
    s.garbage = None;
    Ok(())
}
fn expire(s: &mut State) {
    if matches!(&s.pending,Some(Pending::Ready(d))if Instant::now()>=d.expires) {
        if let Some(Pending::Ready(d)) = s.pending.take() {
            s.garbage = Some(d.head.path);
        }
    }
}
impl WallUiSession {
    pub fn new(
        root: &Path,
        seed: &Path,
        claim: WallArchiveClaim,
        native: NativeWallCli,
        session_nonce: [u8; 16],
    ) -> Result<Self> {
        if !root.is_absolute()
            || !seed.is_absolute()
            || !native.path.is_absolute()
            || session_nonce == [0; 16]
            || claim.epoch != 0
            || claim.native_revision != 1
            || claim.model_calls != 0
            || claim.live_desktop_verified
        {
            return Err(stale());
        }
        let bytes = read_verified(seed, &claim)?;
        let mut d = DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            d.mode(0o700);
        }
        d.create(root).map_err(|_| io())?;
        let path = root.join("seed.json");
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut f| {
                f.write_all(&bytes)?;
                f.sync_all()
            })
            .map_err(|_| io())?;
        Ok(Self {
            root: root.to_path_buf(),
            native,
            session: session_nonce,
            state: Mutex::new(State {
                head: Head { path, claim },
                serial: 0,
                pending: None,
                garbage: None,
            }),
        })
    }
    fn lock(&self) -> Result<MutexGuard<'_, State>> {
        self.state.lock().map_err(|_| io())
    }
    pub fn active(&self) -> Result<WallArchiveClaim> {
        Ok(self.lock()?.head.claim.clone())
    }
    /// Host-only material; do not expose raw archive bytes through HTTP.
    pub fn active_archive(&self) -> Result<Vec<u8>> {
        let s = self.lock()?;
        read_verified(&s.head.path, &s.head.claim)
    }
    pub fn preview(
        &self,
        expected: &WallArchiveClaim,
        action: WallAction,
    ) -> Result<WallUiPreview> {
        let (source, path, ticket) = {
            let mut s = self.lock()?;
            if &s.head.claim != expected {
                return Err(stale());
            }
            expire(&mut s);
            collect(&mut s)?;
            if s.pending.is_some() {
                return Err(busy());
            }
            s.serial = s
                .serial
                .checked_add(1)
                .ok_or_else(|| err(ErrorCode::LimitExceeded, "wall preview ticket limit"))?;
            let ticket = WallUiTicket {
                session: self.session,
                serial: s.serial,
            };
            let path = self.root.join(format!("candidate-{}.json", s.serial));
            s.pending = Some(Pending::Building(ticket.clone()));
            (s.head.path.clone(), path, ticket)
        };
        let result = advance(&source, expected, action.clone(), &self.native, &path);
        let mut s = self.lock()?;
        if &s.head.claim != expected
            || !matches!(&s.pending,Some(Pending::Building(t))if t==&ticket)
        {
            return Err(stale());
        }
        s.pending = None;
        match result {
            Ok(successor)
                if successor.document_id == expected.document_id
                    && successor.incarnation == expected.incarnation
                    && expected.epoch.checked_add(1) == Some(successor.epoch)
                    && expected.native_revision.checked_add(1)
                        == Some(successor.native_revision)
                    && successor.model_calls == 0
                    && !successor.live_desktop_verified =>
            {
                s.pending = Some(Pending::Ready(Draft {
                    ticket: ticket.clone(),
                    head: Head {
                        path,
                        claim: successor.clone(),
                    },
                    expires: Instant::now() + LIFETIME,
                }));
                Ok(WallUiPreview {
                    ticket,
                    predecessor: expected.clone(),
                    successor,
                    action,
                })
            }
            outcome => {
                s.garbage = Some(path);
                let _ = collect(&mut s);
                Err(outcome.err().unwrap_or_else(stale))
            }
        }
    }
    pub fn preview_archive(
        &self,
        ticket: &WallUiTicket,
        expected: &WallArchiveClaim,
    ) -> Result<Vec<u8>> {
        let mut s = self.lock()?;
        if &s.head.claim != expected {
            return Err(stale());
        }
        expire(&mut s);
        match &s.pending {
            Some(Pending::Ready(d)) if &d.ticket == ticket => {
                read_verified(&d.head.path, &d.head.claim)
            }
            _ => Err(stale()),
        }
    }
    pub fn commit(
        &self,
        ticket: &WallUiTicket,
        expected: &WallArchiveClaim,
        confirmed: bool,
    ) -> Result<WallArchiveClaim> {
        if !confirmed {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "explicit preview confirmation required",
            ));
        }
        let mut s = self.lock()?;
        if &s.head.claim != expected {
            return Err(stale());
        }
        expire(&mut s);
        let Some(Pending::Ready(d)) = &s.pending else {
            return Err(stale());
        };
        if &d.ticket != ticket {
            return Err(stale());
        }
        read_verified(&s.head.path, &s.head.claim)?;
        read_verified(&d.head.path, &d.head.claim)?;
        if Instant::now() >= d.expires {
            expire(&mut s);
            return Err(stale());
        }
        let Some(Pending::Ready(d)) = s.pending.take() else {
            return Err(stale());
        };
        let old = std::mem::replace(&mut s.head, d.head);
        if expected.epoch != 0 {
            s.garbage = Some(old.path);
            let _ = collect(&mut s);
        }
        Ok(s.head.claim.clone())
    }
    pub fn cancel(&self, ticket: &WallUiTicket, expected: &WallArchiveClaim) -> Result<()> {
        let mut s = self.lock()?;
        if &s.head.claim != expected {
            return Err(stale());
        }
        expire(&mut s);
        if !matches!(&s.pending,Some(Pending::Ready(d))if &d.ticket==ticket) {
            return Err(stale());
        }
        let Some(Pending::Ready(d)) = s.pending.take() else {
            return Err(stale());
        };
        s.garbage = Some(d.head.path);
        let _ = collect(&mut s);
        Ok(())
    }
}
