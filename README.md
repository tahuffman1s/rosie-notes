# Notes

Notes written by hand or typed, kept as Markdown, for Rosie on eros. A note opens as it is
read: Markdown, drawn. Handwriting is read into Markdown on the device, with its headings,
lists and ticks.

## What it does

- **Read.** Opening a note shows it rendered: headings, paragraphs, nested lists, numbered
  lists, tasks, quotations, code, rules, bold, italic, struck through. A tap on a task ticks
  it. Page keys and swipes turn the pages.
- **Write.** `+` in the list, or Write in a note, gives a ruled page. A finger or a stylus
  draws on it; the ink is drawn with [Tusche](https://github.com/tahuffman1s/tusche) in the
  panel's quickest mode as it is made, and cleaned once the hand rests. Pen and Eraser (rubs
  out whole strokes), Undo and Redo, pages. The handwriting is kept beside the note until it
  is converted.
- **Convert.** Convert reads the page and shows it as Markdown; Add to note puts it at the
  end of the note, Back to handwriting leaves everything as it was. Nothing leaves the
  device.
- **Type.** The editor with Rosie's keyboard (or a USB one), Undo and Redo, as before.
  More has Save, Check spelling (puts right words that are plainly misspelt, in one step
  that Undo takes back), Rename and Delete.
- **Search** over all notes; a hit opens the note at its page.

## How handwriting is read

Written the way it would be on paper; how something is written says what it is:

| Written | Becomes |
|---|---|
| `#`, `##`, `###` before a line | a heading of that level |
| a line twice as big as the others (two ruled rows) | `# ` heading |
| a line underlined from end to end; underlined twice | `## ` heading; `# ` |
| a dash, a dot or a star before a line | `- ` list item |
| `1.` or `1)` before a line | `1. ` numbered item |
| a box before a line; with a tick or a cross in it | `- [ ] ` task; `- [x] ` |
| `>` before a line | `> ` quotation |
| a line begun further right (three quarters of a row a level) | an item one level deeper |
| a ruled row left empty | the end of the paragraph |
| a line that ends where the next word would not have fitted | goes on in the next line |
| a long stroke across the page | `---` |
| words underlined | `**bold**` |
| words crossed out | `~~struck through~~` |

The reader (`src/hwr`, its module text has the details):

1. **Lines.** Strokes are sorted into the ruled rows, each row's baseline and slant are
   measured from its own strokes and every stroke is given to the line it is nearest to,
   so a line may drift. Long flat strokes are taken out as underlines, crossings-out and
   rules.
2. **Characters.** Strokes that lie over one another are one *atom*. Every run of one to
   four neighbouring atoms that could be one character is drawn at 32 by 32 dots and shown
   to a small convolutional network (238 000 weights, one byte each).
3. **Words.** A beam search over the line finds the reading that scores best, counting the
   classifier's answers, where each character stands between baseline and capital height
   (which tells `c` from `C` and a comma from an apostrophe), the gaps, and the language:
   82 840 English words by how common they are, 242 000 pairs of words by how often one
   follows the other, and a price for anything that is no word. **Spelling is put right
   here**: of two readings the one that makes words wins, and what is still one slip from a
   common word afterwards is that word.
4. **Structure**, as in the table.

### How well

Measured on pages whose text is known (`tools/hwr/make_pages.py`,
`cargo run --release --example hwr_eval -- DIR`): hand-printed letters and digits of
writers the network never saw (NIST Special Database 19, partition hsf_4), set on the
ruled page with uneven sizes, gaps and slant.

| Pages, in handwriting not used for anything before | Characters wrong | Words wrong |
|---|---|---|
| 40 sentences as in notes ("Buy milk, eggs and bread"), three times each: 630 words | 2.6% | 6.8% |
| 112 lines of running text (from this licence, capitals and all): 512 words | 2.1% | 6.1% |
| 3 notes with headings, nested lists, tasks, numbers, a rule, a quotation, bold and crossed-out words, five times each: 375 words | 2.9% | 7.2% |

