//! Host-context planning bridge. Real previews, authority, persistence and
//! history remain with the native project owner.
use crate::{
    ask::{ask, AskOutcome, LocalIntent},
    move_semantics::check_move_against_context,
    request::strict_json_bounded,
    semantics::check_intent_against_context,
    types::{Capability, ErrorCode, Fault, Result, Snapshot},
};
use serde::Deserialize;
use serde_json::{json, Value};

pub const MAX_INPUT: usize = crate::desktop_plan::MAX_INPUT;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    schema: String,
    request_id: String,
    input: String,
    capability: Capability,
    snapshot: Snapshot,
    selection_scope: SelectionScope,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SelectionScope {
    kind: SelectionKind,
    layer_state: LayerState,
}
#[derive(Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum SelectionKind {
    Empty,
    LooseBody,
    AuthoredBody,
    Other,
    Unknown,
}
#[derive(Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum LayerState {
    NotApplicable,
    VisibleUnlocked,
    Locked,
    Hidden,
    Unknown,
}

fn bad() -> Fault {
    Fault::new(ErrorCode::InvalidIntent, "需要规范的桌面会话请求。")
}
fn exact(v: &Value, fields: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == fields.len() && fields.iter().all(|k| o.contains_key(*k)))
}
fn selected_scope(s: &SelectionScope) -> Result<()> {
    if matches!(s.layer_state, LayerState::Locked | LayerState::Hidden) {
        return Err(Fault::new(
            ErrorCode::SelectionLocked,
            "选中对象所在图层已锁定或隐藏；请在宿主解锁或显示并重新选择。",
        ));
    }
    if s.kind != SelectionKind::LooseBody || s.layer_state != LayerState::NotApplicable {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "当前原子项目编辑仅接收独立精确体；图块、图层及未知选区尚未接通。",
        ));
    }
    Ok(())
}

fn single_selected(r: &Request) -> Result<()> {
    match r.snapshot.selection_count {
        0 => Err(Fault::new(
            ErrorCode::SelectionRequired,
            "请先选择一个要编辑的精确实体，再继续。",
        )),
        1 => selected_scope(&r.selection_scope),
        _ => Err(Fault::new(
            ErrorCode::SelectionRequired,
            "当前操作只接受一个实体；请取消其余选择，再继续。",
        )),
    }
}
fn move_admission(r: &Request, intent: &crate::move_contract::MoveIntent) -> Result<Value> {
    single_selected(r)?;
    let s = check_move_against_context(intent, &r.capability, &r.snapshot)?;
    let mut summary = json!(s);
    let integral = intent.delta_mm.iter().all(|v| v.fract() == 0.0);
    summary["nativeBinding"] = if integral {
        const MAX: f64 = (1_i64 << 26) as f64;
        if intent.delta_mm.iter().any(|v| v.abs() > MAX) {
            return Err(Fault::new(
                ErrorCode::LimitExceeded,
                "整数毫米位移超出原生局部范围。",
            ));
        }
        if !r.capability.operations.iter().any(|op| op == "move_mm") {
            return Err(Fault::new(
                ErrorCode::Unsupported,
                "当前宿主尚未提供原生整数毫米移动能力；不会改用普通米制移动。",
            ));
        }
        json!({"command":"move_mm","world_displacement_mm":intent.delta_mm.map(|v|v as i64),"body_binding":"host_selected_body","required_owner_operation":"move_mm","fallback_allowed":false})
    } else {
        json!({"command":"move","world_displacement_m":s.displacement_m,"body_binding":"host_selected_body","required_owner_operation":"move","fallback_allowed":false})
    };
    Ok(summary)
}

fn admitted_operation(r: &Request, op: &str) -> Result<()> {
    crate::contracts::validate_context_base(&r.capability, &r.snapshot)?;
    if !r.capability.operations.iter().any(|v| v == op) {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "当前宿主尚未声明此精确操作能力。",
        ));
    }
    if !r.capability.write_authorized {
        return Err(Fault::new(
            ErrorCode::WriteNotAuthorized,
            "尚未获得宿主编辑权限。",
        ));
    }
    Ok(())
}

