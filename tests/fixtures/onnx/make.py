# 시험 그림(직접 그린 인형)과, transformers의 원래 전처리로 만든 깊이.
import sys, glob, numpy as np, onnxruntime
from PIL import Image, ImageDraw
from transformers import DPTImageProcessor
out, model = sys.argv[1:3]
W, H = 700, 900
im = Image.new("RGBA", (W, H), (0, 0, 0, 0)); d = ImageDraw.Draw(im)
def ball(cx, cy, rx, ry, c):
    for i in range(24):
        k = 1 - i / 24; s = .55 + .45 * i / 23
        o = (1 - k) * .35
        d.ellipse([cx - rx*k - rx*o*.6, cy - ry*k - ry*o*.6, cx + rx*k - rx*o*.6, cy + ry*k - ry*o*.6], fill=tuple(int(v*s) for v in c) + (255,))
ball(350, 640, 190, 210, (70, 110, 200)); ball(170, 560, 55, 130, (240, 200, 170)); ball(530, 560, 55, 130, (240, 200, 170))
ball(350, 260, 170, 180, (245, 210, 180)); ball(290, 250, 18, 26, (40, 30, 30)); ball(410, 250, 18, 26, (40, 30, 30)); ball(350, 310, 26, 22, (230, 150, 130)); ball(350, 600, 60, 60, (220, 60, 60))
im.save(out + "/figure.png", optimize=True)
a = np.asarray(im)[..., 3]; ys, xs = np.nonzero(a >= 128); l, t, r, b = xs.min(), ys.min(), xs.max(), ys.max()
w, h = int(r + 1 - l), int(b + 1 - t); m = max(max(w, h)//20, 1)*2; pw, ph = max(w+m, (h+m)//2), max(h+m, (w+m)//2)
x, y = int(l) - (pw-w)//2, int(t) - (ph-h)//2
page = Image.new("RGBA", (pw, ph), (127, 127, 127, 255)); page.alpha_composite(im.crop((x, y, x+pw, y+ph)))
p = DPTImageProcessor(do_resize=True, size={"height": 518, "width": 518}, keep_aspect_ratio=True, ensure_multiple_of=14, resample=3, do_rescale=True, rescale_factor=1/255, do_normalize=True, image_mean=[.485,.456,.406], image_std=[.229,.224,.225])
v = np.asarray(p(page.convert("RGB"), return_tensors="np")["pixel_values"], np.float32)
s = onnxruntime.InferenceSession(glob.glob(model + "/afb6*.onnx")[0], providers=["CPUExecutionProvider"])
raw = s.run(None, {"pixel_values": v})[0].squeeze(); print(v.shape, raw.min(), raw.max())
full = np.asarray(Image.fromarray(raw).resize((pw, ph), Image.BICUBIC))
o = np.zeros((H, W)); o[y:y+ph, x:x+pw] = full[max(0,-y):, max(0,-x):][:H, :W] if x < 0 or y < 0 else full
sel = a >= 128; q = np.clip((o - o[sel].min())/(o[sel].max()-o[sel].min()), 0, 1)*sel
Image.fromarray((q*65535).round().astype(np.uint16)).save(out + "/figure-depth.png", optimize=True)
