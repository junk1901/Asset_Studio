`make.py`로 직접 만든 로봇. 다른 사람의 저작물이 없다. 고치려면 `python tests/fixtures/model/make.py`로 다시 만든다.

뼈 2개로 움직이는 몸통 상자와 그림을 입힌 받침 상자다. 애니메이션은 0.5초와 1.2초이고, 폭 1m, 높이 1.7m, 깊이 1m다.

- `robot.glb`: 그림까지 한 파일에 든 것
- `robot.gltf`, `robot.bin`, `robot.png`: 나누어 저장한 것. 몸통은 cm로 만들고 뼈대에서 0.01배 한다
- `walker.glb`: 걸음을 확인하는 모델. 1초에 앞으로 1.3m 가고, 발은 몸에 붙어 있으며 팔은 왼쪽으로 갔다가 돌아온다
- `marker.glb`: 방향을 확인하는 상자. 앞은 빨강, 뒤는 초록, 왼쪽은 파랑, 오른쪽은 노랑이고 폭 0.8m, 높이 1.2m다
- `robot.obj`, `robot.mtl`: 뼈와 애니메이션이 없고 단위도 없다
- `robot.fbx`(이진), `robot-text.fbx`(글): cm 단위에 Z축이 위다