fn box_admission(r: &Request, w: f64, d: f64, h: f64) -> Result<Value> {
    admitted_operation(r, "simple_box")?;
    if r.capability.max_new < 1 {
        return Err(Fault::new(
            ErrorCode::LimitExceeded,
            "当前宿主不允许新增实体。",
        ));
    }
    if r.snapshot.selection_count != 0 || r.selection_scope.kind != SelectionKind::Empty {
        return Err(Fault::new(
            ErrorCode::SelectionRequired,
            "请清空选区后创建独立体块。",
        ));
    }
    if matches!(
        r.selection_scope.layer_state,
        LayerState::Locked | LayerState::Hidden
    ) {
        return Err(Fault::new(
            ErrorCode::SelectionLocked,
            "目标图层被锁定或隐藏。",
        ));
    }
    if r.selection_scope.layer_state != LayerState::NotApplicable {
        return Err(Fault::new(
            ErrorCode::Unsupported,
            "当前体块要求宿主确认独立 Default 目标。",
        ));
    }
    if ![w, d, h]
        .into_iter()
        .all(|x| x.is_normal() && x > 0. && x <= 1e6)
    {
        return Err(bad());
    }
    Ok(
        json!({"newCount":1,"widthM":w,"depthM":d,"heightM":h,"unit":"m","placementRequiredByHost":true,"preserveOtherEntities":true}),
    )
}

/// Convert a decimal length to integer millimetres without floating-point
/// rounding. The native opening command does not accept submillimetres.
fn opening_length_mm(value: &str) -> Option<i64> {
    let (number, places) = [
        ("毫米", 0_usize),
        ("mm", 0),
        ("厘米", 1),
        ("cm", 1),
        ("米", 3),
        ("m", 3),
    ]
    .into_iter()
    .find_map(|(unit, places)| value.strip_suffix(unit).map(|n| (n.trim(), places)))?;
    let negative = number.starts_with('-');
    let number = number.strip_prefix(['+', '-']).unwrap_or(number);
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    if number.is_empty()
        || (number.contains('.') && fraction.is_empty())
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let fraction = fraction.trim_end_matches('0');
    let remaining = places.checked_sub(fraction.len())?;
    let whole: i64 = if whole.is_empty() {
        0
    } else {
        whole.parse().ok()?
    };
    let fraction: i64 = if fraction.is_empty() {
        0
    } else {
        fraction.parse().ok()?
    };
    let mm = whole
        .checked_mul(10_i64.pow(places as u32))?
        .checked_add(fraction * 10_i64.pow(remaining as u32))?;
    if negative {
        mm.checked_neg()
    } else {
        Some(mm)
    }
}

fn opening_proposal(r: &Request) -> Option<Value> {
    let normalized = crate::planner::normalize_width(&r.input);
    let t = normalized.trim().trim_end_matches(['。', '.', '!', '！']);
    let (head, tail) = [
        "给现有墙开门窗洞",
        "在选中的墙上开门窗洞",
        "给现有墙开窗洞",
        "在选中的墙上开窗洞",
        "在选中的墙上开矩形贯通洞",
        "给现有墙开门洞",
        "在选中的墙上开门洞",
    ]
    .into_iter()
    .find_map(|p| t.strip_prefix(p).map(|s| (p, s)))?;
    let clarify = |field: &str, msg: &str| json!({"kind":"clarification_required","fields":[field],"message":msg});
    let refuse =
        |code: ErrorCode, message: &str| json!({"kind":"refused","fault":Fault::new(code,message)});
    if r.snapshot.selection_count != 1 {
        return Some(clarify(
            "wall_selection",
            if r.snapshot.selection_count == 0 {
                "请先选择要开洞的原生墙。"
            } else {
                "请只保留一面墙，再继续。"
            },
        ));
    }
    if head.contains("门窗洞") {
        return Some(clarify(
            "opening_kind",
            "要开窗洞，还是接触墙底的落地门洞？",
        ));
    }
    if head.ends_with("门洞") {
        return Some(refuse(
            ErrorCode::Unsupported,
            "当前封闭贯通洞不能接触墙底；落地门洞需另外的原生操作。",
        ));
    }
    let mut dims = [None::<i64>; 4];
    let labels = [
        ("左距", 0),
        ("底距", 1),
        ("宽度", 2),
        ("宽", 2),
        ("高度", 3),
        ("高", 3),
    ];
    let tail = tail
        .trim()
        .trim_start_matches(['，', ',', '：', ':', '、'])
        .trim();
    if !tail.is_empty() {
        for item in tail.split(['，', ',', '；', ';', '、']).map(str::trim) {
            let Some((i, v)) = labels
                .iter()
                .find_map(|&(label, i)| item.strip_prefix(label).map(|v| (i, v.trim())))
            else {
                return Some(clarify(
                    "opening_dimensions",
                    "请按左距、底距、宽、高填写尺寸和单位，不附加其他编辑。",
                ));
            };
            let n = opening_length_mm(v.strip_prefix([':', '=']).unwrap_or(v).trim());
            if dims[i].is_some() || n.is_none() {
                return Some(clarify(
                    "opening_dimensions",
                    "每项尺寸只填一次，用米、厘米或毫米，换算后须为整毫米。",
                ));
            }
            dims[i] = n;
        }
    }
    let names = ["left_mm", "bottom_mm", "width_mm", "height_mm"];
    let questions = [
        "从选定墙面左端到洞口左边多远（毫米）？",
        "洞口底边距墙底多高（毫米）？",
        "洞口宽多少（毫米）？",
        "洞口高多少（毫米）？",
    ];
    for i in 0..4 {
        if dims[i].is_none() {
            return Some(clarify(names[i], questions[i]));
        }
    }
    let [Some(left), Some(bottom), Some(w), Some(h)] = dims else {
        return Some(refuse(ErrorCode::InvalidIntent, "洞口尺寸不完整。"));
    };
    Some(opening_admission(r, left, bottom, w, h))
}

