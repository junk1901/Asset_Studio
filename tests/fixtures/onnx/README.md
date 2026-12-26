# ONNX 시험 모델

`mean.onnx`는 이 프로젝트에서 직접 만든 142바이트짜리 모델이다. 크기가 얼마든 그림에서 세 색의 평균을 낸다. 배경 제거와 깊이 뽑기의 앞뒤 처리와 실행 흐름만 확인하는 데 쓰고, 실제로 배경이나 깊이를 구분하지는 못한다.

`figure.png`는 `make.py`로 직접 그린 인형이고, `figure-depth.png`는 그 그림을 `transformers`의 원래 전처리(`DPTImageProcessor`)로 Depth Anything V2 Small(ONNX)에 넣어 얻은 깊이다. 앱의 결과가 이것과 같은지 견준다(TC-M05-09).

```powershell
python tests/fixtures/onnx/make.py tests/fixtures/onnx <모델 폴더>
```
