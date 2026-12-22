"""Actual built host + pinned native public exav; no network/model or compiler."""
import hashlib,json,pathlib,subprocess,sys,tempfile
host,native,source=(pathlib.Path(v).resolve(strict=True) for v in sys.argv[1:])
sha=lambda p:hashlib.sha256(p.read_bytes()).hexdigest()
source_pin=sha(source)
assert source_pin=="ad78cc54ad3c52483040b71dcb5cafda6f3660bdc9f229e21b22ece2cc773815"
with tempfile.TemporaryDirectory(prefix="tomoai-exav-window-search-") as d:
    scratch=pathlib.Path(d)/"new"
    base=[host,"agent-review-cad-window-search","--native-cli",native,"--native-sha256",sha(native),
          "--source",source,"--source-sha256",source_pin,"--scratch",scratch]
    absent=subprocess.run(base,capture_output=True)
    assert absent.returncode==2 and not scratch.exists()
    actual=subprocess.run(base+["--confirm-local-cad-review"],capture_output=True)
    assert actual.returncode==0,(actual.stdout,actual.stderr)
    assert not scratch.exists()
    r=json.loads(actual.stdout)
    assert r["schema"]=="tomoai.cad-window-plan-search/1"
    assert r["source_sha256"]==source_pin and len(r["bundle_sha256"])==64
    assert r["state"]=="enumerated_within_profile" and r["work_units"]<1000
    assert (r["indexed_lines"],r["source_omissions"],r["native_session_omissions"])==(382,67,1)
    assert r["off_grid_occurrences"]==3
    assert r["six_line_unmatched_occurrences"]==2
    assert {p[-1]["handle"] for p in r["unmatched_plan_symbols"]}=={"11A","11C"}
    assert r["sill_mm"] is None and r["head_mm"] is None
    assert not r["three_dimensional_model"] and not r["project_write_authorized"]
    assert len(r["apertures"])==3
    got={}
    for a in r["apertures"]:
        assert a["state"]=="one_plan_candidate" and len(a["possibilities"])==1
        p=a["possibilities"][0]
        got[p["occurrence_path"][-1]["handle"]]=(a,p)
    assert set(got)=={"112","114","120"}
    a,p=got["112"]
    assert (a["axis"],a["jamb_stations_mm"],a["support_offsets_mm"],a["planar_gap_width_mm"])==("x",[3600,4500],[-150,150],900)
    assert p["outer_frame"]==[[116,0],[119,0],[120,0],[121,0]] and p["inside_tracks"]==[[117,0],[118,0]]
    s,=p["supports"]
    assert s["outer_stations_mm"]==[2900,6200]
    assert list(map(len,s["outside_jamb_aliases"]))==[3,3]
    assert [14,0] in s["outside_jamb_aliases"][0] and [15,0] in s["outside_jamb_aliases"][1]
    assert sha(source)==source_pin
    print("actual review CLI: 3 frame witnesses, 2 unmatched, 3 exact-grid exclusions; no heights/commit")
