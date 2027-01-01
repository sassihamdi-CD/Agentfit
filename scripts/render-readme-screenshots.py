#!/usr/bin/env python3
"""Render canonical AgentFit Ratatui text captures as README PNG images."""

from pathlib import Path
import re
import shutil
import subprocess
import sys

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "docs" / "screenshots"
OUTPUT = ROOT / "docs" / "assets"

CAPTURES = [
    ("02-dashboard.txt", "tui-dashboard.png", "DIAGNOSTIC DASHBOARD"),
    ("04-models.txt", "tui-models.png", "MODEL & RUNTIME INSPECTOR"),
    ("05-tool-test-success.txt", "tui-tool-test.png", "NATIVE TOOL-CALL VALIDATION"),
    ("08-fix-preview.txt", "tui-fix-preview.png", "SAFE REPAIR PREVIEW"),
]

COLORS = {
    "background": "#080d18",
    "panel": "#0d1524",
    "panel_top": "#111c2e",
    "border": "#263750",
    "text": "#d8e2f0",
    "muted": "#8495ad",
    "cyan": "#67d5f0",
    "blue": "#82aaff",
    "green": "#70e1a1",
    "red": "#ff8585",
    "orange": "#ffc078",
    "white": "#f4f7fc",
}

TOKEN_COLORS = {
    "✓": COLORS["green"],
    "✗": COLORS["red"],
    "▲": COLORS["orange"],
    "▸": COLORS["cyan"],
    "⚠": COLORS["orange"],
    "CRITICAL": COLORS["red"],
    "HIGH": COLORS["orange"],
    "WARNINGS": COLORS["orange"],
    "FIXABLE": COLORS["green"],
    "PASS": COLORS["green"],
    "FAIL": COLORS["red"],
    "LOCAL-ONLY": COLORS["green"],
    "INFO": COLORS["blue"],
    "LOW": COLORS["muted"],
}

TOKEN_PATTERN = re.compile(
    r"CRITICAL|WARNINGS|FIXABLE|LOCAL-ONLY|PASS|FAIL|HIGH|INFO|LOW|"
    r"[✓✗▲▸⚠┌┐└┘─│]"
)


