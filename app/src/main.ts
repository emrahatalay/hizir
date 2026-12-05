import { mount } from "svelte";
import "./lib/tokens/tokens.css";
import "./lib/tokens/base.css";
import App from "./App.svelte";

if ((import.meta.env.DEV || import.meta.env.VITE_MOCK_IPC) && !("__TAURI_INTERNALS__" in window))
  await import("./dev/mock");

const target = document.getElementById("app");
if (!target) throw new Error("#app missing");

export default mount(App, { target });
