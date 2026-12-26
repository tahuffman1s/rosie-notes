"""The classifier."""
import torch.nn as nn, torch.nn.functional as F

class Net(nn.Module):
    def __init__(s, c1, c2, c3, fc, n):
        super().__init__()
        s.c1 = nn.Conv2d(1, c1, 3, padding=1); s.c2 = nn.Conv2d(c1, c2, 3, padding=1)
        s.c3 = nn.Conv2d(c2, c3, 3, padding=1); s.f1 = nn.Linear(c3 * 16, fc); s.f2 = nn.Linear(fc, n)
        s.b1 = nn.BatchNorm2d(c1); s.b2 = nn.BatchNorm2d(c2); s.b3 = nn.BatchNorm2d(c3)
        s.dp = nn.Dropout(0.25)
    def forward(s, x):
        x = F.max_pool2d(F.relu(s.b1(s.c1(x))), 2)
        x = F.max_pool2d(F.relu(s.b2(s.c2(x))), 2)
        x = F.max_pool2d(F.relu(s.b3(s.c3(x))), 2)
        return s.f2(s.dp(F.relu(s.f1(x.flatten(1)))))
