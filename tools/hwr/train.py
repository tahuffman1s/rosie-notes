import sys, time, numpy as np, torch, torch.nn as nn, torch.nn.functional as F
from torch.utils.data import IterableDataset, DataLoader
from hw import *
from model import Net
torch.set_num_threads(2)
CH = tuple(int(x) for x in (sys.argv[1] if len(sys.argv) > 1 else '12,24,48,160').split(','))
EPOCHS = int(sys.argv[2]) if len(sys.argv) > 2 else 16
TAG = sys.argv[3] if len(sys.argv) > 3 else 'a'
BATCH, STEPS = 256, 1500

tr = np.load('sd19_train.npz'); te = np.load('sd19_test.npz'); fo = np.load('fonts.npz')
def by_class(pts, y):
    d = {}
    for c in np.unique(y):
        ch = chr(c)
        if ch in IDX: d[IDX[ch]] = pts[y == c]
    return d
TR = by_class(tr['pts'], tr['y']); FO = by_class(fo['pts'], fo['y'])
N_AL = len(ALNUM)

class Gen(IterableDataset):
    def __iter__(self):
        info = torch.utils.data.get_worker_info()
        rng = np.random.default_rng(int(time.time() * 1000) % 2**31 + (info.id if info else 0) * 977)
        while True:
            ps, ys, rs = [], [], []
            for _ in range(BATCH):
                u = rng.random()
                if u < 0.07:      # junk: two or three letters side by side
                    k = 2 if rng.random() < 0.8 else 3
                    parts, x = [], 0.0
                    for _ in range(k):
                        c = int(rng.integers(0, N_AL)); a = TR[c]
                        q = augment(unpack(a[rng.integers(len(a))]), rng)
                        q = q - q.min(0); h = max(q[:, 1].max(), 1.0)
                        q = q * (rng.uniform(0.6, 1.0) * 100 / h)
                        q[:, 0] += x; q[:, 1] += rng.uniform(0, 25)
                        x = q[:, 0].max() + rng.uniform(8, 45)
                        parts.append(q)
                    p = np.concatenate(parts); y = JUNK
                elif u < 0.035 + 0.07:   # a task's box
                    y = C_BOX if rng.random() < 0.5 else C_TICKED
                    p = augment(synth_box(rng, y == C_TICKED), rng, 0.6)
                elif u < 0.035 + 0.07 + 0.22:   # a symbol from a font
                    c = int(rng.integers(N_AL, C_BOX))
                    if c not in FO: continue
                    a = FO[c]; p = augment(unpack(a[rng.integers(len(a))]), rng, 1.3); y = c
                elif u < 0.035 + 0.07 + 0.22 + 0.10:   # a letter or digit from a font
                    c = int(rng.integers(0, N_AL)); a = FO[c]
                    p = augment(unpack(a[rng.integers(len(a))]), rng, 1.2); y = c
                else:             # a letter or digit, by hand: small letters most, as in writing
                    v = rng.random()
                    c = int(rng.integers(36, 62)) if v < 0.6 else int(rng.integers(10, 36)) if v < 0.82 else int(rng.integers(0, 10))
                    a = TR[c]; p = augment(unpack(a[rng.integers(len(a))]), rng); y = c
                ps.append(p); ys.append(y); rs.append(rng.uniform(0.75, 1.35))
            yield torch.from_numpy(render(ps, rs)).unsqueeze(1), torch.tensor(ys)

def fold(c):  # case and look-alikes folded, for a score that means something
    ch = CLASSES[c]
    return ch.lower() if ch.isalpha() else ch

def evaluate(net):
    net.eval(); ok = okf = ok3 = n = 0
    y_all = np.array([IDX[chr(c)] for c in te['y']])
    with torch.no_grad():
        for i in range(0, len(y_all), 1024):
            ps = [unpack(r) for r in te['pts'][i:i + 1024]]
            lo = net(torch.from_numpy(render(ps)).unsqueeze(1))
            lo[:, N_AL:] = -1e9   # the test set has letters and digits only
            top = lo.topk(3, 1).indices.numpy(); y = y_all[i:i + 1024]
            ok += (top[:, 0] == y).sum(); ok3 += (top == y[:, None]).any(1).sum()
            okf += sum(fold(a) == fold(b) for a, b in zip(top[:, 0], y)); n += len(y)
    net.train(); return ok / n, okf / n, ok3 / n

if __name__ == '__main__':
    net = Net(*CH, len(CLASSES))
    print('params', sum(p.numel() for p in net.parameters()), flush=True)
    opt = torch.optim.AdamW(net.parameters(), 2e-3, weight_decay=1e-4)
    sched = torch.optim.lr_scheduler.OneCycleLR(opt, 4e-3, total_steps=EPOCHS * STEPS)
    dl = iter(DataLoader(Gen(), batch_size=None, num_workers=2))
    for ep in range(EPOCHS):
        t = time.time(); tot = 0
        for _ in range(STEPS):
            x, y = next(dl)
            loss = F.cross_entropy(net(x), y, label_smoothing=0.05)
            opt.zero_grad(); loss.backward(); opt.step(); sched.step(); tot += loss.item()
        print(ep, round(tot / STEPS, 4), 'test exact/folded/top3 %.4f %.4f %.4f' % evaluate(net), round(time.time() - t), 's', flush=True)
        torch.save(net.state_dict(), f'net_{TAG}.pt')
