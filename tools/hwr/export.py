#!/usr/bin/env python3
"""The trained network as the file the program builds in, and a few pictures with their
answers for the program's own test.

    export.py net_a.pt 12,24,48,160 ../../assets/hwr/model.bin ../../tests/fixtures/hwr_vectors.bin

model.bin: "HWR1", u16 number of classes, the classes (one byte each; 0 is the class for
two letters taken as one), then five layers (three 3x3 convolutions with their batch
norms folded in, two full ones), each as: u16 inputs, u16 outputs, a f32 scale for each
output, the weights as i8 (weight = byte * scale of its output), a f32 bias for each
output. Little endian.

hwr_vectors.bin: u16 count, then for each: u16 points, the points as f32 x, y (one
stroke), f32 ln-probabilities of all classes.
"""
import struct, sys, numpy as np, torch
from hw import *
from model import Net

pt, ch, out, vec = sys.argv[1], tuple(int(x) for x in sys.argv[2].split(',')), sys.argv[3], sys.argv[4]
net = Net(*ch, len(CLASSES)); net.load_state_dict(torch.load(pt)); net.eval()

def pack(w, b):
    w = w.detach().numpy().astype(np.float64); b = b.detach().numpy().astype(np.float32)
    flat = w.reshape(w.shape[0], -1)
    scale = np.abs(flat).max(1) / 127.0
    q = np.round(flat / scale[:, None]).astype(np.int8)
    n_in = w.shape[1]
    return struct.pack('<HH', n_in, w.shape[0]) + scale.astype('<f4').tobytes() + q.tobytes() + b.astype('<f4').tobytes(), \
        torch.tensor((q * scale[:, None]).reshape(w.shape), dtype=torch.float32)

blob = b'HWR1' + struct.pack('<H', len(CLASSES)) + bytes(ord(c) for c in CLASSES)
with torch.no_grad():
    for conv, bn in ((net.c1, net.b1), (net.c2, net.b2), (net.c3, net.b3)):
        g = bn.weight / torch.sqrt(bn.running_var + bn.eps)
        w = conv.weight * g[:, None, None, None]
        b = (conv.bias - bn.running_mean) * g + bn.bias
        data, wq = pack(w, b); blob += data
        # the network as the program will run it: rounded weights, no batch norm
        conv.weight.copy_(wq); conv.bias.copy_(b)
        bn.weight.fill_(1); bn.bias.fill_(0); bn.running_mean.fill_(0); bn.running_var.fill_(1 - bn.eps)
    for fc in (net.f1, net.f2):
        data, wq = pack(fc.weight, fc.bias); blob += data
        fc.weight.copy_(wq)
open(out, 'wb').write(blob)
print(len(blob), 'bytes')

fo = np.load('fonts.npz'); rng = np.random.default_rng(3)
pick = rng.choice(len(fo['pts']), 12, replace=False)
v = struct.pack('<H', len(pick))
with torch.no_grad():
    for i in pick:
        p = unpack(fo['pts'][i])
        lp = torch.log_softmax(net(torch.from_numpy(render([p])).unsqueeze(1)), 1)[0].numpy()
        v += struct.pack('<H', len(p)) + p.astype('<f4').tobytes() + lp.astype('<f4').tobytes()
        print(chr(fo['y'][i]), CLASSES[int(lp.argmax())], round(float(np.exp(lp.max())), 3))
open(vec, 'wb').write(v)
