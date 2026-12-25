# ADR-0002: React 19 + TypeScript 7 + Vite 8 + Biome

- 날짜: 2026-12-25
- 상태: 승인

## 배경

노드 편집과 3D 미리보기가 필요하다. 설치와 빌드는 개발 PC에서 성공했다. `typescript-eslint 8.77`은 TypeScript 6.1 미만만 지원한다.

## 결정

React, TypeScript 7, Vite 8, Tailwind 4, TanStack Query·Virtual, Lucide를 쓴다. 대화상자와 선택 목록은 브라우저 기본 요소(`<dialog>`, `<select>`)를 쓴다. Radix는 실행 중에 `<style>`을 넣어 앱의 보안 정책(CSP)에 막히므로 쓰지 않는다(2026-12-25 변경). lint와 format은 Biome이 맡는다. 라우터와 전역 상태 라이브러리는 넣지 않는다.

## 검토한 대안

- ESLint + TypeScript 6: 한 단계 낮은 버전에 묶인다.
- Svelte·Solid: 노드 편집과 3D 생태계가 React보다 작다.

## 결과와 주의점

Biome에 없는 타입 기반 규칙은 `tsc`와 테스트로 보완한다.
