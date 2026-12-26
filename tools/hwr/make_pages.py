#!/usr/bin/env python3
"""Pages of handwriting whose text is known, to measure the reader with.

    make_pages.py by_class.zip fonts/ OUT_DIR lines SEED [TEXT_FILE COUNT [SKIP]]
    make_pages.py by_class.zip fonts/ OUT_DIR notes SEED

The letters and digits are hand-printed ones from NIST Special Database 19, partition
hsf_4: writers the classifier was not trained on. Each is thinned to a line one dot wide,
traced into strokes and set on the ruled page: on the baseline, at capital or small-letter
height, with gaps inside and between words, all a little uneven. Signs the database lacks
are traced from handwriting fonts (! ? ( ) : ; # and the like) or drawn (full stop, comma,
apostrophe, dash, box, underline).

The writing is real; the way it is set on the page is not: what a person does to a whole
line (slant, drift, letters that touch) is only imitated. The numbers this gives are an
upper bound on what a hand on the device gets.

`lines` writes sentences, one paragraph each: the ones below, or COUNT lines of TEXT_FILE
(after its first SKIP, 40 unless given).
`notes` writes three notes with headings, lists, tasks, a rule, a quotation and marked
words. OUT_DIR gets NAME.ink (see src/ink.rs) and NAME.md (the Markdown it should be read
as).
"""
import glob, io, math, os, random, sys, zipfile
import numpy as np
from PIL import Image, ImageDraw, ImageFont
from skimage.morphology import skeletonize

W, H, PITCH = 825, 1016, 84
ASC = set('bdfhklt') | set('ABCDEFGHIJKLMNOPQRSTUVWXYZ') | set('0123456789')
DESC = set('gpqy')


def trace(sk):
    """A thinned picture as polylines of (x, y)."""
    pts = set(zip(*np.nonzero(sk)[::-1]))

    def nb(p):
        return [(p[0] + dx, p[1] + dy) for dx in (-1, 0, 1) for dy in (-1, 0, 1)
                if (dx or dy) and (p[0] + dx, p[1] + dy) in pts]
    left = set(pts)
    lines = []
    while left:
        ends = [p for p in left if sum(q in left for q in nb(p)) <= 1]
        cur = min(ends) if ends else min(left)
        line = [cur]
        left.discard(cur)
        # start from a pixel already drawn, so the strokes of a crossing meet
        back = [q for q in nb(cur) if q not in left]
        if back:
            line.insert(0, back[0])
        while True:
            nx = [q for q in nb(cur) if q in left]
            if not nx:
                break
            if len(line) > 1:
                d = (cur[0] - line[-2][0], cur[1] - line[-2][1])
                nx.sort(key=lambda q: -((q[0] - cur[0]) * d[0] + (q[1] - cur[1]) * d[1]))
            cur = nx[0]
            line.append(cur)
            left.discard(cur)
        end = [q for q in nb(cur) if q not in left and q not in line[-3:]]
        if end and len(line) > 2:
            line.append(end[0])
        if len(line) >= 2 or not lines:
            lines.append(line)
    return [l[::2] + ([l[-1]] if len(l) % 2 == 0 else []) for l in lines]


class Glyphs:
    def __init__(self, zpath, fonts, rng):
        self.z = zipfile.ZipFile(zpath)
        self.rng = rng
        self.by = {}
        for n in self.z.namelist():
            if n.endswith('.png') and '/hsf_4/' in n:
                self.by.setdefault(chr(int(n.split('/')[1], 16)), []).append(n)
        self.fonts = [ImageFont.truetype(f, 110) for f in sorted(glob.glob(fonts + '/*.ttf'))[::3]]

    def get(self, ch):
        """Strokes of `ch`, the box of the whole at (0, 0)."""
        for _ in range(20):
            if ch in self.by:
                png = self.z.read(self.rng.choice(self.by[ch]))
                im = np.array(Image.open(io.BytesIO(png)).convert('L')) < 128
            else:
                img = Image.new('L', (320, 320), 0)
                ImageDraw.Draw(img).text((100, 70), ch, font=self.rng.choice(self.fonts), fill=255)
                im = np.array(img) > 100
            if im.sum() < 12:
                continue
            lines = [l for l in trace(skeletonize(im)) if len(l) >= 2]
            if not lines:
                continue
            x0 = min(p[0] for l in lines for p in l)
            y0 = min(p[1] for l in lines for p in l)
            return [[(p[0] - x0, p[1] - y0) for p in l] for l in lines]
        raise RuntimeError(ch)


