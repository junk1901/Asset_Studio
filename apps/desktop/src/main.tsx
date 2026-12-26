import { QueryClientProvider } from "@tanstack/react-query";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./app";
import { client } from "./data";
import "./main.css";

document.documentElement.dataset.stage =
  localStorage.getItem("stage") ?? "dark";
const root = document.getElementById("root");
if (!root) throw new Error("#root 요소가 없습니다");
createRoot(root).render(
  <StrictMode>
    <QueryClientProvider client={client}>
      <App />
    </QueryClientProvider>
  </StrictMode>,
);
