//! Isolated pinned-WASM fixture transport only. Not a live CAD adapter.
use crate::{host::*, types::*};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};
const REQ: usize = 64 * 1024;
const RESP: usize = 64 * 1024 * 1024;
fn unknown(msg: &'static str) -> Fault {
    Fault::new(ErrorCode::Unknown, msg)
}
fn read_frame(r: &mut impl BufRead, max: usize) -> io::Result<Vec<u8>> {
    let mut v = Vec::new();
    r.take((max + 1) as u64).read_until(b'\n', &mut v)?;
    if v.len() > max || v.pop() != Some(b'\n') || v.is_empty() || v.contains(&b'\r') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid fixture frame",
        ));
    }
    Ok(v)
}
struct Job {
    bytes: Vec<u8>,
    response: mpsc::SyncSender<io::Result<Vec<u8>>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireFault {
    code: ErrorCode,
    message: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    version: u64,
    id: u64,
    ok: bool,
    value: Option<T>,
    error: Option<WireFault>,
}
/// Caller supplies a trusted fixed test fixture Command, never user/model input.
/// Its sole child is the local stdio shim. No restart or replay on I/O fault.
pub struct KernelBridge {
    child: Child,
    tx: Option<mpsc::SyncSender<Job>>,
    next: u64,
    timeout: Duration,
}
impl KernelBridge {
    pub fn spawn(mut command: Command, timeout: Duration) -> Result<Self> {
        if timeout.is_zero() || timeout > Duration::from_secs(300) {
            return Err(unknown("invalid fixture deadline"));
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| unknown("fixture spawn failed"))?;
        let (mut input, output) = match (child.stdin.take(), child.stdout.take()) {
            (Some(i), Some(o)) => (i, o),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(unknown("fixture pipe failed"));
            }
        };
        let (tx, rx) = mpsc::sync_channel::<Job>(1);
        let worker = thread::Builder::new()
            .name("fixture-stdio".into())
            .spawn(move || {
                let mut output = BufReader::new(output);
                while let Ok(j) = rx.recv() {
                    let result = input
                        .write_all(&j.bytes)
                        .and_then(|_| input.flush())
                        .and_then(|_| read_frame(&mut output, RESP));
                    let failed = result.is_err();
                    if j.response.send(result).is_err() || failed {
                        break;
                    }
                }
            });
        if worker.is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(unknown("fixture worker failed"));
        }
        Ok(Self {
            child,
            tx: Some(tx),
            next: 0,
            timeout,
        })
    }
    fn poison(&mut self) {
        self.tx.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
    fn call<T: DeserializeOwned>(&mut self, op: &'static str, args: Value) -> Result<T> {
        if self.tx.is_none() {
            return Err(unknown("fixture channel closed; no replay"));
        }
        if self.next >= MAX_SAFE_INTEGER {
            return Err(unknown("fixture request limit"));
        }
        self.next += 1;
        let id = self.next;
        let mut bytes = serde_json::to_vec(&json!({"version":1,"id":id,"op":op,"args":args}))
            .map_err(|_| unknown("fixture encode failed"))?;
        bytes.push(b'\n');
        if bytes.len() > REQ {
            return Err(Fault::new(
                ErrorCode::LimitExceeded,
                "fixture request limit",
            ));
        }
        let (tx, rx) = mpsc::sync_channel(1);
        if self
            .tx
            .as_ref()
            .unwrap()
            .try_send(Job {
                bytes,
                response: tx,
            })
            .is_err()
        {
            self.poison();
            return Err(unknown("fixture worker unavailable"));
        }
        let data = match rx.recv_timeout(self.timeout) {
            Ok(Ok(d)) => d,
            _ => {
                self.poison();
                return Err(unknown("fixture transport outcome unknown"));
            }
        };
        if data.first() != Some(&b'{') {
            self.poison();
            return Err(unknown("fixture response not named record"));
        }
        let envelope = match serde_json::from_slice::<Envelope<T>>(&data) {
            Ok(e) if e.version == 1 && e.id == id => e,
            _ => {
                self.poison();
                return Err(unknown("invalid fixture response binding"));
            }
        };
        match (envelope.ok, envelope.value, envelope.error) {
            (true, Some(v), None) => Ok(v),
            (false, None, Some(e)) if !e.message.is_empty() && e.message.len() <= 4096 => {
                Err(Fault::new(e.code, e.message))
            }
            _ => {
                self.poison();
                Err(unknown("invalid fixture response disposition"))
            }
        }
    }
    fn unit(&mut self, op: &'static str, args: Value) -> Result<()> {
        match self.call::<bool>(op, args)? {
            true => Ok(()),
            false => {
                self.poison();
                Err(unknown("invalid fixture action receipt"))
            }
        }
    }
    /// Fixture-local simulated trusted event, never a production authorization.
    pub fn confirmation_event<I: Serialize>(
        &mut self,
        draft: &Draft<I>,
    ) -> Result<HostConfirmationEvent> {
        self.call("confirmation_event", json!({"draft":draft}))
    }
    /// Actual child PID for independent test-only cold-open provenance.
    pub fn fixture_process_id(&self) -> u32 {
        self.child.id()
    }
    pub fn read(&mut self) -> Result<KernelObservation> {
        self.call("read", json!({}))
    }
    pub fn human_move(&mut self, id: &str, mm: Vec3) -> Result<()> {
        self.unit("human_move", json!({"id":id,"mm":mm}))
    }
    pub fn human_select(&mut self, id: &str) -> Result<()> {
        self.unit("human_select", json!({"id":id}))
    }
    pub fn change_plane(&mut self) -> Result<()> {
        self.unit("change_plane", json!({}))
    }
    pub fn undo(&mut self) -> Result<()> {
        self.unit("undo", json!({}))
    }
    pub fn redo(&mut self) -> Result<()> {
        self.unit("redo", json!({}))
    }
    pub fn set_faults(&mut self, lose_next_reply: bool, status_unavailable: bool) -> Result<()> {
        self.unit(
            "set_faults",
            json!({"loseNextReply":lose_next_reply,"statusUnavailable":status_unavailable}),
        )
    }
}
impl Drop for KernelBridge {
    fn drop(&mut self) {
        self.poison();
    }
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct KernelObservation {
    pub archive: String,
    pub revision: u64,
    pub undo_depth: u64,
    pub redo_depth: u64,
    pub views: Vec<Value>,
}
impl<I: LifecycleIntent + Serialize + DeserializeOwned> HostPort<I> for KernelBridge {
    fn capabilities(&mut self) -> Result<Capability> {
        self.call("capabilities", json!({}))
    }
    fn snapshot(&mut self) -> Result<Snapshot> {
        self.call("snapshot", json!({}))
    }
    fn preview(&mut self, intent: &I, binding: &Snapshot) -> Result<Draft<I>> {
        self.call("preview", json!({"intent":intent,"binding":binding}))
    }
    fn inspect(&mut self, target: &InspectionTarget<I>) -> Result<Inspection> {
        let target = match target {
            InspectionTarget::Draft(draft) => json!({"kind":"draft","draft":draft}),
            InspectionTarget::Committed(receipt) => json!({"kind":"committed","receipt":receipt}),
        };
        self.call("inspect", json!({"target":target}))
    }
    fn cancel(&mut self, draft: &Draft<I>) -> Result<()> {
        self.unit("cancel", json!({"draft":draft}))
    }
    fn authorize(
        &mut self,
        draft: &Draft<I>,
        event: &HostConfirmationEvent,
    ) -> Result<Confirmation> {
        self.call("authorize", json!({"draft":draft,"event":event}))
    }
    fn commit(&mut self, draft: &Draft<I>, confirmation: &Confirmation) -> Result<CommitStatus> {
        self.call("commit", json!({"draft":draft,"confirmation":confirmation}))
    }
    fn status(&mut self, request: &RequestRef) -> Result<CommitStatus> {
        self.call("status", json!({"request":request}))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn frames() {
        let mut r = Cursor::new(b"{}\n[1]\n");
        assert_eq!(read_frame(&mut r, 4).unwrap(), b"{}");
        assert_eq!(read_frame(&mut r, 4).unwrap(), b"[1]");
        assert!(read_frame(&mut Cursor::new(b"12345\n"), 4).is_err());
        assert!(read_frame(&mut Cursor::new(b"{}"), 4).is_err());
        assert!(read_frame(&mut Cursor::new(b"{}\r\n"), 4).is_err());
    }
    #[test]
    fn malformed_envelope() {
        assert!(serde_json::from_str::<Envelope<bool>>(
            r#"{"version":1,"id":1,"id":2,"ok":true,"value":true}"#
        )
        .is_err());
        assert!(serde_json::from_str::<Envelope<bool>>(
            r#"{"version":1,"id":1,"ok":true,"value":true,"extra":false}"#
        )
        .is_err());
    }
}
