use super::*;
use crate::source_receipt::{SourceLocation, SourceReceipt};

pub(super) struct BrowserCaptureConfig {
    executable: PathBuf,
    pin: String,
    attempted_pages: std::collections::BTreeSet<String>,
}
impl BrowserCaptureConfig {
    pub(super) fn new(executable: PathBuf, pin: String) -> Result<Self> {
        verify_carrier(&executable, &pin)?;
        Ok(Self {
            executable,
            pin,
            attempted_pages: Default::default(),
        })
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
        &mut self,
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
        if !self.attempted_pages.insert(hash(url.as_bytes())) {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "public_page_already_attempted_no_replay",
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
            let reason = observed_page_problem(v, url);
            let metadata = json!({"schema":"tomoai.public-browser-preflight/1","url_sha256":hash(url.as_bytes()),"same_url":v["url"]==*url,"navigation_http_status":v["status"].as_u64(),"ordinary":v["ordinary"].as_bool(),"blocked":v["blocked"].as_bool(),"visible_image":v["visibleImage"].as_bool(),"reason":reason});
            std::fs::write(
                dir.join("preflight.json"),
                serde_json::to_vec(&metadata)
                    .map_err(|_| err(ErrorCode::Unknown, "browser preflight encoding"))?,
            )
            .map_err(|_| err(ErrorCode::Unknown, "browser preflight receipt write failed"))?;
            if let Some(reason) = reason {
                return Err(err(ErrorCode::WriteNotAuthorized, reason));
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
        let outcome = match &result {
            Ok(bytes) => {
                json!({"state":"screenshot_captured","bytes":bytes.len(),"sha256":hash(bytes)})
            }
            Err(f) => json!({"state":"screenshot_not_captured","code":f.code,"reason":f.message}),
        };
        let _ = serde_json::to_vec(&outcome)
            .ok()
            .and_then(|bytes| std::fs::write(dir.join("capture-outcome.json"), bytes).ok());
        result
    }
}

fn observed_page_problem(v: &Value, url: &str) -> Option<&'static str> {
    if v["url"] != url {
        Some("public_page_url_changed")
    } else if v["status"] == 403 || v["status"] == 429 || v["blocked"] == true {
        Some("public_page_access_refused_no_replay")
    } else if v["status"] != 200 {
        Some("public_page_navigation_unverified")
    } else if v["ordinary"] != true || v["blocked"] != false {
        Some("public_page_not_ordinary")
    } else if v["visibleImage"] != true {
        Some("no_visible_reference_photo")
    } else {
        None
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinguish_ordinary_page_without_photo() {
        let url = "https://en.wikipedia.org/wiki/Example";
        let mut v =
            json!({"url":url,"status":200,"ordinary":true,"blocked":false,"visibleImage":false});
        assert_eq!(
            observed_page_problem(&v, url),
            Some("no_visible_reference_photo")
        );
        v["visibleImage"] = json!(true);
        assert_eq!(observed_page_problem(&v, url), None);
        v["status"] = json!(429);
        assert_eq!(
            observed_page_problem(&v, url),
            Some("public_page_access_refused_no_replay")
        );
    }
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
        let mut config = BrowserCaptureConfig::new(exe, pin).unwrap();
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
