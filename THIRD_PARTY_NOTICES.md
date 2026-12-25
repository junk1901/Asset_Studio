# 옮겨 쓴 코드의 고지문

다른 프로젝트의 알고리즘을 Rust로 옮겨 쓴 부분의 라이선스다. 라이브러리로 쓰는 의존성은 [docs/third-party-inventory.md](docs/third-party-inventory.md)에 있다.

## spritefusion-pixel-snapper

- 원본: <https://github.com/Hugo-Dz/spritefusion-pixel-snapper> 커밋 `02f9315d73`
- 옮긴 곳: `crates/processing/src/snap.rs`의 절단선 찾기와 칸별 다수결
- 바꾼 점: 칸 크기를 주기로 찾고, 투명도를 따로 다루며, 색 묶기를 없앴다

```text
MIT License

Copyright (c) 2025 Hugo Duprez

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the “Software”), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

## PixelOE

- 원본: <https://github.com/KohakuBlueleaf/PixelOE> 커밋 `7ce444b36d`, Copyright 2024 KohakuBlueLeaf
- 옮긴 곳: `crates/processing/src/contrast.rs`의 윤곽선 굵게 하기, 색감 맞추기, 대비 보존 축소
- 바꾼 점: Python에서 Rust로 옮기고 OpenCV와 torch 계산을 직접 구현했다. 투명도 처리와 많이 줄일 때의 평균을 더했다. 색 수 줄이기와 채도 조절은 넣지 않았다
- 라이선스: Apache-2.0. 전문은 [licenses/PixelOE-Apache-2.0.txt](licenses/PixelOE-Apache-2.0.txt)
