"""Generate src/pinyin_syllables.rs from pypinyin's MIT-licensed character dictionary.

Dev-time only; the generated Rust table is embedded and runtime search stays offline.
Usage: python tools/build_pinyin_table.py  (requires `pip install pypinyin`)
"""
import re
from pathlib import Path

from pypinyin import pinyin_dict
from pypinyin.contrib.tone_convert import to_normal


def main() -> None:
    root = Path(__file__).resolve().parent.parent
    data_src = (root / "src" / "pinyin_data.rs").read_text(encoding="utf-8")
    chars = re.findall(r"\('(.)', '[A-Z]'\)", data_src)
    raw = pinyin_dict.pinyin_dict
    rows = []
    for ch in sorted(set(chars)):
        readings = []
        for part in raw.get(ord(ch), "").split(","):
            value = to_normal(part.strip()).lower()
            value = "".join(c for c in value if "a" <= c <= "z")
            if value and value not in readings:
                readings.append(value)
        if readings:
            rows.append((ch, readings))

    lines = [
        "// Generated offline by tools/build_pinyin_table.py from pypinyin (MIT).",
        "// Tone-less syllable candidates for GB2312 common Han characters; first reading is primary.",
        "// Runtime search reads this table only and never performs network or phonetic lookup.",
        "pub(crate) const PINYIN_SYLLABLES: &[(char, &[&str])] = &[",
    ]
    for ch, readings in rows:
        literals = ", ".join(f'"{r}"' for r in readings)
        escaped = ch if ch not in ('\\', "'") else "\\" + ch
        lines.append(f"    ('{escaped}', &[{literals}]),")
    lines.append("];")
    lines.append("")
    out = root / "src" / "pinyin_syllables.rs"
    out.write_text("\n".join(lines), encoding="utf-8", newline="\n")
    print(f"wrote {out} with {len(rows)} characters")


if __name__ == "__main__":
    main()
