"""PixelOE 원본으로 T2-04의 기준 그림을 만든다. 앱에는 들어가지 않는다.

사용법:
  git clone https://github.com/KohakuBlueleaf/PixelOE && git -C PixelOE checkout 7ce444b36d
  uv run --no-project --python 3.12 --with numpy --with pillow --with opencv-python-headless \
      python scripts/pixeloe_reference.py PixelOE/src

입력 그림은 여기서 직접 그린다. torch는 원본이 배열을 나누는 데만 쓰므로 같은 일을 하는 numpy 함수로 대신한다.
"""

import sys
import types
from pathlib import Path

import cv2
import numpy as np
from PIL import Image, ImageDraw


class Tensor(np.ndarray):
    def transpose(self, a, b):
        return np.swapaxes(self, a, b)

    def numpy(self):
        return np.asarray(self)


def lower_median(x, dim, keepdims):
    # torch.median은 짝수 개면 가운데 둘 중 작은 값을 준다.
    n = x.shape[dim]
    values = np.take(np.sort(x, axis=dim), [(n - 1) // 2], axis=dim)
    return types.SimpleNamespace(values=values)


def unfold(x, kernel, _dilation, _padding, stride):
    w = np.lib.stride_tricks.sliding_window_view(x[0, 0], (kernel, kernel))
    w = w[::stride, ::stride]
    return w.reshape(-1, kernel * kernel).T[None].copy().view(Tensor)


def fold(x, shape, _kernel, _dilation, _padding, stride):
    h, w = shape
    x = np.asarray(x)[0].T.reshape(h // stride, w // stride, stride, stride)
    return x.transpose(0, 2, 1, 3).reshape(1, 1, h, w).view(Tensor)


torch = types.ModuleType("torch")
torch.no_grad = lambda: lambda f: f
torch.tensor = lambda x: np.asarray(x).view(Tensor)
torch.median = lower_median
torch.mean = lambda x, dim, keepdims: np.mean(x, axis=dim, keepdims=True)
torch.max = lambda x, dim, keepdims: types.SimpleNamespace(values=np.max(x, axis=dim, keepdims=True))
torch.min = lambda x, dim, keepdims: types.SimpleNamespace(values=np.min(x, axis=dim, keepdims=True))
functional = types.ModuleType("torch.nn.functional")
functional.unfold, functional.fold = unfold, fold
nn = types.ModuleType("torch.nn")
nn.functional = functional
torch.nn = nn
sys.modules.update({"torch": torch, "torch.nn": nn, "torch.nn.functional": functional})


def paint(w, h, draw):
    """네 배로 그린 뒤 줄여 부드러운 그림을 만든다."""
    y, x = np.mgrid[0 : h * 4, 0 : w * 4] / (h * 4)
    back = np.stack([120 + 90 * y, 170 + 40 * x, 210 - 60 * y], -1)
    im = Image.fromarray(back.astype(np.uint8))
    draw(ImageDraw.Draw(im), 4)
    return im.resize((w, h), Image.LANCZOS)


def face(d, s):
    e = lambda x, y, rx, ry, **k: d.ellipse([(x - rx) * s, (y - ry) * s, (x + rx) * s, (y + ry) * s], **k)
    line = lambda pts, c, w: d.line([(x * s, y * s) for x, y in pts], fill=c, width=int(w * s), joint="curve")
    ink = (38, 26, 44)
    d.polygon([(x * s, y * s) for x, y in [(70, 384), (110, 300), (210, 300), (250, 384)]], fill=(176, 58, 62), outline=ink, width=4 * s)
    e(160, 190, 96, 110, fill=(74, 44, 60), outline=ink, width=4 * s)
    e(160, 205, 74, 88, fill=(246, 208, 178), outline=ink, width=3 * s)
    for x in range(86, 236, 15):
        line([(160, 88), (x, 130), (x + 6, 172)], (104, 62, 78), 5)
        line([(160, 88), (x + 5, 130), (x + 10, 168)], ink, 1.5)
    for x in (130, 190):
        e(x, 214, 13, 18, fill=(250, 250, 250), outline=ink, width=3 * s)
        e(x, 218, 8, 12, fill=(52, 116, 160))
        e(x - 3, 211, 3, 4, fill=(255, 255, 255))
        line([(x - 16, 190), (x, 184), (x + 16, 190)], ink, 3)
    line([(160, 226), (156, 244), (163, 246)], (196, 132, 112), 2)
    line([(142, 264), (160, 271), (178, 264)], (150, 50, 60), 3)


def town(d, s):
    box = lambda x0, y0, x1, y1, **k: d.rectangle([x0 * s, y0 * s, x1 * s, y1 * s], **k)
    box(0, 200, 384, 256, fill=(82, 128, 70))
    for i, (x, w, top, c) in enumerate([(20, 90, 90, (196, 160, 120)), (130, 110, 60, (150, 90, 80)), (260, 100, 110, (110, 120, 150))]):
        box(x, top, x + w, 215, fill=c, outline=(40, 32, 36), width=3 * s)
        d.polygon([(p * s, q * s) for p, q in [(x - 8, top), (x + w / 2, top - 45), (x + w + 8, top)]], fill=(120, 48 + i * 20, 44), outline=(40, 32, 36), width=3 * s)
        for wx in range(x + 14, x + w - 16, 26):
            for wy in range(top + 14, 190, 34):
                box(wx, wy, wx + 13, wy + 18, fill=(250, 226, 140), outline=(50, 40, 40), width=2 * s)
    for x in range(4, 384, 9):
        d.line([(x * s, 256 * s), ((x + 4) * s, (225 + x * 7 % 13) * s)], fill=(48, 92, 48), width=2 * s)


def main():
    # 패키지 초기화가 진짜 torch를 부르므로 필요한 하위 패키지만 등록한다.
    root = Path(sys.argv[1]) / "pixeloe"
    for name, path in [("pixeloe", root), ("pixeloe.legacy", root / "legacy")]:
        module = types.ModuleType(name)
        module.__path__ = [str(path)]
        sys.modules[name] = module
    from pixeloe.legacy.pixelize import pixelize

    out = Path(__file__).parent.parent / "tests/fixtures/pixeloe"
    cases = [("face", face, (320, 384), (40, 48), 8, 2), ("face", face, (320, 384), (80, 96), 4, 1), ("town", town, (384, 256), (48, 32), 8, 2)]
    for name, draw, size, target, patch, thickness in cases:
        im = paint(*size, draw)
        im.save(out / f"{name}.png", optimize=True)
        bgr = np.array(im)[:, :, ::-1].copy()
        small = pixelize(bgr, target_size=target, patch_size=patch, thickness=thickness, no_upscale=True)
        assert small.shape[1::-1] == target, (small.shape, target)
        Image.fromarray(small[:, :, ::-1]).save(out / f"{name}-{target[0]}x{target[1]}.png", optimize=True)


main()