The reader's weights were set on other pages (the same 40 sentences and another part of the
licence, 1488 words in other handwriting; there 1.8% of the characters and 5.8% of the words
are wrong), and the three notes were what it was written against.

All 15 notes came out with every line what it was written as (heading, item and its
level, task and whether ticked, number, rule, quotation, paragraph). A page of ten lines
takes a third of a second on a desktop processor. How long it takes on the device has not
been measured; a bar shows how far the reading has come.

What this does and does not say:

- The letters are real handwriting; the way they are set on the page is imitated. A hand
  on the device will do worse than these numbers, by how much is not known: **it has not
  been tried on the device**.
- It reads print: letters written one by one. Joined-up writing is not read (letters that
  touch are one atom, and an atom is never cut).
- English only, and words of the word list are preferred: a name it does not know may
  come out as a word it does.
- Tried on the simulator only, like the rest of this version.

## Controls

- List: Recent / A-Z toggle (remembered in `ROSIE_APP_DATA/sort`), search, + for a new note
  (a page to write on), tap a note to read it; page keys or swipes page the list; X exits.
  A note with handwriting not yet converted says so.
- Note: Write, Type, More. A tap on a task ticks or unticks it. X goes back to the list.
- Page: Type (the editor instead), Convert; Pen / Eraser, Undo, Redo, the pages (the arrow
  after the last page adds one). X, Back, Home and Power keep the handwriting.
- Editor: tap text to place the cursor (opens the keyboard, which has left/right cursor
  keys); Undo, Redo, up/down buttons, More; keyboard Hide key; page keys scroll by a page.
  X, Back, Home and Power save first. A new typed note starts as `# ` and is only created on
  disk (named from its first line) once something is typed.
- Search: type on the keyboard, hits show title and `line N: snippet`.

Notes dir: `$EROS_NOTES_DIR`, else `$ROSIE_SIM_ROOT/notes` in the sim, else `$ROSIE_BOOKS/notes`
(`/mnt/ext1/notes`).

## Screenshots

`docs/screenshots/notes-{list,view,new,write,converted,edit,menu,search,delete-confirm}.png`,
from `sim/*.txt` with sample data from `sim/make-sample.sh DIR` (`ROSIE_SIM_ROOT=DIR`).

| | | |
|---|---|---|
| ![The note as it is read](docs/screenshots/notes-view.png) | ![The page](docs/screenshots/notes-write.png) | ![The page, read](docs/screenshots/notes-converted.png) |

## Building and releasing

```
cargo test
cargo build --release --target armv7-unknown-linux-musleabihf    # device (toolchain: .cargo/config.toml)
ROSIE_PLATFORM=sim ROSIE_SIM_SCRIPT=sim/view.txt ROSIE_SIM_OUT=out.png cargo run
```

A push to `main` with a new version (`Cargo.toml` and `app.toml`, the same in both) is tested,
built and released here as `v<version>` by [rosie-apps](https://github.com/tahuffman1s/rosie-apps)'
shared workflow. Rosie's store, which rosie-apps signs, then takes it over from there.

Licence: AGPL-3.0, like Rosie.

## Files

Reads and writes `.md` and `.txt` files under the notes dir (device default
`/mnt/ext1/notes/`, `DEFAULT_NOTES_DIR`; subfolders optional, depth 8). Hidden files are ignored.
Saves are atomic (`.name.tmp`, fsync, rename). A `.txt` note is shown as it is, without
Markdown.

A note's handwriting is `.<file name>.ink` beside it (hidden, so it is no note of its own;
renamed and deleted with the note): text, a header `ink 1 <width> <height> <row pitch>`, then
`page` lines, each followed by one line a stroke, the first point as `x,y` and every other
as the step from the one before. A note that is handwriting alone is kept as an empty
`Handwriting.md` until it is converted, and is then named from its first line.

## Modules

- `store`: `NoteStore::{list(Sort::Modified|Title), read, create, save, rename, delete, folders,
  has_ink, read_ink, save_ink}`. Paths are relative with '/'; `..`, absolute and hidden
  components are rejected. Title is the first non-blank line minus `#`/`>` markers (stem as
  fallback). `safe_filename`, unique names ("a.md", "a 2.md").
