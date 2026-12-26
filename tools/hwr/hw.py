"""Shared: class list, the glyph renderer (the same arithmetic as src/hwr/raster.rs), augmentation."""
import numpy as np
SYMS = '!?()/\\+=#*&@$%<>[]{}~^|:;"-'
ALNUM = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz'
# After the characters: a box drawn by hand (\x01), one with a tick or a cross in it
# (\x02), and last junk: two letters taken as one (\x00).
CLASSES = list(ALNUM + SYMS) + ['\x01', '\x02', '\x00']
C_BOX, C_TICKED, JUNK = len(CLASSES) - 3, len(CLASSES) - 2, len(CLASSES) - 1
IDX = {c: i for i, c in enumerate(CLASSES)}
S, BOX, R = 32, 24.0, 1.0

def render(pts_list, radius=None):
    """pts_list: list of (n,2) float arrays (x,y). Returns (B,S,S) float32 in 0..1."""
    B = len(pts_list)
    out = np.full((B, S * S), 9.0, np.float32)
    bi, pi, dd = [], [], []
    offs = np.array([(dx, dy) for dy in range(-2, 2) for dx in range(-2, 2)], np.int32)
    for b, p in enumerate(pts_list):
        mn, mx = p.min(0), p.max(0)
        ext = max(mx[0] - mn[0], mx[1] - mn[1], 1e-3)
        s = BOX / ext
        q = (p - (mn + mx) / 2) * s + S / 2
        base = np.floor(q - 0.5).astype(np.int32)                # pixel whose centre is left/above
        cell = base[:, None, :] + offs[None, :, :] + 1           # (n,16,2) pixel coords
        cx = cell[..., 0]; cy = cell[..., 1]
        ok = (cx >= 0) & (cx < S) & (cy >= 0) & (cy < S)
        d = np.sqrt((cx + 0.5 - q[:, None, 0]) ** 2 + (cy + 0.5 - q[:, None, 1]) ** 2)
        bi.append(np.full(ok.sum(), b, np.int64)); pi.append((cy * S + cx)[ok]); dd.append(d[ok])
    bi = np.concatenate(bi); pi = np.concatenate(pi); dd = np.concatenate(dd).astype(np.float32)
    np.minimum.at(out, (bi, pi), dd)
    r = np.full((B, 1), R, np.float32) if radius is None else np.asarray(radius, np.float32).reshape(B, 1)
    return np.clip(r + 0.5 - out, 0, 1).reshape(B, S, S)

def unpack(row):
    n = int((row[:, 0] != 255).sum())
    return row[:n].astype(np.float32)

def augment(p, rng, strong=1.0):
    p = p - p.mean(0)
    size = max(np.ptp(p[:, 0]), np.ptp(p[:, 1]), 1.0)
    a = rng.uniform(-0.2, 0.2) * strong
    sh = rng.uniform(-0.35, 0.35) * strong
    sx = np.exp(rng.uniform(-0.25, 0.25) * strong)
    c, s_ = np.cos(a), np.sin(a)
    M = np.array([[c, -s_], [s_, c]]) @ np.array([[1, sh], [0, 1]]) @ np.array([[sx, 0], [0, 1]])
    p = p @ M.T
    # slow wave: the hand is not a ruler
    f = rng.uniform(0.6, 2.0, 2) * np.pi / size
    ph = rng.uniform(0, 6.28, 2)
    amp = rng.uniform(0, 0.035) * size * strong
    p = p + amp * np.stack([np.sin(p[:, 1] * f[0] + ph[0]), np.sin(p[:, 0] * f[1] + ph[1])], 1)
    p = p + rng.normal(0, 0.004 * size, p.shape)
    return p.astype(np.float32)


def _path(pts, rng, wobble=0.02):
    """Points along a polyline, about one a dot apart, with a hand's wobble."""
    out = []
    for a, b in zip(pts, pts[1:]):
        a, b = np.array(a, float), np.array(b, float)
        n = max(int(np.hypot(*(b - a))), 2)
        t = np.linspace(0, 1, n)[:, None]
        bow = np.sin(t * np.pi) * rng.normal(0, wobble * 100) * np.array([(b - a)[1], -(b - a)[0]]) / max(np.hypot(*(b - a)), 1)
        out.append(a + (b - a) * t + bow)
    return np.concatenate(out)

def synth_box(rng, ticked):
    """A box as people draw one before a task: about square, corners that do not quite
    meet or overshoot, sides that bow; `ticked` with a tick, a cross or a slash in it."""
    w, h = 100 * np.exp(rng.uniform(-0.2, 0.2)), 100.0
    c = np.array([(0, 0), (w, 0), (w, h), (0, h)], float) + rng.normal(0, 4, (4, 2))
    start, turn = int(rng.integers(4)), 1 if rng.random() < 0.5 else -1
    order = [(start + i * turn) % 4 for i in range(5)]
    corners = [c[i] for i in order]
    corners[-1] = corners[-1] + rng.normal(0, 6, 2)          # the end misses the start
    parts = [_path(corners, rng)]
    if ticked:
        kind = rng.random(); j = lambda: rng.normal(0, 5, 2)
        if kind < 0.5:    # a tick, which often flies out of the box
            fly = rng.uniform(0, 0.45)
            parts.append(_path([np.array((w * .2, h * .5)) + j(), np.array((w * .42, h * .8)) + j(), np.array((w * (.85 + fly), h * (.15 - fly))) + j()], rng))
        elif kind < 0.85:  # a cross
            parts.append(_path([np.array((w * .15, h * .15)) + j(), np.array((w * .85, h * .85)) + j()], rng))
            parts.append(_path([np.array((w * .85, h * .15)) + j(), np.array((w * .15, h * .85)) + j()], rng))
        else:              # one stroke through it
            parts.append(_path([np.array((w * .1, h * .9)) + j(), np.array((w * .9, h * .1)) + j()], rng))
    p = np.concatenate(parts)
    if len(p) > 200: p = p[rng.choice(len(p), 200, replace=False)]
    return p.astype(np.float32)
