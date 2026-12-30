import "@fontsource-variable/archivo/wdth.css";
import "@fontsource-variable/montserrat/wght.css";
import "./styles/base.css";
import "./styles/controls.css";
import "./styles/shell.css";
import "./styles/sheets.css";
import "./styles/convert.css";
import "./styles/tools.css";
import "./styles/pages.css";
import "./styles/areas.css";
import "./styles/sheet-tools.css";
import "./styles/learn.css";
import "./styles/download.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App";
import { startApp } from "./state/app";

void startApp();
createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
