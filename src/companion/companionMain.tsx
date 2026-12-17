import React from "react";
import ReactDOM from "react-dom/client";
import { CompanionApp } from "./CompanionApp";
import "./companion.css";

const rootElement = document.getElementById("root");
if (rootElement === null) {
  throw new Error("The companion page has no #root element to draw into.");
}

ReactDOM.createRoot(rootElement).render(
  <React.StrictMode>
    <CompanionApp />
  </React.StrictMode>,
);
