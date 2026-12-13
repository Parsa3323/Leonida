import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  // While working on the interface, the panel itself answers the API.
  server: { port: 5174, proxy: { "/api": "http://127.0.0.1:8080" } },
});
