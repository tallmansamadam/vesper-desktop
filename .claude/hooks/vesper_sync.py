#!/usr/bin/env python3
"""Claude Code hook: keep Vesper's implementations in step.

One feature, four platforms:
  Windows + Linux  -> native/ (Rust; one codebase, watch cfg(...) blocks)
  Python original  -> *.py in the desktop repo root
  Android (+ iOS)  -> vesper-mobile/lib/*.dart (Flutter, sibling repo)

A hook cannot port code by itself, so this one makes skipping a port impossible
to do quietly:
  post  (PostToolUse on Edit/Write): scene data -> run the parity check and
        fail loudly if the platforms disagree; other feature files -> record
        the counterpart files that still need the same change.
  stop  (Stop): refuse to finish while a recorded port is outstanding or the
        scene parity check fails.

Works from either repo. Siblings are found next to each other or via
VESPER_DESKTOP / VESPER_MOBILE.
"""
import json, os, subprocess, sys
from pathlib import Path

HERE = Path(__file__).resolve()
THIS = HERE.parents[2]  # repo root this hook lives in


def find(env, name, marker):
    p = os.environ.get(env)
    cands = [Path(p)] if p else []
    cands += [THIS, THIS.parent / name]
    for c in cands:
        if (c / marker).exists():
            return c.resolve()
    return None


DESKTOP = find("VESPER_DESKTOP", "vesper-desktop", "native/Cargo.toml")
MOBILE = find("VESPER_MOBILE", "vesper-mobile", "pubspec.yaml")

# group name -> (rust, python, dart); None = no equivalent on that platform.
GROUPS = {
    "scenes":     ("native/src/scenes.rs",     "scenes.py",     "lib/scenes.dart"),
    "effects":    ("native/src/effects.rs",    "effects.py",    "lib/effects.dart"),
    "controller": ("native/src/controller.rs", "devices.py",    "lib/controller.dart"),
    "lifx":       ("native/src/lifx.rs",       "lifx_lan.py",   "lib/lifx.dart"),
    "colour":     ("native/src/color.rs",      "lifx_lan.py",   "lib/scenes.dart"),
    "hue":        ("native/src/hue.rs",        "hue.py",        "lib/hue.dart"),
    "govee":      ("native/src/govee.rs",      "govee.py",      "lib/govee.dart"),
    "wiz":        ("native/src/wiz.rs",        "wiz.py",        None),
    "yeelight":   ("native/src/yeelight.rs",   "yeelight.py",   None),
    "nanoleaf":   ("native/src/nanoleaf.rs",   "nanoleaf.py",   None),
    "ambience":   ("native/src/ambience.rs",   "ambience.py",   "lib/ambience.dart"),
    "schedule":   ("native/src/schedule.rs",   None,            "lib/schedule.dart"),
    "knob":       ("native/src/knob.rs",       None,            "lib/knob.dart"),
    "noise":      ("native/src/noise.rs",      None,            "lib/noise.dart"),
    "splash":     ("native/src/splash.rs",     None,            "lib/splash.dart"),
}
SCENE_FILES = {"native/src/scenes.rs", "scenes.py", "lib/scenes.dart"}


def abs_of(platform, rel):
    root = MOBILE if platform == "dart" else DESKTOP
    return (root / rel).resolve() if root and rel else None


def classify(path):
    """-> (group, platform) for an edited file, or (None, None)."""
    p = Path(path).resolve()
    for g, files in GROUPS.items():
        for plat, rel in zip(("rust", "python", "dart"), files):
            a = abs_of(plat, rel)
            if a and a == p:
                return g, plat
    return None, None


def state_file():
    return THIS / ".claude" / ".vesper-sync-pending.json"


def load_pending():
    try:
        return json.loads(state_file().read_text())
    except Exception:
        return {}


def save_pending(d):
    f = state_file()
    if d:
        f.write_text(json.dumps(d, indent=1))
    elif f.exists():
        f.unlink()