class Page:
    def __init__(self, g, rng):
        self.g, self.rng, self.strokes = g, rng, []

    def add(self, pts):
        self.strokes.append([(int(round(x)), int(round(y))) for x, y in pts])

    def text(self, s, row, x=44.0, cap=None, rows=1):
        """Write `s` on ruled row `row` from `x`; returns where it ends."""
        r = self.rng
        cap = cap or r.uniform(44, 54)
        xh = cap * r.uniform(0.6, 0.66)
        base = (row + rows) * PITCH + r.uniform(-3, 3)
        slope = r.uniform(-0.012, 0.012)
        x_start = x
        for ch in s:
            if ch == ' ':
                x += xh * r.uniform(0.85, 1.15)
                continue
            y = base + (x - x_start) * slope + r.uniform(-1.5, 1.5)
            if ch in ".,'-":
                x = self.small(ch, x, y, cap, xh) + xh * r.uniform(0.1, 0.22)
                continue
            ls = self.g.get(ch)
            gw = max(p[0] for l in ls for p in l) or 1
            gh = max(p[1] for l in ls for p in l) or 1
            if ch in ASC or ch in '!?()#$%&@/[]':
                h, top = cap * r.uniform(0.92, 1.04), None
            elif ch in DESC:
                h, top = xh * r.uniform(1.4, 1.55), y - xh * r.uniform(0.95, 1.05)
            elif ch in 'ij':
                h, top = cap * r.uniform(0.85, 0.95) + (xh * 0.45 if ch == 'j' else 0), None
            elif ch == ':':
                h, top = xh * r.uniform(0.85, 1.0), None
            elif ch == ';':
                h, top = xh * 1.25, y - xh * 0.95
            elif ch == '"':
                h, top = cap * 0.33, y - cap
            elif ch in '+=*':
                h, top = cap * 0.5, y - cap * 0.8
            elif ch == '>':
                h, top = cap * 0.6, y - cap * 0.75
            else:
                h, top = xh * r.uniform(0.93, 1.07), None
            k = h / gh
            if gw * k > 1.5 * cap:      # a wide flat scrawl is not made huge
                k = 1.5 * cap / gw
            if ch == 'j' and top is None:
                top = y + xh * 0.45 - gh * k
            if top is None:
                top = y - gh * k
            for l in ls:
                self.add([(x + p[0] * k, top + p[1] * k) for p in l])
            x += gw * k + xh * r.uniform(0.1, 0.24)
        return x

    def small(self, ch, x, y, cap, xh):
        r = self.rng
        if ch == '.':
            self.add([(x + 2, y - 2)])
            return x + 4
        if ch == ',':
            self.add([(x + 5, y - 3), (x + 4, y + 3), (x + 1, y + 9)])
            return x + 6
        if ch == "'":
            self.add([(x + 3, y - cap), (x + 2, y - cap + 10)])
            return x + 4
        w = xh * r.uniform(0.45, 0.7)
        m = y - xh * 0.5
        self.add([(x, m), (x + w / 2, m + r.uniform(-1, 1)), (x + w, m + r.uniform(-2, 2))])
        return x + w

    def bullet(self, row, x, kind='-'):
        r = self.rng
        y = (row + 1) * PITCH - 16 + r.uniform(-3, 3)
        if kind == '-':
            self.add([(x, y), (x + 9, y + 1), (x + r.uniform(16, 22), y + r.uniform(-1, 1))])
            return x + 44
        self.add([(x + 3 + 3 * math.cos(a / 3), y + 3 * math.sin(a / 3)) for a in range(0, 24)])
        return x + 36

    def box(self, row, x, done):
        r = self.rng
        s = r.uniform(30, 36)
        b = (row + 1) * PITCH - 4

        def j():
            return r.uniform(-1.5, 1.5)
        c = [(x + j(), b - s + j()), (x + s + j(), b - s + j()), (x + s + j(), b + j()), (x + j(), b + j()),
             (x + j(), b - s + j())]
        pts = []
        for a, bb in zip(c, c[1:]):
            pts += [(a[0] + (bb[0] - a[0]) * t / 4, a[1] + (bb[1] - a[1]) * t / 4) for t in range(4)]
        self.add(pts + [c[-1]])
        if done:
            self.add([(x + s * 0.2, b - s * 0.5), (x + s * 0.42, b - s * 0.22), (x + s * 0.8, b - s * 0.82)])
        return x + s + 26

    def underline(self, row, x0, x1, dy=10):
        y = (row + 1) * PITCH + dy
        n = 8
        self.add([(x0 + (x1 - x0) * i / n, y + self.rng.uniform(-1.5, 1.5)) for i in range(n + 1)])

    def strike(self, row, x0, x1):
        y = (row + 1) * PITCH - 16
        n = 6
        self.add([(x0 + (x1 - x0) * i / n, y + self.rng.uniform(-2, 2)) for i in range(n + 1)])

    def rule(self, row):
        y = (row + 1) * PITCH - 30
        n = 10
        self.add([(60 + 680 * i / n, y + self.rng.uniform(-2, 2)) for i in range(n + 1)])

    def ink(self):
        out = [f'ink 1 {W} {H} {PITCH}', 'page']
        for s in self.strokes:
            keep = [s[0]] + [p for i, p in enumerate(s[1:], 1) if p != s[i - 1]]
            last = (0, 0)
            parts = []
            for p in keep:
                parts.append(f'{p[0] - last[0]},{p[1] - last[1]}')
                last = p
            out.append(' '.join(parts))
        return '\n'.join(out) + '\n'


