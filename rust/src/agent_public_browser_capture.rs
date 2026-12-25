use super::*;
use crate::source_receipt::{SourceLocation, SourceReceipt};

// Bound the entire open/inspect/capture task independently of the much
// longer user modeling/source phase; scoped close gets at most another 5s.
const BROWSER_TASK_SECONDS: u64 = 30;
fn browser_task_deadline(deadline: Instant) -> Instant {
    deadline.min(Instant::now() + Duration::from_secs(BROWSER_TASK_SECONDS))
}
fn browser_wait_error(cancel: &CancelToken, phase: &str) -> crate::types::Fault {
    if cancel.is_cancelled() {
        err(ErrorCode::Stale, "public browser cancelled")
    } else {
        err(
            ErrorCode::LimitExceeded,
            &format!("public browser {phase} timed out"),
        )
    }
}
// A browser daemon/descendant may inherit stdout after the launcher exits.
// Never block on join/EOF beyond the task deadline, even during scoped close.
fn read_browser_child(
    mut child: std::process::Child,
    deadline: Instant,
    cancel: &CancelToken,
) -> Result<(std::process::ExitStatus, Vec<u8>)> {
    let stdout = child.stdout.take().expect("piped");
    let reader = thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.take(262145).read_to_end(&mut bytes).map(|_| bytes)
    });
    let status = loop {
        if cancel.is_cancelled() || Instant::now() >= deadline {
            // Only the exact owned launcher is terminated. Do not kill user
            // browsers or unrelated processes; the scoped session close follows.
            let _ = child.kill();
            let reap_deadline = Instant::now() + Duration::from_millis(250);
            while Instant::now() < reap_deadline && matches!(child.try_wait(), Ok(None)) {
                thread::sleep(Duration::from_millis(10));
            }
            return Err(browser_wait_error(cancel, "process"));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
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
    while !reader.is_finished() {
        if cancel.is_cancelled() || Instant::now() >= deadline {
            // Drop the detached reader handle; it will exit when inherited pipe
            // closes. Do not join its potentially persistent descendant here.
            return Err(browser_wait_error(cancel, "output"));
        }
        thread::sleep(Duration::from_millis(20));
    }
    let bytes = reader
        .join()
        .map_err(|_| err(ErrorCode::Unknown, "public browser output failed"))?
        .map_err(|_| err(ErrorCode::Unknown, "public browser output failed"))?;
    Ok((status, bytes))
}
pub(super) struct BrowserCaptureConfig {
    executable: PathBuf,
    pin: String,
    attempted_pages: std::collections::BTreeSet<String>,
}
impl BrowserCaptureConfig {
    pub(super) fn new(executable: PathBuf, pin: String) -> Result<Self> {
        if executable
            .file_stem()
            .and_then(|n| n.to_str())
            .is_some_and(|n| {
                ["chrome", "chromium", "msedge", "firefox"]
                    .iter()
                    .any(|name| n.eq_ignore_ascii_case(name))
            })
        {
            return Err(err(ErrorCode::IncompatibleHost,"--public-browser-cli requires the agent-browser CLI executable, not Chrome/Chromium/Edge/Firefox"));
        }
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
        if cancel.is_cancelled() || Instant::now() >= deadline {
            return Err(browser_wait_error(cancel, "process"));
        }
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
        let child = command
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
        let (status, bytes) = read_browser_child(child, deadline, cancel)?;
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
        let deadline = browser_task_deadline(deadline);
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
            let observed=self.command(&dir,&session,&["eval",r#"(()=>{const images=Array.from(document.images).filter(i=>{const r=i.getBoundingClientRect();return i.complete&&i.naturalWidth>=200&&i.naturalHeight>=120&&r.width>=120&&r.height>=80&&r.bottom>0&&r.right>0&&r.top<innerHeight&&r.left<innerWidth});const best=images.filter(i=>Boolean(i.closest("main, article, #content"))).sort((a,b)=>{const ar=a.getBoundingClientRect(),br=b.getBoundingClientRect();return br.width*br.height-ar.width*ar.height})[0];let selected=null;if(best){let chain=[],e=best;while(e){let n=1,p=e;while(p.previousElementSibling){n++;p=p.previousElementSibling}chain.unshift(e.tagName.toLowerCase()+":nth-child("+n+")");e=e.parentElement}const r=best.getBoundingClientRect();selected={selector:chain.join(">"),rect:[r.x,r.y,r.width,r.height],natural:[best.naturalWidth,best.naturalHeight]}}return {url:location.href,status:performance.getEntriesByType("navigation")[0]?.responseStatus,ordinary:!!document.querySelector("main, article, #content"),blocked:/verify you are human|access denied|too many requests|just a moment|captcha challenge/i.test(document.title+" "+document.body.innerText.slice(0,1000)),visibleImage:images.length>0,viewport:[innerWidth,innerHeight],selected}})()"#],deadline,cancel)?;
            let v = &observed["result"];
            let reason = observed_page_problem(v, url);
            let selector = v["selected"]["selector"].as_str().filter(|s| {
                !s.is_empty()
                    && s.len() <= 1024
                    && s.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b"-:>()".contains(&b)
                    })
            });
            let metadata = json!({"schema":"tomoai.public-browser-preflight/1","url_sha256":hash(url.as_bytes()),"same_url":v["url"]==*url,"navigation_http_status":v["status"].as_u64(),"ordinary":v["ordinary"].as_bool(),"blocked":v["blocked"].as_bool(),"visible_image":v["visibleImage"].as_bool(),"capture_kind":if selector.is_some(){"visible_article_image_region"}else{"page_viewport"},"viewport_px":v["viewport"],"selected_display_rect_px":v["selected"]["rect"],"selected_natural_px":v["selected"]["natural"],"reason":reason});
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
            if let Some(selector) = selector {
                self.command(
                    &dir,
                    &session,
                    &["screenshot", selector, p],
                    deadline,
                    cancel,
                )?;
            } else {
                self.command(&dir, &session, &["screenshot", p], deadline, cancel)?;
            }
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

pub(super) struct BrowserImageSearch {
    config: BrowserCaptureConfig,
    root: PathBuf,
    cancel: CancelToken,
    provider_blocked: bool,
}

impl BrowserImageSearch {
    pub(super) fn new(
        executable: PathBuf,
        pin: String,
        root: PathBuf,
        cancel: CancelToken,
    ) -> Result<Self> {
        Ok(Self {
            config: BrowserCaptureConfig::new(executable, pin)?,
            root,
            cancel,
            provider_blocked: false,
        })
    }
    fn fresh_session(&self) -> Result<(PathBuf, String)> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| err(ErrorCode::Unknown, "browser clock unavailable"))?
            .as_nanos();
        let session = format!("tomoai-image-search-{}-{nonce}", std::process::id());
        let dir = self.root.join(&session);
        std::fs::create_dir(&dir).map_err(|_| {
            err(
                ErrorCode::Unknown,
                "fresh browser search directory unavailable",
            )
        })?;
        std::fs::write(dir.join("fresh-config.json"), b"{}")
            .map_err(|_| err(ErrorCode::Unknown, "fresh browser search config failed"))?;
        Ok((dir, session))
    }
    fn close(&self, dir: &Path, session: &str) {
        let _ = self.config.command(
            dir,
            session,
            &["close"],
            Instant::now() + Duration::from_secs(5),
            &CancelToken::default(),
        );
    }
}
fn percent_query(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
fn public_url(url: &str) -> bool {
    if url.len() > 4096 || url.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return false;
    }
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host.contains('.')
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && host.bytes().any(|b| b.is_ascii_alphabetic())
        && !host.ends_with(".local")
        && !host.ends_with(".localhost")
        && !host.ends_with(".internal")
}
fn bing_preview(url: &str) -> bool {
    public_url(url)
        && url.starts_with("https://www.bing.com/images/search?")
        && url
            .split_once('?')
            .is_some_and(|(_, q)| q.split('&').any(|p| p == "view=detailV2"))
}
const BROWSER_SEARCH_DOM: &str = r#"({url:location.href,q:new URL(location.href).searchParams.get("q"),status:performance.getEntriesByType("navigation")[0]?.responseStatus,blocked:/verify you are human|access denied|too many requests|captcha challenge|just a moment/i.test(document.title+" "+document.body.innerText.slice(0,1000)),cardCount:document.querySelectorAll("a.iusc").length,cards:Array.from(document.querySelectorAll("a.iusc")).filter(a=>{let r=a.getBoundingClientRect(),i=a.querySelector("img");return i&&r.width>=80&&r.height>=80&&r.top<innerHeight&&r.bottom>0&&r.right>0&&r.left<innerWidth}).slice(0,12).map(a=>{let m={};try{m=JSON.parse(a.getAttribute("m")||"{}")}catch{};return {title:m.t||a.querySelector("img")?.alt||"",source:m.purl||null,preview:a.href,domain:m.purl?(()=>{try{return new URL(m.purl).hostname}catch{return null}})():null}})})"#;
const BROWSER_PREVIEW_DOM: &str = r#"({url:location.href,status:performance.getEntriesByType("navigation")[0]?.responseStatus,blocked:/verify you are human|access denied|too many requests|captcha challenge|just a moment/i.test(document.title+" "+document.body.innerText.slice(0,1000)),viewport:[innerWidth,innerHeight],visibleImages:Array.from(document.images).filter(i=>{let r=i.getBoundingClientRect();return i.complete&&i.naturalWidth>=200&&i.naturalHeight>=120&&r.width>=160&&r.height>=100&&r.top<innerHeight&&r.bottom>0&&r.right>0&&r.left<innerWidth}).slice(0,24).map(i=>({alt:i.alt,width:i.naturalWidth,height:i.naturalHeight,rect:(()=>{let r=i.getBoundingClientRect();return [r.x,r.y,r.width,r.height]})(),selector:(()=>{let a=[],e=i;while(e){let n=1,p=e;while(p.previousElementSibling){n++;p=p.previousElementSibling}a.unshift(e.tagName.toLowerCase()+":nth-child("+n+")");e=e.parentElement}return a.join(">")})()})),links:Array.from(document.querySelectorAll("a[href]")).filter(a=>{let r=a.getBoundingClientRect();return r.width>0&&r.height>0&&r.top<innerHeight&&r.bottom>0&&r.right>0&&r.left<innerWidth}).slice(0,100).map(a=>a.href)})"#;
impl crate::public_research_mcp::BrowserResearchCarrier for BrowserImageSearch {
    fn provider_blocked(&self) -> bool {
        self.provider_blocked
    }
    fn search(
        &mut self,
        query: &str,
        deadline: Instant,
    ) -> Result<crate::public_research_mcp::BrowserSearchResult> {
        use crate::public_research_mcp::{BrowserImageLead, BrowserSearchResult};
        let deadline = browser_task_deadline(deadline);
        if self.provider_blocked {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "public_browser_provider_blocked_no_replay",
            ));
        }
        if query.is_empty() || query.len() > 512 || query.chars().any(char::is_control) {
            return Err(err(
                ErrorCode::InvalidIntent,
                "bounded public browser subject required",
            ));
        }
        let url = format!(
            "https://www.bing.com/images/search?q={}",
            percent_query(query)
        );
        let (dir, session) = self.fresh_session()?;
        let result = (|| {
            let open =
                self.config
                    .command(&dir, &session, &["open", &url], deadline, &self.cancel)?;
            let fresh = open["lifecycle"]["launched"] == true
                && open["lifecycle"]["reused"] == false
                && open["lifecycle"]["restoreStatus"] == "not_configured";
            self.config
                .command(&dir, &session, &["wait", "1200"], deadline, &self.cancel)?;
            let v = self.config.command(
                &dir,
                &session,
                &["eval", BROWSER_SEARCH_DOM],
                deadline,
                &self.cancel,
            )?;
            let v = &v["result"];
            let status = v["status"].as_u64().and_then(|n| u16::try_from(n).ok());
            let blocked = v["blocked"] == true || matches!(status, Some(403 | 429));
            self.provider_blocked |= blocked;
            let ordinary = fresh
                && !blocked
                && v["blocked"] == false
                && status == Some(200)
                && v["q"] == query
                && v["url"]
                    .as_str()
                    .is_some_and(|u| u.starts_with("https://www.bing.com/images/search?"));
            let mut leads = Vec::new();
            let mut seen = std::collections::BTreeSet::new();
            if ordinary {
                for item in v["cards"].as_array().into_iter().flatten().take(12) {
                    let (Some(title), Some(page), Some(preview)) = (
                        item["title"].as_str(),
                        item["source"].as_str(),
                        item["preview"].as_str(),
                    ) else {
                        continue;
                    };
                    if title.trim().is_empty()
                        || title.chars().count() > 200
                        || !public_url(page)
                        || !bing_preview(preview)
                        || !seen.insert(preview.to_owned())
                    {
                        continue;
                    }
                    leads.push(BrowserImageLead {
                        title: title
                            .chars()
                            .filter(|c| !c.is_control())
                            .take(200)
                            .collect(),
                        page_url: page.to_owned(),
                        preview_url: preview.to_owned(),
                        displayed_domain: item["domain"]
                            .as_str()
                            .map(|d| d.chars().take(200).collect()),
                    });
                }
            }
            let receipt = json!({"schema":"tomoai.browser-image-search-local/1","query_sha256":hash(query.as_bytes()),"observed_http_status":status,"fresh_unauthenticated_browser":fresh,"blocked_or_challenge":blocked,"query_matched":v["q"]==query,"dom_image_cards":v["cardCount"],"visible_dom_rows":v["cards"].as_array().map(Vec::len),"visible_candidates":leads.len(),"original_file_downloaded":false});
            std::fs::write(
                dir.join("search-receipt.json"),
                serde_json::to_vec(&receipt)
                    .map_err(|_| err(ErrorCode::Unknown, "browser search receipt encoding"))?,
            )
            .map_err(|_| err(ErrorCode::Unknown, "browser search receipt write failed"))?;
            Ok(BrowserSearchResult {
                observed_http_status: status,
                fresh_unauthenticated_browser: fresh,
                blocked_or_challenge: blocked,
                leads,
            })
        })();
        self.close(&dir, &session);
        result
    }
    fn open(
        &mut self,
        lead: &crate::public_research_mcp::BrowserImageLead,
        deadline: Instant,
    ) -> Result<crate::public_research_mcp::BrowserOpenedImage> {
        use crate::public_research_mcp::BrowserOpenedImage;
        use crate::source_receipt::{AcquisitionReceipt, RightsStatement};
        let deadline = browser_task_deadline(deadline);
        if self.provider_blocked {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "public_browser_provider_blocked_no_replay",
            ));
        }
        let url = &lead.preview_url;
        if !bing_preview(url)
            || !public_url(&lead.page_url)
            || !self.config.attempted_pages.insert(hash(url.as_bytes()))
        {
            return Err(err(
                ErrorCode::WriteNotAuthorized,
                "unselected or already-attempted public preview",
            ));
        }
        let (dir, session) = self.fresh_session()?;
        let result = (|| {
            let opened =
                self.config
                    .command(&dir, &session, &["open", url], deadline, &self.cancel)?;
            let fresh = opened["lifecycle"]["launched"] == true
                && opened["lifecycle"]["reused"] == false
                && opened["lifecycle"]["restoreStatus"] == "not_configured";
            let v = self.config.command(
                &dir,
                &session,
                &["eval", BROWSER_PREVIEW_DOM],
                deadline,
                &self.cancel,
            )?;
            let v = &v["result"];
            // The result preview is tied to its exact DOM URL and visible publisher
            // link. No arbitrary navigation to URLs suggested by the model.
            let same = v["url"] == *url;
            let source_link = v["links"]
                .as_array()
                .is_some_and(|links| links.iter().any(|l| l == &lead.page_url));
            let status = v["status"].as_u64().and_then(|n| u16::try_from(n).ok());
            let blocked = v["blocked"] == true || matches!(status, Some(403 | 429));
            self.provider_blocked |= blocked;
            let selected = v["visibleImages"].as_array().and_then(|images| {
                let mut matches = images.iter().filter(|i| {
                    i["alt"]
                        .as_str()
                        .is_some_and(|alt| alt.trim() == lead.title.trim())
                });
                let first = matches.next()?;
                if matches.next().is_some() {
                    return None;
                }
                first["selector"].as_str().filter(|s| {
                    s.len() <= 1024
                        && s.bytes().all(|b| {
                            b.is_ascii_lowercase() || b.is_ascii_digit() || b"-:>()".contains(&b)
                        })
                })
            });
            let selected_visible = selected.is_some();
            let selected_rect = v["visibleImages"]
                .as_array()
                .and_then(|images| images.iter().find(|i| i["selector"].as_str() == selected))
                .and_then(|i| i.get("rect"))
                .cloned();
            let ordinary = fresh
                && !blocked
                && v["blocked"] == false
                && status == Some(200)
                && same
                && source_link
                && selected_visible;
            let receipt = json!({"schema":"tomoai.browser-image-preview-local/1","preview_url_sha256":hash(url.as_bytes()),"publisher_url_sha256":hash(lead.page_url.as_bytes()),"observed_http_status":status,"fresh":fresh,"blocked":blocked,"same_preview_url":same,"visible_publisher_link":source_link,"visible_preview_image":selected_visible,"viewport_px":v["viewport"],"selected_display_rect_px":selected_rect,"original_file_downloaded":false});
            std::fs::write(
                dir.join("preview-receipt.json"),
                serde_json::to_vec(&receipt)
                    .map_err(|_| err(ErrorCode::Unknown, "browser preview receipt encoding"))?,
            )
            .map_err(|_| err(ErrorCode::Unknown, "browser preview receipt write failed"))?;
            if !ordinary {
                return Err(err(
                    ErrorCode::WriteNotAuthorized,
                    if blocked {
                        "public_page_access_refused_no_replay"
                    } else {
                        "selected_public_preview_unverified"
                    },
                ));
            }
            let path = dir.join("public-page.png");
            let p = path
                .to_str()
                .ok_or_else(|| err(ErrorCode::IncompatibleHost, "browser capture path encoding"))?;
            self.config.command(
                &dir,
                &session,
                &["screenshot", selected.expect("verified"), p],
                deadline,
                &self.cancel,
            )?;
            let m = std::fs::symlink_metadata(&path)
                .map_err(|_| err(ErrorCode::Unknown, "screenshot missing"))?;
            if !m.is_file() || m.len() == 0 || m.len() > 4 * 1024 * 1024 {
                return Err(err(ErrorCode::LimitExceeded, "screenshot size"));
            }
            let screenshot_bytes = std::fs::read(&path)
                .map_err(|_| err(ErrorCode::Unknown, "screenshot read failed"))?;
            let source_id = format!("browser-preview-{}", &hash(url.as_bytes())[..32]);
            let page_source=SourceReceipt{schema:crate::source_receipt::SOURCE_RECEIPT_SCHEMA.into(),source_id,publisher:"www.bing.com".into(),title:"Ordinary public search result preview (screenshot, not original image download)".into(),source:SourceLocation::PublicHttps{url:url.clone()},acquisition:AcquisitionReceipt::CitationOnly{consulted_date:crate::public_source_acquisition::utc_date(std::time::SystemTime::now())?},rights:RightsStatement::Unknown,claims:vec![]};
            Ok(BrowserOpenedImage {
                page_source,
                observed_page_url: url.clone(),
                navigation_http_status: 200,
                ordinary_public_page_visible: true,
                fresh_unauthenticated_browser: true,
                blocked_or_challenge: false,
                screenshot_bytes,
            })
        })();
        self.close(&dir, &session);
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
    fn browser_pipe_fixture_child() {
        match std::env::var("TOMOAI_BROWSER_PIPE_FIXTURE").as_deref() {
            Ok("spawn") => {
                // The launcher returns; the exact test child still owns stdout.
                let child=Command::new(std::env::current_exe().unwrap())
                    .args(["--exact","agent_provider::compatible::browser_capture::tests::browser_pipe_fixture_child","--nocapture"])
                    .env("TOMOAI_BROWSER_PIPE_FIXTURE","sleep")
                    .stdin(Stdio::null()).stdout(Stdio::inherit()).stderr(Stdio::null())
                    .spawn().unwrap();
                drop(child);
            }
            Ok("sleep") => thread::sleep(Duration::from_secs(5)),
            _ => {}
        }
    }
    #[test]
    fn browser_process_and_inherited_stdout_are_bounded() {
        for (mode, expected) in [
            ("spawn", "output timed out"),
            ("sleep", "process timed out"),
        ] {
            let child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "agent_provider::compatible::browser_capture::tests::browser_pipe_fixture_child",
                    "--nocapture",
                ])
                .env("TOMOAI_BROWSER_PIPE_FIXTURE", mode)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let start = Instant::now();
            let error = read_browser_child(
                child,
                start + Duration::from_millis(1200),
                &CancelToken::default(),
            )
            .unwrap_err();
            assert_eq!(error.code, ErrorCode::LimitExceeded);
            assert!(
                error.message.contains(expected),
                "{mode}: {}",
                error.message
            );
            assert!(
                start.elapsed() < Duration::from_secs(3),
                "unbounded browser pipe"
            );
        }
        let deadline = Instant::now() + Duration::from_secs(900);
        assert!(browser_task_deadline(deadline) < Instant::now() + Duration::from_secs(31));
        assert!(
            BrowserCaptureConfig::new(PathBuf::from("chrome.exe"), "0".repeat(64))
                .err()
                .unwrap()
                .message
                .contains("agent-browser")
        );
    }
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
    #[ignore = "actual previously observed public Bing card transport only; no subject relevance claim or model"]
    fn actual_previously_observed_browser_card_selector_transport() {
        use crate::public_research_mcp::{BrowserImageLead, BrowserResearchCarrier};
        let exe = PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_BROWSER_EXE").unwrap());
        let pin = std::env::var("TOMOAI_PUBLIC_BROWSER_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_BROWSER_OUTPUT").unwrap());
        let lead = BrowserImageLead {
            title: std::env::var("TOMOAI_PUBLIC_BROWSER_CARD_TITLE").unwrap(),
            page_url: std::env::var("TOMOAI_PUBLIC_BROWSER_CARD_PAGE_URL").unwrap(),
            preview_url: std::env::var("TOMOAI_PUBLIC_BROWSER_CARD_PREVIEW_URL").unwrap(),
            displayed_domain: None,
        };
        let mut browser = BrowserImageSearch::new(exe, pin, root, CancelToken::default()).unwrap();
        let image = browser
            .open(&lead, Instant::now() + Duration::from_secs(90))
            .unwrap();
        assert_eq!(image.navigation_http_status, 200);
        assert_eq!(image.observed_page_url, lead.preview_url);
        crate::source_receipt::validate_source_receipt(&image.page_source).unwrap();
        let (w, h, _) = crate::reference_input::decode(&image.screenshot_bytes).unwrap();
        assert!(w >= 160 && h >= 100);
        println!("actual previously observed card preview selector screenshot bytes={} sha256={} dimensions={}x{}; transport-only, no subject relevance claim; provider_calls=0",image.screenshot_bytes.len(),hash(&image.screenshot_bytes),w,h);
    }
    #[test]
    #[ignore = "explicit actual public Bing search and selected preview screenshot; no remote model"]
    fn actual_browser_image_search_selected_preview() {
        use crate::public_research_mcp::BrowserResearchCarrier;
        let exe = PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_BROWSER_EXE").unwrap());
        let pin = std::env::var("TOMOAI_PUBLIC_BROWSER_SHA256").unwrap();
        let root = PathBuf::from(std::env::var_os("TOMOAI_PUBLIC_BROWSER_OUTPUT").unwrap());
        let query = std::env::var("TOMOAI_PUBLIC_BROWSER_QUERY").unwrap();
        let title_marker = std::env::var("TOMOAI_PUBLIC_BROWSER_TITLE_MARKER")
            .unwrap()
            .to_lowercase();
        let mut browser = BrowserImageSearch::new(exe, pin, root, CancelToken::default()).unwrap();
        let result = browser
            .search(&query, Instant::now() + Duration::from_secs(90))
            .unwrap();
        assert_eq!(result.observed_http_status, Some(200));
        assert!(result.fresh_unauthenticated_browser && !result.blocked_or_challenge);
        println!(
            "actual Bing search query_sha={} candidates={}",
            hash(query.as_bytes()),
            result.leads.len()
        );
        for lead in &result.leads {
            println!(
                "candidate title={} publisher={}",
                lead.title,
                lead.displayed_domain.as_deref().unwrap_or("unknown")
            );
        }
        let selected = result
            .leads
            .iter()
            .find(|l| l.title.to_lowercase().contains(&title_marker))
            .expect("actual matching visible title required; no substituted result");
        let image = browser
            .open(selected, Instant::now() + Duration::from_secs(90))
            .unwrap();
        assert_eq!(image.navigation_http_status, 200);
        assert_eq!(image.observed_page_url, selected.preview_url);
        let (w, h, _) = crate::reference_input::decode(&image.screenshot_bytes).unwrap();
        assert!(w >= 160 && h >= 100);
        println!(
            "actual selected preview screenshot {} path digest={} dimension={}x{} provider_calls=0",
            image.screenshot_bytes.len(),
            hash(&image.screenshot_bytes),
            w,
            h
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
