"""SD19 by_class -> skeleton point sets. Train: hsf_0,1,2,3,6,7. Test: hsf_4 (other writers)."""
import zipfile, io, sys, random, collections
import numpy as np
from PIL import Image
from skimage.morphology import skeletonize
from multiprocessing import Pool

ZIP = '../data/by_class.zip'
MAXP = 200
TRAIN_CAP, TEST_CAP = 9000, 900

def work(args):
    names = args
    z = zipfile.ZipFile(ZIP)
    out = []
    for n in names:
        im = np.array(Image.open(io.BytesIO(z.read(n))).convert('L')) < 128
        if im.sum() < 12:
            out.append(None); continue
        sk = skeletonize(im)
        ys, xs = np.nonzero(sk)
        if len(xs) < 4:
            out.append(None); continue
        if len(xs) > MAXP:
            idx = np.linspace(0, len(xs) - 1, MAXP).astype(int)
            # keep spatial spread: random subset is fine for a disc-union render
            idx = np.random.default_rng(len(xs)).choice(len(xs), MAXP, replace=False)
            xs, ys = xs[idx], ys[idx]
        p = np.full((MAXP, 2), 255, np.uint8)
        p[:len(xs), 0] = xs; p[:len(xs), 1] = ys
        out.append(p)
    return out

def main():
    z = zipfile.ZipFile(ZIP)
    by = collections.defaultdict(list)
    for n in z.namelist():
        if not n.endswith('.png'): continue
        _, cls, part, _ = n.split('/')
        if not part.startswith('hsf_'): continue
        by[(chr(int(cls, 16)), part == 'hsf_4')].append(n)
    random.seed(1)
    for split, cap in (('train', TRAIN_CAP), ('test', TEST_CAP)):
        names, labels = [], []
        for (ch, is_test), lst in sorted(by.items()):
            if is_test != (split == 'test'): continue
            random.shuffle(lst)
            names += lst[:cap]; labels += [ord(ch)] * min(cap, len(lst))
        print(split, len(names), flush=True)
        chunks = [names[i:i + 2000] for i in range(0, len(names), 2000)]
        res = []
        with Pool(4) as p:
            for i, r in enumerate(p.imap(work, chunks)):
                res += r
                if i % 20 == 0: print(split, i, len(chunks), flush=True)
        keep = [i for i, r in enumerate(res) if r is not None]
        np.savez_compressed(f'sd19_{split}.npz', pts=np.stack([res[i] for i in keep]),
                            y=np.array([labels[i] for i in keep], np.uint8))
main()