LINES = """Call the dentist on Monday
Buy milk, eggs and bread
The meeting starts at 10
Send the report to Anna
Water the plants twice a week
Book a table for six people
Pick up the parcel today
Remember to charge the phone
Train leaves at 7 from platform 2
Finish reading chapter 12
Ask about the new schedule
Pay the rent before Friday
Dinner with Tom and Sarah
The garden needs more light
Write down every good idea
Check the tyres and the oil
We walked along the river
Her birthday is in March
Return the books to the library
Nothing happened until noon
A long walk clears the mind
Try the recipe with less sugar
Three coffees and one tea
Back up the photos tonight
Is the window still open?
What a lovely quiet morning!
It doesn't have to be perfect
Clean the kitchen, then rest
Could we move it to Thursday?
Bring warm clothes and boots
The answer was 42 all along
Fix the door (it sticks)
Maybe a small house by the sea
Order new filters for the pump
Learn ten words every day
The bus was late again
Plan the trip to Lisbon
Find a gift for mother
Don't forget the keys
Budget: 250 for food
""".strip().split('\n')


def wrap(text, n=28):
    out, cur = [], ''
    for w in text.split():
        if len(cur) + len(w) + 1 > n and cur:
            out.append(cur)
            cur = w
        else:
            cur = (cur + ' ' + w).strip()
    if cur:
        out.append(cur)
    return out


def lines_pages(g, rng, save, lines, seed):
    # A sentence that does not fit goes on in the next row: read, it is one paragraph.
    # A row is left empty after each.
    state = {'page': Page(g, rng), 'row': 0, 'done': [], 'n': 0}

    def flush():
        if state['done']:
            save(f"lines{seed}-{state['n']:02}", state['page'], '\n\n'.join(state['done']))
            state['n'] += 1
        state.update(page=Page(g, rng), row=0, done=[])
    for s in lines:
        if state['row'] > 9:
            flush()
        page = state['page']
        cap = rng.uniform(42, 52)
        x = x0 = rng.uniform(40, 56)
        for w in s.split():
            mark = len(page.strokes)
            end = page.text(w, state['row'], x=x, cap=cap)
            if end > W - 24 and x > x0:
                del page.strokes[mark:]
                state['row'] += 1
                end = page.text(w, state['row'], x=x0, cap=cap)
            x = end + cap * 0.62 * rng.uniform(0.85, 1.15)
        state['done'].append(s)
        state['row'] += 2
    flush()


