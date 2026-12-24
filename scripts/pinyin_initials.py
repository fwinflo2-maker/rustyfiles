"""Writes crates/rf-core/data/pinyin_initials.txt: the letters the pinyin of each Chinese character can begin with.

    python scripts/pinyin_initials.py Unihan.zip

Unihan.zip is the Unicode Character Database's file: https://www.unicode.org/Public/UCD/latest/ucd/Unihan.zip

Which readings count (issue 3691):
  * kMandarin, the most customary reading, for every character of U+4E00-U+9FFF, simplified and traditional;
  * kTGHZ2013, the readings of the 8,105 characters in China's official table, and kHanyuPinlu, the readings met in modern
    texts: a character read more than one way is found by each of them (重 by z and c, 行 by x and h);
  * a traditional character also has the kTGHZ2013 readings of its simplified form, which that table lists alone (廈 as 厦, so
    that "xm" finds 廈門 as it finds 厦门).
kXHC1983 and kHanyuPinyin are left out: they add old readings nobody types (已 as si, 市 as fu).
"""
import collections
import pathlib
import re
import sys
import unicodedata
import zipfile

OUT = pathlib.Path(__file__).resolve().parent.parent / "crates" / "rf-core" / "data" / "pinyin_initials.txt"
HAN = range(0x4E00, 0xA000)

HEAD = """\
# The letters the pinyin of a Chinese character can begin with: a letter, then the characters read that way. A character with
# readings that begin differently is on more than one line. Written by scripts/pinyin_initials.py; do not edit by hand.
# From the Unihan database of the Unicode Character Database, version {version}. Copyright (c) 1991-{year} Unicode, Inc.
# Unicode License v3: see UNICODE-LICENSE.txt beside this file.
"""


def fields(archive, name, wanted):
    found = collections.defaultdict(dict)
    text = archive.read(name).decode("utf-8")
    for line in text.splitlines():
        if line.startswith("U+"):
            code, field, value = line.split("\t", 2)
            if field in wanted:
                found[int(code[2:], 16)][field] = value
    return found, text


def initials(value):
    """"047.150:chóng 481.090:zhòng" or "zhòng(1823) chóng(329)": {"c", "z"}"""
    words = re.findall(r"[^\W\d_]+", unicodedata.normalize("NFC", value))
    return {unicodedata.normalize("NFD", word)[0] for word in words}


def main():
    archive = zipfile.ZipFile(sys.argv[1])
    readings, text = fields(archive, "Unihan_Readings.txt", {"kMandarin", "kTGHZ2013", "kHanyuPinlu"})
    variants, _ = fields(archive, "Unihan_Variants.txt", {"kSimplifiedVariant"})
    lines = collections.defaultdict(list)
    for code in HAN:
        letters = set().union(*(initials(value) for value in readings[code].values()))
        for simplified in re.findall(r"U\+([0-9A-F]+)", variants[code].get("kSimplifiedVariant", "")):
            letters |= initials(readings[int(simplified, 16)].get("kTGHZ2013", ""))
        for letter in letters:
            assert "a" <= letter <= "z", (chr(code), letter)
            lines[letter].append(chr(code))
    # (the zero of dates, 二〇二六, is no Han character to Unicode and has no reading there)
    lines["l"].insert(0, "〇")
    version = re.search(r"Unicode Version ([\d.]+)", text)[1]
    year = re.search(r"© (\d{4})", text)[1]
    body = "".join(f"{letter} {''.join(chars)}\n" for letter, chars in sorted(lines.items()))
    OUT.parent.mkdir(exist_ok=True)
    OUT.write_text(HEAD.format(version=version, year=year) + body, encoding="utf-8", newline="\n")
    print(f"{OUT}: {len({c for chars in lines.values() for c in chars})} characters")


if __name__ == "__main__":
    main()
