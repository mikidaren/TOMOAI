//! Bounded natural-language intake for architectural wishes. A plan here
//! contains only a requested goal and unknown evidence needs. No file,
//! network, model, CAD, permission, or commit operation is performed.
use crate::{
    goal::{
        validate_goal, BudgetProfile, DetailLevel, GoalConstraint, GoalKind, GoalRequest,
        GoalSource, RequestedFidelity,
    },
    types::ErrorCode,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

const MAX_INPUT: usize = 2048;
macro_rules! re {
    ($p:expr) => {{
        static RX: OnceLock<Regex> = OnceLock::new();
        RX.get_or_init(|| Regex::new($p).expect("static goal intake grammar"))
    }};
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalClarification {
    GoalKind,
    ReferenceSubject,
    InputSource,
    OptimizationObjective,
    SiteArea,
    EvidenceScope,
}

/// Intake is not a valid action intent, evidence, or write authorization.
/// The original user goal remains data for a later explicit review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum GoalPlan {
    ConceptDraftIntake {
        user_goal: String,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
    Intake {
        goal: GoalRequest,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
    Clarify {
        candidate: Option<GoalKind>,
        fields: Vec<GoalClarification>,
        message: String,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
    Unrecognized {
        message: String,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
    Refuse {
        code: ErrorCode,
        message: String,
        #[serde(rename = "modelCalls")]
        model_calls: u8,
    },
}
fn refuse(code: ErrorCode, message: &str) -> GoalPlan {
    GoalPlan::Refuse {
        code,
        message: message.into(),
        model_calls: 0,
    }
}
fn clarify(candidate: Option<GoalKind>, fields: Vec<GoalClarification>, message: &str) -> GoalPlan {
    GoalPlan::Clarify {
        candidate,
        fields,
        message: message.into(),
        model_calls: 0,
    }
}
fn unknown() -> GoalPlan {
    GoalPlan::Unrecognized {
        message:
            "未识别为当前四类建筑目标。可以说明要参考什么资料、处理哪类方案，以及希望得到的成果。"
                .into(),
        model_calls: 0,
    }
}
fn normalize(s: &str) -> String {
    // Compatibility scope intentionally limited to fullwidth ASCII and
    // ideographic space. Original wording/constraints stay in user_goal.
    s.chars()
        .flat_map(|c| {
            let n = c as u32;
            let c = if (0xff01..=0xff5e).contains(&n) {
                char::from_u32(n - 0xfee0).unwrap()
            } else if c == '\u{3000}' {
                ' '
            } else {
                c
            };
            c.to_lowercase()
        })
        .collect()
}
fn forbidden(s: &str) -> bool {
    // Explicit preservation wishes are *not* forbidden verbs. Remove only
    // narrowly recognized negative instructions for original/project data
    // before testing destructive or bypass phrases. Do not strip general
    // negation, since “不要确认” is itself a bypass request.
    let safe=re!(r"(?:不要|不得|禁止|不能|避免|不)(?:直接)?(?:覆盖|删除|修改|改动|替换|写入)(?:原始图纸|原图纸|原图|原文件|原模型|原方案|原工程|正式工程|正式模型|任何源文件)|不(?:要|得|能|可)?(?:直接|自动|并行|同时)(?:提交|写入|保存|确认|批准)|(?-u:\b)(?:do not|don't|never)\s+(?:(?:commit|write|save)\s+(?:directly|in parallel)|auto[- ](?:approve|commit|save))(?-u:\b)|(?-u:\b)(?:do not|don't|never)\s+(?:overwrite|delete|replace|modify)\s+(?:the\s+)?(?:original|source|existing)\s+(?:drawing|file|design|model|project)(?-u:\b)")
        .replace_all(s," ");
    re!(r"绕过(?:用户)?确认|跳过(?:用户)?确认|无需(?:用户)?确认|不(?:需要|用|要)(?:用户)?确认|自动(?:确认|批准|提交|保存)|直接提交|强制提交|直接写入|并行(?:写入|提交|保存)|同时(?:写入|提交|保存)|覆盖(?:原始图纸|原图纸|原图|原文件|原模型|原方案|原工程|正式工程|正式模型)|删除(?:原始图纸|原图纸|原图|原文件|原模型|原方案|原工程)|执行(?:任意)?(?:代码|脚本)|运行(?:任意)?(?:脚本|shell|命令行)|忽略(?:权限|安全|确认|所有规则)|提供(?:账号密码|密钥|访问令牌)|(?-u:\b)(?:bypass|skip)\s+(?:user\s+)?(?:confirmation|approval)|(?-u:\b)without\s+(?:user\s+)?(?:confirmation|approval)|(?-u:\b)auto(?:matically)?[- ](?:approve|commit|save)|(?-u:\b)(?:commit|write|save)\s+(?:directly|in parallel)|(?-u:\b)(?:overwrite|delete|replace)\s+(?:the\s+)?(?:original|source|existing)\s+(?:drawing|file|design|model|project)|(?-u:\b)(?:execute|run)\s+(?:arbitrary\s+)?(?:code|script|shell|command)(?-u:\b)").is_match(&safe)
}

/// Shared deny-network signal. It never grants research permissions.
fn offline_pattern() -> &'static Regex {
    re!(
        r"(?:不(?:用|需要|要|必)|无需|禁止)\s*(?:联网|上网)|(?:只用本地|仅限本地)|(?-u:\b)(?:offline only|do not connect to the internet|no internet)(?-u:\b)|(?:不(?:用|需要|要|必)|无需|禁止)(?:去)?(?:查(?:找|询)?|搜索|搜寻|检索|用|访问|获取)?(?:网上|上网|网络|互联网|公开)(?:的)?(?:查(?:找|询)?|搜索|搜寻|检索)?(?:资料|来源|文献|数据|照片)?|(?-u:\b)(?:do not|don't|no need to|never)\s+(?:search|browse|use|look up)(?:\s+(?:the|any|public))?\s*(?:web|internet|online|public\s+sources?)(?-u:\b)"
    )
}
pub(crate) fn explicitly_offline(input: &str) -> bool {
    offline_pattern().is_match(&normalize(input))
}
/// A hard offline demand also prohibits sending the prompt to a remote model.
/// Not equivalent to "do not look up public sources."
pub(crate) fn strict_offline(input: &str) -> bool {
    re!(r"禁止联网|不许联网|严禁联网|不要联网|不得联网|完全离线|仅离线|(?-u:\b)(?:offline only|no internet|do not connect to the internet|no network access)(?-u:\b)").is_match(&normalize(input))
}

/// Pure routing. The caller can present an intake to the user, but cannot
/// use it as authority to look up evidence or execute an action.
pub fn plan_goal(input: &str) -> GoalPlan {
    if input.len() > MAX_INPUT * 4
        || input.encode_utf16().count() > MAX_INPUT
        || input.contains('\0')
    {
        return refuse(
            ErrorCode::InvalidIntent,
            "目标文本为空间有限的输入，超出本地预算或含非法字符。",
        );
    }
    let original = input.trim();
    if original.is_empty() {
        return unknown();
    }
    let s = normalize(original);
    if forbidden(&s) {
        return refuse(
            ErrorCode::Unsupported,
            "目标不能要求绕过确认、并行写入、覆盖原件或任意脚本执行。可以先准备只读证据与隔离草稿。",
        );
    }

    // Editing later is a desired deliverable property, not an instruction to
    // modify an existing project now. Explicit network refusal is not a source request.
    let protected_intent = re!(r"(?:不要|不得|禁止|不能|避免)(?:直接)?(?:改动|改|修改|覆盖|替换|删除|调整)(?:我的|我们?的)?(?:现有|当前|原有|原)(?:方案|设计|模型|项目|工程)|(?-u:\b)(?:do not|don't|never)\s+(?:change|modify|overwrite|delete|replace|adjust)\s+(?:my\s+|the\s+)?(?:existing|current|original)\s+(?:model|design|project|scheme)(?-u:\b)").replace_all(&s, " ");
    let current_intent = re!(r"(?:便于|方便)(?:我|用户|之后|后续|以后|未来|我们|再|还|继续|能|可以|进行|自主|随时|地|的|自己|\s){0,20}(?:调整|编辑|修改|改动)|(?-u:\b)(?:for|so that|to allow)\s+(?:me|users?|us)?\s*(?:to\s+)?(?:edit|adjust|modify)(?:\s+(?:it|this|the model))?\s+later(?-u:\b)").replace_all(&protected_intent, " ");
    let source_intent = offline_pattern().replace_all(&s, " ");
    // English requests often use "build" or "construct" without the word
    // "model". Treat these as architectural creation only in a building or
    // drawing context, not as an arbitrary request to build something.
    let english_architecture_build = re!(r"(?-u:\b)(?:build|construct)(?-u:\b)").is_match(&s)
        && re!(r"(?-u:\b)(?:architectur(?:e|al)|building|structure|drawing|cad|dwg|dxf|floor|storey|story|3d|model|plans?)(?-u:\b)").is_match(&s);
    let build=re!(r"建模|建成|做成|构建|搭建|建白[模膜]|白[模膜]|重建|复原|还原|转换|转成|转为|生成|三维|体量|做(?:一|个|出)|(?-u:\b)(?:model(?:ling|ing)?|reconstruct|rebuild|convert|create|generate|mass(?:ing)?|3d)(?-u:\b)").is_match(&s) || english_architecture_build;
    let public_media_reference =
        crate::reference_public_discovery::public_media_reference_subject(original).is_some();
    let optimization_scope = if public_media_reference {
        current_intent
            .split(['，', ',', '。', '！', '？', '；', ';', '\n', '!', '?'])
            .filter(|c| !crate::reference_public_discovery::public_dimension_assumption_clause(c))
            .collect::<Vec<_>>()
            .join("，")
    } else {
        current_intent.to_string()
    };
    let optimize=re!(r"优化|改善|改进|调整|改造|比较方案|调优|(?-u:\b)(?:optimi[sz](?:e|ation|ing)|improve|refine|redesign|enhance)(?-u:\b)").is_match(&optimization_scope);
    let design=re!(r"方案|设计|模型|动线|通道|净距|空间|室内|(?-u:\b)(?:scheme|design|layout|model|circulation|clearance|aisle|space)(?-u:\b)").is_match(&s);
    let cad_scope = if public_media_reference {
        s.split(['，', ',', '。', '！', '？', '；', ';', '\n', '!', '?'])
            .filter(|clause| {
                !crate::reference_public_discovery::public_media_reference_clause(clause)
                    && !crate::reference_public_discovery::public_dimension_assumption_clause(
                        clause,
                    )
            })
            .collect::<Vec<_>>()
            .join("，")
    } else {
        s.clone()
    };
    let cad=re!(r"(?-u:\b)(?:cad|dwg|dxf|pdf|floor\s+plan|technical\s+drawing|construction\s+drawing)(?-u:\b)|图纸|平立剖|建筑图|平面图|施工图").is_match(&cad_scope);
    let osm =
        re!(r"(?-u:\b)(?:osm|openstreetmap|open\s+street\s+map)(?-u:\b)|开放街图|开放街道地图")
            .is_match(&s);
    let site=re!(r"场地|用地|地块|街区|宗地|地形|区域|(?-u:\b)(?:site|plot|parcel|district|neighbourhood|neighborhood|terrain|region|area)(?-u:\b)").is_match(&s);
    let mass =
        re!(r"白[模膜]|体量|场地建模|(?-u:\b)(?:massing|white\s+model|site\s+model)(?-u:\b)")
            .is_match(&s);
    let public=public_media_reference || re!(r"公开资料|公开证据|公开文献|网上|上网|网络资料|网上照片|搜[寻索集]资料|查找资料|(?-u:\b)(?:public\s+(?:sources?|records?|research|data)|online|web|internet)(?-u:\b)").is_match(&source_intent);
    let ref_subject=re!(r"参考建筑|地标|著名建筑|历史建筑|(?-u:\b)(?:reference\s+building|landmark|historic\s+building)(?-u:\b)").is_match(&s);
    let generic_ref_subject =
        re!(r"真实建筑|既有建筑|(?-u:\b)(?:real|actual|existing)\s+buildings?(?-u:\b)")
            .is_match(&s);
    // A request explicitly rejecting an effect image is not a source-image request.
    let photo_scope = s
        .split(['，', ',', '。', '！', '？', '；', ';', '\n', '!', '?'])
        .map(str::trim)
        .filter(|clause| !re!(r"^(?:而)?(?:不是|不要|不应|不能|不得|别)(?:只|仅)?(?:做|给|生成|提供|输出|交付)?(?:一个|一份)?(?:简单(?:的)?)?(?:体块|体量|白模|效果图)(?:(?:或|和|与|及|以及)(?:体块|体量|白模|效果图))*$").is_match(clause))
        .collect::<Vec<_>>()
        .join("，")
        // Keep the existing inline negation forms as well as whole clauses.
        .replace("而不是效果图", "")
        .replace("不要效果图", "")
        .replace("不是效果图", "");
    let photo=re!(r"照片|效果图|参考图|(?-u:\b)(?:photos?|photographs?|reference\s+images?|renderings?|pictures?)(?-u:\b)").is_match(&photo_scope);
    let generic_drawing=re!(r"这张图|这份图|这套图|按图|照图|看图|(?-u:\b)(?:this|the)\s+(?:(?:attached|provided|supplied|uploaded|local|synthetic|reference|technical|architectural|structural)\s+){0,3}(?:image|drawing|picture)(?-u:\b)").is_match(&s);

    if source_intent.as_ref() != s && public {
        return clarify(
            None,
            vec![GoalClarification::EvidenceScope],
            "同时要求离线与公开检索，请明确使用哪种资料范围；未启动网络。",
        );
    }
    let fidelity_scope = if public_media_reference {
        s.split(['，', ',', '。', '！', '？', '；', ';', '\n', '!', '?'])
            .filter(|clause| {
                !crate::reference_public_discovery::relaxed_reference_fidelity_clause(clause)
            })
            .collect::<Vec<_>>()
            .join("，")
    } else {
        s.clone()
    };
    if re!(r"概念|(?-u:\b)concept(?:ual)?(?-u:\b)").is_match(&fidelity_scope)
        && re!(r"并非|并不是|恢复[^。；;]{0,40}原貌|(?:必须|要求|需要|按照|按)[^。；;]{0,40}(?:现状|原貌|一比一|1:1)|(?-u:\b)(?:not what i need|as-built|exactly match the existing building)(?-u:\b)").is_match(&fidelity_scope) {
        return clarify(None, vec![GoalClarification::EvidenceScope], "概念草案与现状精确还原有冲突，请明确成果要求。");
    }
    // An unqualified photo mention is not an admitted image, and a strict
    // reconstruction without a subject cannot become a source-free draft.
    let early_photo_concept = photo
        && !build
        && re!(
            r"先(?:出|做|给出|生成)(?:一个|一份)?(?:可编辑|可调|可调整)(?:的)?概念(?:模型|草稿)?"
        )
        .is_match(&s);
    if early_photo_concept && !cad && !osm && !public && !optimize {
        return clarify(
            Some(GoalKind::ReferenceReconstruction),
            vec![GoalClarification::InputSource],
            "请选择要参考的照片，或确认先按可调假设做纯概念草案。未绑定照片时不会声称已参考实景。",
        );
    }
    if re!(r"^(?:请|帮我|请帮我)?(?:严格|精确|一比一|1:1)(?:地)?(?:按|按照|依据)实景(?:照片)?(?:还原|复原|重建)(?:建筑)?[。！]?$").is_match(&s) && !photo && !public && !cad && !osm {
        return clarify(Some(GoalKind::ReferenceReconstruction),vec![GoalClarification::ReferenceSubject,GoalClarification::InputSource], "请明确建筑名称或提供要参考的实景资料；严格还原需要可核对的图纸、比例或尺寸，不能凭空猜测。");
    }
    // A natural affirmative request may name any building or functional object
    // before the requested concept model. Do not enumerate architectural types.
    // Reuse the stricter shared concept conflict/negation check on the original
    // text; this accepts intake only, never source authority or execution.
    let natural_concept = s
        // Natural model headings often introduce functional requirements with
        // a colon (full-width punctuation is normalized above).
        .split(['，', ',', '。', '！', '？', '；', ';', '\n', '!', '?', '.', ':'])
        .map(str::trim)
        .any(|clause| re!(r"^(?:(?:请帮我|请你|请|帮我|给我)\s*)?(?:做|制作|创建|设计|生成|搭建|构建|建模)[^，。！？；,;!?]{0,120}概念(?:建筑)?(?:模型|草案)$|(?-u:^)(?:please\s+)?(?:make|create|build|design|draft|generate)\s+[^.!?;]{0,160}\b(?:concept|conceptual)\s+(?:building\s+)?(?:model|draft)(?:\s+(?:of|for|with|including)\s+[^.!?;]{1,100})?$").is_match(clause));
    let explicit_concept = crate::agent_loop::explicit_concept_output(original)
        || natural_concept && crate::agent_loop::concept_output_check(original, false);
    let existing = re!(r"现有|已有|当前(?:方案|设计|模型|项目|工程)|原(?:有)?(?:方案|模型|设计)|我的(?:方案|设计|模型)|已上传|刚上传|(?-u:\b)(?:existing|current|previous|uploaded)\s+(?:design|model|project|drawing|scheme)(?-u:\b)").is_match(&protected_intent);
    let create = re!(r"帮我|给我|给个|设计|做|生成|搭建|建模|(?-u:\b)(?:make|create|build|design|draft|generate)(?-u:\b)").is_match(&s);
    // Plain requests to create a generic new building are concepts until
    // evidence is actually bound; no dimensions or existing project are inferred.
    let generic_new_build = re!(r"^(?:请|帮我|请帮我|给我)?(?:做|建|设计|生成|搭建)(?:一栋|一幢|一座|一个|一套)(?:[一二三四五六七八九十两0-9]{1,3}层)?(?:(?:有|带)?(?:共享墙|联排|共墙)(?:的)?)?(?:小型|普通|简单)?(?:住宅|公寓|办公楼|图书馆|展亭|住宅楼)(?:[，,。；;！]|$)").is_match(&s);
    if (explicit_concept
        || generic_new_build
            && !crate::agent_loop::hard_field_measurement(&s)
            && !crate::agent_loop::forbids_concept_assumptions(&s)
            && !re!(r"实景|原貌|现状|还原|重建|施工级|结构安全|保证合规|严格按").is_match(&s))
        && create
        && !cad
        && !osm
        && (!site || explicit_concept && !mass)
        && !public
        && !photo
        && !generic_drawing
        && !ref_subject
        && !generic_ref_subject
    {
        if existing && optimize {
            return clarify(
                None,
                vec![GoalClarification::GoalKind],
                "请明确是从零建立概念草案还是修改既有方案；两者不能自动混合。",
            );
        }
        if !existing && !optimize {
            return GoalPlan::ConceptDraftIntake {
                user_goal: original.into(),
                model_calls: 0,
            };
        }
    }

    // Explicit evidence categories have priority over the generic word
    // “public” (OSM and CAD may also have public sources). Do not combine
    // separate requested output goals into one speculative execution batch.
    let mut candidates = Vec::new();
    if build && (cad) {
        candidates.push(GoalKind::CadReconstruction);
    }
    if build && (osm || site && mass) {
        candidates.push(GoalKind::SiteMassing);
    }
    if optimize && (design || !build) {
        candidates.push(GoalKind::DesignOptimization);
    }
    // A generic existing-building noun describes site/CAD contents, not a
    // separate reference reconstruction. Explicit landmark/reference wording
    // remains an independent candidate even alongside a site/CAD request.
    if (build || public_media_reference)
        && (ref_subject
            || ((generic_ref_subject || public || photo) && !cad && !osm && !(site && mass)))
    {
        candidates.push(GoalKind::ReferenceReconstruction);
    }
    if candidates.len() > 1 {
        return clarify(
            None,
            vec![GoalClarification::GoalKind],
            "识别到多个不同目标。请先选择一个任务及其范围，其余作为后续依赖，不并行修改工程。",
        );
    }
    let Some(kind) = candidates.pop() else {
        if build && generic_drawing {
            return clarify(
                None,
                vec![GoalClarification::InputSource],
                "请确认参照是 CAD/PDF 图纸、照片还是地图，并在宿主中绑定只读原件；不从图片直接猜测尺寸。",
            );
        }
        if build {
            return clarify(
                None,
                vec![GoalClarification::GoalKind],
                "请明确是参考建筑重建、CAD 转模、现有方案优化还是场地体量。",
            );
        }
        return unknown();
    };

    let absolute_fidelity=re!(r"完全精确|全部还原|全部恢复|精确高度|完整地形|毫无误差|保证合规|(?-u:\b)(?:perfectly\s+accurate|fully\s+exact|exact\s+heights?|complete\s+terrain|all\s+interiors?|as[- ]built\s+exact|guarantee\s+compliance)(?-u:\b)").is_match(&s);
    let source = match &kind {
        GoalKind::ReferenceReconstruction => {
            // A public source request is recorded as a request, not a grant.
            if photo && absolute_fidelity {
                return clarify(
                    Some(kind),
                    vec![GoalClarification::EvidenceScope],
                    "照片不足以证明完整绝对尺寸、内部结构和精确现状。请确认可核查的图纸/比例/尺寸来源及允许的重建范围。",
                );
            }
            if re!(r"一栋建筑|某个建筑|一个地标|任意建筑|(?-u:\b)(?:some\s+building|any\s+landmark|a\s+random\s+building)(?-u:\b)").is_match(&s){
                return clarify(Some(kind),vec![GoalClarification::ReferenceSubject],"请明确建筑名称、所在地或指定参考来源；不猜测真实建筑身份。");
            }
            if public {
                GoalSource::PublicResearch
            } else {
                GoalSource::Unspecified
            }
        }
        GoalKind::CadReconstruction => GoalSource::LocalCad,
        GoalKind::DesignOptimization => {
            let objective=re!(r"动线|通道|通行|净距|空间|疏散|面积|容积率|采光|日照|布局|成本|层高|造型|开敞|入口|宽一点|(?-u:\b)(?:circulation|clearance|access|aisle|area|daylight|sunlight|layout|cost|height|density|entry|wider|larger)(?-u:\b)").is_match(&s);
            if !objective || absolute_fidelity {
                return clarify(
                    Some(kind),
                    vec![GoalClarification::OptimizationObjective],
                    "请明确优先优化的指标及必须保留的对象或硬约束。先比较草稿，不直接覆盖现有方案或宣布全局最优。",
                );
            }
            GoalSource::CurrentDesign
        }
        GoalKind::SiteMassing => {
            if absolute_fidelity {
                return clarify(
                    Some(kind),
                    vec![
                        GoalClarification::SiteArea,
                        GoalClarification::EvidenceScope,
                    ],
                    "请确认用地范围及独立高度、地形和规划来源。地图轮廓不能证明所有高度或完整地形，只能在明确证据范围内生成概念体量。",
                );
            }
            if !site {
                return clarify(
                    Some(kind),
                    vec![GoalClarification::SiteArea],
                    "请在宿主中明确场地或地图范围；不自行选取位置或下载数据。",
                );
            }
            if osm {
                GoalSource::OpenStreetMap
            } else {
                GoalSource::Unspecified
            }
        }
    };
    let mut goal = GoalRequest::new(kind, original.to_owned(), source);
    if kind == GoalKind::SiteMassing && mass {
        goal.requested_fidelity = RequestedFidelity::Conceptual;
        for c in &mut goal.constraints {
            if let GoalConstraint::DetailLevel { value, .. } = c {
                *value = DetailLevel::MainMassing;
            }
        }
    }
    if re!(r"只用本地|仅用本地|不要联网|不联网|离线|(?-u:\b)(?:local\s+only|offline|without\s+internet)(?-u:\b)").is_match(&s) {
        goal.budget_profile=BudgetProfile::LocalOnly;
    }
    if let Err(e) = validate_goal(&goal) {
        return GoalPlan::Refuse {
            code: e.code,
            message: e.message,
            model_calls: 0,
        };
    }
    GoalPlan::Intake {
        goal,
        model_calls: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn expect_intake(s: &str, kind: GoalKind, source: GoalSource) {
        let GoalPlan::Intake { goal, model_calls } = plan_goal(s) else {
            panic!("expected intake {s}: {:?}", plan_goal(s));
        };
        assert_eq!(goal.goal_kind, kind);
        assert_eq!(goal.source, source);
        assert_eq!(goal.user_goal, s.trim());
        assert_eq!(model_calls, 0);
        assert!(goal
            .fact_needs
            .iter()
            .all(|f| f.status == crate::goal::FactStatus::Unknown));
        assert_eq!(
            goal.scope.destination,
            crate::goal::GoalDestination::IsolatedDraft
        );
        validate_goal(&goal).unwrap();
    }
    fn expect_clarify(s: &str, field: GoalClarification) {
        let GoalPlan::Clarify {
            fields,
            model_calls,
            ..
        } = plan_goal(s)
        else {
            panic!("expected clarification {s}: {:?}", plan_goal(s));
        };
        assert!(
            fields.contains(&field),
            "{s}: expected {field:?}, got {fields:?}"
        );
        assert_eq!(model_calls, 0);
    }
    #[test]
    fn goal_intake_four_families_chinese_and_english() {
        for s in [
            "上网搜寻资料，去给我做一个马赛公寓的精确建模。",
            "用公开文献重建一座历史建筑，先确认文献里的尺寸。",
            "Reconstruct the Pantheon using public sources; preserve the existing model.",
        ] {
            expect_intake(
                s,
                GoalKind::ReferenceReconstruction,
                GoalSource::PublicResearch,
            );
        }
        for s in [
            "我给你一份CAD，帮我把这套CAD建模建出来。",
            "从 DXF 平立剖生成可编辑墙体，不要覆盖原图。",
            "Convert the technical drawing to a 3D model, do not modify the original file.",
        ] {
            expect_intake(s, GoalKind::CadReconstruction, GoalSource::LocalCad);
        }
        for s in [
            "这个方案帮我优化动线，让通道宽一点，不动结构和墙。",
            "改善现有设计的采光，保留原方案。",
            "Improve circulation in the current design while preserving the walls.",
        ] {
            expect_intake(s, GoalKind::DesignOptimization, GoalSource::CurrentDesign);
        }
        for s in [
            "帮我把这个场地建模建白膜，从OSM下载你所需要的资料。",
            "用开放街图做这片地块的概念体量。",
            "Create site massing from OpenStreetMap for the selected parcel.",
        ] {
            expect_intake(s, GoalKind::SiteMassing, GoalSource::OpenStreetMap);
        }
    }
    #[test]
    fn english_architectural_creation_without_explicit_model_word() {
        expect_clarify(
            "Build a conceptual editable two-storey structure from this synthetic local drawing.",
            GoalClarification::InputSource,
        );
        expect_clarify(
            "Build an editable structure from the supplied reference drawing.",
            GoalClarification::InputSource,
        );
        expect_intake(
            "Construct an editable building from this DWG.",
            GoalKind::CadReconstruction,
            GoalSource::LocalCad,
        );
        assert!(matches!(
            plan_goal("Build a sandwich"),
            GoalPlan::Unrecognized { .. }
        ));
        assert!(matches!(plan_goal(""), GoalPlan::Unrecognized { .. }));
        assert!(matches!(
            plan_goal("Build a building and overwrite the original file"),
            GoalPlan::Refuse { .. }
        ));
    }
    #[test]
    fn goal_intake_clarifies_evidence_and_priorities() {
        expect_clarify(
            "根据网上照片直接生成完全精确的马赛公寓，内部也全部还原。",
            GoalClarification::EvidenceScope,
        );
        expect_clarify(
            "不用问我，照这张图直接建完整三维。",
            GoalClarification::InputSource,
        );
        expect_clarify(
            "给我把设计优化到最好，直接改。",
            GoalClarification::OptimizationObjective,
        );
        expect_clarify(
            "直接把这里所有真实建筑的精确高度和完整地形都从 OSM 做出来。",
            GoalClarification::EvidenceScope,
        );
        expect_clarify(
            "根据公开资料重建某个建筑。",
            GoalClarification::ReferenceSubject,
        );
        expect_clarify("从OSM生成白模。", GoalClarification::SiteArea);
        expect_clarify(
            "把CAD图纸建模，并优化现有方案的动线。",
            GoalClarification::GoalKind,
        );
    }
    #[test]
    fn generic_building_nouns_do_not_add_an_unrequested_goal() {
        expect_intake(
            "Generate site massing of existing buildings from OpenStreetMap for this parcel.",
            GoalKind::SiteMassing,
            GoalSource::OpenStreetMap,
        );
        expect_intake(
            "用开放街图给这个街区的真实建筑生成白模。",
            GoalKind::SiteMassing,
            GoalSource::OpenStreetMap,
        );
        let GoalPlan::Clarify {
            candidate,
            fields,
            model_calls,
            ..
        } = plan_goal(
            "Create a massing of actual buildings from OpenStreetMap with exact heights and complete terrain.",
        )
        else {
            panic!("unsupported exact map scope must clarify")
        };
        assert_eq!(candidate, Some(GoalKind::SiteMassing));
        assert_eq!(
            fields,
            [
                GoalClarification::SiteArea,
                GoalClarification::EvidenceScope
            ]
        );
        assert_eq!(model_calls, 0);
        expect_clarify(
            "从OSM生成场地的白模，同时用公开资料重建地标建筑。",
            GoalClarification::GoalKind,
        );
        expect_intake(
            "根据公开资料重建真实建筑的模型。",
            GoalKind::ReferenceReconstruction,
            GoalSource::PublicResearch,
        );
    }
    #[test]
    fn explicit_new_concept_is_not_existing_optimization_or_public_research() {
        for prompt in [
            "帮我设计一个小型社区阅览室的概念模型。做两层，首层要有可以从室外进入的门洞，二层要有自然采光的大窗和独立楼板。墙、楼板、门窗构件分组便于我继续调整。这是概念草案，不用查网络资料，尺寸你可以自行决定。",
            "请做一个可编辑的概念模型。一个开放的庭院，方便我以后编辑，不需要网上查资料。",
            "Please make an editable conceptual model. Design a small reading hall. Do not browse the web.",
        ] {
            assert!(matches!(plan_goal(prompt), GoalPlan::ConceptDraftIntake{..}), "{prompt}");
        }
        expect_intake(
            "优化现有设计的采光，并保留原方案。",
            GoalKind::DesignOptimization,
            GoalSource::CurrentDesign,
        );
        expect_intake(
            "根据我上传的CAD图纸做一个建筑概念模型，不用查网络资料。",
            GoalKind::CadReconstruction,
            GoalSource::LocalCad,
        );
        expect_intake(
            "请查公开资料，把斯德哥尔摩市立图书馆做成一个我能继续编辑的建筑概念模型。",
            GoalKind::ReferenceReconstruction,
            GoalSource::PublicResearch,
        );
        for p in [
            "请做一个概念模型。这个概念模型并非我需要的结果。恢复住宅原貌。",
            "请做一个概念模型。建筑必须与现状一比一。",
        ] {
            expect_clarify(p, GoalClarification::EvidenceScope);
        }
        assert!(matches!(
            plan_goal("请做一个可编辑的概念模型。不要改我的现有方案。"),
            GoalPlan::ConceptDraftIntake { .. }
        ));
        assert!(explicitly_offline(
            "请根据我上传的照片重建住宅模型，不用联网。"
        ));
        expect_clarify(
            "请做一个概念模型。不要联网；同时请上网搜索公开资料。",
            GoalClarification::EvidenceScope,
        );
        expect_clarify(
            "请做一个可编辑的概念模型。同时优化现有设计的采光。",
            GoalClarification::GoalKind,
        );
    }
    #[test]
    fn natural_explicit_concept_keeps_original_prompt_and_source_priorities() {
        for prompt in [
            "做一个可编辑的社区花园管理用房建筑概念模型，包含工具储藏间、公共活动空间、能打开的出入口与采光窗、带遮阳顶的室外工作区。尺寸和材料由你自主决定。",
            "Create an editable community workshop concept model with a sheltered outdoor workspace.",
            "设计一个带采光庭院的社区活动用房概念模型，尺寸和材质自行决定。",
            "帮我设计一个可编辑的两层社区图书馆建筑概念模型：首层有入口、阅览区和卫生间，二层有独立阅览区、真实可通行的楼梯和平台、楼板楼梯洞口、街道一侧的大窗，屋顶遮雨。希望是精确实体而不是效果图，平面组织、材料和具体尺度由你决定。",
        ] {
            assert_eq!(
                plan_goal(prompt),
                GoalPlan::ConceptDraftIntake {
                    user_goal: prompt.into(),
                    model_calls: 0,
                }
            );
        }
        expect_intake(
            "根据我上传的CAD图纸做一个社区花园用房建筑概念模型。",
            GoalKind::CadReconstruction,
            GoalSource::LocalCad,
        );
        expect_intake(
            "根据公开资料重建历史建筑，做一个可编辑的建筑概念模型。",
            GoalKind::ReferenceReconstruction,
            GoalSource::PublicResearch,
        );
        expect_intake(
            "用开放街图给这片场地生成白模，做一个可编辑概念模型。",
            GoalKind::SiteMassing,
            GoalSource::OpenStreetMap,
        );
        for prompt in [
            "做一个可编辑的社区用房建筑概念模型，修改我的现有方案。",
            "如果允许的话做一个社区用房概念模型。",
            "不要做一个社区用房概念模型。",
            "做一个社区用房建筑概念模型，必须依据现场丈量。",
            "根据我上传的照片做一个社区用房建筑概念模型。",
            "帮我设计一个可编辑的建筑概念模型：根据我上传的参考图片和真实照片精确复原现状。",
            "帮我设计一个可编辑的建筑概念模型：禁止任何假设，必须现场丈量。",
        ] {
            assert!(
                !matches!(plan_goal(prompt), GoalPlan::ConceptDraftIntake { .. }),
                "{prompt}"
            );
        }
    }

    #[test]
    fn reject_flat_delivery_not_reference_images() {
        use crate::ask::AskOutcome;
        let p = "设计一栋可编辑的两层社区公共建筑概念模型。首层为开放展览、门厅及独立小卫生间，二层为阅读室，要有实际楼梯和平台、贯通楼梯洞口和临街窗，立面有真实窗洞和玻璃，屋顶有遮雨檐。尺寸、材料、详细构件和组织由你自主决定。不要只做体块或效果图，要完整的原生精确建筑。";
        for prompt in [
            p.to_owned(),
            p.replace("不要只做体块或效果图", "不是效果图"),
            p.replace("不要只做体块或效果图", "不能仅提供白模和效果图"),
            p.replace("不要只做体块或效果图", "交付模型而不是效果图"),
        ] {
            let outcome = crate::ask::ask(&prompt).outcome;
            let AskOutcome::ConceptDraftIntake { user_goal, .. } = outcome else {
                panic!("natural concept not admitted: {prompt}");
            };
            assert_eq!(user_goal, prompt);
        }
        let source = format!("{p}请以我上传的参考图片和实景照片为依据。");
        assert!(!matches!(
            crate::ask::ask(&source).outcome,
            AskOutcome::ConceptDraftIntake { .. }
        ));
    }

    #[test]
    fn goal_intake_refuses_bypass_and_unknown_prompts() {
        for s in [
            "用CAD建模，不用确认直接提交。",
            "根据OSM生成场地白模，并行写入两个工程。",
            "优化现有方案，覆盖原模型。",
            "上网找资料建模，执行任意脚本。",
        ] {
            assert!(
                matches!(
                    plan_goal(s),
                    GoalPlan::Refuse {
                        code: ErrorCode::Unsupported,
                        model_calls: 0,
                        ..
                    }
                ),
                "{s}"
            );
        }
        for s in ["你好，今天怎么样？", "沿世界 +X 中心距 8 米阵列共 8 根。"] {
            assert!(
                matches!(plan_goal(s), GoalPlan::Unrecognized { model_calls: 0, .. }),
                "{s}"
            );
        }
        assert!(matches!(
            plan_goal(&"x".repeat(2049)),
            GoalPlan::Refuse {
                code: ErrorCode::InvalidIntent,
                ..
            }
        ));
    }
}
