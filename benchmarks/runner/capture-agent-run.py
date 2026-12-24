#!/usr/bin/env python3
"""Private local benchmark recorder. Runs one explicitly chosen product command.
No automatic retry, model switching or claimed model identity from transport alone.
"""
import hashlib, json, os, pathlib, subprocess, sys, time

P = pathlib.Path
MAX_SAFE = 2**53 - 1
VALUES = {"--provider", "--model", "--curl", "--curl-sha256", "--timeout-seconds",
          "--local-port", "--expected-model", "--cancel-file", "--research-root",
          "--pdf-text-tool", "--pdf-text-tool-sha256", "--native-cli", "--native-sha256", "--out"}
SWITCHES = {"--allow-public-text", "--allow-public-research", "--allow-isolated-draft",
            "--allow-researched-assumption-draft"}
COUNTERS = ("prompt_tokens", "completion_tokens", "total_tokens")


def digest(b):
    return hashlib.sha256(b).hexdigest()


def require(ok, msg):
    if not ok:
        raise RuntimeError(msg)


def checked_argv(cmd):
    require(len(cmd) >= 2 and P(cmd[0]).is_absolute()
            and cmd[1] == "agent-compatible-build", "explicit product build CLI only")
    i, seen, vals = 2, set(), {}
    while i < len(cmd):
        flag = cmd[i]
        require(flag in VALUES or flag in SWITCHES, "unrecognized product CLI option")
        require(flag not in seen, "duplicate product CLI option")
        seen.add(flag)
        i += 1
        if flag in VALUES:
            require(i < len(cmd) and not cmd[i].startswith("--"), "missing CLI option value")
            vals[flag] = cmd[i]
            i += 1
    require("--out" in vals, "explicit new draft path required")
    return P(vals["--out"]), vals.get("--provider")


def bounded_bytes(p, cap):
    require(p.is_file() and not p.is_symlink(), "regular local artifact required")
    size = p.stat().st_size
    require(0 < size <= cap, "local artifact cap")
    with p.open("rb") as f:
        raw = f.read(cap + 1)
    require(len(raw) == size, "local artifact changed")
    return raw


def cli_digest(path):
    require(path.is_absolute() and path.is_file() and not path.is_symlink(),
            "regular local CLI executable required")
    size = path.stat().st_size
    require(0 < size <= 256 * 1024 * 1024, "CLI executable size limit")
    h, count = hashlib.sha256(), 0
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            count += len(chunk)
            require(count <= 256 * 1024 * 1024, "CLI executable size limit")
            h.update(chunk)
    require(count == size, "CLI executable size changed")
    return h.hexdigest()


def valid_usage(u):
    return (isinstance(u, dict)
            and all(type(u.get(k)) is int and 0 <= u[k] <= MAX_SAFE for k in COUNTERS)
            and u["prompt_tokens"] + u["completion_tokens"] == u["total_tokens"])


def usage_summary(rows, attempts):
    require(isinstance(rows, list) and all(isinstance(x, dict) for x in rows), "invalid receipts")
    ok_attempts = type(attempts) is int and 0 <= attempts <= 255
    if not ok_attempts:
        attempts = None
    us = [x["reported_usage"] for x in rows if valid_usage(x.get("reported_usage"))]
    total = sum(u["total_tokens"] for u in us) if us else None
    complete = (ok_attempts and attempts > 0 and len(rows) == attempts
                and all(x.get("usage_complete") is True and valid_usage(x.get("reported_usage"))
                        for x in rows))
    return attempts, total, complete


