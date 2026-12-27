use super::*;
use std::fs::{self, OpenOptions};

/// Local-only sequential checkpoints. The directory belongs to one run.
/// An unmatched start is uncertain, never permission to repeat an operation.
pub(super) struct TurnProgress {
    root: PathBuf,
    seq: u64,
}
impl TurnProgress {
    pub(super) fn new(root: &Path) -> Result<Self> {
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        dir.create(root).map_err(|_| Self::fault())?;
        Ok(Self {
            root: root.into(),
            seq: 0,
        })
    }
    fn fault() -> crate::types::Fault {
        err(
            ErrorCode::Unknown,
            "local turn progress could not be persisted; no automatic replay",
        )
    }
    pub(super) fn append(&mut self, kind: &str, data: Value) -> Result<()> {
        let next = self.seq + 1;
        let leaf = self.root.join(format!("{next:06}.json"));
        let temp = self.root.join(format!("{next:06}.partial"));
        let record = json!({"schema":"tomoai.local-turn-progress/1",
            "sequence":next,"event":kind,"data":data,"automatic_replay_authorized":false});
        let bytes = serde_json::to_vec(&record).map_err(|_| Self::fault())?;
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|_| Self::fault())?;
        f.write_all(&bytes)
            .and_then(|_| f.sync_all())
            .map_err(|_| Self::fault())?;
        drop(f);
        if leaf.exists() {
            return Err(Self::fault());
        }
        fs::rename(&temp, &leaf).map_err(|_| Self::fault())?;
        #[cfg(unix)]
        File::open(&self.root)
            .and_then(|d| d.sync_all())
            .map_err(|_| Self::fault())?;
        self.seq = next;
        Ok(())
    }
}

impl CompatibleHost {
    /// Caller selects a fresh private run directory; nothing is uploaded by
    /// this journal. This stores model decisions and local tool data, not
    /// credentials, wire authorization headers or image payloads.
    pub fn enable_turn_progress(&mut self, root: &Path, prompt: &str) -> Result<()> {
        if self.run_started || self.turn_progress.is_some() || !self.receipts.is_empty() {
            return Err(TurnProgress::fault());
        }
        let mut p = TurnProgress::new(root)?;
        p.append(
            "run_started",
            json!({"original":prompt,"provider":self.config.provider.name(),
            "model":self.config.model,"task_token_ceiling":self.config.total_limit()}),
        )?;
        self.turn_progress = Some(p);
        Ok(())
    }
    pub(super) fn progress(&mut self, kind: &str, data: Value) -> Result<()> {
        if let Some(p) = &mut self.turn_progress {
            p.append(kind, data)?;
        }
        Ok(())
    }
}
