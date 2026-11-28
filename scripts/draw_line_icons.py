"""Generate six line icons derived from the project's color icons.

Size variants share geometry and only compensate stroke weight for 16–24 px.
"""
from __future__ import annotations

import argparse
import math
from pathlib import Path

OUT = Path(__file__).resolve().parents[1] / "src/icons/line"


def svg(body: str, *, small: bool = False) -> str:
    weight = "1.8" if small else "1.65"
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" '
        f'stroke="currentColor" stroke-width="{weight}" '
        'stroke-linecap="round" stroke-linejoin="round">\n'
        + body + "\n</svg>\n"
    )

def gear_path() -> str:
    """Six project-drawn teeth: short flat caps and tangent-matched curves."""
    def point(x: float, y: float, tooth: int) -> str:
        angle = tooth * math.pi / 3
        return (f"{12 + x * math.cos(angle) - y * math.sin(angle):.3f} "
                f"{12 + x * math.sin(angle) + y * math.cos(angle):.3f}")

    root_y = -7 * math.sqrt(3) / 2
    shoulder_x = 3.5 - 1.05 * math.sqrt(3) / 2
    shoulder_y = root_y - 1.05 / 2
    commands = [f"M{point(-1.05, -9.1, 0)}"]
    for tooth in range(6):
        # Each flat is 2.1 units wide. Both end tangents are horizontal.
        commands.append(f"L{point(1.05, -9.1, tooth)}")
        commands.append(f"C{point(1.70, -9.1, tooth)} {point(1.95, -8.75, tooth)} {point(2.10, -8.05, tooth)}")
        commands.append(f"C{point(2.25, -7.35, tooth)} {point(shoulder_x, shoulder_y, tooth)} {point(3.5, root_y, tooth)}")
        # Mirroring the next tooth matches the tangent through the root.
        commands.append(f"C{point(-shoulder_x, shoulder_y, tooth + 1)} {point(-2.25, -7.35, tooth + 1)} {point(-2.10, -8.05, tooth + 1)}")
        commands.append(f"C{point(-1.95, -8.75, tooth + 1)} {point(-1.70, -9.1, tooth + 1)} {point(-1.05, -9.1, tooth + 1)}")
    return " ".join(commands) + " Z"


def sliders() -> str:
    # Rails meet each knob's outside without crossing its hollow center.
    rows = []
    for y, center in [(5.5, 8), (12, 16), (18.5, 10)]:
        rows.extend([
            f'  <path d="M3 {y:g}H{center - 2.25:g}M{center + 2.25:g} {y:g}H21"/>',
            f'  <circle cx="{center}" cy="{y:g}" r="2.25"/>',
        ])
    return "\n".join(rows)


def bodies() -> dict[str, str]:
    grid = "\n".join(
        f'  <rect x="{x}" y="{y}" width="7" height="7" rx="2"/>'
        for x, y in [(3.5, 3.5), (13.5, 3.5), (3.5, 13.5), (13.5, 13.5)]
    )
    save = (
        # The shell, shutter and label share x=12. The shorter clipped corner
        # no longer competes with the shutter or pulls the upper half right.
        '  <path d="M6 3.5h10.5c.4 0 .8.16 1.08.44l1.98 1.98c.28.28.44.68.44 1.08v11.5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2v-13a2 2 0 0 1 2-2Z"/>\n'
        '  <path d="M8.5 3.5v4.25a.75.75 0 0 0 .75.75h5.5a.75.75 0 0 0 .75-.75V3.5"/>\n'
        '  <path d="M7.5 20.5v-5.15a.85.85 0 0 1 .85-.85h7.3a.85.85 0 0 1 .85.85v5.15"/>'
    )
    return {
        "settings": f'  <path d="{gear_path()}"/>\n  <circle cx="12" cy="12" r="3.1"/>',
        "save": save,
        "trainer": sliders(),
        "mod": grid,
        "extensions": (
            '  <rect x="4.5" y="7" width="15" height="13.5" rx="3"/>\n'
            '  <path d="M9 3.5V7M15 3.5V7M12 11v5M9.5 13.5h5"/>'
        ),
        "about": (
            '  <circle cx="12" cy="12" r="9"/>\n'
            '  <circle cx="12" cy="7.75" r="1" fill="currentColor" stroke="none"/>\n'
            '  <path d="M12 11.5v5"/>'
        ),
    }


def main(out: Path) -> None:
    for small in (False, True):
        destination = out / "small" if small else out
        destination.mkdir(parents=True, exist_ok=True)
        for name, body in bodies().items():
            (destination / f"{name}.svg").write_text(svg(body, small=small), encoding="utf-8")
            print(f"  {destination.name}/{name}.svg")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", type=Path, default=OUT, help="输出目录；默认 src/icons/line")
    main(parser.parse_args().out)
