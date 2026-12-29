import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: { port: 5173, strictPort: true, host: "127.0.0.1" },
  build: { target: "chrome120", chunkSizeWarningLimit: 800 },
  test: { environment: "jsdom", setupFiles: ["src/test-setup.ts"], globals: true },
});
