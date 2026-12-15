#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
"""Rebuilds crates/server/suffixes.csv from the game's data tables, as published by wago.tools.

    python3 -I tools/update_suffixes.py            # the latest Forever build
    python3 -I tools/update_suffixes.py 1.60.1.71427

Run it when the server logs a bonus ID it does not know.
"""
import csv
import io
import json
import pathlib
import sys
import urllib.request

OUTPUT = pathlib.Path(__file__).resolve().parent.parent / "crates/server/suffixes.csv"
SUFFIX = "5"  # the bonus type that adds a name description


def fetch(path):
    request = urllib.request.Request("https://wago.tools/" + path, headers={"User-Agent": "suffix-table"})
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read().decode("utf-8")


def table(name, build):
    return list(csv.DictReader(io.StringIO(fetch(f"db2/{name}/csv?build={build}"))))


def main():
    build = sys.argv[1] if len(sys.argv) > 1 else json.loads(fetch("api/builds"))["wowf"][0]["version"]
    if not all(part.isdigit() for part in build.split(".")):
        sys.exit(f"not a build number: {build!r}")
    descriptions = {row["ID"]: row["Description_lang"] for row in table("ItemNameDescription", build)}
    names = {}
    for row in table("ItemBonus", build):
        name = descriptions.get(row["Value_0"], "")
        if row["Type"] == SUFFIX and name.startswith("of ") and name.isprintable():
            names[int(row["ParentItemBonusListID"])] = name
    if not names:
        sys.exit("no suffixes found, so the table was left alone")

    lowest = {}
    for bonus, name in sorted(names.items()):
        lowest.setdefault(name, bonus)
    with open(OUTPUT, "w", encoding="utf-8", newline="\n") as file:
        file.write(f"# Built by tools/update_suffixes.py from wago.tools, game build {build}\n")
        file.write("# bonus ID, the ID it is published under (the lowest with the same name), name\n")
        for bonus, name in sorted(names.items()):
            file.write(f"{bonus},{lowest[name]},{name}\n")
    print(f"{len(names)} IDs for {len(lowest)} names, game build {build}")


main()
