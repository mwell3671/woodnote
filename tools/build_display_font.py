"""Build the embedded serif subset used for the Woodnote brand mark and fixed headings.

The character set comes from `Display::text()` in src/ui/display_font.rs, so the font can
never fall behind the strings the interface actually draws. Run after changing those strings:

    python tools/build_display_font.py

Source: Noto Serif SC (SIL Open Font License 1.1), pinned to weight 600 and renamed so the
embedded family is unambiguous. The script needs fontTools.
"""
import pathlib
import re
import sys

from fontTools.ttLib import TTFont
from fontTools import subset
from fontTools.varLib import instancer

ROOT = pathlib.Path(__file__).resolve().parent.parent
SOURCE = pathlib.Path(r"C:\Windows\Fonts\NotoSerifSC-VF.ttf")
OUT_DIR = ROOT / "assets" / "fonts"
OUT_FONT = OUT_DIR / "woodnote-serif.ttf"
OUT_CHARS = OUT_DIR / "display_chars.txt"
OUT_LICENSE = OUT_DIR / "OFL-NotoSerifSC.txt"
FAMILY = "Woodnote Serif"

OFL_TEXT = """SIL OPEN FONT LICENSE Version 1.1 - 26 February 2007

PREAMBLE
The goals of the Open Font License (OFL) are to stimulate worldwide
development of collaborative font projects, to support the font creation
efforts of academic and linguistic communities, and to provide a free and
open framework in which fonts may be shared and improved in partnership
with others.

The OFL allows the licensed fonts to be used, studied, modified and
redistributed freely as long as they are not sold by themselves. The
fonts, including any derivative works, can be bundled, embedded,
redistributed and/or sold with any software provided that any reserved
names are not used by derivative works. The fonts and derivatives,
however, cannot be released under any other type of license. The
requirement for fonts to remain under this license does not apply
to any document created using the fonts or their derivatives.

DEFINITIONS
"Font Software" refers to the set of files released by the Copyright
Holder(s) under this license and clearly marked as such. This may
include source files, build scripts and documentation.

"Reserved Font Name" refers to any names specified as such after the
copyright statement(s).

"Original Version" refers to the collection of Font Software components as
distributed by the Copyright Holder(s).

"Modified Version" refers to any derivative made by adding to, deleting,
or substituting -- in part or in whole -- any of the components of the
Original Version, by changing formats or by porting the Font Software to a
new environment.

"Author" refers to any designer, engineer, programmer, technical
writer or other person who contributed to the Font Software.

PERMISSION & CONDITIONS
Permission is hereby granted, free of charge, to any person obtaining
a copy of the Font Software, to use, study, copy, merge, embed, modify,
redistribute, and sell modified and unmodified copies of the Font
Software, subject to the following conditions:

1) Neither the Font Software nor any of its individual components,
in Original or Modified Versions, may be sold by itself.

2) Original or Modified Versions of the Font Software may be bundled,
redistributed and/or sold with any software, provided that each copy
contains the above copyright notice and this license. These can be
included either as stand-alone text files, human-readable headers or
in the appropriate machine-readable metadata fields within text or
binary files as long as those fields can be easily viewed by the user.

3) No Modified Version of the Font Software may use the Reserved Font
Name(s) unless explicit written permission is granted by the corresponding
Copyright Holder. This restriction only applies to the primary font name as
presented to the users.

4) The name(s) of the Copyright Holder(s) or the Author(s) of the Font
Software shall not be used to promote, endorse or advertise any
Modified Version, except to acknowledge the contribution(s) of the
Copyright Holder(s) and the Author(s) or with their explicit written
permission.

5) The Font Software, modified or unmodified, in part or in whole,
must be distributed entirely under this license, and must not be
distributed under any other license. The requirement for fonts to
remain under this license does not apply to any document created
using the Font Software.

TERMINATION
This license becomes null and void if any of the above conditions are
not met.

DISCLAIMER
THE FONT SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO ANY WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT
OF COPYRIGHT, PATENT, TRADEMARK, OR OTHER RIGHT. IN NO EVENT SHALL THE
COPYRIGHT HOLDER BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY,
INCLUDING ANY GENERAL, SPECIAL, INDIRECT, INCIDENTAL, OR CONSEQUENTIAL
DAMAGES, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF THE USE OR INABILITY TO USE THE FONT SOFTWARE OR FROM
OTHER DEALINGS IN THE FONT SOFTWARE.
"""


def display_strings() -> list[str]:
    source = (ROOT / "src" / "ui" / "display_font.rs").read_text(encoding="utf-8")
    body = source.split("pub fn text(self)", 1)[1].split("\n    }\n", 1)[0]
    return re.findall(r'"([^"\\]*)"', body)


def rename(font: TTFont) -> None:
    for record in font["name"].names:
        if record.nameID == 1:
            record.string = FAMILY
        elif record.nameID == 2:
            record.string = "Regular"
        elif record.nameID == 3:
            record.string = f"{FAMILY};woodnote;1"
        elif record.nameID == 4:
            record.string = FAMILY
        elif record.nameID == 6:
            record.string = "WoodnoteSerif-Regular"
    font["OS/2"].usWeightClass = 600


def main() -> int:
    if not SOURCE.is_file():
        print(f"source font not found: {SOURCE}", file=sys.stderr)
        return 1
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    strings = display_strings()
    chars = set("".join(strings)) | {chr(c) for c in range(0x20, 0x7F)}
    print(f"{len(strings)} display strings, {len(chars)} characters")

    font = TTFont(SOURCE)
    copyright_line = font["name"].getDebugName(0) or ""
    font = instancer.instantiateVariableFont(font, {"wght": 600})
    rename(font)

    options = subset.Options()
    options.hinting = False
    options.notdef_outline = True
    options.layout_features = ["kern"]
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
    options.drop_tables += [
        "DSIG", "GDEF", "GPOS", "GSUB", "STAT", "avar", "BASE",
        "hvar", "vvar", "vhea", "vmtx", "VORG",
    ]
    subsetter = subset.Subsetter(options)
    subsetter.populate(text="".join(sorted(chars)))
    subsetter.subset(font)
    font.save(OUT_FONT)

    OUT_CHARS.write_text("".join(sorted(chars)), encoding="utf-8")
    OUT_LICENSE.write_text(
        "Noto Serif SC\n"
        f"{copyright_line}\n"
        "Licensed under the SIL Open Font License, Version 1.1.\n\n"
        "The embedded file woodnote-serif.ttf is a subset of Noto Serif SC pinned to\n"
        "weight 600. Its family was renamed to \"Woodnote Serif\".\n\n"
        + OFL_TEXT,
        encoding="utf-8",
    )
    print(f"wrote {OUT_FONT} ({OUT_FONT.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
