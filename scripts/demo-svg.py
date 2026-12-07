#!/usr/bin/env python3
"""Render a terminal session to an animated SVG (standard library only).

Each --step is a command to show and a file holding its captured output. The
command is typed out character by character, then the output appears line by
line. A later step clears the screen. The last frame holds for a few seconds and
the animation loops. ANSI SGR colours in the output (16 colour, bright, bold,
dim, reset) become <tspan fill=...>.

    demo-svg.py --step 'mcpgrader -- ./server' out1.txt \\
                --step 'mcpgrader check --snapshot s.json' out2.txt \\
                -o docs/demo.svg

The animation is SMIL (<animate>), which GitHub shows for SVGs used as images.
"""

import argparse
import re
import sys
from xml.sax.saxutils import escape, quoteattr

FONT_STACK = (
    "ui-monospace, SFMono-Regular, 'SF Mono', Menlo, Consolas, "
    "'DejaVu Sans Mono', 'Liberation Mono', monospace"
)
FONT_SIZE = 14
CHAR_W = 8.4
LINE_H = 20
PAD_X = 22
PAD_TOP = 18
PAD_BOTTOM = 22
TITLE_H = 38
MARGIN = 0

BG = "#16181d"
TITLE_BG = "#20232a"
FG = "#d7dae0"
PROMPT = "#9ece6a"
DOTS = ("#ff5f56", "#ffbd2e", "#27c93f")

# 0-7 normal, 8-15 bright (index = SGR code offset).
PALETTE = [
    "#45475a", "#f7768e", "#9ece6a", "#e0af68",
    "#7aa2f7", "#bb9af7", "#7dcfff", "#c0caf5",
    "#6b7089", "#ff899d", "#b9f27c", "#ffc777",
    "#9ab8ff", "#d0b0ff", "#a4e0ff", "#ffffff",
]

CSI = re.compile(r"\x1b\[([0-?]*)[ -/]*([@-~])")
OTHER_ESC = re.compile(r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)|\x1b[()][A-Za-z0-9]|\x1b[=>]")
XML_ILLEGAL = re.compile("[\x00-\x08\x0b\x0c\x0e-\x1f\x7f\ufffe\uffff]")


class Style:
    __slots__ = ("fg", "bold", "dim")

    def __init__(self):
        self.fg = None
        self.bold = False
        self.dim = False

    def key(self):
        return (self.fg, self.bold, self.dim)

    def apply(self, params):
        codes = [int(p) if p else 0 for p in params.split(";")] if params else [0]
        i = 0
        while i < len(codes):
            c = codes[i]
            if c == 0:
                self.fg, self.bold, self.dim = None, False, False
            elif c == 1:
                self.bold = True
            elif c == 2:
                self.dim = True
            elif c == 22:
                self.bold = self.dim = False
            elif 30 <= c <= 37:
                self.fg = PALETTE[c - 30]
            elif 90 <= c <= 97:
                self.fg = PALETTE[c - 90 + 8]
            elif c == 39:
                self.fg = None
            elif c in (38, 48):
                # 256 colour or truecolour: skip its arguments, colour not supported.
                i += 2 if i + 1 < len(codes) and codes[i + 1] == 5 else 4
            i += 1


def clean(text):
    """Drop a lone ESC and characters that are illegal in XML 1.0."""
    return XML_ILLEGAL.sub("", text.replace("\x1b", ""))


def parse_line(line):
    """Split one line into [(text, style key)] runs."""
    line = OTHER_ESC.sub("", line.replace("\t", "    ").replace("\r", ""))
    style = Style()
    runs = []
    pos = 0
    for match in CSI.finditer(line):
        if match.start() > pos:
            runs.append((clean(line[pos:match.start()]), style.key()))
        if match.group(2) == "m" and re.fullmatch(r"[0-9;]*", match.group(1)):
            style.apply(match.group(1))
        pos = match.end()
    if pos < len(line):
        runs.append((clean(line[pos:]), style.key()))
    return [(t, k) for t, k in runs if t]


def truncate(runs, cols):
    """Cut runs to `cols` characters, ending in an ellipsis when something is lost."""
    total = sum(len(t) for t, _ in runs)
    if total <= cols:
        return runs
    out, left = [], cols - 1
    for text, key in runs:
        if left <= 0:
            break
        out.append((text[:left], key))
        left -= len(text)
    out.append(("…", out[-1][1] if out else (None, False, False)))
    return out


