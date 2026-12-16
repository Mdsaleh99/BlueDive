import "@radix-ui/themes/styles.css";
import { Theme } from "@radix-ui/themes";
import React from "react";
import ReactDOM from "react-dom/client";
import { OverlayApp } from "./OverlayApp";
import "../theme/pointerCursors.css";
import "./tokens.css";
import "./overlay.css";

const rootElement = document.getElementById("root");
if (rootElement === null) {
  throw new Error("The overlay page has no #root element to draw into.");
}

ReactDOM.createRoot(rootElement).render(
  <React.StrictMode>
    {/* The window is transparent, so the theme paints no background of its own. The Dock is
        always dark, like the rest of the BlueDive overlay design. */}
    <Theme appearance="dark" accentColor="sky" grayColor="slate" radius="large" hasBackground={false}>
      <OverlayApp />
    </Theme>
  </React.StrictMode>,
);
