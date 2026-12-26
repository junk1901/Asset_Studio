"""시험 영상 `turn.mp4`를 만든다.

    $env:STUDIO_FRAMES = "$PWD\\target\\frames.ppm"
    cargo test -p studio-processing make_frames_for_the_test_video -- --ignored
    python -I tests/fixtures/video/make.py <ffmpeg.exe> target/frames.ppm tests/fixtures/video/turn.mp4

FFmpeg가 없는 PC에서도 시험할 수 있게 같은 그림을 압축해 끝의 `free` 칸에 넣는다. 재생기는 이 칸을 건너뛴다.
"""

import subprocess
import sys
import zlib
from pathlib import Path

ffmpeg, frames, out = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
subprocess.run(
    [ffmpeg, "-v", "error", "-f", "image2pipe", "-framerate", "24", "-c:v", "ppm", "-i", frames]
    + ["-c:v", "libx264", "-crf", "18", "-pix_fmt", "yuv420p", "-movflags", "+faststart"]
    + ["-fflags", "+bitexact", "-flags:v", "+bitexact", "-y", out],
    check=True,
)
body = b"free" + b"studio-frames" + zlib.compress(frames.read_bytes(), 9)
with out.open("ab") as f:
    f.write((len(body) + 4).to_bytes(4, "big") + body)
print(out.stat().st_size)