def num(value):
    return ("%.4f" % value).rstrip("0").rstrip(".")


def text_element(runs, x, y, cols_len):
    """One <text> per run, each pinned to its column on a fixed character grid.

    Fonts differ between viewers, so every run gets an explicit x and a textLength
    (glyphs squeezed or stretched to fit). A single textLength over a whole line
    would let runs drift into each other when the real glyph widths differ.
    """
    del cols_len  # kept for the call sites; each run is sized on its own
    parts = []
    col = 0
    for text, (fg, bold, dim) in runs:
        start, col = col, col + len(text)
        # Leading/trailing spaces only move the column; trimming them keeps
        # textLength honest for the visible glyphs.
        stripped = text.strip(" ")
        if not stripped:
            continue
        lead = len(text) - len(text.lstrip(" "))
        attrs = ['fill="%s"' % (fg or FG)]
        if bold:
            attrs.append('font-weight="700"')
        if dim:
            attrs.append('fill-opacity="0.55"')
        parts.append(
            '<text x="%s" y="%s" textLength="%s" lengthAdjust="spacingAndGlyphs"%s>%s</text>'
            % (
                num(x + (start + lead) * CHAR_W),
                num(y),
                num(len(stripped) * CHAR_W),
                (" " + " ".join(attrs)) if attrs else "",
                escape(stripped),
            )
        )
    return "<g>%s</g>" % "".join(parts)


def animate(attr, values, key_times, total):
    return (
        '<animate attributeName="%s" calcMode="discrete" dur="%ss" repeatCount="indefinite" '
        'values="%s" keyTimes="%s"/>'
        % (attr, num(total), ";".join(values), ";".join(num(t) for t in key_times))
    )