def run_parity():
    if not DESKTOP:
        return 0, "desktop repo not found; parity not checked"
    cmd = [sys.executable, str(DESKTOP / "scripts" / "check_parity.py")]
    if MOBILE:
        cmd += ["--mobile", str(MOBILE / "lib" / "scenes.dart")]
    r = subprocess.run(cmd, capture_output=True, text=True)
    return r.returncode, (r.stdout + r.stderr).strip()


def label(plat):
    return {"rust": "Rust (Windows + Linux)", "python": "Python original", "dart": "Android/Flutter"}[plat]


def post(ev):
    path = (ev.get("tool_input") or {}).get("file_path")
    if not path:
        return 0
    group, plat = classify(path)
    pending = load_pending()

    # Editing a counterpart settles it.
    key = str(Path(path).resolve())
    if key in pending:
        pending.pop(key)
        save_pending(pending)
        return 0  # finishing a port that was already requested, not a new change

    if group is None:
        return 0

    if group == "scenes":
        # Scene data has a deterministic check, so it is the ground truth:
        # agree -> nothing outstanding; disagree -> fail loudly.
        code, out = run_parity()
        if code != 0:
            print("Vesper scene data differs between platforms. Port the change to every "
                  "implementation (white-scene Kelvin changes also need the tile tint tables: "
                  "white_tint in scenes.rs, _WHITE_TINTS in scenes.py, _whiteTints in scenes.dart), "
                  "then re-run: python scripts/check_parity.py\n" + out, file=sys.stderr)
            return 2
        for rel, plat2 in zip(GROUPS["scenes"], ("rust", "python", "dart")):
            a = abs_of(plat2, rel)
            if a:
                pending.pop(str(a), None)
        save_pending(pending)
        return 0

    rels = dict(zip(("rust", "python", "dart"), GROUPS[group]))
    todo = []
    for other, rel in rels.items():
        if other == plat or not rel:
            continue
        a = abs_of(other, rel)
        if a is None:
            todo.append((other, rel, None))
        elif str(a) not in pending:
            todo.append((other, rel, a))
    for other, rel, a in todo:
        if a:
            pending[str(a)] = f"{group}: port the change from {Path(path).name} ({label(plat)})"
    save_pending(pending)

    msgs = []
    outstanding = [f"- {label(o)}: {rel}" + ("" if a else "  (repo not found here; clone it as a sibling)")
                   for o, rel, a in todo]
    if outstanding:
        msgs.append(f"You changed '{group}' in {Path(path).name} ({label(plat)}). Vesper ships on "
                    "Windows, Linux, Android and the Python original, so the same change must be "
                    "ported to:\n" + "\n".join(outstanding))
    if plat == "rust":
        msgs.append("Windows and Linux share this Rust code. If the change is OS-specific, check the "
                    "cfg(windows)/cfg(target_os = \"linux\") blocks so both platforms are covered.")
    if msgs:
        print(json.dumps({"hookSpecificOutput": {"hookEventName": "PostToolUse",
                                                 "additionalContext": "\n".join(msgs)}}))
    return 0


def stop(ev):
    if ev.get("stop_hook_active"):
        return 0  # already nudged once this turn; never loop
    pending = load_pending()
    code, out = run_parity()
    problems = []
    if pending:
        problems.append("Ports still outstanding:\n" + "\n".join(f"- {p}  <- {why}" for p, why in pending.items()))
    if code != 0:
        problems.append(out)
    if not problems:
        save_pending({})
        return 0
    problems.append("Port these now, or if a platform genuinely has no equivalent say so explicitly "
                    "(for scenes, record it in scripts/parity-gaps.txt). Then finish.")
    print(json.dumps({"decision": "block", "reason": "\n\n".join(problems)}))
    return 0


def main():
    mode = sys.argv[1] if len(sys.argv) > 1 else "post"
    try:
        ev = json.load(sys.stdin)
    except Exception:
        ev = {}
    sys.exit(post(ev) if mode == "post" else stop(ev))


if __name__ == "__main__":
    main()
