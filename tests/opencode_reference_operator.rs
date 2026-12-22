//! Actual subprocess local review; fake source captures only, zero model or network.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
const FREE: &str = "opencode/deepseek-v4.1-flash-free";
const IMG: &str = "https://example.invalid/fixture-view.png";
fn sha(b: &[u8]) -> String {
    Sha256::digest(b)
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn write(p: &Path, name: &str, v: &Value) -> Vec<u8> {
    let b = serde_json::to_vec(v).unwrap();
    fs::write(p.join(name), &b).unwrap();
    b
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn source(id: &str, url: &str, kind: &str, b: &[u8]) -> Value {
    json!({"schema":"tomoai.source-receipt/1","sourceId":id,"publisher":"Synthetic test","title":"Synthetic local reference",
      "source":{"kind":"public_https","url":url},"acquisition":{"kind":"bytes","acquiredUtc":"2026-12-22","mediaType":kind,"bytes":b.len(),"sha256":sha(b),"retention":"available_for_local_recheck"},
      "rights":{"kind":"unknown"},"claims":[]})
}
fn run(root: &Path, model: &str, build: bool) -> (i32, Value) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_tomoai"));
    c.arg(if build {
        "agent-opencode-reference-build"
    } else {
        "agent-opencode-reference-review"
    })
    .arg("--bundle")
    .arg(root)
    .args(["--model", model]);
    if build {
        c.args(["--approve-review", "wrong", "--opencode"])
            .arg(root.join("must-not-read-oc"))
            .args(["--opencode-sha256", "unused", "--provider-work"])
            .arg(root.join("must-not-create"))
            .arg("--native-cli")
            .arg(root.join("must-not-read-native"))
            .args(["--native-sha256", "unused", "--out"])
            .arg(root.join("must-not-write"))
            .args(["--allow-public-text", "--allow-isolated-draft"]);
    }
    let o = c.env_remove("TOMOAI_OPENCODE_API_KEY").output().unwrap();
    (
        o.status.code().unwrap(),
        serde_json::from_slice(&o.stdout).unwrap(),
    )
}
#[test]
fn local_review_binds_original_capture_and_refuses_unapproved_build_before_carrier() {
    let tmp = std::env::temp_dir().join(format!(
        "tomoai-reference-p26-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&tmp).unwrap();
    let t = Temp(tmp.canonicalize().unwrap());
    let p = &t.0;
    let pg = write(
        p,
        "wiki-page.json",
        &json!({"query":{"pages":[{"pageid":21,"ns":0,"title":"The House","pageprops":{"wikibase_item":"Q101"}}]}}),
    );
    let c = json!({"rank":"normal","id":"Q101$abcd","mainsnak":{"property":"P31","snaktype":"value","datavalue":{"value":{"id":"Q3947","entity-type":"item","numeric-id":3947}}}});
    let classes = write(p, "wiki-classes.json", &json!({"claims":{"P31":[c]}}));
    let entity = write(
        p,
        "wiki-entity.json",
        &json!({"success":1,"entities":{"Q101":{"id":"Q101","type":"item","lastrevid":333,
        "sitelinks":{"enwiki":{"site":"enwiki","title":"The House"}},"claims":{"P31":[c],"P757":[{"rank":"normal","mainsnak":{"property":"P757","snaktype":"value","datavalue":{"value":"120"}}}]}}}}),
    );
    let parts = json!([{"name":"The House","ref":"120","latitude":50.0,"longitude":2.0}]);
    let registry = write(
        p,
        "registry.json",
        &json!({"total_count":1,"results":[{"id_no":"120","uuid":"518092a5-4ae1-572f-982d-1b95cca62e3e","name_en":"The House",
        "date_inscribed":"2000","date_end":null,"category_id":1,"iso_codes":["NL"],"components_count":1,"components_list":parts.to_string()}]}),
    );
    let doc = format!("<p>The House</p><img src=\"{IMG}\">");
    fs::write(p.join("publication.bin"), &doc).unwrap();
    let mut img = Vec::new();
    {
        let mut e = png::Encoder::new(&mut img, 1, 1);
        e.set_color(png::ColorType::Rgb);
        e.set_depth(png::BitDepth::Eight);
        e.write_header()
            .unwrap()
            .write_image_data(&[20, 30, 40])
            .unwrap();
    }
    fs::write(p.join("view-image.bin"), &img).unwrap();
    let m = json!({"schema":"tomoai.opencode-reviewed-reference/1","prompt":"请查公开资料重建参考建筑 The House。请做一个可编辑的概念模型。",
        "page":{"language":"en","page_id":21},"property":"120","component":null,"wiki":[
      {"endpoint":"https://en.wikipedia.org/w/api.php","params":[["action","query"],["pageids","21"],["prop","pageprops"],["ppprop","wikibase_item|disambiguation"],["format","json"],["formatversion","2"]],"sha256":sha(&pg)},
      {"endpoint":"https://www.wikidata.org/w/api.php","params":[["action","wbgetclaims"],["entity","Q101"],["property","P31"],["format","json"]],"sha256":sha(&classes)},
      {"endpoint":"https://www.wikidata.org/w/api.php","params":[["action","wbgetentities"],["ids","Q101"],["props","info|sitelinks|claims"],["sitefilter","zhwiki|enwiki|frwiki|nlwiki|dewiki|eswiki|commonswiki"],["format","json"]],"sha256":sha(&entity)}],
      "registry":source("registry","https://data.unesco.org/api/explore/v2.1/catalog/datasets/whc001/records?where=id_no%20%3D%20%22120%22&limit=2","application/json",&registry),
      "publication":source("publication","https://example.invalid/fixture.html","text/html",doc.as_bytes()),
      "view_image":source("image",IMG,"image/png",&img),
      "artist_view":{"locator":"synthetic caption in original publication","reviewed_epoch":"synthetic fixture","exact_subject_qid":"Q101","publication_subject_label":"The House","view_role":"end","cues":["asymmetric_openings"]}});
    write(p, "manifest.json", &m);
    let (rc, v) = run(p, FREE, false);
    assert_eq!(rc, 0, "{v}");
    assert_eq!(v["provider_calls"], 0);
    assert_eq!(v["network_calls"], 0);
    assert_eq!(v["asset_egress_authorized"], false);
    assert_eq!(
        v["preview"]["approved_projection"]["observed_cues"],
        json!(["asymmetric_openings"])
    );
    assert!(!v["preview"].to_string().contains(IMG));
    assert_eq!(run(p, FREE, false).1["review_sha256"], v["review_sha256"]);
    assert_eq!(run(p, "opencode-go/deepseek-v4.1-flash", false).0, 2);
    let (rc, err) = run(p, FREE, true);
    assert_eq!(rc, 2);
    assert_eq!(err["code"], "write_not_authorized");
    assert!(!p.join("must-not-create").exists());
    fs::write(p.join("view-image.bin"), [1, 2, 3]).unwrap();
    assert_eq!(run(p, FREE, false).0, 2);
}
