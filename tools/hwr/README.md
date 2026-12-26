# The handwriting reader's data

What `assets/hwr` is made from, and how to make it again. Python 3 with `torch`, `numpy`,
`pillow` and `scikit-image`; a processor is enough (the network is small), an hour or so.

```
# 1. NIST Special Database 19, by class (1 GB): hand-printed letters and digits.
curl -O https://s3.amazonaws.com/nist-srd/SD19/by_class.zip
python prep_sd19.py                # by_class.zip -> sd19_train.npz, sd19_test.npz

# 2. Handwriting fonts, for the signs: any 60 or so from github.com/google/fonts
#    (ofl/caveat, ofl/indieflower, ofl/patrickhand, ofl/kalam, ...) as fonts/*.ttf.
python prep_fonts.py               # fonts/*.ttf -> fonts.npz

# 3. The network: 24 passes, each 1500 steps of 256 pictures.
python train.py 16,32,64,192 24 b  # -> net_b.pt; prints its score on hsf_4 after each pass
python export.py net_b.pt 16,32,64,192 ../../assets/hwr/model.bin ../../tests/fixtures/hwr_vectors.bin

# 4. Words and pairs: SymSpell's English frequency dictionaries.
python make_words.py frequency_dictionary_en_82_765.txt frequency_bigramdictionary_en_243_342.txt \
    ../../assets/hwr/words.bin ../../assets/hwr/pairs.bin

# 5. Pages to measure with (and tests/fixtures).
python make_pages.py by_class.zip fonts/ pages/lines lines 1
python make_pages.py by_class.zip fonts/ pages/notes notes 1
python make_pages.py by_class.zip fonts/ pages/text lines 7 SOME_TEXT.txt 200
cargo run --release --example hwr_eval -- pages/lines --show
```

`prep_sd19.py` and `prep_fonts.py` expect their inputs at the paths written in them.

| File | |
|---|---|
| `hw.py` | the classes, the picture a group of strokes is drawn as (the same arithmetic as `src/hwr/raster.rs`), how a picture is varied while learning, boxes |
| `model.py` | the network |
| `prep_sd19.py` | pictures to points: each is thinned to a line one dot wide and kept as up to 200 of its dots |
| `prep_fonts.py` | the same for every printable character of each font |
| `train.py` | learning. A picture is a hand-printed letter or digit (small letters most often, as in writing), a sign or a letter from a font, a box, or two or three letters side by side, which is the class "not one character" |
| `export.py` | the weights as one byte each with a scale for every output, batch norms folded in; and a few pictures with the answers the rounded network gives, which `src/hwr/net.rs` tests itself against |
| `make_words.py` | the word list and the pairs |
| `make_pages.py` | pages whose text is known |

The examples that go with them: `hwr_eval` (how much is read wrong; `name=value` tries a
weight of `hwr::decode::Params`), `hwr_lines` (how one page is cut into lines and what each
was read as), `hwr_bench` (how long it takes).