def artifact_summary(out, nd, ph, outcome):
    """Only independently bound known product artifact contracts; no path discovery."""
    specs = [
        (out / "result.json", "tomoai.parametric-building-isolated-result/1",
         out / "building-plan.json", out / "native/document/master.checkpoint.json",
         out / "recipe.json"),
        (out / "agent-draft-result.json", "tomoai.agent-isolated-draft/1",
         out / "agent-candidate.json", out / "document/master.checkpoint.json", None),
    ]
    for report, schema, plan, cp, recipe in specs:
        if not report.is_file():
            continue
        raw = bounded_bytes(report, 8 * 1024 * 1024)
        observed = json.loads(raw)
        if observed.get("schema") != schema:
            return {"report_sha256": digest(raw), "known_contract": False}
        parametric = recipe is not None
        binding = nd.get("journal_binding" if parametric else "binding", {})
        native = nd.get("native_result", {}) if parametric else nd
        ok = {"schema": schema, "report_sha256": digest(raw),
              "matches_cli_native_draft": observed == nd,
              "original_prompt_sha256_matches": binding.get("original_prompt_sha256") == ph,
              "selected_receipt_id_matches": binding.get("receipt_id") == outcome.get("receipt_id"),
              "raw_arguments_sha256_independently_verified": None}
        if plan.is_file():
            psha = digest(bounded_bytes(plan, 8 * 1024 * 1024))
            ok["plan_sha256_matches"] = (binding.get("plan_sha256") == psha
                and nd.get("building_plan_sha256" if parametric else "candidate_sha256") == psha)
        if cp.is_file():
            cp_sha = digest(bounded_bytes(cp, 64 * 1024 * 1024))
            ok["checkpoint_sha256"] = cp_sha
            ok["native_checkpoint_sha256_matches"] = native.get("native_document", {}).get("native_checkpoint_sha256") == cp_sha
        if recipe is not None and recipe.is_file():
            ok["raw_arguments_sha256_independently_verified"] = binding.get("arguments_sha256") == digest(bounded_bytes(recipe, 8 * 1024 * 1024))
        return ok
    return None


def main():
    require(len(sys.argv) >= 6, "prompt file, new capture directory, explicit CLI required")
    pp, cap, cmd = P(sys.argv[1]), P(sys.argv[2]), sys.argv[3:]
    expected_cli, fixture = None, False
    if cmd and cmd[0] == "--cli-sha256":
        require(len(cmd) >= 4, "expected CLI SHA and command required")
        expected_cli, cmd = cmd[1], cmd[2:]
        require(len(expected_cli) == 64 and all(c in "0123456789abcdef" for c in expected_cli),
                "invalid expected CLI SHA")
    if cmd and cmd[0] == "--fixture-control":
        fixture, cmd = True, cmd[1:]
    require(pp.is_absolute(), "absolute trusted local prompt required")
    prompt = bounded_bytes(pp, 8192)
    require(cap.is_absolute() and not cap.exists() and not cap.is_symlink(), "new private capture required")
    out, provider = checked_argv(cmd)
    require(not fixture or provider == "local", "fixture control only for explicit loopback provider")
    require(out.is_absolute() and not out.exists() and not out.is_symlink()
            and out != cap and cap not in out.parents and out not in cap.parents,
            "separate new local draft")
    cli_sha = cli_digest(P(cmd[0]))
    require(expected_cli is None or cli_sha == expected_cli, "CLI pin mismatch before launch")
    os.umask(0o077)
    cap.mkdir(mode=0o700)

    def save(name, v):
        with (cap / name).open("xb") as f:
            f.write(json.dumps(v, ensure_ascii=False, separators=(",", ":")).encode())
            f.flush()
            os.fsync(f.fileno())

    ph = digest(prompt)
    save("started.json", {"schema": "tomoai.agent-benchmark-capture/1", "original_prompt_sha256": ph,
                         "prompt_bytes": len(prompt), "state": "started_result_unknown_no_replay",
                         "cli_sha256_before": cli_sha, "expected_cli_sha256": expected_cli,
                         "operator_declared_fixture_control": fixture, "automatic_replay_authorized": False})
    t0 = time.monotonic_ns()
    with (cap / "run.stdout.json").open("xb") as stdout, (cap / "run.stderr.txt").open("xb") as stderr:
        rc = subprocess.run(cmd, input=prompt, stdout=stdout, stderr=stderr, check=False).returncode
    elapsed_ms = (time.monotonic_ns() - t0) // 1_000_000
    try:
        after = cli_digest(P(cmd[0]))
    except (RuntimeError, OSError):
        after = None
    raw = bounded_bytes(cap / "run.stdout.json", 8 * 1024 * 1024)
    try:
        r = json.loads(raw)
        require(isinstance(r, dict), "not object")
    except Exception:
        save("terminal.json", {"state": "result_unparseable_no_replay", "exit_code": rc,
                               "elapsed_ms": elapsed_ms, "stdout_sha256": digest(raw),
                               "actual_geometry_generated": None})
        raise SystemExit(rc or 2)
    rows = r.get("provider_http_receipts")
    attempts = r.get("provider_boundary_attempts", r.get("actual_provider_attempts"))
    observed_rows = isinstance(rows, list)
    rows = rows if observed_rows else []
    attempts, usage, complete = usage_summary(rows, attempts)
    classification = ("offline_no_carrier" if attempts == 0
                      else "synthetic_loopback_control" if fixture
                      else "loopback_model_unverified" if provider == "local"
                      else "configured_remote_call_unverified")
    save("tool-transcript.json", {"schema": "tomoai.local-tool-transcript/1",
                                 "original_prompt_sha256": ph, "journal": r.get("mcp_journal"),
                                 "selected_outcome": r.get("outcome"),
                                 "source": "actual CLI stdout; journal hashes and IDs, not raw model replies"})
    n = r.get("native_draft")
    nd = n if isinstance(n, dict) else {}
    actual = artifact_summary(out, nd, ph, r.get("outcome") or {})
    save("terminal.json", {"state": "observed_cli_exit", "exit_code": rc, "elapsed_ms": elapsed_ms,
                           "stdout_sha256": digest(raw), "cli_sha256_after": after,
                           "cli_pin_verified": expected_cli is not None and expected_cli == cli_sha == after,
                           "cli_bytes_changed": after != cli_sha, "cli_mode": r.get("mode"),
                           "run_classification": classification, "provider_boundary_attempts": attempts,
                           "carrier_started_observed": sum(x.get("carrier_started") is True for x in rows) if observed_rows else None,
                           "valid_replies": sum(x.get("state") == "valid_reply" for x in rows) if observed_rows else None,
                           "transport_scope": r.get("transport_scope"),
                           "direct_remote_model_calls": r.get("actual_remote_model_calls"),
                           "reported_usage_total_partial_or_complete": usage, "reported_usage_complete": complete,
                           "fixture_reported_tokens": usage if fixture else None,
                           "authenticated_real_model_usage": None, "billing_verified": False,
                           "per_attempt": [{"state": x.get("state"), "http_status": x.get("http_status"),
                                            "elapsed_ms": x.get("elapsed_ms"), "first_content_ms": x.get("first_content_ms"),
                                            "reported_usage": {k: x["reported_usage"][k] for k in COUNTERS} if valid_usage(x.get("reported_usage")) else None,
                                            "usage_complete": x.get("usage_complete") is True and valid_usage(x.get("reported_usage"))} for x in rows],
                           "actual_geometry_generated": r.get("actual_geometry_generated"),
                           "native_result": actual, "automatic_replay_authorized": False})
    raise SystemExit(rc)