def load_font(size: int) -> ImageFont.FreeTypeFont:
    """Find a monospace font without depending on a hardcoded user path."""
    candidates = []

    if shutil.which("fc-match"):
        result = subprocess.run(
            ["fc-match", "-f", "%{file}", "DejaVu Sans Mono"],
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode == 0 and result.stdout.strip():
            candidates.append(result.stdout.strip())

    candidates.extend([
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/liberation2/LiberationMono-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
    ])

    for candidate in candidates:
        if Path(candidate).is_file():
            return ImageFont.truetype(candidate, size=size)

    raise RuntimeError(
        "Could not find a monospace font. Install fonts-dejavu-core."
    )


def draw_terminal_line(
    draw: ImageDraw.ImageDraw,
    position: tuple[int, int],
    line: str,
    font: ImageFont.FreeTypeFont,
) -> None:
    """Draw a line in monospace, coloring diagnostic indicators and borders."""
    x, y = position
    cursor = x

    for match in TOKEN_PATTERN.finditer(line):
        prefix = line[:match.start()]
        if prefix:
            draw.text((cursor, y), prefix, font=font, fill=COLORS["text"])
            cursor += draw.textlength(prefix, font=font)

        token = match.group()
        if token in "┌┐└┘─│":
            color = COLORS["border"]
        else:
            color = TOKEN_COLORS.get(token, COLORS["text"])

        draw.text((cursor, y), token, font=font, fill=color)
        cursor += draw.textlength(token, font=font)

        line = line[match.end():]
        # Subsequent matching is relative to the remaining text.
        # Reconstructing the remainder avoids cursor/offset mismatches.
        return draw_terminal_remainder(
            draw, cursor, y, line, font
        )

    if line:
        draw.text((cursor, y), line, font=font, fill=COLORS["text"])


def draw_terminal_remainder(
    draw: ImageDraw.ImageDraw,
    cursor: float,
    y: int,
    remainder: str,
    font: ImageFont.FreeTypeFont,
) -> None:
    """Continue drawing after a highlighted token."""
    for match in TOKEN_PATTERN.finditer(remainder):
        prefix = remainder[:match.start()]
        if prefix:
            draw.text((cursor, y), prefix, font=font, fill=COLORS["text"])
            cursor += draw.textlength(prefix, font=font)

        token = match.group()
        color = (
            COLORS["border"]
            if token in "┌┐└┘─│"
            else TOKEN_COLORS.get(token, COLORS["text"])
        )
        draw.text((cursor, y), token, font=font, fill=color)
        cursor += draw.textlength(token, font=font)

        remainder = remainder[match.end():]
        return draw_terminal_remainder(draw, cursor, y, remainder, font)

    if remainder:
        draw.text((cursor, y), remainder, font=font, fill=COLORS["text"])


def render(source_name: str, output_name: str, title: str) -> None:
    source_path = SOURCE / source_name
    output_path = OUTPUT / output_name

    if not source_path.is_file():
        raise FileNotFoundError(f"Missing capture: {source_path}")

    content = source_path.read_text(encoding="utf-8")
    lines = content.rstrip("\n").splitlines()

    if not lines:
        raise ValueError(f"Capture is empty: {source_path}")

    version_match = re.search(r"\bv(\d+\.\d+\.\d+)\b", lines[0])
    version = version_match.group(1) if version_match else "unknown"

    font = load_font(16)
    small_font = load_font(12)
    title_font = load_font(14)

    columns = max(len(line) for line in lines)
    line_height = 22
    cell_width = font.getlength("M")

    padding_x = 26
    padding_y = 24
    window_margin = 34
    titlebar_height = 58
    footer_height = 42

    terminal_width = int(columns * cell_width)
    window_width = terminal_width + padding_x * 2
    window_height = (
        titlebar_height
        + padding_y * 2
        + len(lines) * line_height
        + footer_height
    )

    canvas_width = window_width + window_margin * 2
    canvas_height = window_height + window_margin * 2

    image = Image.new("RGB", (canvas_width, canvas_height))
    pixels = image.load()

    # Subtle vertical background gradient.
    top = (8, 13, 24)
    bottom = (15, 25, 42)
    for y in range(canvas_height):
        ratio = y / max(canvas_height - 1, 1)
        color = tuple(
            int(top[i] * (1 - ratio) + bottom[i] * ratio)
            for i in range(3)
        )
        for x in range(canvas_width):
            pixels[x, y] = color

    draw = ImageDraw.Draw(image)

    left = window_margin
    top_y = window_margin
    right = left + window_width
    bottom_y = top_y + window_height

    # Terminal window.
    draw.rounded_rectangle(
        (left, top_y, right, bottom_y),
        radius=15,
        fill=COLORS["panel"],
        outline=COLORS["border"],
        width=2,
    )

    # Title bar.
    draw.rounded_rectangle(
        (left + 1, top_y + 1, right - 1, top_y + titlebar_height),
        radius=14,
        fill=COLORS["panel_top"],
    )
    draw.rectangle(
        (left + 1, top_y + titlebar_height - 14,
         right - 1, top_y + titlebar_height),
        fill=COLORS["panel_top"],
    )

    # Window controls.
    for index, color in enumerate(("#ff6b6b", "#ffc857", "#52d58a")):
        cx = left + 25 + index * 23
        cy = top_y + 29
        draw.ellipse((cx - 6, cy - 6, cx + 6, cy + 6), fill=color)

    draw.text(
        (left + 105, top_y + 20),
        f"agentfit  /  {title.lower()}",
        font=small_font,
        fill=COLORS["muted"],
    )

    chip = f"v{version}"
    chip_width = draw.textlength(chip, font=small_font) + 22
    chip_x = right - chip_width - 22
    draw.rounded_rectangle(
        (chip_x, top_y + 17, right - 18, top_y + 41),
        radius=8,
        fill="#17352f",
        outline="#28634d",
    )
    draw.text(
        (chip_x + 11, top_y + 22),
        chip,
        font=small_font,
        fill=COLORS["green"],
    )

    # Terminal content.
    content_x = left + padding_x
    content_y = top_y + titlebar_height + padding_y

    for index, line in enumerate(lines):
        draw_terminal_line(
            draw,
            (content_x, content_y + index * line_height),
            line,
            font,
        )

    # Footer separator and provenance label.
    footer_y = bottom_y - footer_height
    draw.line(
        (left + 1, footer_y, right - 1, footer_y),
        fill=COLORS["border"],
        width=1,
    )
    draw.text(
        (left + padding_x, footer_y + 14),
        "Rendered from the canonical Ratatui TestBackend capture",
        font=small_font,
        fill=COLORS["muted"],
    )
    draw.text(
        (right - padding_x - 105, footer_y + 14),
        "AGENTFIT",
        font=title_font,
        fill=COLORS["cyan"],
    )

    OUTPUT.mkdir(parents=True, exist_ok=True)
    image.save(output_path, format="PNG", optimize=True)

    print(
        f"Created {output_path.relative_to(ROOT)} "
        f"({image.width}x{image.height}, {len(lines)} rows, v{version})"
    )


def main() -> int:
    try:
        for source_name, output_name, title in CAPTURES:
            render(source_name, output_name, title)
    except (OSError, ValueError, RuntimeError) as error:
        print(f"ERROR: {error}", file=sys.stderr)
        return 1

    print("\nAll four README images generated successfully.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
