use super::{
    carrier_environment, err, model_id, quote, verify_carrier, CompatibleConfig, CompatibleProvider,
};
use crate::types::{ErrorCode, Result};
use serde::Serialize;
use serde_json::Value;
use std::{
    io::{Read, Write},
    path::Path,
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

pub const GO_MODEL_CATALOG_URL: &str = "https://opencode.ai/inference/go/v1/models";
const GO_CHAT_URL: &str = "https://opencode.ai/inference/go/openai/v1";
const MAX_CATALOG: usize = 2 * 1024 * 1024;

/// Account-visible advertised model metadata, not a successful inference or
/// balance check. Only the selected Go credential is used for this read.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoCatalogModel {
    id: String,
    name: String,
    canonical_id: Option<String>,
    input_modalities: Vec<String>,
    output_modalities: Vec<String>,
    context_tokens: Option<u64>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    input_price: Option<f64>,
    output_price: Option<f64>,
    cache_read_price: Option<f64>,
    chat_completions: bool,
    png_jpeg_vision: bool,
    structured_output: bool,
    json_object: bool,
}
impl GoCatalogModel {
    pub fn id(&self) -> &str {
        &self.id
    }
    pub fn vision(&self) -> bool {
        self.png_jpeg_vision
    }
    pub fn selectable(&self) -> bool {
        self.chat_completions
            && self.input_modalities.iter().any(|x| x == "text")
            && self.output_modalities.iter().any(|x| x == "text")
            && matches!((self.context_tokens,self.output_tokens), (Some(c),Some(o)) if c>=1024 && o>0 && o<=c)
    }
    pub fn output_tokens(&self) -> Option<u64> {
        self.output_tokens
    }
    pub fn apply(&self, config: CompatibleConfig) -> Result<CompatibleConfig> {
        if !self.selectable()
            || !matches!(config.provider, CompatibleProvider::OpenCodeGo)
            || config.model != self.id
        {
            return Err(err(
                ErrorCode::InvalidIntent,
                "selected Go model lacks compatible advertised chat capacity",
            ));
        }
        let mut c = config.with_documented_catalog_limits(
            self.context_tokens.unwrap(),
            self.output_tokens.unwrap(),
            GO_MODEL_CATALOG_URL,
        )?;
        if let Some(id) = &self.canonical_id {
            c = c.with_documented_reported_alias(id)?;
        }
        c.catalog_vision = self.png_jpeg_vision;
        if !self.json_object {
            c = c.with_json_prompt_only();
        }
        Ok(c)
    }
}
// Explicit per-run metadata scope, never ambient account-wide role selection.
// Professional reuses synchronous internal CLI entrypoints on the same worker.
// The guard restores previous context on every return (including unwind).
thread_local! { static SELECTED_GO_MODELS: std::cell::RefCell<Vec<GoCatalogModel>> = const { std::cell::RefCell::new(Vec::new()) }; }
pub(crate) struct GoCatalogScope(Vec<GoCatalogModel>);
impl GoCatalogScope {
    pub(crate) fn enter(rows: &[GoCatalogModel]) -> Self {
        Self(SELECTED_GO_MODELS.with(|current| current.replace(rows.to_vec())))
    }
}
impl Drop for GoCatalogScope {
    fn drop(&mut self) {
        SELECTED_GO_MODELS.with(|current| current.replace(std::mem::take(&mut self.0)));
    }
}
pub(crate) fn active_go_model(provider: CompatibleProvider, model: &str) -> Option<GoCatalogModel> {
    if !matches!(provider, CompatibleProvider::OpenCodeGo) {
        return None;
    }
    SELECTED_GO_MODELS.with(|current| current.borrow().iter().find(|m| m.id() == model).cloned())
}
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoModelCatalog {
    source: &'static str,
    fetched_unix_seconds: u64,
    models: Vec<GoCatalogModel>,
}
impl GoModelCatalog {
    pub fn model(&self, id: &str) -> Option<&GoCatalogModel> {
        self.models.iter().find(|m| m.id() == id)
    }
    pub fn models(&self) -> &[GoCatalogModel] {
        &self.models
    }
    pub fn projection(&self) -> Value {
        let mut v = serde_json::to_value(self).expect("catalog metadata serializable");
        for (row, model) in v["models"]
            .as_array_mut()
            .expect("model array")
            .iter_mut()
            .zip(&self.models)
        {
            row["selectable"] = serde_json::json!(model.selectable());
        }
        v
    }
}
fn str_field(v: &Value, k: &str) -> Option<String> {
    v[k].as_str()
        .filter(|s| !s.is_empty() && s.len() <= 160 && !s.chars().any(char::is_control))
        .map(str::to_owned)
}
fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|x| x.as_str())
        .filter(|s| s.len() <= 64 && !s.chars().any(char::is_control))
        .take(32)
        .map(str::to_owned)
        .collect()
}
fn price(v: &Value) -> Option<f64> {
    v.as_f64().filter(|n| n.is_finite() && *n >= 0.0)
}
fn parse_catalog(raw: &[u8]) -> Result<GoModelCatalog> {
    if raw.len() > MAX_CATALOG {
        return Err(err(ErrorCode::LimitExceeded, "Go model catalog size"));
    }
    let v: Value = serde_json::from_slice(raw)
        .map_err(|_| err(ErrorCode::InvalidIntent, "invalid Go model catalog JSON"))?;
    let data = v["data"]
        .as_array()
        .filter(|a| v["object"] == "list" && !a.is_empty() && a.len() <= 256)
        .ok_or_else(|| err(ErrorCode::InvalidIntent, "invalid Go model catalog list"))?;
    let mut models = Vec::new();
    for row in data {
        let Some(id) = str_field(row, "id").filter(|s| model_id(s)) else {
            continue;
        };
        if models.iter().any(|m: &GoCatalogModel| m.id == id) {
            return Err(err(ErrorCode::InvalidIntent, "duplicate Go model ID"));
        }
        let input_modalities = strings(&row["modalities"]["input"]);
        let output_modalities = strings(&row["modalities"]["output"]);
        let png_jpeg_vision = input_modalities.iter().any(|s| s == "image/png")
            && input_modalities.iter().any(|s| s == "image/jpeg");
        models.push(GoCatalogModel {
            name: str_field(row, "name").unwrap_or_else(|| id.clone()),
            id,
            canonical_id: str_field(row, "canonical_id").filter(|s| model_id(s)),
            input_modalities,
            output_modalities,
            png_jpeg_vision,
            context_tokens: row["limit"]["context"].as_u64(),
            input_tokens: row["limit"]["input"].as_u64(),
            output_tokens: row["limit"]["output"].as_u64(),
            input_price: price(&row["cost"]["text"]["input"]["price"]),
            output_price: price(&row["cost"]["text"]["output"]["price"]),
            cache_read_price: price(&row["cost"]["text"]["input"]["cache"]["read"]),
            chat_completions: row["type"] == "chat"
                && row["api"]["chat-completions"]["base_url"]
                    .as_str()
                    .is_some_and(|s| s.trim_end_matches('/') == GO_CHAT_URL),
            structured_output: row["capabilities"]["structured_output"] == true
                || row["capabilities"]["structured_output"]["supported"] == true,
            json_object: row["capabilities"]["response_format"] == true
                || row["capabilities"]["response_format"]["supported"] == true,
        });
    }
    if models.is_empty() {
        return Err(err(ErrorCode::InvalidIntent, "no Go model metadata"));
    }
    models.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    Ok(GoModelCatalog {
        source: GO_MODEL_CATALOG_URL,
        fetched_unix_seconds: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |s| s.as_secs()),
        models,
    })
}
/// Fixed account catalogue GET only, never a model completion. Credentials
/// travel via carrier stdin, not process args; no redirect or caller URL.
pub fn fetch_go_model_catalog(curl: &Path, pin: &str) -> Result<GoModelCatalog> {
    verify_carrier(curl, pin)?;
    let credential = std::env::var("OPENCODE_API_KEY")
        .map_err(|_| err(ErrorCode::InvalidIntent, "Go credential is not configured"))?;
    let config = CompatibleConfig::new(
        CompatibleProvider::OpenCodeGo,
        "catalog",
        Some(credential),
        30,
    )?;
    let key = config
        .key
        .as_ref()
        .ok_or_else(|| err(ErrorCode::InvalidIntent, "Go credential is not configured"))?;
    let conf=format!("url = {}\nheader = {}\nheader = \"Accept: application/json\"\nmax-time = 30\nconnect-timeout = 10\nmax-filesize = {}\nproto = \"=https\"\nmax-redirs = 0\nsilent\nfail\nwrite-out = \"\\nTOMOAI_CATALOG_HTTP:%{{http_code}}\"\n",quote(GO_MODEL_CATALOG_URL),quote(&format!("Authorization: Bearer {key}")),MAX_CATALOG);
    let mut command = Command::new(curl);
    carrier_environment(&mut command, |k| std::env::var_os(k));
    let mut child = command
        .args(["-q", "--config", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| err(ErrorCode::Unknown, "Go catalog carrier unavailable"))?;
    let written = child
        .stdin
        .take()
        .expect("piped")
        .write_all(conf.as_bytes());
    let mut raw = Vec::new();
    let read = child
        .stdout
        .take()
        .expect("piped")
        .take((MAX_CATALOG + 1) as u64)
        .read_to_end(&mut raw);
    if written.is_err() || read.is_err() || raw.len() > MAX_CATALOG {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err(
            ErrorCode::LimitExceeded,
            "Go model catalog response unavailable",
        ));
    }
    if !child.wait().is_ok_and(|s| s.success()) {
        return Err(err(
            ErrorCode::Unknown,
            "Go model catalog request failed; no model was called",
        ));
    }
    let body = raw
        .strip_suffix(b"\nTOMOAI_CATALOG_HTTP:200")
        .ok_or_else(|| {
            err(
                ErrorCode::Unknown,
                "Go model catalog did not return HTTP 200",
            )
        })?;
    parse_catalog(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "explicit read-only authenticated official catalogue GET; no model invocation"]
    fn actual_go_catalog_metadata() {
        let curl = std::env::var("TOMOAI_CATALOG_CURL").unwrap();
        let pin = std::env::var("TOMOAI_CATALOG_CURL_SHA").unwrap();
        let cat = fetch_go_model_catalog(Path::new(&curl), &pin).unwrap();
        let all = cat.models();
        let selectable = all.iter().filter(|m| m.selectable()).count();
        let vision = all.iter().filter(|m| m.selectable() && m.vision()).count();
        assert!(selectable > 0 && vision > 0);
        println!("official GET metadata models={} selectable={} png_jpeg_supervisor={}; no model invocation",all.len(),selectable,vision);
    }
    #[test]
    fn catalog_is_metadata_not_inference() {
        let mut c=parse_catalog(br#"{"object":"list","data":[{"id":"vision","canonical_id":"vendor/vision","name":"Vision","type":"chat","modalities":{"input":["text","image/jpeg","image/png"],"output":["text"]},"limit":{"context":1048576,"output":131072},"cost":{"text":{"input":{"price":0.435,"cache":{"read":0.003625}},"output":{"price":0.87}}},"api":{"chat-completions":{"base_url":"https://opencode.ai/inference/go/openai/v1"}}},{"id":"text","type":"chat","modalities":{"input":["text"],"output":["text"]},"limit":{"context":8000,"output":1000},"api":{"chat-completions":{"base_url":"https://opencode.ai/inference/go/openai/v1"}}},{"id":"other","type":"chat","modalities":{"input":["text","image/png","image/jpeg"],"output":["text"]},"limit":{"context":8000,"output":1000},"api":{"chat-completions":{"base_url":"https://untrusted.invalid"}}}]}"#).unwrap();
        let m = c.model("vision").unwrap();
        assert!(m.vision() && m.selectable());
        assert_eq!(m.output_tokens(), Some(131072));
        assert!(c.model("text").unwrap().selectable() && !c.model("text").unwrap().vision());
        assert!(!c.model("other").unwrap().selectable());
        let cfg = m
            .apply(
                CompatibleConfig::new(CompatibleProvider::OpenCodeGo, "vision", None, 30).unwrap(),
            )
            .unwrap();
        assert_eq!(cfg.provider_output_limit(), 131072);
        assert_eq!(
            cfg.documented_reported_alias.as_deref(),
            Some("vendor/vision")
        );
        assert!(!cfg.request_json_object);
        let body: Value =
            serde_json::from_slice(&super::super::body(&cfg, b"{}", 500000).unwrap()).unwrap();
        assert!(body.get("response_format").is_none());
        c.models.clear();
        assert!(c.model("vision").is_none());
    }
}