fn opening_admission(r: &Request, left: i64, bottom: i64, w: i64, h: i64) -> Value {
    let admission = (|| -> Result<()> {
        admitted_operation(r, "cut_planar_wall_opening_mm")?;
        single_selected(r)?;
        if !r.snapshot.selection_editable || !r.snapshot.selection_exact {
            return Err(Fault::new(
                ErrorCode::Unsupported,
                "当前选墙不可编辑或未证明精确几何。",
            ));
        }
        const MAX: i64 = 1 << 26;
        if [left, bottom, w, h].into_iter().any(|n| n <= 0 || n > MAX)
            || left.checked_add(w).is_none_or(|n| n > MAX)
            || bottom.checked_add(h).is_none_or(|n| n > MAX)
        {
            return Err(Fault::new(
                ErrorCode::InvalidIntent,
                "需要正尺寸和严格内置的毫米贯通洞；落地门洞不在此范围。",
            ));
        }
        Ok(())
    })();
    match admission {
        Err(fault) => json!({"kind":"refused","fault":fault}),
        Ok(()) => {
            json!({"kind":"host_preview_required","intent":{"operation":"create_planar_wall_opening_mm","schema":"tomoai.intent/1","source":"single_selected_wall","frame":"host_selected_entry_face_left_bottom","left_mm":left,"bottom_mm":bottom,"width_mm":w,"height_mm":h},"expected_context":r.snapshot,"selection_scope":{"kind":"loose_body","layer_state":"not_applicable"},"summary":{"newCount":0,"updatedCount":1,"hostEntryAndExitFacesRequired":true,"preserveOtherEntities":true},"requires":{"native_preview":true,"explicit_confirmation":true,"single_undo":true}})
        }
    }
}

