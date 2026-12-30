# Diagnosing an IFC run

Run from tools/cad2bim-harness. All data and reports stay in private directories outside Git. The self-contained HTML opens directly without scripts, external fonts or a web server. The companion summary.md is suitable for review after checking names for sensitive content. diagnostics.json preserves all unpaired IDs, issue codes and component outlines.

```sh
python inject.py --out-dir FAULTS
python diagnose.py --cases-dir FAULTS --out-dir REVIEW
python diagnose.py --candidate CURRENT.ifc --reference TRUTH.ifc --previous OLD.ifc --out-dir SINGLE
python diagnose.py --cases-dir CASES --products-dir RUN/products --out-dir BATCH
```

Supply one folder or an immediate folder per case. Each contains reference.ifc, candidate.ifc and optionally prev_candidate.ifc. With --products-dir the candidate comes from CASE_NAME.ifc in that directory. Check E3 health.json first and use a dedicated output tree. Missing predictions are failures, not skipped cases. Exit 1 indicates at least one current case without a valid score. Missing or invalid previous files are reported separately. E1 class F1 deltas are percentage points. The total retains any hard validation penalty.

## Reading an alert

1. Read the original E1 score. Registration and level correction never change it.
2. XY maps reference to candidate in world mm. First reflect X if indicated, then rotate counterclockwise by a multiple of 90 degrees and add the reported translation. Confidence is matched-component Dice. Repeating bays, symmetric layouts or few surviving bodies can produce competing transforms. Treat ambiguous results as hypotheses.
3. Residual pairing uses 16 nearest neighbours with Z weighted by 0.2, a weighted 120 mm search radius, maximum XY and extent differences of 100 mm and up to 20% volume discrepancy. Lower-cost nonconflicting pairs win. Same-class pairs vote for the median candidate minus reference centre height per reference storey. Unassigned objects cannot establish a named datum. Large storey jumps may appear as missing and extra bodies.
4. After subtracting that median, a centre gap and size discrepancy at most 50 mm each and volume discrepancy at most 5% indicate a plausible match or class confusion. Inspect native issue codes for missing aggregate ownership and LANDING. Equal bounds and volume can conceal local shape differences.
5. SVG polygons are plan convex hulls in reference coordinates. Red and blue show unmatched or inconsistent components, not exact clipped differences. Legitimate splits and merges can trigger component alerts even with a perfect E1 union score. Use the unadjusted score and IFC IDs for final review.
