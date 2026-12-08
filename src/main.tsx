import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { installLinkHandler } from "./links";
import { installQuitHandler } from "./quit";
import "./styles.css";

installLinkHandler();
installQuitHandler();

createRoot(document.getElementById("root") as HTMLElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
