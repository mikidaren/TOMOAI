"""Pure E6 gate over E1 case results and one completed E3 health manifest."""

import math
import re

from geometry import CLASSES

TOTAL_MIN = 85
CLASS_MIN = 65
DROP_PP = 1
TIME_MS = 180_000
RSS_BYTES = 4_096 * 1024**2
ISOLATION = (
    "Windows AppContainer (zero capabilities, token-verified)",
    "Linux unshare (user, net, PID; namespace-verified)",
)


def _object(value):
    return value if isinstance(value, dict) else {}


def _bounded(number, maximum):
    return (
        not isinstance(number, bool)
        and isinstance(number, (int, float))
        and 0 <= number <= maximum
    )


def _clean(issues):
    return isinstance(issues, list) and all(
        _object(item).get("severity") == "warning" for item in issues
    )


def _score(label, row, failures):
    row = _object(row)
    classes = _object(row.get("classes"))
    total = row.get("total")
    if (
        row.get("status") != "scored"
        or not _clean(row.get("candidate_issues"))
        or not _clean(row.get("reference_issues"))
    ):
        failures.append(f"{label}: E1 status or red lines")
        return None
    f1 = {k: _object(classes.get(k)).get("f1") for k in CLASSES}
    if (
        not _bounded(total, 100)
        or set(classes) != set(CLASSES)
        or not all(_bounded(x, 1) for x in f1.values())
    ):
        failures.append(f"{label}: expected a finite total and eight class F1 values")
        return None
    return {"total": total, **{k: v * 100 for k, v in f1.items()}}


def _attempt(label, attempt, failures, warnings):
    a = _object(attempt)
    calls = a.get("provider_calls")
    if type(calls) is not int or calls != 0:
        failures.append(f"{label}: missing or nonzero provider_calls")
    if (
        a.get("validation") != "valid"
        or not _clean(a.get("issues"))
        or a.get("native_status") != "verified"
        or a.get("native_issues") != []
    ):
        failures.append(f"{label}: IFC validation or native lint failed")
    if a.get("complete") is not True:
        warnings.append(f"{label}: partial or unclaimed reconstruction")
    for stage in ("model", "lint"):
        run = _object(a.get(stage))
        if (
            type(run.get("exit_code")) is not int
            or run["exit_code"] != 0
            or run.get("memory_exceeded") is not False
            or run.get("timed_out") is not False
            or run.get("error")
            or run.get("isolation") not in ISOLATION
        ):
            failures.append(f"{label}: {stage} failed or missing isolation evidence")
        if not _bounded(run.get("peak_rss_bytes"), RSS_BYTES):
            failures.append(f"{label}: {stage} RSS missing or over {RSS_BYTES} bytes")
        if stage == "model" and not _bounded(run.get("elapsed_ms"), TIME_MS):
            failures.append(f"{label}: model time missing or over {TIME_MS} ms")


def _health(health, cases, failures, warnings):
    if health.get("schema") != "cad2bim-health/1" or health.get("status") != "verified":
        failures.append("Batch not verified")
    if health.get("complete_claims") is not True:
        warnings.append("Batch includes partial or unclaimed reconstruction")
    archive = _object(health.get("archive"))
    files = _object(archive.get("files"))
    if (
        type(archive.get("count")) is not int
        or archive["count"] != len(cases)
        or set(files) != {f"{key}.ifc" for key in cases}
        or type(archive.get("bytes")) is not int
        or archive["bytes"] <= 0
        or not re.fullmatch("[0-9a-f]{64}", str(archive.get("sha256")))
    ):
        failures.append("Missing or inconsistent archive metadata")
    for key, case in cases.items():
        case = _object(case)
        if case.get("ok") is not True:
            failures.append(f"{key}: batch case failed")
        digest = case.get("sha256")
        if (
            not re.fullmatch("[0-9a-f]{64}", str(digest))
            or files.get(f"{key}.ifc") != digest
        ):
            failures.append(f"{key}: missing or inconsistent archive entry")
        if not _bounded(case.get("peak_rss_bytes"), RSS_BYTES):
            failures.append(f"{key}: case RSS missing or over budget")
        attempts = case.get("attempts")
        if not isinstance(attempts, list) or not attempts:
            failures.append(f"{key}: missing attempts")
            continue
        repeat = _object(case.get("key")).get("repeat")
        if (
            type(repeat) is not int
            or len(attempts) != repeat
            or (repeat > 1 and case.get("deterministic") is not True)
        ):
            failures.append(f"{key}: missing or inconsistent repeats")
        for n, a in enumerate(attempts, 1):
            label = f"{key} attempt {n}"
            if _object(a).get("sha256") != digest:
                failures.append(f"{label}: mismatched IFC digest")
            _attempt(label, a, failures, warnings)


def assess(scores: dict, health: dict, previous: dict | None = None) -> dict:
    """Scores and previous are case maps. Only complete E1 matrices get aggregates."""
    failures = []
    warnings = []
    health = _object(health)
    cases = _object(health.get("cases"))
    scores = _object(scores)
    if not scores or scores.keys() != cases.keys():
        failures.append("Expected identical nonempty score and health case sets")
    _health(health, cases, failures, warnings)
    if previous is not None and _object(previous).keys() != scores.keys():
        failures.append("Previous score case set differs")
    matrix = []
    for key, row in scores.items():
        current = _score(key, row, failures)
        if not current:
            continue
        matrix.append(current)
        baseline = None
        if previous is not None:
            baseline = _score(f"{key} previous", _object(previous).get(key), failures)
        for name, value in current.items():
            minimum = TOTAL_MIN if name == "total" else CLASS_MIN
            if value < minimum:
                failures.append(f"{key} {name}: {value:.4f}% below {minimum}%")
            if baseline and baseline[name] - value > DROP_PP + 1e-10:
                failures.append(
                    f"{key} {name}: regression of {baseline[name] - value:.4f} pp"
                )
    complete = (
        bool(matrix) and len(matrix) == len(scores) and scores.keys() == cases.keys()
    )
    return {
        "ok": not failures,
        "failures": failures,
        "warnings": warnings,
        "mean": math.fsum(item["total"] for item in matrix) / len(matrix)
        if complete
        else None,
        "minimum_by_class": {
            k: min(item[k] for item in matrix) if complete else None for k in CLASSES
        },
    }
