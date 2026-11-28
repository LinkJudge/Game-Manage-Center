"""兼容旧mono目录：从当前线稿导出，不再从彩色旧轮廓重新转换。"""
from __future__ import annotations
import argparse
from pathlib import Path
import xml.etree.ElementTree as ET

ROOT = Path(__file__).resolve().parents[1]
NAMES = ('settings', 'save', 'trainer', 'mod', 'extensions', 'about')

def export(source: Path, destination: Path) -> None:
    prepared = {}
    for name in NAMES:
        data = (source / f'{name}.svg').read_bytes()
        ET.fromstring(data)
        prepared[name] = data
    destination.mkdir(parents=True, exist_ok=True)
    for name, data in prepared.items():
        (destination / f'{name}.svg').write_bytes(data)
        print(f'{name}.svg')

def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--source', type=Path, default=ROOT/'src/icons/line')
    parser.add_argument('--out', type=Path, default=ROOT/'src/icons/mono')
    args = parser.parse_args()
    export(args.source, args.out)

if __name__ == '__main__':
    main()
