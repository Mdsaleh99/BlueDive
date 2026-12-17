import "@radix-ui/themes/styles.css";
import { Theme } from "@radix-ui/themes";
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
    {/* The window is see-through, so the theme paints no background of its own. */}
    <Theme appearance="dark" accentColor="sky" grayColor="slate" radius="large" hasBackground={false}>
      <CompanionApp />
    </Theme>
  </React.StrictMode>,
);
