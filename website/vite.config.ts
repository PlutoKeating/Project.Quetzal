import { reactRouter } from "@react-router/dev/vite";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

const designSystem = fileURLToPath(new URL("../packages/design-system", import.meta.url));

// 纯静态站：所有页面在构建时预渲染；Worker 只接管 /dl/*、/api/*、/install*。
// 视觉语言只有一份：packages/design-system。样式、字体与光学脚本都在构建时从那里取，官网不另存副本。
export default defineConfig({
  plugins: [reactRouter()],
  // The shared daylight sheets also redesign the showcase. Import only their
  // palette into this product; leave every shared stylesheet on disk untouched.
  css: { postcss: { plugins: [{
    postcssPlugin: 'gleanit-site-palette',
    Once(root) {
      root.walkRules(rule => {
        // The dusk cones use literal colours. Keep every angle, stop and mask;
        // tint only the stops so dark ink stays readable on the light canvas.
        if (rule.selector === '.qz-dusk') {
          const stops: Record<string, string> = {
            '#da8d55': '#ffb788', '#8a5446': '#ffdbba', '#3d2934': '#ffead6',
            '#171320': '#fff5ea', '#251c29': '#e3d6f0', '#100e17': '#f4edf7',
          };
          rule.walkDecls('--qz-optical-horizon', decl => {
            decl.value = decl.value.replace(/#[\da-f]{6}/g, dark => stops[dark] ? `light-dark(${stops[dark]}, ${dark})` : dark);
          });
        }
        if (!rule.selector.includes('[data-theme="morning"]')) return;
        if (rule.selector !== 'html[data-theme="morning"]') { rule.remove(); return; }
        rule.selector = 'html[data-theme="light"]';
        rule.walkDecls(decl => {
          if (decl.prop === '--qz-stage-glass') {
            decl.value = 'linear-gradient(180deg, var(--qz-glass-control) 0%, var(--qz-surface) 65%, transparent 100%)';
          } else if (!/^(?:color-scheme|--qz-(?:ink|void|line|glass|fill|surface|well|inline-code|hairline|border|ice|amber|focus|selection)(?:-[\w-]+)?)$/.test(decl.prop)) {
            decl.remove();
          }
        });
      });
    },
  }] } },
  resolve: {
    alias: {
      "~": fileURLToPath(new URL("./app", import.meta.url)),
      "@shared": fileURLToPath(new URL("./shared", import.meta.url)),
      "@design": designSystem,
    },
  },
  server: { fs: { allow: [fileURLToPath(new URL(".", import.meta.url)), designSystem] } },
  build: { target: "es2022" },
});