def notes(g, rng, save):
    # 1: a heading by #, bullets, nesting, tasks
    p = Page(g, rng)
    x = p.text('#', 0, x=44)
    p.text('Weekend', 0, x=x + 22)
    for row, (s, deep) in enumerate([('buy paint', 0), ('two brushes', 1), ('white and grey', 1), ('call Peter', 0)], 1):
        x = p.bullet(row, 48 + 66 * deep)
        p.text(s, row, x=x)
    x = p.box(5, 46, True)
    p.text('wash the car', 5, x=x)
    x = p.box(6, 46, False)
    p.text('fix the gate', 6, x=x)
    p.text('Rain is likely on Sunday', 8)
    save('note-list', p, '# Weekend\n\n- buy paint\n    - two brushes\n    - white and grey\n- call Peter\n'
         '- [x] wash the car\n- [ ] fix the gate\n\nRain is likely on Sunday')
    # 2: a big heading, numbers, a paragraph over three lines, a rule, a quotation
    p = Page(g, rng)
    p.text('Recipe', 0, cap=118, rows=2)
    for row, s in enumerate(['Boil the water', 'Add salt and rice', 'Wait ten minutes'], 2):
        x = p.text(f'{row - 1}.', row, x=46)
        p.text(s, row, x=x + 30)
    para = ['This is enough for four', 'people and keeps well in', 'the fridge.']
    for i, s in enumerate(para):
        # a line that goes on reaches the edge of the page: written until it does
        for cap in (48, 52, 44, 56, 40, 60, 48):
            mark = len(p.strokes)
            end = p.text(s, 6 + i, cap=cap)
            if i == 2 or 660 < end < W - 20:
                break
            del p.strokes[mark:]
    p.rule(9)
    x = p.text('>', 10, x=46)
    p.text('Always taste first', 10, x=x + 20)
    save('note-recipe', p, '# Recipe\n\n1. Boil the water\n2. Add salt and rice\n3. Wait ten minutes\n\n'
         + ' '.join(para) + '\n\n---\n\n> Always taste first')
    # 3: an underlined heading, bold and crossed-out words
    p = Page(g, rng)
    end = p.text('Monday plan', 0)
    p.underline(0, 40, end + 4)
    x = p.text('Meet', 2)
    a = x + 30
    x = p.text('Anna', 2, x=a)
    p.underline(2, a - 4, x)
    p.text('at noon', 2, x=x + 30)
    x = p.text('Bring the', 4)
    a = x + 30
    x = p.text('old', 4, x=a)
    p.strike(4, a - 6, x + 4)
    p.text('new plans', 4, x=x + 30)
    save('note-marks', p, '## Monday plan\n\nMeet **Anna** at noon\n\nBring the ~~old~~ new plans')


def main():
    zpath, fonts, out, mode = sys.argv[1:5]
    seed = int(sys.argv[5]) if len(sys.argv) > 5 else 1
    rng = random.Random(seed)
    g = Glyphs(zpath, fonts, rng)
    os.makedirs(out, exist_ok=True)

    def save(name, page, md):
        open(f'{out}/{name}.ink', 'w').write(page.ink())
        open(f'{out}/{name}.md', 'w').write(md + '\n')
    if mode == 'notes':
        notes(g, rng, save)
        return
    lines = list(LINES)
    if len(sys.argv) > 6:
        ok = set("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789 .,'-!?():;")
        text = ''.join(c if c in ok else ' ' for c in open(sys.argv[6]).read())
        skip = int(sys.argv[8]) if len(sys.argv) > 8 else 40
        lines = wrap(text)[skip:skip + int(sys.argv[7])]
    lines_pages(g, rng, save, lines, seed)


main()
