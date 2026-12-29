import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { followService } from "./lib/service";
import { Popup } from "./pages/Popup";
import { Boundary } from "./ui/Boundary";
import "./styles.css";

followService();
const isPopup = location.hash === "#popup";
const root = document.getElementById("root");
if (root)
  createRoot(root).render(
    <StrictMode>
      <Boundary name="The window">{isPopup ? <Popup /> : <App />}</Boundary>
    </StrictMode>,
  );
