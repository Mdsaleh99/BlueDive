import "@radix-ui/themes/styles.css";
import { Theme } from "@radix-ui/themes";
import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./theme/pointerCursors.css";
import "./App.css";

const rootElement = document.getElementById("root");
if (rootElement === null) {
  throw new Error("The page has no #root element to draw into.");
}

ReactDOM.createRoot(rootElement).render(
  <React.StrictMode>
    {/* BlueDive is dark by default, and its sky-blue logo colour is Radix's "sky" accent. */}
    <Theme appearance="dark" accentColor="sky" grayColor="slate" radius="large">
      <App />
    </Theme>
  </React.StrictMode>,
);