- `mdview`: Markdown for reading. `parse(text, plain) -> Vec<Placed>` (blocks with their source
  lines), `inline` (styles as `Span`s with a `Face`), `layout(blocks, &Metrics, measure) ->
  Vec<Line>` (wrapped lines of styled runs), `paginate`, `toggle_task`. Pure: the UI measures
  and draws (`ui/view.rs`).
- `ink`: `Ink` (pages of `Stroke`s, undo, redo, `erase`, `to_text`/`from_text`).
- `hwr`: `recognize(&Ink, progress) -> String`. `page` (lines, atoms), `raster` and `net` (the
  classifier), `lexicon` (words and pairs), `decode` (the search; `Params` are its weights),
  `structure` (what lines are; Markdown).
- `spell`: `suggest`, `correct`, `correct_text` (a whole Markdown note; code, links, names and
  words in capitals are left alone).
- `search`: `search(&store, query, per_note) -> Vec<SearchHit{path,title,matches[line,col,snippet]}>`,
  case-insensitive.
- `buffer`, `wrap`, `editor`, `markdown`: the text editor, as before (`Editor` = Buffer + Layout
  + viewport; `LineKind` styles its rows).
- `ui`: the screens. `ui/ink_screen.rs` is the page: the SDK's loop delivers taps and swipes,
  not the path of a finger, so while the page is shown the app reads the input itself, draws
  strokes with Tusche (`tusche-rosie` is Rosie's display as its panel) and hit-tests its own
  widget tree; a message that leaves the page ends that loop.

## The classifier and the word list

Built in (`assets/hwr`, 1.2 MB together), made by `tools/hwr`:

| File | What | Made from |
|---|---|---|
| `model.bin` | the network's weights | `prep_sd19.py`, `prep_fonts.py`, `train.py`, `export.py` |
| `words.bin` | 82 840 words with how common each is | `make_words.py` |
| `pairs.bin` | 242 342 pairs of words | `make_words.py` |

- Letters and digits: [NIST Special Database 19](https://www.nist.gov/srd/nist-special-database-19)
  (hand-printed forms, public domain), partitions hsf_0 to hsf_3, hsf_6 and hsf_7 to learn
  from, hsf_4 kept apart to measure with. Each picture is thinned to a line one dot wide, so
  that it looks like a stroke drawn on the page.
- Signs the database lacks (`! ? ( ) / + = # * & @ $ % < > [ ] { } ~ ^ | : ; " -`): 64
  handwriting fonts from [Google Fonts](https://github.com/google/fonts) (OFL and Apache
  licences), thinned the same way. Used to learn from only; no font is in the program.
- Boxes, empty and ticked: drawn by `synth_box` in `hw.py`.
- Words and pairs: [SymSpell](https://github.com/wolfgarbe/SymSpell)'s English frequency
  dictionaries (MIT), which are Google Books Ngram counts met with SCOWL.

To make them again: `tools/hwr/README.md`.

## UI layer notes

Editor loop: apply action on `Editor` (`insert_char`, `move_*`, `page`, `tap(row, x)`, `undo`...),
then `take_dirty()` gives on-screen row indices to repaint (partial e-ink refresh; an empty vec
means no refresh), and `row(i)`/`view()` give text, `LineKind`, cursor column and selection
range per row. Call `set_width`/`set_measure`/`set_viewport_rows` on layout or font changes
(forces a full redraw). Save with `store.save(path, &editor.text())` then `editor.mark_saved()`.

The page: `Presenter` paces what goes to the panel (`Pace::looks`, a tile again at once: new
ink only turns dots that stood still), goes direct where the panel has the mode, and shows
what was drawn quick once more in greys when the hand has rested 0.9 s. The display's game
mode is on from the first touch until 15 s after the last. When the page is left, the SDK's
picture of the screen is set to the one with the ink on it (`Ctx::draw_raw`).

Icon: `icon.svg`.

The [Rosie SDK](https://github.com/tahuffman1s/rosie-sdk) is followed by itself (`.github/workflows/sdk.yml`): when a
part of it that this app uses changes, the app is tested with it and released again.
