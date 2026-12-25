import tailwind from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react(), tailwind()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  // 화면은 설치된 파일에서 읽으므로 three.js가 한 덩어리로 커도 괜찮다.
  build: { target: "es2023", chunkSizeWarningLimit: 1000 },
});
