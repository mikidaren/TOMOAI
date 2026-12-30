"""Boundary, incomplete evidence and regression checks without invoking a CLI."""

import json
import math
from copy import deepcopy
from unittest import TestCase

from regression import CLASSES, ISOLATION, RSS_BYTES, TIME_MS, assess


def example():
    score = {
        "status": "scored",
        "candidate_issues": [],
        "reference_issues": [{"severity": "warning"}],
        "total": 85,
        "classes": {k: {"f1": 0.85} for k in CLASSES},
    }
    stage = {
        "isolation": ISOLATION[0],
        "exit_code": 0,
        "memory_exceeded": False,
        "timed_out": False,
        "elapsed_ms": TIME_MS,
        "peak_rss_bytes": RSS_BYTES,
    }
    digest = "f" * 64
    first = {
        "native_status": "verified",
        "native_issues": [],
        "validation": "valid",
        "issues": [],
        "provider_calls": 0,
        "complete": True,
        "sha256": digest,
        "model": stage,
        "lint": dict(stage, isolation=ISOLATION[1]),
    }
    row = {
        "attempts": [first, deepcopy(first)],
        "deterministic": True,
        "key": {"repeat": 2},
        "ok": True,
        "peak_rss_bytes": RSS_BYTES,
        "sha256": digest,
    }
    scores = {"left": score, "right": deepcopy(score)}
    health = {
        "schema": "cad2bim-health/1",
        "complete_claims": True,
        "status": "verified",
        "cases": {"left": row, "right": deepcopy(row)},
        "archive": {
            "count": 2,
            "sha256": "a" * 64,
            "bytes": 420,
            "files": {k + ".ifc": digest for k in scores},
        },
    }
    return scores, health


class Gate(TestCase):
    def test_boundaries_and_partial_claims(self):
        scores, health = example()
        scores["right"]["classes"]["Wall"]["f1"] = 0.65
        health["complete_claims"] = False
        health["cases"]["right"]["attempts"][1]["complete"] = False
        result = assess(scores, health)
        self.assertTrue(result["ok"], result)
        self.assertTrue(result["warnings"])
        self.assertEqual(result["mean"], 85)
        self.assertEqual(result["minimum_by_class"]["Wall"], 65)

    def test_one_low_cell_or_low_total_blocks(self):
        scores, health = example()
        scores["right"]["classes"]["Wall"]["f1"] = 0.64999
        scores["left"]["total"] = 84.99
        result = assess(scores, health)
        self.assertFalse(result["ok"])
        self.assertEqual(len(result["failures"]), 2)

    def test_second_attempt_independently_gated(self):
        for stage, key, value in [
            ("model", "elapsed_ms", TIME_MS + 1),
            ("model", "elapsed_ms", math.nan),
            ("lint", "peak_rss_bytes", RSS_BYTES + 1),
            ("lint", "timed_out", True),
            ("model", "memory_exceeded", True),
            ("lint", "isolation", "unavailable"),
            ("model", "isolation", "test"),
            ("model", "exit_code", 2),
            (None, "provider_calls", 1),
            (None, "provider_calls", False),
            (None, "validation", "invalid_candidate"),
            (None, "native_issues", [{"severity": "error"}]),
            (None, "native_status", "unverified"),
        ]:
            with self.subTest(stage=stage, key=key, value=value):
                scores, health = example()
                attempt = health["cases"]["left"]["attempts"][1]
                target = attempt[stage] if stage else attempt
                target[key] = value
                result = assess(scores, health)
                self.assertFalse(result["ok"])
                self.assertIn("attempt 2", result["failures"][0])

    def test_aggregate_not_computed_on_missing_or_invalid_input(self):
        for value in (None, True, 1.01, math.inf, math.nan):
            with self.subTest(value=value):
                scores, health = example()
                scores["right"]["classes"]["Door"]["f1"] = value
                result = assess(scores, health)
                self.assertFalse(result["ok"])
                self.assertIsNone(result["mean"])
                self.assertIsNone(result["minimum_by_class"]["Door"])
                json.dumps(result, allow_nan=False)
        scores, health = example()
        scores.pop("right")
        self.assertIsNone(assess(scores, health)["mean"])
        self.assertFalse(assess({}, {})["ok"])

    def test_incomplete_batch_or_broken_manifest(self):
        for fault in (
            "status",
            "archive",
            "missing",
            "hash",
            "case",
            "repeat",
            "determinism",
            "redline",
        ):
            with self.subTest(fault=fault):
                scores, health = example()
                case = health["cases"]["left"]
                if fault == "status":
                    health["status"] = "running"
                elif fault == "archive":
                    del health["archive"]
                elif fault == "missing":
                    del health["archive"]["files"]["left.ifc"]
                elif fault == "hash":
                    health["archive"]["files"]["left.ifc"] = "b" * 64
                elif fault == "case":
                    case["ok"] = False
                elif fault == "repeat":
                    case["attempts"].pop()
                elif fault == "determinism":
                    case["deterministic"] = False
                else:
                    scores["left"]["candidate_issues"] = [{"severity": "error"}]
                self.assertFalse(assess(scores, health)["ok"])

    def test_previous_regression_more_than_one_point(self):
        scores, health = example()
        old = deepcopy(scores)
        old["left"]["total"] = 86
        old["left"]["classes"]["Window"]["f1"] = 0.86
        self.assertTrue(assess(scores, health, old)["ok"])
        old["left"]["total"] = 86.01
        old["left"]["classes"]["Window"]["f1"] = 0.861
        self.assertEqual(len(assess(scores, health, old)["failures"]), 2)
        self.assertFalse(assess(scores, health, {})["ok"])
        old["left"]["total"] = math.nan
        self.assertFalse(assess(scores, health, old)["ok"])
