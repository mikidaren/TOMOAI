use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    time::Duration,
};
use tomoai_core::{
    agent_provider::compatible::{
        CancelToken, CompatibleConfig, CompatibleHost, CompatibleProvider,
    },
    local_pdf_drawing::review_page,
    local_pdf_scan_agent::{run_pdf_scan_agent, PdfScanAgentPaths},
};
fn hash(p: &Path) -> String {
    Sha256::digest(fs::read(p).unwrap())
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect()
}
fn scan_pdf() -> Vec<u8> {
    let mut pix = vec![255; 64 * 48];
    for y in 7..41 {
        for x in 7..57 {
            if !(10..54).contains(&x) || !(10..38).contains(&y) {
                pix[y * 64 + x] = 0;
            }
        }
    }
    let stream = b"q 192 0 0 144 48 36 cm /Im0 Do Q\n";
    let mut c = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
    c.extend(stream);
    c.extend(b"endstream");
    let mut im=format!("<< /Type /XObject /Subtype /Image /Width 64 /Height 48 /ColorSpace /DeviceGray /BitsPerComponent 8 /Length {} >>\nstream\n",pix.len()).into_bytes();
    im.extend(pix);
    im.extend(b"\nendstream");
    let objs=[b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 288 216] /Resources << /XObject << /Im0 5 0 R >> >> /Contents 4 0 R >>".to_vec(),c,im];
    let mut b = b"%PDF-1.4\n".to_vec();
    let mut offsets = vec![];
    for (i, o) in objs.iter().enumerate() {
        offsets.push(b.len());
        b.extend(format!("{} 0 obj\n", i + 1).as_bytes());
        b.extend(o);
        b.extend(b"\nendobj\n");
    }
    let x = b.len();
    b.extend(b"xref\n0 6\n0000000000 65535 f \n");
    for n in offsets {
        b.extend(format!("{n:010} 00000 n \n").as_bytes());
    }
    b.extend(format!("trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n").as_bytes());
    b
}
fn base64(b: &[u8]) -> String {
    let chars = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for c in b.chunks(3) {
        let n = ((c[0] as usize) << 16)
            | ((c.get(1).copied().unwrap_or(0) as usize) << 8)
            | c.get(2).copied().unwrap_or(0) as usize;
        o.push(chars[(n >> 18) & 63] as char);
        o.push(chars[(n >> 12) & 63] as char);
        o.push(if c.len() > 1 {
            chars[(n >> 6) & 63] as char
        } else {
            '='
        });
        o.push(if c.len() > 2 {
            chars[n & 63] as char
        } else {
            '='
        });
    }
    o
}
#[test]
#[ignore = "actual local Poppler, compatible localhost and native TOMO3D"]
fn actual_scanned_pdf_visual_concept_with_explicit_image_grant() {
    run_fixture(false);
}
#[test]
#[ignore = "actual embedded scanned PDF image grant and native geometry"]
fn actual_embedded_scanned_pdf_visual_concept() {
    run_fixture(true);
}
fn run_fixture(embedded: bool) {
    let path = |k| PathBuf::from(std::env::var_os(k).expect(k));
    let cairo = path("TOMOAI_PDF_CAIRO");
    let text = path("TOMOAI_PDF_TEXT");
    let curl = path("TOMOAI_PDF_CURL");
    let native = path("TOMOAI_PDF_NATIVE");
    let root = std::env::temp_dir().join(format!(
        "tomoai-pdf-scan-agent-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&root).unwrap();
    let pdf = root.join("scan.pdf");
    let image = root.join(if embedded {
        "run/pdf-page.png"
    } else {
        "page.png"
    });
    let draft = root.join(if embedded { "run/draft" } else { "native" });
    fs::write(&pdf, scan_pdf()).unwrap();
    let pin = hash(&pdf);
    let review = review_page(&pdf, &pin, 1, &cairo, &hash(&cairo), &text, &hash(&text)).unwrap();
    assert!(review.lines.is_empty());
    assert_eq!(review.raster_or_image_count, 1);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let configure = || {
        CompatibleHost::new(
            CompatibleConfig::new(CompatibleProvider::Local { port }, "scan-fixture", None, 60)
                .unwrap()
                .with_non_streaming(),
            curl.clone(),
            hash(&curl),
            true,
            CancelToken::default(),
        )
        .unwrap()
    };
    let cairo_sha = hash(&cairo);
    let native_sha = hash(&native);
    let paths = || PdfScanAgentPaths {
        pdf: &pdf,
        cairo: &cairo,
        cairo_sha: &cairo_sha,
        image_out: &image,
        native: &native,
        native_sha: &native_sha,
        draft_out: &draft,
    };
    let prompt="Create an editable conceptual room from the selected scanned plan. Use adjustable assumption dimensions, not verified measurements.";
    let mut denied = configure();
    let no = run_pdf_scan_agent(&mut denied, prompt, &review, None, false, true, paths()).unwrap();
    assert_eq!(no["state"], "needs_scan_vision");
    assert!(denied.receipts().is_empty());
    assert!(!image.exists());
    assert!(!draft.exists());
    let mut unavailable = CompatibleHost::new(
        CompatibleConfig::new(
            CompatibleProvider::OpenCodeGo,
            "deepseek-v4.1-flash",
            None,
            60,
        )
        .unwrap(),
        curl.clone(),
        hash(&curl),
        true,
        CancelToken::default(),
    )
    .unwrap();
    let unavailable_img = root.join("offline-page.png");
    let unavailable_draft = root.join("offline-draft");
    let offline = run_pdf_scan_agent(
        &mut unavailable,
        prompt,
        &review,
        None,
        true,
        true,
        PdfScanAgentPaths {
            pdf: &pdf,
            cairo: &cairo,
            cairo_sha: &cairo_sha,
            image_out: &unavailable_img,
            native: &native,
            native_sha: &native_sha,
            draft_out: &unavailable_draft,
        },
    )
    .unwrap();
    assert_eq!(offline["state"], "needs_scan_vision");
    assert_eq!(offline["actual_provider_attempts"], 0);
    assert!(unavailable.receipts().is_empty());
    assert!(!unavailable_draft.exists());
    let img = image.clone();
    let source = pdf.clone();
    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let mut reader = BufReader::new(&s);
        let mut len = 0;
        loop {
            let mut l = String::new();
            reader.read_line(&mut l).unwrap();
            if l == "\r\n" {
                break;
            }
            if let Some((k, v)) = l.split_once(':') {
                if k.eq_ignore_ascii_case("content-length") {
                    len = v.trim().parse().unwrap();
                }
            }
        }
        let mut b = vec![0; len];
        reader.read_exact(&mut b).unwrap();
        let req: Value = serde_json::from_slice(&b).unwrap();
        let content = req["messages"][1]["content"].as_array().unwrap();
        let f: Value = serde_json::from_str(content[0]["text"].as_str().unwrap()).unwrap();
        assert!(f["original"]
            .as_str()
            .unwrap()
            .contains("locally rendered scan of the selected PDF page 1"));
        let data = content.iter().find(|v| v["type"] == "image_url").unwrap()["image_url"]["url"]
            .as_str()
            .unwrap();
        assert_eq!(
            data,
            format!("data:image/png;base64,{}", base64(&fs::read(&img).unwrap()))
        );
        assert!(!String::from_utf8_lossy(&b).contains(&base64(&fs::read(source).unwrap())));
        assert!(f["offers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["tool"] == "component_layout"));
        let part = |key: &str, origin, size| json!({"key":key,"role":"wall","material":"wall","rect":{"origin_mm":origin,"size_mm":size},"repeats":[],"basis":"explicit_concept_assumption","photo_region_note":"Synthetic scan outline; dimensions are adjustable concept assumptions."});
        let args = json!({"schema":"tomoai.component-layout/1","destination":"new_isolated_checkpoint","units":"mm","building_key":"room","evidence":{"kind":"explicit_concept"},"materials":[{"key":"wall","rgb":[200,200,200]}],"prototypes":[{"key":"room","extent_mm":[4000,3000,2500],"parts":[part("front",[0,0,0],[4000,250,2500]),part("back",[0,2750,0],[4000,250,2500]),part("left",[0,250,0],[250,2500,2500]),part("right",[3750,250,0],[250,2500,2500])],"protected_voids":[]}],"instances":[{"key":"room-1","prototype":"room","group":"room","origin_mm":[0,0,0]}]});
        let decision = json!({"type":"call","tool":"component_layout","arguments":args,"finish_if_prepared":true});
        drop(reader);
        if embedded {
            let chunk = json!({"object":"chat.completion.chunk","id":"fixture","model":"scan-fixture","choices":[{"index":0,"delta":{"content":decision.to_string()},"finish_reason":"stop"}]});
            let usage = json!({"object":"chat.completion.chunk","id":"fixture","model":"scan-fixture","choices":[],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}});
            let events = format!("data: {chunk}\n\ndata: {usage}\n\ndata: [DONE]\n\n");
            write!(s,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",events.len(),events).unwrap();
            return;
        }
        let body=json!({"object":"chat.completion","id":"fixture","model":"scan-fixture","choices":[{"index":0,"message":{"role":"assistant","content":decision.to_string()},"finish_reason":"stop"}],"usage":{"prompt_tokens":100,"completion_tokens":30,"total_tokens":130}}).to_string();
        write!(s,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
    });
    if embedded {
        use tomoai_core::{desktop_agent_embedded::*, desktop_agent_run::DesktopAgentGrant};
        let config = DesktopEmbeddedConfig {
            native: native.clone(),
            native_sha: native_sha.clone(),
            curl: curl.clone(),
            curl_sha: hash(&curl),
            provider: CompatibleProvider::Local { port },
            model: "scan-fixture".into(),
            pdf: None,
            timeout_seconds: 120,
            max_task_tokens: Some(10000),
            max_output_tokens: Some(1000),
        };
        let grant = DesktopAgentGrant {
            public_text: true,
            public_research: false,
            researched_concept: false,
            isolated_draft: true,
            preview: false,
        };
        let options = DesktopAgentOptions {
            mode: DesktopAgentMode::Quick,
            source_context: None,
            attachments: vec![DesktopAttachment {
                path: pdf.clone(),
                sha256: pin.clone(),
                kind: DesktopAttachmentKind::PdfPage(DesktopPdfPageOptions {
                    page: 1,
                    scale: None,
                    allow_derived_text: false,
                    cairo: cairo.clone(),
                    cairo_sha: cairo_sha.clone(),
                    text: text.clone(),
                    text_sha: hash(&text),
                }),
            }],
            allow_image_vision: true,
        };
        let mut worker =
            EmbeddedDesktopAgentRun::start(&config, &grant, &options, &root.join("run"), prompt)
                .unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(180);
        let status = loop {
            let r = worker.poll();
            if r["state"] != "running" && r["state"] != "cancellation_requested" {
                break r;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(25));
        };
        assert_eq!(
            status["state"], "isolated_native_draft_verified",
            "{status}"
        );
        assert_eq!(
            status["cli_reported_state"],
            "isolated_native_visual_concept"
        );
        assert_eq!(status["append_eligible"], true);
        assert_eq!(status["geometry_kind"], "pdf_scan_visual_concept");
        assert_eq!(status["vector_geometry_extracted"], false);
        assert_eq!(status["scale_verified"], false);
        assert_eq!(status["actual_remote_model_calls"], 0);
        assert_eq!(status["provider_boundary_attempts"], 1);
        assert_eq!(status["occurrence_count"], 4);
        assert_eq!(status["source_image_sha256"], hash(&image));
        assert_eq!(
            status["checkpoint_sha256"],
            hash(
                &root
                    .join("run")
                    .join(status["checkpoint_leaf"].as_str().unwrap())
            )
        );
        assert_eq!(hash(&pdf), pin);
        server.join().unwrap();
        fs::write(
            root.join("embedded-status.json"),
            serde_json::to_vec(&status).unwrap(),
        )
        .unwrap();
        println!(
            "Actual embedded scan visual native concept: {}",
            root.display()
        );
        return;
    }
    let mut host = configure();
    let r = run_pdf_scan_agent(&mut host, prompt, &review, None, true, true, paths()).unwrap();
    assert_eq!(r["state"], "isolated_native_visual_concept", "{r}");
    assert_eq!(r["vector_geometry_extracted"], false);
    assert_eq!(r["scale_verified"], false);
    assert_eq!(r["local_page_image"]["image_sha256"], hash(&image));
    assert_eq!(r["native_report"]["actual_remote_model_calls"], 0);
    assert_eq!(r["native_report"]["provider_boundary_attempts"], 1);
    assert_eq!(
        r["native_report"]["native_draft"]["actual_occurrence_bounds_checked"],
        4
    );
    assert!(draft.join("document/master.checkpoint.json").is_file());
    assert_eq!(hash(&pdf), pin);
    server.join().unwrap();
    println!(
        "Actual scan page pixels, 4 native wall bodies, local fixture only: {}",
        root.display()
    );
}
