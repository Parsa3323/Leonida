import React from "react";
import ReactDOM from "react-dom/client";
import "@fontsource-variable/geist";
import "./styles.css";
import App from "./App";
import SubPage from "./Sub";

/** A subscription link opened in a browser. */
const sub = window.location.pathname.match(/^\/sub\/([^/]+)\/?$/)?.[1];

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {sub ? <SubPage token={sub} /> : <App />}
  </React.StrictMode>,
);
