#!/usr/bin/env python3
"""List every rule id in the registry and the tests, fixtures and snapshots that mention it.

Usage: python3 -I scripts/rule-coverage.py [--md]

Rule ids come from the RULES list in crates/mcpgrader-checks/src/lib.rs. A Rust test is a
`#[test]` function (an inline one in src/ or one under a tests/ directory). It "mentions" a rule
when the id appears in its body. A test counts as negative when its name suggests the rule must
stay quiet (no, not, clean, ignore, skip, ...). This is a heuristic to find gaps, not proof of
coverage: read the tests it points at.
"""
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
LIB = ROOT / "crates/mcpgrader-checks/src/lib.rs"
NEG = re.compile(
    r"(^|_)(no|not|never|clean|ignores?|skips?|silent|quiet|without|accepts?|allows?|fine|ok|passes|"
    r"negative|false_positive|stays|disabled|exempt|unchanged|absent|empty|missing_is_ok)(_|$)"
)


def rule_ids():
    text = LIB.read_text()
    block = text[text.index("static RULES"):]
    block = block[: block.index("];")]
    return re.findall(r"::((?:SPEC|QUAL|SEC|PERF|MIG)\d{3})\b", block)


def rust_tests():
    """Yield (path, test name, body) for every #[test] fn under crates/."""
    for path in sorted((ROOT / "crates").rglob("*.rs")):
        text = path.read_text()
        parts = re.split(r"(?m)^\s*#\[(?:tokio::)?test[^\]]*\]\s*$", text)
        for chunk in parts[1:]:
            m = re.search(r"fn\s+(\w+)", chunk)
            if not m:
                continue
            # The body ends where the next top-level item starts; this is close enough.
            yield path.relative_to(ROOT), m.group(1), chunk.split("\n#[cfg(test)]")[0]


def main():
    ids = rule_ids()
    tests = list(rust_tests())
    others = [
        p for d in ("fixtures", "crates", "docs") for p in (ROOT / d).rglob("*")
        if p.suffix in {".snap", ".json", ".toml", ".md"} and p.is_file()
    ]
    other_text = {p: p.read_text(errors="replace") for p in others}
    rows = []
    for rid in ids:
        pat = re.compile(rf"\b{rid}\b")
        hits = [(f, n) for f, n, body in tests if pat.search(body)]
        neg = [h for h in hits if NEG.search(h[1])]
        pos = [h for h in hits if h not in neg]
        snaps = sum(1 for p, t in other_text.items() if p.suffix == ".snap" and pat.search(t))
        fixtures = sum(
            1 for p, t in other_text.items()
            if p.suffix in {".json", ".toml"} and "fixtures" in p.parts and pat.search(t)
        )
        rows.append((rid, len(pos), len(neg), snaps, fixtures, hits))
    md = "--md" in sys.argv
    head = ("rule", "pos-tests", "neg-tests", "snap-files", "fixture-files", "test names (first 4)")
    if md:
        print("| " + " | ".join(head) + " |\n|" + "---|" * len(head))
    else:
        print("\t".join(head))
    for rid, p, n, s, f, hits in rows:
        names = ", ".join(sorted({h[1] for h in hits})[:4])
        cells = (rid, str(p), str(n), str(s), str(f), names)
        print(("| " + " | ".join(cells) + " |") if md else "\t".join(cells))


main()