def render(steps, args):
    cols = args.cols
    scenes = []
    t = 0.4
    for command, output in steps:
        lines = [truncate(parse_line(raw), cols) for raw in output.rstrip("\n").split("\n")]
        prompt = "$ " + command
        prompt = prompt if len(prompt) <= cols else prompt[: cols - 1] + "…"
        type_start = t
        type_end = type_start + args.type_delay * len(prompt)
        out_start = type_end + 0.45
        line_times = [out_start + args.line_delay * i for i in range(len(lines))]
        end = (line_times[-1] if lines else out_start) + 0.2
        scenes.append(
            dict(prompt=prompt, lines=lines, type_start=type_start, type_end=type_end,
                 out_start=out_start, line_times=line_times, show_start=type_start - 0.1, end=end)
        )
        t = end + args.hold
    # The last scene holds longer, then everything restarts.
    t = t - args.hold + args.final_hold
    total = t
    for i, scene in enumerate(scenes):
        scene["show_end"] = total if i == len(scenes) - 1 else scenes[i + 1]["show_start"]

    rows = max(1 + len(s["lines"]) for s in scenes)
    inner_w = cols * CHAR_W + 2 * PAD_X
    width = inner_w
    height = TITLE_H + PAD_TOP + rows * LINE_H + PAD_BOTTOM
    parts = []
    parts.append(
        '<svg xmlns="http://www.w3.org/2000/svg" width="%s" height="%s" viewBox="0 0 %s %s" '
        'role="img" aria-label="%s">'
        % (num(width), num(height), num(width), num(height), escape(args.title, {'"': "&quot;"}))
    )
    parts.append("<title>%s</title>" % escape(args.title))
    parts.append(
        # No fill here: a CSS fill would override each run's fill attribute.
        "<style>text{font-family:%s;font-size:%spx;white-space:pre}</style>"
        % (FONT_STACK, FONT_SIZE)
    )
    parts.append(
        '<defs><clipPath id="win"><rect width="%s" height="%s" rx="10"/></clipPath></defs>'
        % (num(width), num(height))
    )
    parts.append('<g clip-path="url(#win)">')
    parts.append('<rect width="%s" height="%s" fill="%s"/>' % (num(width), num(height), BG))
    parts.append('<rect width="%s" height="%s" fill="%s"/>' % (num(width), TITLE_H, TITLE_BG))
    for i, color in enumerate(DOTS):
        parts.append('<circle cx="%d" cy="%d" r="6" fill="%s"/>' % (20 + 20 * i, TITLE_H // 2, color))
    parts.append("</g>")

    # Base (non-animated) attributes describe the finished first scene, so viewers
    # that ignore SMIL (link previews, image viewers) show real output, not an empty
    # window. Browsers run the animations, which override these values.
    for n, scene in enumerate(scenes):
        first = n == 0
        a, b = scene["show_start"] / total, scene["show_end"] / total
        parts.append('<g opacity="%s">' % ("1" if first else "0"))
        parts.append(animate("opacity", ["0", "1", "0", "0"], [0, a, b, 1], total) if b < 1 else
                     animate("opacity", ["0", "1"], [0, a], total))
        top = TITLE_H + PAD_TOP
        baseline = top + FONT_SIZE
        # The prompt, revealed one character at a time through a clip rectangle.
        prompt = scene["prompt"]
        clip_id = "type%d" % n
        parts.append(
            '<clipPath id="%s"><rect x="0" y="%s" width="%s" height="%s">'
            % (clip_id, num(top - 2), num(width) if first else "0", LINE_H)
        )
        widths = ["0"] + [num(PAD_X + CHAR_W * k) for k in range(1, len(prompt) + 1)]
        widths[0] = "0"
        times = [0] + [
            (scene["type_start"] + (scene["type_end"] - scene["type_start"]) * k / len(prompt)) / total
            for k in range(len(prompt))
        ]
        # width 0 until typing starts, then one more character per step, full afterwards.
        parts.append(animate("width", widths, times, total))
        parts.append("</rect></clipPath>")
        parts.append('<g clip-path="url(#%s)">' % clip_id)
        parts.append(
            text_element(
                [("$", (PROMPT, True, False)), (prompt[1:], (None, False, False))],
                PAD_X, baseline, len(prompt),
            )
        )
        parts.append("</g>")
        # A block cursor that follows the typing and disappears when output starts.
        cursor_x = ["%s" % num(PAD_X + CHAR_W * k) for k in range(0, len(prompt) + 1)]
        cursor_t = [0] + [
            (scene["type_start"] + (scene["type_end"] - scene["type_start"]) * k / len(prompt)) / total
            for k in range(len(prompt))
        ]
        parts.append(
            '<rect x="%s" y="%s" width="%s" height="%d" fill="%s" opacity="0">'
            % (num(PAD_X), num(top + 1), num(CHAR_W), LINE_H - 4, FG)
        )
        parts.append(animate("x", cursor_x, cursor_t, total))
        parts.append(animate("opacity", ["0", "0.8", "0", "0"],
                             [0, scene["type_start"] / total, scene["out_start"] / total, 1], total))
        parts.append("</rect>")
        for i, runs in enumerate(scene["lines"]):
            y = baseline + LINE_H * (i + 1)
            length = sum(len(t) for t, _ in runs)
            parts.append('<g opacity="%s">' % ("1" if first else "0"))
            parts.append(animate("opacity", ["0", "1", "1"], [0, scene["line_times"][i] / total, 1], total))
            if runs:
                parts.append(text_element(runs, PAD_X, y, length))
            parts.append("</g>")
        parts.append("</g>")
    parts.append("</svg>")
    return "\n".join(parts) + "\n"


def main(argv=None):
    parser = argparse.ArgumentParser(
        description="Render a terminal session to an animated SVG (standard library only)."
    )
    parser.add_argument(
        "--step", nargs=2, action="append", metavar=("COMMAND", "OUTPUT_FILE"), required=True,
        help="a command to show typed out, and a file with its captured output (repeatable)",
    )
    parser.add_argument("-o", "--output", default="-", help="SVG file to write (default: stdout)")
    parser.add_argument("--cols", type=int, default=100, help="terminal width in columns (default: 100)")
    parser.add_argument("--title", default="mcpgrader demo", help="accessible title of the image")
    parser.add_argument("--type-delay", type=float, default=0.035, help="seconds per typed character")
    parser.add_argument("--line-delay", type=float, default=0.07, help="seconds between output lines")
    parser.add_argument("--hold", type=float, default=2.0, help="seconds a finished step stays before the next one")
    parser.add_argument("--final-hold", type=float, default=5.0, help="seconds the last frame holds before the loop restarts")
    args = parser.parse_args(argv)

    steps = []
    for command, path in args.step:
        try:
            with open(path, encoding="utf-8") as handle:
                steps.append((command, handle.read()))
        except OSError as error:
            parser.error("cannot read %s: %s" % (path, error))
    svg = render(steps, args)
    if args.output == "-":
        sys.stdout.write(svg)
    else:
        with open(args.output, "w", encoding="utf-8") as handle:
            handle.write(svg)


if __name__ == "__main__":
    main()
