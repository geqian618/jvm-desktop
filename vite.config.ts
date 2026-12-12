import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    // 固定 IPv4：默认的 localhost 在本机只监听 ::1，WebView2 若先连
    // 127.0.0.1 会逐条重试，模块多时启动会被拖到几十秒。
    host: "127.0.0.1",
    port: 5173,
    strictPort: true,
  },
  build: {
    target: "chrome105",
    outDir: "dist",
  },
});