fn parse_request(raw: &[u8]) -> Result<(Value, Request)> {
    let v = strict_json_bounded(raw, MAX_INPUT).map_err(|_| bad())?;
    if !exact(
        &v,
        &[
            "schema",
            "request_id",
            "input",
            "capability",
            "snapshot",
            "selection_scope",
        ],
    ) || !exact(
        &v["capability"],
        &[
            "protocolMajor",
            "hostVersion",
            "operations",
            "maxNew",
            "preview",
            "undo",
            "writeAuthorized",
        ],
    ) || !exact(
        &v["snapshot"],
        &[
            "session",
            "document",
            "revision",
            "selectionVersion",
            "planeVersion",
            "selectionCount",
            "selectionEditable",
            "selectionExact",
        ],
    ) || !exact(&v["selection_scope"], &["kind", "layer_state"])
    {
        return Err(bad());
    }
    let r: Request = serde_json::from_value(v.clone()).map_err(|_| bad())?;
    if r.schema != "tomoai.desktop-session/1"
        || r.request_id.is_empty()
        || r.request_id.len() > 80
        || !r
            .request_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        || r.input.is_empty()
        || r.input.len() > 4096
    {
        return Err(bad());
    }

    Ok((v, r))
}
fn intent_proposal(r: &Request, intent: &LocalIntent, scope: &Value) -> Value {
    let admission = match intent {
        LocalIntent::ArrayLinear { intent } => single_selected(r)
            .and_then(|()| check_intent_against_context(intent, &r.capability, &r.snapshot))
            .map(|s| json!(s)),
        LocalIntent::Move { intent } => move_admission(r, intent),
        LocalIntent::SimpleBox {
            width_m,
            depth_m,
            height_m,
        } => box_admission(r, *width_m, *depth_m, *height_m),
        _ => Err(Fault::new(
            ErrorCode::Unsupported,
            "当前宿主未接通此原子建模动作。",
        )),
    };
    match admission {
        Ok(summary) => {
            json!({"kind":"host_preview_required","intent":intent,"summary":summary,
                    "expected_context":r.snapshot,"selection_scope":scope,
                    "requires":{"native_preview":true,"explicit_confirmation":true,"single_undo":true}})
        }
        Err(fault) => json!({"kind":"refused","fault":fault}),
    }
}

pub fn review(raw: &[u8]) -> Result<Value> {
    let (v, r) = parse_request(raw)?;
    let a = ask(&r.input);
    let proposal = if let Some(p) = opening_proposal(&r) {
        p
    } else {
        match &a.outcome {
            AskOutcome::LocalProposal { intent, .. } => {
                intent_proposal(&r, intent, &v["selection_scope"])
            }
            AskOutcome::LocalClarify {
                fields, message, ..
            } => {
                json!({"kind":"clarification_required","fields":fields,"message":message,"ask":a,"next_action":"resubmit_complete_request"})
            }
            AskOutcome::GoalClarify { .. } | AskOutcome::FocusQuestion { .. } => {
                json!({"kind":"clarification_required","ask":a})
            }
            AskOutcome::Refuse { code, message } => {
                json!({"kind":"refused","fault":{"code":code,"message":message}})
            }
            _ => json!({"kind":"review_only","ask":a}),
        }
    };
    Ok(
        json!({"schema":"tomoai.desktop-session-result/1","request_id":r.request_id,"proposal":proposal,
        "host_context_authenticated":false,"native_preview_present":false,"execution_authorized":false,"native_invocations":0,"model_calls":0}),
    )
}

