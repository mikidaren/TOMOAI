"""Renderer tests use only inline synthetic evidence."""

import math
import unittest
from xml.etree import ElementTree as ET

from diagnostic_view import render


def sample():
    changes = [
        {"kind": name, "previous": 50, "score": 50 + delta, "delta": delta}
        for name, delta in zip(
            ("Beam", "Slab", "Column", "Wall", "Door", "Window", "Stair", "Railing"),
            (3, 4, 8, 6, 2, 1, -7, -4),
            strict=True,
        )
    ]
    return {
        "total": 46.5,
        "status": "scored",
        "alignment": {
            "shift": [80, -120],
            "angle_deg": 90,
            "mirrored": True,
            "support": 8,
            "confidence": 0.8,
            "ambiguous": True,
        },
        "levels": [
            {"storey": "B1", "dz_mm": -50, "count": 3},
            {"storey": "G", "dz_mm": 45, "count": 5},
        ],
        "confusion": [
            {
                "reference": 123,
                "candidate": 99,
                "expected": "Stair",
                "actual": "Slab",
                "storey": "G",
            }
        ],
        "issues": [
            {
                "code": "missing_landing",
                "severity": "error",
                "message": "未定义平台",
                "id": 99,
            }
        ],
        "changes": changes,
        "plan": [
            {
                "id": i,
                "kind": "Wall",
                "storey": "G" if i <= 2 else "B1",
                "outline": [[-1, 2], [500, 100], [40, 22]],
                "state": state,
            }
            for i, state in enumerate(("fn", "fp", "match", "fn"))
        ],
        "missing": [{"id": 101, "kind": "Door", "storey": "G", "name": "入口"}],
        "extra": [{"id": 206, "kind": "Stair", "storey": "G", "name": "错层"}],
    }


class ReportTests(unittest.TestCase):
    def test_floor_plans_and_class_signals(self):
        html, md = render({"楼梯": sample()})
        self.assertEqual(render({"楼梯": sample()}), (html, md))
        self.assertEqual(html.count("<svg "), 2)
        svg = ET.fromstring(html[html.index("<svg ") : html.index("</svg>") + 6])
        self.assertEqual([p.attrib["class"] for p in svg], ["match", "fn", "fp"])
        self.assertIn("-1.00,-2.00", svg[0].attrib["d"])
        self.assertIn('<tr class="bad"><td>B1', html)
        self.assertNotIn('<tr class="bad"><td>G</td><td>+45.00', html)
        for text in (
            "ΔX +80.00",
            "ΔY -120.00",
            "90.00°",
            "有多解",
            "-50.00 mm",
            "镜像",
            "80.0%",
            "入口",
            "错层",
            "Stair -7.00",
            "Railing -4.00",
            "回归警报",
            "提分 Top 5",
        ):
            self.assertIn(text, md)
        self.assertIn("missing_landing", html)
        self.assertIn("Column +8.00", md)
        self.assertNotIn("Window +1.00", md)
        self.assertIn("水平凸包", html)
        self.assertIn("未作配准", html)

    def test_escaping(self):
        row = sample()
        name = '"><script>alert("bad")</script>\n[link](remote)'
        row["plan"][0]["kind"] = name
        row["plan"][0]["storey"] = name
        row["issues"][0]["message"] = name
        row["missing"][0]["name"] = name
        html, md = render({name: row})
        for value in (html, md):
            self.assertNotIn("<script", value)
            self.assertIn("&lt;script&gt;", value)
        self.assertNotIn("[link](remote)", md)
        self.assertIn("default-src 'none'", html)
        self.assertNotIn(" src=", html)

    def test_invalid_geometry_and_no_previous(self):
        row = sample()
        row["plan"][0]["outline"] = [[math.nan, 0], [0, 0]]
        row["changes"] = [
            {"kind": "Slab", "score": 56.1, "previous": None, "delta": None}
        ]
        html, md = render(
            {"no prior": row, "invalid": {"status": "invalid_reference", "total": None}}
        )
        self.assertIn("无效轮廓 1", html)
        self.assertNotIn("nan,", html)
        self.assertNotIn("回归警报", md)
        self.assertIn("暂无可比较的上一版", html)
        self.assertIn("— / 100", md)
        self.assertNotIn("<article", render({})[0])
