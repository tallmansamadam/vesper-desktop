#!/usr/bin/env python3
"""Check that every Vesper implementation carries the same scene data.

Compares scene name, kind, brightness, white kelvin, colour and palette across:
  - native/src/scenes.rs   (Rust app: Windows + Linux .deb)
  - scenes.py              (Python/Tkinter original)
  - ../vesper-mobile/lib/scenes.dart   (Flutter: Android/iOS), if present

Usage:  python scripts/check_parity.py [--mobile PATH/TO/scenes.dart]
Exit status 1 if anything differs, so it can gate commits and CI.
Order is compared too: scene order is the on-screen order.
"""
import argparse, ast, re, sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def norm(kind, pct, kelvin=None, rgb=None, colors=None):
    return {
        "kind": kind,
        "pct": float(pct),
        "kelvin": int(kelvin) if kind == "white" else None,
        "rgb": tuple(rgb) if kind == "color" else None,
        "colors": tuple(tuple(c) for c in colors) if kind in ("palette", "walls") else None,
    }


def split_args(s):
    """Split on top-level commas, respecting (), [] and quotes."""
    out, depth, cur, q = [], 0, "", None
    for ch in s:
        if q:
            cur += ch
            if ch == q:
                q = None
            continue
        if ch in "\"'":
            q = ch; cur += ch; continue
        if ch in "([":
            depth += 1
        elif ch in ")]":
            depth -= 1
        if ch == "," and depth == 0:
            out.append(cur.strip()); cur = ""
        else:
            cur += ch
    if cur.strip():
        out.append(cur.strip())
    return out


def call_args(text, start):
    """text[start] is just after '('. Return (args_text, end_index)."""
    depth, i = 1, start
    while depth:
        c = text[i]
        if c in "([": depth += 1
        elif c in ")]": depth -= 1
        i += 1
    return text[start:i - 1], i


def ints(s):
    return [int(x) for x in re.findall(r"-?\d+", s)]


def load_rust(path):
    text = path.read_text()
    body = text[text.index("pub static SCENES"):]
    body = body[: body.index("\n];")]
    scenes = {}
    for m in re.finditer(r"\b(white|color|palette|walls)\(", body):
        args, _ = call_args(body, m.end())
        a = split_args(args)
        name, pct = a[0].strip('"'), a[1]
        if m.group(1) == "white":
            scenes[name] = norm("white", pct, kelvin=a[2])
        elif m.group(1) == "color":
            scenes[name] = norm("color", pct, rgb=ints(a[2]))
        else:
            n = ints(a[2])
            scenes[name] = norm(m.group(1), pct, colors=[n[i:i + 3] for i in range(0, len(n), 3)])
    return scenes


def load_python(path):
    tree = ast.parse(path.read_text())
    for node in tree.body:
        if isinstance(node, ast.Assign) and any(getattr(t, "id", "") == "SCENES" for t in node.targets):
            data = ast.literal_eval(node.value)
            break
    else:
        raise SystemExit("scenes.py: SCENES not found")
    scenes = {}
    for d in data:
        scenes[d["name"]] = norm(d["kind"], d["pct"], kelvin=d.get("kelvin"),
                                 rgb=d.get("rgb"), colors=d.get("colors"))
    return scenes


def load_dart(path):
    text = path.read_text()
    start = text.index("kAllScenes = [")
    body = text[start:]
    scenes = {}
    for m in re.finditer(r"\bScene\(", body):
        args, _ = call_args(body, m.end())
        a = split_args(args)
        if len(a) < 3 or not a[0].startswith("'"):
            continue
        name, kind, pct = a[0].strip("'"), a[1].split(".")[1], a[2]
        named = {k.strip(): v.strip() for k, v in (x.split(":", 1) for x in a[3:] if ":" in x)}
        if kind == "white":
            scenes[name] = norm("white", pct, kelvin=named.get("kelvin", 3500))
        elif kind == "color":
            scenes[name] = norm("color", pct, rgb=ints(named["rgb"]))
        else:
            n = ints(named["colors"])
            scenes[name] = norm(kind, pct, colors=[n[i:i + 3] for i in range(0, len(n), 3)])
    return scenes


def compare(ref_label, ref, label, other):
    problems = []
    for name in ref:
        if name not in other:
            problems.append(f"{label}: missing scene '{name}'")
    for name in other:
        if name not in ref:
            problems.append(f"{label}: extra scene '{name}' (not in {ref_label})")
    for name in ref:
        if name in other and ref[name] != other[name]:
            diffs = [k for k in ref[name] if ref[name][k] != other[name][k]]
            for k in diffs:
                problems.append(f"{label}: '{name}' {k}: {ref_label}={ref[name][k]} {label}={other[name][k]}")
    if list(ref) != list(other) and not problems:
        problems.append(f"{label}: same scenes but different order than {ref_label}")
    return problems


def known_gaps():
    """scripts/parity-gaps.txt: lines like 'android: Halloween' for scenes a
    platform deliberately lacks for now (e.g. waiting on artwork or a release
    tier). Remove the line when the scene is ported."""
    f = ROOT / "scripts" / "parity-gaps.txt"
    gaps = set()
    if f.exists():
        for line in f.read_text().splitlines():
            line = line.split("#", 1)[0].strip()
            if ":" in line:
                label, name = line.split(":", 1)
                gaps.add((label.strip(), name.strip()))
    return gaps


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--mobile", default=str(ROOT.parent / "vesper-mobile" / "lib" / "scenes.dart"))
    ap.add_argument("--require-mobile", action="store_true", help="fail if scenes.dart can't be found")
    args = ap.parse_args()

    rust = load_rust(ROOT / "native/src/scenes.rs")
    py = load_python(ROOT / "scenes.py")
    problems = compare("rust", rust, "python", py)
    checked = ["rust", "python"]

    mobile = Path(args.mobile)
    if mobile.exists():
        problems += compare("rust", rust, "android", load_dart(mobile))
        checked.append("android")
    elif args.require_mobile:
        problems.append(f"android: {mobile} not found")
    else:
        print(f"note: {mobile} not found, android not checked")

    gaps = known_gaps()
    waived = [p for p in problems if any(p == f"{l}: missing scene '{n}'" for l, n in gaps)]
    problems = [p for p in problems if p not in waived]
    for p in waived:
        print(f"known gap: {p}")

    if problems:
        print("SCENE PARITY FAILED:")
        for p in problems:
            print("  -", p)
        sys.exit(1)
    print(f"scene parity ok ({', '.join(checked)}; {len(rust)} scenes)")


if __name__ == "__main__":
    main()
