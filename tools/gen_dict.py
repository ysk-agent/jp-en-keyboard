#!/usr/bin/env python3
"""Generate a reading -> surfaces TSV from mozcpy's MeCab/Mozc dictionary.

mozcpy ships Mozc's dictionary as a MeCab binary (sys.dic): a
double-array trie keyed by the reading (kana) whose leaf tokens carry
the surface form as their feature string and a word cost. This script
walks the whole trie (vectorised with numpy over the base/check
arrays), collects every (reading, surface, cost) triple, and emits:

    reading<TAB>surface1|surface2|...

with surfaces sorted by ascending cost (mozcpy's rank order),
deduplicated, capped per reading. Only kana readings are kept
(katakana readings are folded to hiragana).

Run with the bench venv (has mozcpy + medie + numpy):
  bench/.venv/bin/python tools/gen_dict.py android/app/src/main/assets/dict.tsv
"""
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "bench" / ".venv" / "lib" / "python3.12" / "site-packages"))

from medie import Medie  # noqa: E402
import mozcpy  # noqa: E402
import os  # noqa: E402

MAX_SURFACES = 4
MAX_READING_LEN = 20
# Readings whose cheapest surface costs more than this are dictionary
# noise (rare/archaic entries); Mozc costs for common words sit well
# below it. Keeps the TSV asset small enough to ship in the APK.
MAX_MIN_COST = 10000

KATA2HIRA = {chr(c): chr(c - 0x60) for c in range(ord("ァ"), ord("ヶ") + 1)}


def to_hira(s: str) -> str:
    return "".join(KATA2HIRA.get(ch, ch) for ch in s)


def is_kana(s: str) -> bool:
    return all(("ぁ" <= ch <= "ゖ") or ch in "ーゎゐゑ" for ch in s)


def main() -> int:
    out_path = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("dict.tsv")
    dic = os.path.join(os.path.dirname(mozcpy.__file__), "dic", "sys.dic")
    m = Medie(dic)
    n = (m.token_offset - m.da_offset) // 8
    raw = np.frombuffer(m.mm[m.da_offset:m.token_offset], dtype=np.uint8).copy()
    pairs = raw.reshape(n, 2, 4)
    base = pairs[:, 0, :].copy().view(np.int32).ravel().astype(np.int64)
    check = pairs[:, 1, :].copy().view(np.uint32).ravel().astype(np.int64)

    # base value -> node index, for nodes that can be parents (base > 0).
    # A base value is owned by exactly one node with children.
    pos_base = base > 0
    base_to_node = {}
    for idx in np.nonzero(pos_base)[0]:
        b = int(base[idx])
        if b not in base_to_node:
            base_to_node[b] = int(idx)

    # Parent + edge byte for every used node.
    idxs = np.arange(1, n, dtype=np.int64)
    b = check[1:]
    byte = idxs - b - 1
    valid = (byte >= 0) & (byte <= 255) & (b > 0)
    cand = idxs[valid]
    cand_byte = byte[valid]
    cand_parent_base = b[valid]
    parent = np.full(n, -1, dtype=np.int64)
    edge = np.zeros(n, dtype=np.uint8)
    for i, pb, by in zip(cand.tolist(), cand_parent_base.tolist(), cand_byte.tolist()):
        p = base_to_node.get(pb)
        if p is not None and p != i:
            parent[i] = p
            edge[i] = by

    # BFS from the root, accumulating key bytes; record word-end nodes.
    keys: dict[int, bytes] = {0: b""}
    frontier = [0]
    word_nodes: list[tuple[int, bytes]] = []
    children: dict[int, list[int]] = {}
    for i in range(1, n):
        if parent[i] >= 0:
            children.setdefault(int(parent[i]), []).append(i)
    while frontier:
        nxt = []
        for node in frontier:
            for child in children.get(node, ()):
                kb = keys[node] + bytes([int(edge[child])])
                keys[child] = kb
                nxt.append(child)
                # Leaf check (mirrors medie._retrieve_leaf_tokens).
                lb = int(base[child])
                if 0 <= lb < n and int(check[lb]) == lb and int(base[lb]) < 0:
                    word_nodes.append((child, kb))
        frontier = nxt
    print(f"trie nodes used: {len(keys)}, word-end nodes: {len(word_nodes)}", file=sys.stderr)

    entries: dict[str, list[tuple[int, str]]] = {}
    skipped = 0
    for node, kb in word_nodes:
        try:
            reading = kb.decode("utf-8")
        except UnicodeDecodeError:
            skipped += 1
            continue
        reading = to_hira(reading)
        if not reading or len(reading) > MAX_READING_LEN or not is_kana(reading):
            skipped += 1
            continue
        toks = m._retrieve_leaf_tokens(node, reading)
        for t in toks:
            surface = t["feature"]
            if not surface or any(c in surface for c in "|\t\n\r"):
                continue
            entries.setdefault(reading, []).append((int(t["cost"]), surface))
    print(f"readings kept: {len(entries)}, skipped keys: {skipped}", file=sys.stderr)

    lines = []
    dropped_cost = 0
    for reading in sorted(entries):
        ranked = sorted(entries[reading])
        if ranked[0][0] > MAX_MIN_COST:
            dropped_cost += 1
            continue
        seen: list[str] = []
        for _cost, surface in ranked:
            # Skip the katakana rendition of the reading itself: it is
            # conversion noise, and the kana passthrough covers it.
            if surface == "".join(chr(ord(c) + 0x60) if "ぁ" <= c <= "ゖ" else c for c in reading):
                continue
            if surface not in seen:
                seen.append(surface)
            if len(seen) >= MAX_SURFACES:
                break
        if seen:
            lines.append(f"{reading}\t{'|'.join(seen)}")
    print(f"dropped by cost filter: {dropped_cost}", file=sys.stderr)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"wrote {out_path}: {len(lines)} readings, {out_path.stat().st_size} bytes", file=sys.stderr)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
