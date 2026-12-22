//! Fixed host-owned Wikimedia identity GET carrier. It cannot accept URL strings
//! from a model. IdentityResponse is data, never content instructions.
use crate::reference_identity::{
    IdentityRequest, IdentityResponse, IdentityTransport, IdentityTransportFailure as Fail,
    MAX_IDENTITY_RESPONSE_BYTES,
};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};
pub struct PinnedIdentityTransport {
    curl: PathBuf,
    pin: String,
}
fn hash(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|v| format!("{v:02x}"))
        .collect()
}
impl PinnedIdentityTransport {
    pub fn new(curl: &Path, pin: &str) -> Result<Self, Fail> {
        if !curl.is_absolute()
            || pin.len() != 64
            || !pin
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(Fail::Unavailable);
        }
        let path = fs::canonicalize(curl).map_err(|_| Fail::Unavailable)?;
        if fs::metadata(&path).map_err(|_| Fail::Unavailable)?.len() > 64 * 1024 * 1024
            || hash(&fs::read(&path).map_err(|_| Fail::Unavailable)?) != pin
        {
            return Err(Fail::Unavailable);
        }
        Ok(Self {
            curl: path,
            pin: pin.into(),
        })
    }
}
impl IdentityTransport for PinnedIdentityTransport {
    fn get(&mut self, r: &IdentityRequest, deadline: Instant) -> Result<IdentityResponse, Fail> {
        self.get_fixed(r.endpoint(), r.params(), deadline)
    }
}
impl PinnedIdentityTransport {
    pub(crate) fn unesco_record(
        &mut self,
        property: &str,
        deadline: Instant,
    ) -> Result<IdentityResponse, Fail> {
        let url = crate::reference_subject_scope::unesco_record_url(property)
            .map_err(|_| Fail::Unavailable)?;
        self.get_fixed(&url, vec![], deadline)
    }
    pub(crate) fn authority_catalog(
        &mut self,
        request: &crate::reference_authority_catalog::CatalogRequest,
        deadline: Instant,
    ) -> Result<IdentityResponse, Fail> {
        self.get_fixed(request.endpoint(), request.params(), deadline)
    }
    fn get_fixed(
        &mut self,
        endpoint: &str,
        params: Vec<(&'static str, String)>,
        deadline: Instant,
    ) -> Result<IdentityResponse, Fail> {
        let remain = deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(15));
        if remain < Duration::from_secs(1) {
            return Err(Fail::Timeout);
        }
        let metadata = fs::metadata(&self.curl).map_err(|_| Fail::Unavailable)?;
        if !metadata.is_file()
            || metadata.len() > 64 * 1024 * 1024
            || hash(&fs::read(&self.curl).map_err(|_| Fail::Unavailable)?) != self.pin
        {
            return Err(Fail::Unavailable);
        }
        let mut c = Command::new(&self.curl);
        c.env_remove("TOMOAI_OPENCODE_API_KEY")
            .env_remove("OPENCODE_API_KEY")
            .env_remove("OPENCODE_GO_API_KEY")
            .env_remove("OPENAI_API_KEY");
        c.args([
            "--disable",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--globoff",
            "--max-redirs",
            "0",
            "--connect-timeout",
            "8",
            "--max-filesize",
            "262144",
            "--user-agent",
            "TOMOAI-Research/0.1 (https://github.com/mikidaren/TOMOAI)",
            "--max-time",
        ])
        .arg(format!("{:.3}", remain.as_secs_f64()))
        .arg("--get");
        for (k, v) in params {
            c.args(["--data-urlencode", &format!("{k}={v}")]);
        }
        let mut child = c
            .args(["--write-out", "\nTOMOAI_HTTP:%{http_code}"])
            .arg(endpoint)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Fail::Unavailable)?;
        let mut data = Vec::new();
        let read = child
            .stdout
            .take()
            .ok_or(Fail::Unavailable)?
            .take((MAX_IDENTITY_RESPONSE_BYTES + 64) as u64)
            .read_to_end(&mut data);
        if read.is_err() || data.len() > MAX_IDENTITY_RESPONSE_BYTES + 32 {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Fail::TooLarge);
        }
        let status = child.wait().map_err(|_| Fail::Unavailable)?;
        if !status.success() {
            return Err(match status.code() {
                Some(28) => Fail::Timeout,
                Some(63) => Fail::TooLarge,
                _ => Fail::Unavailable,
            });
        }
        let marker = b"\nTOMOAI_HTTP:";
        if data.len() < marker.len() + 3 {
            return Err(Fail::Unavailable);
        }
        let off = data.len() - marker.len() - 3;
        if &data[off..off + marker.len()] != marker {
            return Err(Fail::Unavailable);
        }
        let status = std::str::from_utf8(&data[off + marker.len()..])
            .ok()
            .and_then(|v| v.parse::<u16>().ok())
            .filter(|v| (100..=599).contains(v))
            .ok_or(Fail::Unavailable)?;
        data.truncate(off);
        if data.len() > MAX_IDENTITY_RESPONSE_BYTES {
            return Err(Fail::TooLarge);
        }
        if Instant::now() >= deadline {
            return Err(Fail::Timeout);
        }
        Ok(IdentityResponse {
            http_status: status,
            body: data,
        })
    }
}

impl crate::reference_identity_media::IdentityMediaTransport for PinnedIdentityTransport {
    fn get(
        &mut self,
        r: &crate::reference_identity_media::IdentityMediaRequest,
        deadline: Instant,
    ) -> Result<IdentityResponse, Fail> {
        self.get_fixed(r.endpoint(), r.params(), deadline)
    }
}

impl crate::reference_identity_summary::IdentitySummaryTransport for PinnedIdentityTransport {
    fn get(
        &mut self,
        r: &crate::reference_identity_summary::IdentitySummaryRequest,
        deadline: Instant,
    ) -> Result<IdentityResponse, Fail> {
        self.get_fixed(r.endpoint(), r.params(), deadline)
    }
}
