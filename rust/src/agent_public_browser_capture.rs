use super::*;
use crate::source_receipt::{SourceLocation, SourceReceipt};

pub(super) struct BrowserCaptureConfig {
    executable: PathBuf,
    pin: String,
}
impl BrowserCaptureConfig {
    pub(super) fn new(executable: PathBuf, pin: String) -> Result<Self> {
        verify_carrier(&executable, &pin)?;
        Ok(Self { executable, pin })
    }
    fn command(
        &self,
        dir: &Path,
        session: &str,
        args: &[&str],
        deadline: Instant,
        cancel: &CancelToken,
    ) -> Result<Value> {
        verify_carrier(&self.executable, &self.pin)?;
        let mut command = Command::new(&self.executable);
        command.env_clear();
        for key in [
            "PATH",
            "SystemRoot",
            "WINDIR",
            "TEMP",
            "TMP",
            "USERPROFILE",
            "LOCALAPPDATA",
            "APPDATA",
            "HOME",
            "HOMEDRIVE",
            "HOMEPATH",
            "PROGRAMFILES",
            "PROGRAMFILES(X86)",
        ] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        let mut child = command
            .current_dir(dir)
            .args([
                "--session",
                session,
                "--config",
                "fresh-config.json",
                "--json",
            ])
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| err(ErrorCode::IncompatibleHost, "public browser launch failed"))?;
        let stdout = child.stdout.take().expect("piped");
        let reader = thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout.take(262145).read_to_end(&mut bytes).map(|_| bytes)
        });
        let status = loop {
            if cancel.is_cancelled() || Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(err(
                    ErrorCode::Stale,
                    "public browser cancelled or timed out",
                ));
            }
            match child.try_wait() {
                Ok(Some(s)) => break s,
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(_) => {
                    let _ = child.kill();
                    return Err(err(
                        ErrorCode::Unknown,
                        "public browser process status unavailable",
                    ));
                }
            }
        };
        let bytes = reader
            .join()
            .map_err(|_| err(ErrorCode::Unknown, "public browser output failed"))?
            .map_err(|_| err(ErrorCode::Unknown, "public browser output failed"))?;
        let v = strict_json_bounded(&bytes, 262144)
            .map_err(|_| err(ErrorCode::Unknown, "browser protocol response invalid"))?;
        if !status.success() || v["success"] != true {
            return Err(err(
                ErrorCode::IncompatibleHost,
                "public browser command refused",
            ));
        }
        Ok(v["data"].clone())
    }
    pub(super) fn capture(
        &self,
        root: &Path,
        source: &SourceReceipt,
        deadline: Instant,
        cancel: &CancelToken,
    ) -> Result<Vec<u8>> {
        let SourceLocation::PublicHttps { url } = &source.source else {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "public article required",
            ));
        };
        // This adapter is for the already-acquired selected encyclopedia article.
        // No arbitrary URL navigation, denied-source retry, login or challenge solving.
        let Some((host, _)) = url
            .strip_prefix("https://")
            .and_then(|u| u.split_once("/wiki/"))
        else {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "public encyclopedia article required",
            ));
        };
        if !host.ends_with(".wikipedia.org")
            || !host[..host.len() - 14]
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b == b'-')
        {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "public encyclopedia host required",
            ));
        }
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| err(ErrorCode::Unknown, "clock unavailable"))?
            .as_nanos();
        let session = format!("tomoai-visual-{}-{nonce}", std::process::id());
        let dir = root.join(&session);
        std::fs::create_dir(&dir).map_err(|_| {
            err(
                ErrorCode::Unknown,
                "fresh browser capture directory unavailable",
            )
        })?;
        std::fs::write(dir.join("fresh-config.json"), b"{}")
            .map_err(|_| err(ErrorCode::Unknown, "fresh browser config failed"))?;
        let result = (|| {
            let open = self.command(&dir, &session, &["open", url], deadline, cancel)?;
            if open["url"] != *url
                || open["lifecycle"]["launched"] != true
                || open["lifecycle"]["reused"] != false
                || open["lifecycle"]["restoreStatus"] != "not_configured"
            {
                return Err(err(
                    ErrorCode::WriteNotAuthorized,
                    "ordinary fresh page not established",
                ));
            }
            let observed=self.command(&dir,&session,&["eval",r#"({url:location.href,status:performance.getEntriesByType("navigation")[0]?.responseStatus,ordinary:!!document.querySelector("main, article, #content"),blocked:/verify you are human|access denied|too many requests|just a moment|captcha challenge/i.test(document.title+" "+document.body.innerText.slice(0,1000)),visibleImage:Array.from(document.images).some(i=>{const r=i.getBoundingClientRect();return i.complete&&i.naturalWidth>=200&&i.naturalHeight>=120&&r.width>=120&&r.height>=80&&r.bottom>0&&r.right>0&&r.top<innerHeight&&r.left<innerWidth})})"#],deadline,cancel)?;
            let v = &observed["result"];
            if v["url"] != *url
                || v["status"] != 200
                || v["ordinary"] != true
                || v["blocked"] != false
                || v["visibleImage"] != true
            {
                return Err(err(
                    ErrorCode::WriteNotAuthorized,
                    "ordinary visible public image not established",
                ));
            }
            let path = dir.join("public-page.png");
            let p = path
                .to_str()
                .ok_or_else(|| err(ErrorCode::IncompatibleHost, "browser capture path encoding"))?;
            self.command(&dir, &session, &["screenshot", p], deadline, cancel)?;
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|_| err(ErrorCode::Unknown, "public browser screenshot unavailable"))?;
            if !metadata.is_file() || metadata.len() == 0 || metadata.len() > 4 * 1024 * 1024 {
                return Err(err(ErrorCode::LimitExceeded, "public screenshot size"));
            }
            std::fs::read(&path)
                .map_err(|_| err(ErrorCode::Unknown, "public screenshot read failed"))
        })();
        let _ = self.command(
            &dir,
            &session,
            &["close"],
            Instant::now() + Duration::from_secs(5),
            &CancelToken::default(),
        );
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "explicit ordinary public browser navigation; no provider call"]
    fn actual_selected_secondary_page_screenshot() {
        let exe = PathBuf::from(
            std::env::var_os("TOMOAI_PUBLIC_BROWSER_EXE").expect("browser executable"),
        );
        let pin = std::env::var("TOMOAI_PUBLIC_BROWSER_SHA256").unwrap();
        let receipt_path =
            PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_BROWSER_SOURCE_RECEIPT").unwrap());
        let source = crate::source_receipt::parse_source_receipt(
            &std::fs::read_to_string(&receipt_path).unwrap(),
        )
        .unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_BROWSER_OUTPUT").unwrap());
        let config = BrowserCaptureConfig::new(exe, pin).unwrap();
        let bytes = config
            .capture(
                &root,
                &source,
                Instant::now() + Duration::from_secs(60),
                &CancelToken::default(),
            )
            .unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        println!(
            "actual public article screenshot: {} bytes sha256={} provider_calls=0",
            bytes.len(),
            hash(&bytes)
        );
    }
}
