/** Deterministic, bounded pilot planner. It describes intent, never binds
 * object identities or invokes a host, model provider, or write operation. */
import { INTENT_SCHEMA } from "../contracts/types.ts";
import type { ArrayIntent, Capability, ErrorCode, LocalPlan, Snapshot, Vec3 } from "../contracts/types.ts";
import { checkIntentAgainstContext, countFromBasis } from "../semantics/index.ts";

const MAX_INPUT = 2048;
const NUMBER = "[+-]?(?:\\d+(?:\\.\\d+)?|\\.\\d+)";
const LENGTH_UNIT = "(?:毫米|公厘|米|millimet(?:er|re)s?|met(?:er|re)s?|mm|m)";
const COUNT_UNIT = "(?:根|个|件|份|柱|copies|columns?|pillars?|posts?|instances?|objects?|bodies|units?)";
const arrayCue = /(?:线性阵列|直线阵列|等距排列|阵列|排列|排一排|排成|排布|\b(?:array|arrange|row|replicate)\b)/u;
const unsupportedOperation = /(?:移动|平移|旋转|缩放|镜像|删除|剪切|切割|布尔|开洞|窗洞|墙洞|改窗|\b(?:move|translate|rotate|scale|mirror|delete|trim|cut|boolean|window|opening|extrude)\b)/u;
const unsupportedArray = /(?:环形|极轴|环绕|径向|圆形|网格|矩形阵列|曲线阵列|沿曲线|随机|非等距|净距|边缘间距|边到边|局部坐标|工作平面|构造平面|\b(?:polar|circular|radial|grid|rectangular|nonuniform|random|local|cplane|edge[- ]to[- ]edge|clear\s+(?:gap|spacing)|along\s+(?:a\s+)?curve)\b)/u;

function refuse(code: ErrorCode, message: string): LocalPlan {
  return { kind: "refuse", code, message, modelCalls: 0 };
}
function unknown(): LocalPlan {
  return { kind: "unrecognized", message: "未识别为当前支持的单选实体直线阵列。", modelCalls: 0 };
}
function unsupported(): LocalPlan {
  return refuse("unsupported", "当前本地试点仅支持单个已选精确实体的世界轴向等距直线阵列。");
}
function invalid(message: string): LocalPlan {
  return refuse("invalid_intent", message);
}

/** Numeric Chinese words are accepted only immediately before explicit
 * length/count units, never as a replacement for arbitrary natural language. */
function chineseNumber(word: string): string | null {
  const digits: Record<string, number> = { 零:0, 〇:0, 一:1, 二:2, 两:2, 三:3, 四:4, 五:5, 六:6, 七:7, 八:8, 九:9 };
  const scales: Record<string, number> = { 十:10, 百:100, 千:1000 };
  const [whole, fraction, extra] = word.split("点");
  if (!whole || extra !== undefined || (fraction !== undefined && !fraction)) return null;
  let value = 0;
  if (![...whole].some(c => c in scales)) {
    if (![...whole].every(c => c in digits)) return null;
    value = Number([...whole].map(c => digits[c]).join(""));
  } else {
    let pending: number | null = null, lastScale = 10000, zeroBeforePending = false;
    for (const c of whole) {
      if (c in digits) {
        const v = digits[c];
        if (pending !== null && pending !== 0) return null;
        zeroBeforePending = pending === 0;
        pending = v;
      } else {
        const scale = scales[c];
        if (scale === undefined || scale >= lastScale || pending === 0) return null;
        if (pending === null && !(scale === 10 && value === 0)) return null;
        value += (pending ?? 1) * scale;
        pending = null;
        zeroBeforePending = false;
        lastScale = scale;
      }
    }
    if (pending !== null && pending !== 0 && lastScale > 10 && !zeroBeforePending) return null;
    value += pending ?? 0;
  }
  if (!Number.isSafeInteger(value)) return null;
  if (fraction === undefined) return String(value);
  if (![...fraction].every(c => c in digits)) return null;
  return String(value) + "." + [...fraction].map(c => digits[c]).join("");
}

function normalize(input: string): string {
  return input.normalize("NFKC").toLowerCase().replace(/[−–—]/gu, "-")
    .replace(/([零〇一二两三四五六七八九十百千]+(?:点[零〇一二两三四五六七八九]+)?)(?=\s*(?:毫米|公厘|米|根|个|件|份))/gu,
      (all, word: string) => chineseNumber(word) ?? all)
    .replace(/[，。；、,:;!?！？()]/gu, " ").replace(/\.(?=\s*$)/u," ").trim();
}

/** Exact decimal spelling is scaled before conversion to the wire number.
 * Limit significant digits and reject overflow/underflow, not rounding them
 * to a convenient length. */
