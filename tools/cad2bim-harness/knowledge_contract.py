"""Read-only E5 checks for local, independently authored construction examples."""

import argparse
import hashlib
import json
from pathlib import Path

# Exact tag union. Expected IDs come from the curated family indexes, not tags.
QUERIES = {
    "Stair and Landing": ("stair",),
    "Railing and Guard": ("guardrail",),
    "Window and Curtain Wall": ("window", "curtain-wall"),
    "Roof and Parapet": ("roof",),
    "Foundation Footing and Raft": ("foundation",),
    "China Standard Practice Samples": ("标准做法",),
}

# Narrow use contexts. An attic entrance is not a general door size prior.
ROUTES = {
    "Beam": ("foundation", "grade-beam-depth", "Grade beams"),
    "Slab": ("roof", "roof-slab-depth", "Roof slabs"),
    "Column": ("foundation", "column-width-x", "Column at footing"),
    "Wall": ("window", "window-wall-depth", "Opening substrate"),
    "Door": ("roof", "entry-rough-width", "Attic entrance only"),
    "Window": ("curtain-wall", "mullion-pitch", "Curtain wall modules"),
    "Stair": ("stair", "riser-height", "Flight geometry"),
    "Railing": ("guardrail", "rail-height-vertical", "Vertical guard height"),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def local(base, name):
    path = (base / name).resolve(strict=True)
    require(path.is_relative_to(base) and path.is_file(), "Expected a local file")
    return path


def checked(path, expected):
    data = path.read_bytes()
    require(hashlib.sha256(data).hexdigest() == expected, f"SHA mismatch: {path.name}")
    return data


def keyed(items, field):
    keys = {x[field]: x for x in items}
    require(
        keys and len(keys) == len(items) and all(keys), f"Missing or duplicate {field}"
    )
    return keys


def inspect_link(link):
    members = keyed(link["members"], "key")
    params = keyed(link["parameters"], "key")
    evidence = set(link["evidence_keys"])
    require(all(evidence) and link["contacts"], "Missing evidence or contacts")
    for key, p in params.items():
        low, high = p["allowed_um"]
        value = p["value_um"]
        require(
            all(type(x) is int for x in (low, high, value))
            and low <= value <= high
            and p["evidence_key"] in evidence,
            f"Invalid micrometre range or evidence for {key}",
        )
    used = set()
    for edge in link["contacts"]:
        a, b = edge["a"], edge["b"]
        ends = {a["member"], b["member"]}
        require(
            len(ends) == 2
            and ends <= members.keys()
            and a["boundary_label"]
            and b["boundary_label"]
            and edge["evidence_key"] in evidence
            and edge["intent"]
            in {
                "bearing_transfer",
                "intended_touch",
                "clearance_required",
                "no_volume_overlap",
            },
            "Invalid contact",
        )
        if edge["intent"] == "bearing_transfer":
            normal = edge.get("source_normal_a_to_b") or []
            require(
                len(normal) == 3
                and all(type(n) is int for n in normal)
                and sum(map(abs, normal)) == 1,
                "Invalid bearing axis",
            )
        used.update(ends)
    return sorted(
        key for key in members.keys() - used if members[key]["role"] != "reference"
    )


def audit_card(root, entry, card):
    identifier = card["card_id"]
    spec = entry["manifest"]
    if isinstance(spec, dict):
        path, pin = spec["path"], spec["sha256"]
    else:
        path, pin = spec, entry["manifest_sha256"]
    manifest = local(root, path)
    (item,) = json.loads(checked(manifest, pin))["items"]
    sidecar = local(manifest.parent, item.get("sidecar_file") or item["sidecar"])
    link = json.loads(checked(sidecar, item["sidecar_sha256"]))
    canonical = json.dumps(
        card, sort_keys=True, separators=(",", ":"), ensure_ascii=False
    )
    sha = hashlib.sha256(canonical.encode()).hexdigest()
    require(
        identifier == item["card_id"] == link["card_id"]
        and sha == item["card_canonical_sha256"] == link["card_canonical_sha256"]
        and entry.get("card_canonical_sha256", sha) == sha,
        f"Incorrect card binding: {identifier}",
    )
    model = local(manifest.parent, item["model_file"])
    asset = link["asset"]
    require(
        asset["declared_units"] == item["units"] == "mm"
        and model.stat().st_size == asset["source_bytes"],
        "Invalid model size or units",
    )
    with model.open("rb") as source:
        require(
            hashlib.file_digest(source, "sha256").hexdigest() == asset["source_sha256"],
            "3DM SHA mismatch",
        )
    for ref in (entry, item):
        for field in ("source_bytes", "source_sha256"):
            require(
                ref.get(field, asset[field]) == asset[field], f"Inconsistent {field}"
            )
    require(
        entry.get("sidecar_sha256", item["sidecar_sha256"]) == item["sidecar_sha256"],
        "Inconsistent sidecar pin",
    )
    missing = inspect_link(link)
    return {
        "tags": card["tags"],
        "sidecar_sha256": item["sidecar_sha256"],
        "source_sha256": asset["source_sha256"],
        "parameters": keyed(link["parameters"], "key"),
        "members": len(link["members"]),
        "contacts": len(link["contacts"]),
        "unlinked_physical": missing,
    }


def retrieve(cards, tags):
    return sorted(
        identifier
        for identifier, item in cards.items()
        if set(tags).intersection(item["tags"])
    )


def audit(root):
    base = (root / "cards" / "Architectural Parametric Assemblies").resolve(strict=True)
    catalog = {}
    groups = {}
    for family in QUERIES:
        folder = base / family
        index = json.loads(local(folder, "family-index.json").read_bytes())
        raw = checked(
            local(folder, index["card_jsonl"]),
            index.get("raw_card_sha256") or index["card_jsonl_sha256"],
        )
        cards = keyed([json.loads(line) for line in raw.splitlines()], "card_id")
        entries = keyed(index["items"], "card_id")
        require(
            cards.keys() == entries.keys() and not catalog.keys() & cards.keys(),
            f"Inconsistent index: {family}",
        )
        groups[family] = set(entries)
        for identifier, card in cards.items():
            catalog[identifier] = audit_card(folder, entries[identifier], card)
    results = {}
    for family, tags in QUERIES.items():
        hits = retrieve(catalog, tags)
        expected = groups[family]
        results[family] = {
            "tags": tags,
            "retrieved": hits,
            "missing": sorted(expected - set(hits)),
            "unexpected": sorted(set(hits) - expected),
            "recall": len(expected.intersection(hits)) / len(expected),
        }
    routes = {}
    for kind, (tag, key, context) in ROUTES.items():
        eligible = [
            i
            for i in retrieve(catalog, [tag])
            if key in catalog[i]["parameters"] and not catalog[i]["unlinked_physical"]
        ]
        routes[kind] = {
            "context": context,
            "tag": tag,
            "key": key,
            "eligible_examples": eligible,
        }
    return {
        "schema": "knowledge-contract/1",
        "execution_authorized": False,
        "exact_tag_union": results,
        "cards": catalog,
        "routes": routes,
        "warnings": {
            i: c["unlinked_physical"]
            for i, c in catalog.items()
            if c["unlinked_physical"]
        },
        "ok": all(not r["missing"] and not r["unexpected"] for r in results.values())
        and all(r["eligible_examples"] for r in routes.values()),
    }


def guide(report):
    lines = [
        "# Local construction example lookup",
        "",
        (
            "Exact tags over six example families. Confirm scope and source evidence before use. "
            "Values and allowed bounds are editable model examples in µm, never normative limits, "
            "design defaults or execution approval. Prioritize the project drawings. "
            "Check applicable rules and conditions independently. Unlinked physical members exclude their card from lookup."
        ),
        "",
        "| Class | Scope | Tag | Parameter | Example | Value [min, max] µm |",
        "|---|---|---|---|---|---|",
    ]
    for kind, route in report["routes"].items():
        ids = route["eligible_examples"]
        value = "Unavailable"
        if ids:
            p = report["cards"][ids[0]]["parameters"][route["key"]]
            value = f"{p['value_um']} {p['allowed_um']}"
        lines.append(
            f"| {kind} | {route['context']} | {route['tag']} | {route['key']} | {ids[0] if ids else '—'} | {value} |"
        )
    lines.extend(["", "## Physical contact gaps", ""])
    for key, missing in report["warnings"].items():
        lines.append(f"- {key} — {', '.join(missing)}")
    return "\n".join(lines) + "\n"


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cases-dir", type=Path, required=True, help="knowledge root")
    parser.add_argument("--out-dir", type=Path, required=True)
    args = parser.parse_args(argv)
    out = args.out_dir.resolve()
    if out.is_relative_to(args.cases_dir.resolve()) or out.is_relative_to(
        Path(__file__).resolve().parents[2]
    ):
        parser.error("Write reports outside the repository and input tree")
    out.mkdir(parents=True, exist_ok=True)
    try:
        report = audit(args.cases_dir)
    except (ValueError, TypeError, KeyError, OSError, AttributeError) as exc:
        report = {"ok": False, "error": str(exc)}
    (out / "knowledge.json").write_text(
        json.dumps(report, ensure_ascii=False, indent=2) + "\n", encoding="utf8"
    )
    (out / "priors.md").write_text(
        guide(report) if report["ok"] else "Contract failed. See knowledge.json.\n",
        encoding="utf8",
    )
    return int(not report["ok"])


if __name__ == "__main__":
    raise SystemExit(main())
