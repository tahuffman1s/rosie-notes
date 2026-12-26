"""Handwriting fonts -> skeleton point sets for every printable ASCII char."""
import glob, numpy as np
from PIL import Image, ImageDraw, ImageFont
from skimage.morphology import skeletonize
MAXP = 200
CHARS = [chr(c) for c in range(33, 127)]
pts, ys, fid = [], [], []
for fi, path in enumerate(sorted(glob.glob('../fonts/*.ttf'))):
    try:
        font = ImageFont.truetype(path, 110)
    except Exception as e:
        print('skip', path, e); continue
    nd = None
    for ch in CHARS:
        im = Image.new('L', (320, 320), 0)
        ImageDraw.Draw(im).text((100, 70), ch, font=font, fill=255)
        a = np.array(im) > 100
        if a.sum() < 20: continue
        sk = skeletonize(a)
        yy, xx = np.nonzero(sk)
        if len(xx) < 3: continue
        ext = max(xx.max() - xx.min(), yy.max() - yy.min(), 1)
        s = min(1.0, 126.0 / ext)
        x = (xx - xx.min()) * s; y = (yy - yy.min()) * s
        if len(x) > MAXP:
            idx = np.random.default_rng(len(x)).choice(len(x), MAXP, replace=False)
            x, y = x[idx], y[idx]
        p = np.full((MAXP, 2), 255, np.uint8)
        p[:len(x), 0] = np.round(x); p[:len(x), 1] = np.round(y)
        pts.append(p); ys.append(ord(ch)); fid.append(fi)
np.savez_compressed('fonts.npz', pts=np.stack(pts), y=np.array(ys, np.uint8), font=np.array(fid, np.uint8))
print(len(pts), len(set(fid)))
