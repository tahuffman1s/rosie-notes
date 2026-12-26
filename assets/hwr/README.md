# What the handwriting reader is built with

| File | What | From |
|---|---|---|
| `model.bin` | the weights of the classifier | learned from NIST Special Database 19 (hand-printed letters and digits; a work of the United States government, in the public domain) and from handwriting fonts of Google Fonts (signs only; the fonts themselves are not here) |
| `words.bin` | English words with how common each is | SymSpell's `frequency_dictionary_en_82_765.txt` |
| `pairs.bin` | which words follow which, and how often | SymSpell's `frequency_bigramdictionary_en_243_342.txt` |

SymSpell is Copyright (c) Wolf Garbe, MIT licence: `LICENSE-SymSpell.txt`. Its dictionaries are
Google Books Ngram counts met with the SCOWL word lists.

The formats are written at the top of `tools/hwr/export.py` and `tools/hwr/make_words.py`, which
make these files; `tools/hwr/README.md` says how.
