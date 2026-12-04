import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Em dev, o painel roda no Vite (5173) e a API no `rustberth serve` (29100).
export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    proxy: {
      "/api": "http://127.0.0.1:29100",
      "/webhooks": "http://127.0.0.1:29100",
    },
  },
});
