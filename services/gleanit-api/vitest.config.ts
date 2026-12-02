import { defineConfig } from "vitest/config";

// 默认单测跑在 Node 里：D1 用 node:sqlite 门面执行真实迁移，CausallyID 用本地 HTTP 假 issuer。
// 与 website 的 vitest 配置分开，避免把 React Router 的页面测试拖进来。
export default defineConfig({
  test: {
    environment: "node",
    include: ["test/**/*.test.ts"],
    testTimeout: 20000,
  },
});
