//! Provider accounting is AI-side, not CAD-side. This Rust port replaces
//! the pure accounting logic reviewed in TOMO3D desktop tomoTokenUsage.ts;
//! it does not fetch a provider, read credentials or authorize CAD actions.
use crate::{
    request::strict_json_bounded,
    types::{ErrorCode, Fault, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
pub const MAX_INPUT: usize = 64 * 1024;
const MAX_SAFE: u64 = 9_007_199_254_740_991;
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Provider {
    Local,
    Openai,
    Deepseek,
    Magpie,
    Gemini,
    Anthropic,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    provider: Provider,
    // Only usage metadata is needed. No prompt, geometry, URL, credentials,
    // model response, private attachment or other provider payload is admitted.
    #[serde(default)]
    usage: Option<Value>,
}
#[derive(Serialize, PartialEq, Eq, Debug)]
struct Receipt {
    source: &'static str,
    input: Option<u64>,
    output: Option<u64>,
    total: Option<u64>,
}
fn count(v: Option<&Value>) -> Option<u64> {
    let n = v?.as_u64().or_else(|| {
        let f = v?.as_f64()?;
        (f >= 0. && f <= MAX_SAFE as f64 && f.fract() == 0.).then_some(f as u64)
    })?;
    (n <= MAX_SAFE).then_some(n)
}
fn sum(a: Option<u64>, b: Option<u64>) -> Option<u64> {
    a?.checked_add(b?).filter(|&n| n <= MAX_SAFE)
}
fn cache(u: &Value, k: &str) -> Option<u64> {
    match u.get(k) {
        None => Some(0),
        x => count(x),
    }
}
fn acct(p: Provider, u: &Value) -> Receipt {
    let get = |k: &str| count(u.get(k));
    let (input, output, total) = match p {
        Provider::Local => {
            return Receipt {
                source: "local",
                input: Some(0),
                output: Some(0),
                total: Some(0),
            }
        }
        Provider::Gemini => (
            get("promptTokenCount"),
            get("candidatesTokenCount"),
            get("totalTokenCount"),
        ),
        Provider::Anthropic => {
            let input = sum(
                sum(get("input_tokens"), cache(u, "cache_read_input_tokens")),
                cache(u, "cache_creation_input_tokens"),
            );
            let output = get("output_tokens");
            (input, output, sum(input, output))
        }
        _ => (
            get("prompt_tokens"),
            get("completion_tokens"),
            get("total_tokens"),
        ),
    };
    Receipt {
        source: "provider",
        input,
        output,
        total,
    }
}
pub fn review(bytes: &[u8]) -> Result<Value> {
    let err = || {
        Fault::new(
            ErrorCode::InvalidIntent,
            "strict provider usage metadata required",
        )
    };
    let v = strict_json_bounded(bytes, MAX_INPUT).map_err(|_| err())?;
    if !v.is_object()
        || v.get("usage")
            .is_some_and(|x| !x.is_object() && !x.is_null())
    {
        return Err(err());
    }
    let r: Request = serde_json::from_value(v).map_err(|_| err())?;
    if r.schema != "tomoai.provider-usage/1"
        || matches!(r.provider, Provider::Local) && r.usage.is_some()
    {
        return Err(err());
    }
    let u = r.usage.unwrap_or(Value::Null);
    let permitted: &[&str] = match r.provider {
        Provider::Local => &[],
        Provider::Gemini => &[
            "promptTokenCount",
            "candidatesTokenCount",
            "totalTokenCount",
        ],
        Provider::Anthropic => &[
            "input_tokens",
            "cache_read_input_tokens",
            "cache_creation_input_tokens",
            "output_tokens",
        ],
        _ => &["prompt_tokens", "completion_tokens", "total_tokens"],
    };
    if u.as_object()
        .is_some_and(|m| m.keys().any(|k| !permitted.contains(&k.as_str())))
    {
        return Err(err());
    }

    // Accept the specific service counters only. Unknown counters overhead
    // may exist, but must not be mistaken for a token count or a price.
    let a = acct(r.provider, &u);
    Ok(
        json!({"schema":"tomoai.provider-usage-report/1","usage":a,"source_is_declared_not_authenticated":true,"actual_model_calls":0,"actual_network_calls":0,"pricing_not_inferred":true,"execution_authorized":false}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn r(p: &str, u: Value) -> Value {
        let q = json!({"schema":"tomoai.provider-usage/1","provider":p,"usage":u});
        review(q.to_string().as_bytes()).unwrap()["usage"].clone()
    }
    #[test]
    fn all_formats_and_missing_counts() {
        assert_eq!(
            r(
                "openai",
                json!({"prompt_tokens":12,"completion_tokens":7,"total_tokens":23})
            ),
            json!({"source":"provider","input":12,"output":7,"total":23})
        );
        assert_eq!(
            r(
                "gemini",
                json!({"promptTokenCount":11,"candidatesTokenCount":9,"totalTokenCount":24})
            ),
            json!({"source":"provider","input":11,"output":9,"total":24})
        );
        assert_eq!(
            r(
                "anthropic",
                json!({"input_tokens":4,"cache_read_input_tokens":8,"cache_creation_input_tokens":16,"output_tokens":5})
            ),
            json!({"source":"provider","input":28,"output":5,"total":33})
        );
        assert_eq!(
            r("deepseek", json!({})),
            json!({"source":"provider","input":null,"output":null,"total":null})
        );
        assert_eq!(
            r("anthropic", json!({"input_tokens":4,"output_tokens":5})),
            json!({"source":"provider","input":4,"output":5,"total":9})
        );
        for v in [
            json!(-1),
            json!(1.5),
            json!("1"),
            json!(MAX_SAFE + 1),
            Value::Null,
        ] {
            assert!(r("magpie", json!({"prompt_tokens":v}))["input"].is_null());
        }
        assert!(r(
            "anthropic",
            json!({"input_tokens":MAX_SAFE,"cache_read_input_tokens":1,"output_tokens":3})
        )["input"]
            .is_null());
    }
    #[test]
    fn refuses_provider_payload_or_forged_authority() {
        for s in [
            r#"{"schema":"tomoai.provider-usage/1","provider":"local","usage":{"input_tokens":10}}"#,
            r#"{"schema":"tomoai.provider-usage/1","provider":"openai","api_key":"secret"}"#,
            r#"{"schema":"tomoai.provider-usage/1","provider":"openai","execution_authorized":true}"#,
            r#"{"schema":"tomoai.provider-usage/1","provider":"openai","usage":{"prompt_tokens":1,"prompt_tokens":2}}"#,
        ] {
            assert!(review(s.as_bytes()).is_err());
        }
        assert_eq!(
            review(br#"{"schema":"tomoai.provider-usage/1","provider":"local"}"#).unwrap()["usage"],
            json!({"source":"local","input":0,"output":0,"total":0})
        );
    }
}
pub fn schema() -> Value {
    let c = json!({"type":["number","null"]});
    json!({"type":"object","additionalProperties":false,"required":["schema","provider"],"properties":{"schema":{"const":"tomoai.provider-usage/1"},"provider":{"enum":["local","openai","deepseek","magpie","gemini","anthropic"]},"usage":{"type":["object","null"],"additionalProperties":false,"properties":{"prompt_tokens":c,"completion_tokens":c,"total_tokens":c,"promptTokenCount":c,"candidatesTokenCount":c,"totalTokenCount":c,"input_tokens":c,"output_tokens":c,"cache_read_input_tokens":c,"cache_creation_input_tokens":c}}}})
}