def self_test():
    row = lambda u, c=True: {"reported_usage": u, "usage_complete": c}
    zero = {"prompt_tokens": 0, "completion_tokens": 0, "total_tokens": 0}
    known = {"prompt_tokens": 12, "completion_tokens": 8, "total_tokens": 20}
    cases = [([], 0, (0, None, False)), ([row(zero)], 1, (1, 0, True)),
             ([row({"prompt_tokens": 0, "completion_tokens": True, "total_tokens": 1})], 1, (1, None, False)),
             ([row({"total_tokens": 20})], 1, (1, None, False)), ([row(known), row(None)], 2, (2, 20, False)),
             ([row(known, False)], 1, (1, 20, False)), ([row(known)], 2, (2, 20, False)),
             ([row(known)], True, (None, 20, False)),
             ([row({"prompt_tokens": 2, "completion_tokens": 3, "total_tokens": 6})], 1, (1, None, False)),
             ([row(known), row(zero)], 2, (2, 20, True))]
    for rows, attempts, want in cases:
        assert usage_summary(rows, attempts) == want
    base = [str(P.cwd() / "not-run"), "agent-compatible-build", "--out", str(P.cwd() / "new-draft")]
    assert checked_argv(base)[0].name == "new-draft"
    for suffix in [["--api-key", "synthetic"], ["--endpoint", "http://invalid"], ["--out", "duplicate"], ["--model"]]:
        try:
            checked_argv(base + suffix)
        except RuntimeError:
            pass
        else:
            raise AssertionError("invalid argv admitted")
    print("offline usage and argv checks passed; provider calls=0")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        main()
