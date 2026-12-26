#!/usr/bin/env python3
"""The word list of the handwriting reader and the spelling check, and which words follow
which.

    make_words.py frequency_dictionary_en_82_765.txt frequency_bigramdictionary_en_243_342.txt \\
        ../../assets/hwr/words.bin ../../assets/hwr/pairs.bin

The source is SymSpell's English frequency dictionary (MIT; Google Books Ngram counts
met with SCOWL): https://github.com/wolfgarbe/SymSpell

words.bin: the words in byte order, each as
    <bytes shared with the word before: 1 byte> <the rest of the word> <0x80 + q>
where q (1..=126) is the word's frequency on a log scale: q = (log10(count) - 4) * 18.

pairs.bin: a f32 (little endian): the number the counts of pairs are divided by, so that a
pair's count over its first word's count is the share of that word's uses the pair makes
up (the two files count different amounts of text). Then, for each first word that has
followers, in the order of words.bin (a word's number is its place there, from 0):
    <its number less that of the first word before, as a varint> <followers, as a varint>
and for each follower, in order:
    <its number less that of the follower before, as a varint> <q: 1 byte>
with q = (log10(count) - 6.5) * 18. A varint is 7 bits a byte, low bits first, the top bit
set on every byte but the last.
"""
import math, re, struct, sys

src, pairs_src, out, pairs_out = sys.argv[1:5]
words = {}
for line in open(src, encoding='utf-8-sig'):
    w, f = line.split()
    if re.fullmatch(r"[a-z']+", w):
        words[w] = int(f)
# Single letters are no words but these two; the source counts every letter.
for w in list(words):
    if len(w) == 1 and w not in ('a', 'i'):
        del words[w]
# The source gives every contraction the same small count: as common as they are.
for w in words:
    if "'" in w:
        words[w] = max(words[w], 30_000_000)
for w, f in {'ok': 5e7, 'hi': 5e7, 'todo': 5e6, 'tbd': 1e6, 'vs': 2e7, 'etc': 8e7, 'eg': 5e6, 'ie': 5e6,
             'am': 3e8, 'pm': 3e8, 'app': 5e7, 'apps': 3e7, 'online': 1e8, 'website': 1e8}.items():
    words[w] = max(words.get(w, 0), int(f))

blob = bytearray()
prev = b''
for w in sorted(words, key=lambda w: w.encode()):
    b = w.encode()
    n = 0
    while n < min(len(b), len(prev), 255) and b[n] == prev[n]:
        n += 1
    q = round((math.log10(words[w]) - 4) * 18)
    blob += bytes([n]) + b[n:] + bytes([0x80 + max(1, min(126, q))])
    prev = b
open(out, 'wb').write(blob)
print(len(words), 'words,', len(blob), 'bytes')


def varint(n):
    b = bytearray()
    while n >= 0x80:
        b.append(0x80 | (n & 0x7f)); n >>= 7
    b.append(n)
    return bytes(b)

order = {w: i for i, w in enumerate(sorted(words, key=lambda w: w.encode()))}
follow = {}
for line in open(pairs_src, encoding='utf-8-sig'):
    a, b, c = line.split()
    if a in order and b in order:
        follow.setdefault(order[a], {})[order[b]] = int(c)
# Counted in more text than the words were: by how much, taken from the commonest words,
# whose followers are nearly all listed.
common = sorted(follow, key=lambda i: -sum(follow[i].values()))[:50]
names = {i: w for w, i in order.items()}
ratios = sorted(sum(follow[i].values()) / words[names[i]] for i in common)
print('pairs over words, commonest 50:', [round(r, 1) for r in ratios[::7]])
scale = ratios[len(ratios) * 3 // 4]
blob = bytearray(struct.pack('<f', scale))
prev = 0
for a in sorted(follow):
    blob += varint(a - prev) + varint(len(follow[a])); prev = a
    last = 0
    for b in sorted(follow[a]):
        q = round((math.log10(follow[a][b]) - 6.5) * 18)
        blob += varint(b - last) + bytes([max(1, min(255, q))]); last = b
open(pairs_out, 'wb').write(blob)
print(sum(len(f) for f in follow.values()), 'pairs,', len(blob), 'bytes, scale', round(scale, 2))
