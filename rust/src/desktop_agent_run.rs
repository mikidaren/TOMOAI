//! Native desktop host bridge to the existing compatible agent CLI.
use crate::{
    agent_provider::compatible::{carrier_environment, CompatibleProvider},
    types::{ErrorCode, Fault, Result},
};
use serde_json::{json, Value};
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::mpsc::{self, Receiver, TryRecvError},
    thread,
};
fn bad(s: &str) -> Fault {
    Fault::new(ErrorCode::InvalidIntent, s)
}
fn unknown(s: &str) -> Fault {
    Fault::new(ErrorCode::Unknown, s)
}
fn new_file(p: &Path, b: &[u8]) -> Result<()> {
    let mut opts = OpenOptions::new();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts
        .open(p)
        .map_err(|_| unknown("run marker unavailable"))?;
    f.write_all(b)
        .and_then(|()| f.sync_all())
        .map_err(|_| unknown("run marker outcome unknown"))
}
/// Constructed by trusted desktop host installation configuration.
pub struct DesktopAgentConfig {
    pub cli: PathBuf,
    pub cli_sha: String,
    pub native: PathBuf,
    pub native_sha: String,
    pub curl: PathBuf,
    pub curl_sha: String,
    pub provider: CompatibleProvider,
    pub model: String,
    pub pdf: Option<(PathBuf, String)>,
}
/// Explicit user grants held by the trusted host, not deserialized from model output.
pub struct DesktopAgentGrant {
    pub public_text: bool,
    pub public_research: bool,
    pub researched_concept: bool,
    pub isolated_draft: bool,
    pub preview: bool,
}
pub struct DesktopAgentRun {
    root: PathBuf,
    rx: Receiver<std::io::Result<Output>>,
    cancelled: bool,
    terminal: Option<Value>,
}
impl DesktopAgentRun {
    pub fn start(
        c: &DesktopAgentConfig,
        g: &DesktopAgentGrant,
        root: &Path,
        prompt: &str,
    ) -> Result<Self> {
        if !g.public_text
            || !g.isolated_draft
            || g.researched_concept && !g.public_research
            || c.pdf.is_some() && !g.public_research
            || prompt.trim().is_empty()
        {
            return Err(bad("explicit user isolated draft scope required"));
        }
        if !c.cli.is_absolute()
            || crate::reference_runner::digest_file(&c.cli, 256 * 1024 * 1024)? != c.cli_sha
        {
            return Err(bad("installed TOMOAI pin differs"));
        }
        if !root.is_absolute() || root.file_name().is_none() {
            return Err(bad("new host-owned run path required"));
        }
        let mut dir = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            dir.mode(0o700);
        }
        dir.create(root).map_err(|_| bad("run already exists"))?;
        if g.public_research {
            fs::create_dir(root.join("research")).map_err(|_| bad("research directory"))?;
        }
        new_file(
            &root.join("started.json"),
            b"{\"state\":\"started_unknown_no_replay\"}",
        )?;
        let mut cmd = Command::new(&c.cli);
        cmd.arg("agent-compatible-build")
            .arg("--provider")
            .arg(c.provider.name())
            .arg("--model")
            .arg(&c.model)
            .arg("--curl")
            .arg(&c.curl)
            .arg("--curl-sha256")
            .arg(&c.curl_sha)
            .arg("--allow-public-text")
            .arg("--native-cli")
            .arg(&c.native)
            .arg("--native-sha256")
            .arg(&c.native_sha)
            .arg("--out")
            .arg(root.join("draft"))
            .arg("--allow-isolated-draft")
            .arg("--cancel-file")
            .arg(root.join("cancel"));
        if let CompatibleProvider::Local { port } = c.provider {
            cmd.arg("--local-port").arg(port.to_string());
        }
        if g.public_research {
            cmd.arg("--allow-public-research")
                .arg("--research-root")
                .arg(root.join("research"));
            if let Some((p, s)) = &c.pdf {
                cmd.arg("--pdf-text-tool")
                    .arg(p)
                    .arg("--pdf-text-tool-sha256")
                    .arg(s);
            }
        }
        if g.researched_concept {
            cmd.arg("--allow-researched-assumption-draft");
        }
        if g.preview {
            cmd.arg("--allow-local-render")
                .arg("--preview-out")
                .arg(root.join("preview"));
        }
        cmd.current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        carrier_environment(&mut cmd, |key| std::env::var_os(key));
        if let Some(k) = c.provider.credential_env() {
            if let Some(v) = std::env::var_os(k) {
                cmd.env(k, v);
            }
        }
        let mut child = cmd
            .spawn()
            .map_err(|_| unknown("CLI launch unavailable; no replay"))?;
        let p = prompt.as_bytes().to_vec();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let done = (|| {
                child
                    .stdin
                    .take()
                    .ok_or_else(|| std::io::Error::other("stdin unavailable"))?
                    .write_all(&p)?;
                child.wait_with_output()
            })();
            let _ = tx.send(done);
        });
        Ok(Self {
            root: root.to_path_buf(),
            rx,
            cancelled: false,
            terminal: None,
        })
    }
    pub fn cancel(&mut self) -> Result<()> {
        if self.terminal.is_some() || self.cancelled {
            return Err(bad("run terminal or already cancelling"));
        }
        new_file(&self.root.join("cancel"), b"host cancellation requested\n")?;
        self.cancelled = true;
        Ok(())
    }
    pub fn poll(&mut self) -> Value {
        if let Some(v) = &self.terminal {
            return v.clone();
        }
        let mut status = match self.rx.try_recv() {
            Err(TryRecvError::Empty) => {
                return json!({"state":if self.cancelled{"cancellation_requested"}else{"running"},"automatic_replay_authorized":false,"project_write_authorized":false})
            }
            Ok(Ok(o)) => match serde_json::from_slice::<Value>(&o.stdout) {
                Ok(r) => project(&r, o.status.success()),
                Err(_) => json!({"state":"unknown_no_replay"}),
            },
            Ok(Err(_)) | Err(TryRecvError::Disconnected) => json!({"state":"unknown_no_replay"}),
        };
        status["automatic_replay_authorized"] = json!(false);
        status["project_write_authorized"] = json!(false);
        self.terminal = Some(status.clone());
        status
    }
}
fn project(r: &Value, success: bool) -> Value {
    let n = &r["native_draft"];
    let mode = &r["mode"];
    let tokens = &r["total_reported_tokens"];
    let fault = [&n["fault"], &r["outcome"]["fault"], &r["fault"]]
        .into_iter()
        .find(|x| x.is_object())
        .cloned()
        .unwrap_or_else(|| {
            if r["code"].is_string() && r["message"].is_string() {
                json!({"code":r["code"],"message":r["message"]})
            } else {
                Value::Null
            }
        });
    let cp = if success
        && r["actual_geometry_generated"] == true
        && n["state"] == "isolated_native_document_verified"
        && n["project_write_authorized"] == false
    {
        match n["schema"].as_str() {
            Some("tomoai.agent-isolated-draft/1") => Some("draft/document/master.checkpoint.json"),
            Some("tomoai.parametric-building-isolated-result/1") => {
                Some("draft/native/document/master.checkpoint.json")
            }
            _ => None,
        }
    } else {
        None
    };
    let p = &r["native_preview"];
    let png = cp.is_some() && p["state"] == "captured" && p["completion_verified"] == true;
    let clarification = &r["mcp_journal"]["source_clarification"];
    let local_clarification = &r["mcp_journal"]["local_clarification"];
    let last_provider = r["provider_http_receipts"]
        .as_array()
        .and_then(|a| a.last())
        .map(|v| &v["state"])
        .unwrap_or(&Value::Null);
    let provider_outcome_unconfirmed = match last_provider.as_str() {
        Some(
            "valid_reply"
            | "http_refused_no_replay"
            | "carrier_start_failed"
            | "reported_budget_exceeded",
        ) => false,
        Some(_) => true,
        None => mode == "provider_attempt_unverified",
    };
    let state = if cp.is_some() {
        "isolated_native_draft_verified"
    } else if !success && r["ok"] == false {
        "cli_refused"
    } else if r["actual_geometry_generated"].is_null()
        || r["actual_geometry_generated"] == true
        || provider_outcome_unconfirmed
    {
        "unknown_no_replay"
    } else if last_provider == "http_refused_no_replay" {
        "provider_http_refused"
    } else if last_provider == "carrier_start_failed" {
        "provider_not_started"
    } else if mode == "offline_fallback" {
        "offline_no_geometry"
    } else if success && clarification.is_object() {
        "source_clarification_requested"
    } else if success && local_clarification.is_object() {
        "local_clarification_requested"
    } else {
        "finished_without_verified_draft"
    };
    json!({"state":state,"cli_success":success,"provider_mode":mode,"provider_streams_complete":r["provider_streams_complete"],"provider_boundary_attempts":r.get("provider_boundary_attempts").unwrap_or(&r["actual_provider_attempts"]),"actual_remote_model_calls":r["actual_remote_model_calls"],"source_clarification":clarification,"local_clarification":local_clarification,"reason":r["reason"],"local_outcome":r["local_outcome"],"cli_reported_state":r["state"],"provider_last_state":last_provider,"provider_outcome_unconfirmed":provider_outcome_unconfirmed,"actual_geometry_generated":r["actual_geometry_generated"],"outcome":r["outcome"]["state"],"fault":fault,"reported_tokens":tokens,"token_usage_complete":r["token_usage_complete"]==true,"usage_unavailable":tokens.is_null(),"checkpoint_leaf":cp,"native_preview_state":p["state"],"preview_leaf":if png{Some("preview/preview.png")}else{None}})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_clarification_preserves_candidate_and_never_opens_geometry() {
        let c = json!({"schema":"tomoai.public-source-clarification/1","state":"subject_choice_requested","question":"请确认建筑。","candidates":[{"page_id":7,"title":"示例候选","candidate_only":true}],"identity_verified":false,"measurement_verified":false,"execution_authorized":false,"automatic_replay_authorized":false});
        let r = json!({"mode":"loopback_response","actual_geometry_generated":false,"provider_streams_complete":true,"provider_boundary_attempts":2,"actual_remote_model_calls":0,"outcome":{"state":"stopped"},"mcp_journal":{"source_clarification":c},"total_reported_tokens":12,"token_usage_complete":false});
        let s = project(&r, true);
        assert_eq!(s["state"], "source_clarification_requested");
        assert_eq!(s["source_clarification"], c);
        assert_eq!(s["provider_streams_complete"], true);
        assert_eq!(s["reported_tokens"], 12);
        assert_eq!(s["token_usage_complete"], false);
        assert!(s["checkpoint_leaf"].is_null() && s["preview_leaf"].is_null());
    }
    #[test]
    fn projects_actual_offline_and_interrupted_outcomes() {
        let r = json!({"mode":"offline_fallback","reason":"credential_unavailable","local_outcome":{"outcome":{"kind":"local_clarify","fields":["step"],"message":"请提供间距。"}},"actual_provider_attempts":0,"actual_remote_model_calls":0,"actual_geometry_generated":false});
        let s = project(&r, true);
        assert_eq!(s["state"], "offline_no_geometry");
        assert_eq!(s["reason"], "credential_unavailable");
        assert_eq!(s["local_outcome"], r["local_outcome"]);
        assert_eq!(s["provider_boundary_attempts"], 0);
        assert!(s["checkpoint_leaf"].is_null());
        let mut r = json!({"mode":"live_llm","actual_geometry_generated":false,"provider_streams_complete":false,"provider_http_receipts":[{"state":"valid_reply"},{"state":"timeout_no_replay"}]});
        assert_eq!(project(&r, true)["state"], "unknown_no_replay");
        r["provider_http_receipts"][1]["state"] = json!("http_refused_no_replay");
        assert_eq!(project(&r, true)["state"], "provider_http_refused");
        assert_eq!(project(&r, true)["provider_outcome_unconfirmed"], false);
        let r = json!({"mode":"local_only","actual_geometry_generated":false,"mcp_journal":{"local_clarification":{"question":"请先选择照片。","fields":["input_source"]}}});
        let s = project(&r, true);
        assert_eq!(s["state"], "local_clarification_requested");
        assert_eq!(
            s["local_clarification"],
            r["mcp_journal"]["local_clarification"]
        );
    }
}