/// Original packet belongs to the trusted desktop host. Provider sees only
/// the natural request, coarse scope, capability and permitted typed actions.
/// Do not reroute a locally understood request or refusal through a model.
pub(crate) fn selected_model_frame(raw: &[u8]) -> Result<Option<Value>> {
    let (v, r) = parse_request(raw)?;
    let current = review(raw)?;
    if current["proposal"]["kind"] != "review_only"
        || current["proposal"]["ask"]["outcome"]["kind"] != "unrecognized"
    {
        return Ok(None);
    }
    crate::contracts::validate_context_base(&r.capability, &r.snapshot)?;
    if !r.capability.write_authorized {
        return Ok(None);
    }
    let enabled = |op: &str| r.capability.operations.iter().any(|v| v == op);
    let mut actions = vec![];
    if r.snapshot.selection_count == 1
        && r.snapshot.selection_editable
        && r.snapshot.selection_exact
        && selected_scope(&r.selection_scope).is_ok()
    {
        if enabled("move") {
            actions.push(
                json!({"operation":"move","delta_mm":["world X mm","world Y mm","world Z mm"]}),
            );
        }
        if enabled("array_linear") && r.capability.max_new > 0 {
            actions.push(json!({"operation":"array_linear","step_mm":["world X step mm","world Y step mm","world Z step mm"],"total_including_source":"positive integer incl existing object"}));
        }
        if enabled("cut_planar_wall_opening_mm") {
            actions.push(json!({"operation":"create_planar_wall_opening_mm","left_mm":"positive integer","bottom_mm":"positive integer","width_mm":"positive integer","height_mm":"positive integer"}));
        }
    } else if r.snapshot.selection_count == 0
        && r.selection_scope.kind == SelectionKind::Empty
        && r.selection_scope.layer_state == LayerState::NotApplicable
        && enabled("simple_box")
        && r.capability.max_new > 0
    {
        actions.push(json!({"operation":"simple_box","width_m":"positive metres","depth_m":"positive metres","height_m":"positive metres"}));
    }
    if actions.is_empty() {
        return Ok(None);
    }
    actions.push(json!({"operation":"clarify","question":"one necessary missing fact"}));
    actions.push(json!({"operation":"unsupported"}));
    Ok(Some(
        json!({"schema":"tomoai.agent-turn/1","original":r.input,"selection":{"count":r.snapshot.selection_count,"kind":v["selection_scope"]["kind"],"editable":r.snapshot.selection_editable,"exact":r.snapshot.selection_exact},"max_new":r.capability.max_new,"offers":[{"tool":"desktop_selected_edit","description":"One typed existing-document proposal; host owns target, preview and confirmation."}],"reply_contract":{"exactly_one_json_object":actions},"scope":"Interpret the original natural request. No fabricated dimensions, use explicit units, clarify genuinely missing information. No IDs, revision, native commands, scripts, geometry execution or claims, no compound action. If the request is outside the offered actions, return unsupported. Host rechecks the same actual document/selection before native preview and explicit user confirmation."}),
    ))
}
#[derive(Deserialize)]
#[serde(tag = "operation", rename_all = "snake_case", deny_unknown_fields)]
enum ModelAction {
    Move {
        delta_mm: [f64; 3],
    },
    ArrayLinear {
        step_mm: [f64; 3],
        total_including_source: u64,
    },
    SimpleBox {
        width_m: f64,
        depth_m: f64,
        height_m: f64,
    },
    CreatePlanarWallOpeningMm {
        left_mm: i64,
        bottom_mm: i64,
        width_mm: i64,
        height_mm: i64,
    },
    Clarify {
        question: String,
    },
    Unsupported,
}
pub(crate) fn review_model_selected(raw: &[u8], reply: &[u8]) -> Result<Value> {
    let (v, r) = parse_request(raw)?;
    let mut result = review(raw)?;
    let frame = selected_model_frame(raw)?.ok_or_else(bad)?;
    let decision = strict_json_bounded(reply, MAX_INPUT).map_err(|_| bad())?;
    let operation = decision["operation"].as_str().ok_or_else(bad)?;
    if !frame["reply_contract"]["exactly_one_json_object"]
        .as_array()
        .is_some_and(|xs| xs.iter().any(|v| v["operation"] == operation))
    {
        return Err(bad());
    }
    let action: ModelAction = serde_json::from_value(decision).map_err(|_| bad())?;
    let proposal = match action {
        ModelAction::Move { delta_mm } => intent_proposal(
            &r,
            &LocalIntent::Move {
                intent: crate::move_contract::MoveIntent::new(delta_mm),
            },
            &v["selection_scope"],
        ),
        ModelAction::ArrayLinear {
            step_mm,
            total_including_source,
        } => intent_proposal(
            &r,
            &LocalIntent::ArrayLinear {
                intent: crate::types::ArrayIntent::new(step_mm, total_including_source),
            },
            &v["selection_scope"],
        ),
        ModelAction::SimpleBox {
            width_m,
            depth_m,
            height_m,
        } => intent_proposal(
            &r,
            &LocalIntent::SimpleBox {
                width_m,
                depth_m,
                height_m,
            },
            &v["selection_scope"],
        ),
        ModelAction::CreatePlanarWallOpeningMm {
            left_mm,
            bottom_mm,
            width_mm,
            height_mm,
        } => opening_admission(&r, left_mm, bottom_mm, width_mm, height_mm),
        ModelAction::Clarify { question }
            if !question.trim().is_empty() && question.len() <= 1024 =>
        {
            json!({"kind":"clarification_required","message":question,"next_action":"resubmit_complete_request"})
        }
        ModelAction::Clarify { .. } | ModelAction::Unsupported => {
            json!({"kind":"refused","fault":{"code":"unsupported","message":"Selected model request requires an unsupported native operation or missing input."}})
        }
    };
    result["proposal"] = proposal;
    result["model_calls"] = json!(1);
    Ok(result)
}
