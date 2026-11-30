/// <reference types="vite/client" />

/** 构建期注入的应用版本号（来源 package.json），仅用于非 Tauri 环境下兜底 */
declare const __APP_VERSION__: string;