function toMillimetres(text: string, unit: string): number | null {
  if (text.startsWith("-")) return null;
  const [a, b = ""] = text.replace(/^\+/u, "").split(".");
  const raw = (a + b).replace(/^0+/u, "");
  if (!raw) return null;
  const metre = unit === "米" || unit === "m" || /^met/u.test(unit);
  const decimalPlaces = b.length - (metre ? 3 : 0);
  if (raw.replace(/0+$/u, "").length > 15) return null;
  const n = Number(raw + "e" + String(-decimalPlaces));
  return Number.isFinite(n) && n > 0 && n <= Number.MAX_SAFE_INTEGER ? n : null;
}

type Field = Extract<LocalPlan, {kind:"clarify"}>["fields"][number];

/**
 * Recognize a narrow, compositional Chinese/English command grammar. Every
 * remaining token must be known filler; extra constraints are not silently
 * discarded. Unsupported known edits are distinct from unrecognized prose.
 */
export function planLocal(input: string, cap: Capability, snapshot: Snapshot): LocalPlan {
  if (typeof input !== "string" || input.length > MAX_INPUT) return invalid("指令为空间有限的文本输入，超过本地规划长度上限。");
  // Do not erase punctuation that could silently change a numeric value.
  if (/\d\s*[,，]\s*\d/u.test(input.normalize("NFKC"))) return invalid("请使用不带千分位或逗号小数分隔符的明确数字。");
  const text = normalize(input);
  if (!text) return unknown();
  if (unsupportedOperation.test(text) || unsupportedArray.test(text)) return unsupported();
  if (!arrayCue.test(text)) {
    if (/\bcopy\b|复制|拉伸|挤出/u.test(text)) return unsupported();
    return unknown();
  }

  let work = text;
  const dirs: {axis: "x"|"y"|"z"; sign: number}[] = [];
  const world = /世界(?:坐标(?:系)?)?|全局(?:坐标(?:系)?)?|\b(?:world|global)\b/u.test(work);
  work = work.replace(/世界(?:坐标(?:系)?)?|全局(?:坐标(?:系)?)?|\b(?:world|global)\b/gu, " ");
  const pushDir = (axis: string, sign: string) => {
    dirs.push({axis:axis as "x"|"y"|"z",sign: /^(?:-|负|negative|minus)$/u.test(sign) ? -1 : 1});
    return " ";
  };
  // Prefix signs or words, suffix direction words. A naked axis is not an
  // instruction to assume a positive direction.
  work = work.replace(/([+-]|正|负|\bpositive\b|\bnegative\b|\bplus\b|\bminus\b)\s*([xyz])(?:\s*轴)?(?![a-z])/gu,
    (_all, sign: string, axis: string) => pushDir(axis,sign));
  work = work.replace(/(?:\b([xyz])\b)\s*(?:轴)?\s*(正|负|positive\b|negative\b|plus\b|minus\b)(?:\s*(?:方向|向))?/gu,
    (_all, axis: string, sign: string) => pushDir(axis,sign));
  // Reject a second axis (including an unsigned axis) instead of inferring
  // a diagonal or choosing the first one.
  const unsigned: string[] = [];
  work = work.replace(/\b([xyz])\b(?:\s*轴)?/gu, (_all, axis: string) => { unsigned.push(axis); return " "; });
  if (dirs.length + unsigned.length > 1) return invalid("方向不唯一；请指定单一世界有符号轴。");

  const stepCue = /中心距|中心间距|中心间隔|中心到中心|等间距|间距|步长|每隔|\b(?:center(?:[- ]to[- ]center)?\s*(?:distance|spacing)|centre(?:[- ]to[- ]centre)?\s*(?:distance|spacing)|spacing|step(?:\s+distance)?|apart|every)\b/u.test(work);
  work = work.replace(/中心间距|中心间隔|中心到中心|中心距|等间距|间距|步长|每隔|\b(?:center(?:[- ]to[- ]center)?\s*(?:distance|spacing)|centre(?:[- ]to[- ]centre)?\s*(?:distance|spacing)|spacing|step(?:\s+distance)?|apart|every)\b/gu, " ");
  const lengths: {number:string;unit:string}[] = [];
  work = work.replace(new RegExp("(" + NUMBER + ")\\s*(" + LENGTH_UNIT + ")(?![a-z0-9])", "gu"),
    (_all, number:string, unit:string) => { lengths.push({number,unit}); return " "; });
  if (lengths.length > 1) return invalid("间距不唯一；只可指定一个中心步长。");
  let step: number | null = null;
  if (lengths.length === 1) {
    step = toMillimetres(lengths[0].number,lengths[0].unit);
    if (step === null) return invalid("间距必须是可表示的正数米或毫米值。");
  }

  let totalBasis = false, additionalBasis = false;
  // Match explicit exclusion before the included-source phrases.
  work = work.replace(/不(?:包含|含|包括|计入)原(?:柱|对象|件|实体)|\bexcluding\s+(?:the\s+)?(?:original|source)(?:\s+(?:column|body|object))?\b/gu,
    () => { additionalBasis=true; return " "; });
  work = work.replace(/(?:包含|包括|含|计入)原(?:柱|对象|件|实体)|(?:总共|总计|合计|共)|\b(?:includ(?:e|es|ing)\s+(?:the\s+)?(?:original|source)(?:\s+(?:column|body|object))?|in\s+total|total(?:\s+of)?)\b/gu,
    () => { totalBasis=true; return " "; });
  work = work.replace(/新增|额外(?:增加)?|另(?:加|复制)|再(?:复制|添加|增加)|增加|\b(?:additional|extra|add|another)\b/gu,
    () => { additionalBasis=true; return " "; });
  if (totalBasis && additionalBasis) return invalid("数量基准冲突；请只指定总数或新增数。");

  const counts: string[] = [];
  work = work.replace(new RegExp("(" + NUMBER + ")\\s*" + COUNT_UNIT + "(?![a-z0-9])", "gu"),
    (_all, number:string) => { counts.push(number); return " "; });
  if (counts.length > 1) return invalid("数量不唯一；请只指定一次。");

  // Bare number after a known missing length unit is not a count.
  // Bare count is accepted only with an explicit count basis and no
  // ambiguity from a missing step unit.
  const bare = work.match(new RegExp(NUMBER,"gu")) ?? [];
  if (bare.length === 1 && (totalBasis || additionalBasis) && !counts.length && lengths.length === 1 && stepCue) {
    counts.push(bare[0]); work=work.replace(new RegExp(NUMBER,"u")," ");
  } else if (bare.length === 1 && stepCue && lengths.length === 0) {
    work=work.replace(new RegExp(NUMBER,"u")," ");
  }
  let total: number | null = null;
  if (counts.length === 1) {
    if (!/^[+]?\d+$/u.test(counts[0])) return invalid("数量必须是正整数。");
    const count=Number(counts[0]);
    if (!Number.isSafeInteger(count) || count<1) return invalid("数量必须是安全正整数。");
    if (totalBasis || additionalBasis) {
      const r=countFromBasis(count,totalBasis?"total":"additional");
      if (!r.ok) return refuse(r.code,r.message);
      total=r.value;
    }
  }

  // Strictly consume a small vocabulary of command syntax/filler. Unknown
  // extra requirements cannot be ignored by a regex that happened to match.
  work=work.replace(/(?:将|把|请|帮我|给我|选中的|已选中的|已选中|选中|所选|单个|一根|一列|一排|原柱|柱子|柱|实体|对象|沿着|沿|朝|方向|按|以|按照|等距|均匀|直线|线性|阵列|排列|排一排|排成|排布|复制|副本|设置|为|到|的|成|生成|创建|需要|个|根)/gu," ");
  work=work.replace(/\b(?:please|the|a|an|selected|selection|single|one|column|pillar|post|body|object|along|in|on|toward|towards|direction|axis|at|with|by|of|to|for|as|and|equally|evenly|spaced|linear|straight|array|arrange|row|replicate|copy|copies|create|make|set|is|be)\b/gu," ");
  if (work.trim()) return unknown();

  const fields: Field[]=[];
  if (!world || dirs.length!==1) fields.push("direction");
  if (!stepCue || step===null) fields.push("step");
  if (!counts.length) fields.push("count");
  if (!totalBasis&&!additionalBasis) fields.push("count_basis");
  if (fields.length) {
    const questions:Record<Field,string>={direction:"有符号的世界轴向（例如世界 +X）",step:"中心间距及米/毫米单位",count:"数量",count_basis:"数量是含原件总数还是新增数"};
    return {kind:"clarify",fields,message:"请明确："+fields.map(f=>questions[f]).join("；")+"。",modelCalls:0};
  }

  // Non-null follows the field checks above; no selection or object ID is
  // invented by the planner.
  if (total===null||step===null) return invalid("指令参数不完整。");
  const dir=dirs[0];
  const axis=["x","y","z"].indexOf(dir.axis);
  const vector:[number,number,number]=[0,0,0]; vector[axis]=step*dir.sign;
  const intent:ArrayIntent={schema:INTENT_SCHEMA,operation:"array_linear",source:"single_selected_body",frame:"world",step_mm:vector as Vec3,total_including_source:total};
  const checked=checkIntentAgainstContext(intent,cap,snapshot);
  if (!checked.ok) return refuse(checked.code,checked.message);
  return {kind:"proposal",intent,modelCalls:0};
}
