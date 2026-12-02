import type { CacheLike } from "./releases";

/** Worker 绑定与公开配置。密钥（GITHUB_TOKEN）只经 wrangler secret 提供，不写进仓库。 */
export interface Env {
  /** D1：账号索引、设备登记、删除墓碑与回执。生产必须绑定。 */
  DB?: D1Database;
  DEVICE_REGISTRY?: DurableObjectNamespace;
  /** CausallyID（三产品统一账号）issuer；账号删除事件与访问令牌都从这里发现公钥。 */
  CAUSALLY_ISSUER?: string;
  /** 在 CausallyID 登记了 GleanIt 的客户端 ID，逗号分隔。 */
  CAUSALLY_CLIENT_IDS?: string;
  /** 逗号分隔的 Host 白名单；过渡期同时接受 gleanit 与 quetzal。 */
  ALLOWED_HOSTS?: string;
  /** 浏览器可读取响应的 Origin。 */
  CORS_ORIGINS?: string;
  /** production 时只认 ALLOWED_HOSTS；localhost 仅在非生产放行。 */
  APP_ENV?: string;
  APP_VERSION?: string;
  /** 可选：提高 GitHub API 限额。 */
  GITHUB_TOKEN?: string;
  /** Workers 的 caches.default；测试注入内存实现。 */
  CACHE?: CacheLike;
  /** 测试注入的上游 fetch；生产用全局 fetch。 */
  FETCH?: typeof fetch;
}

export const DEFAULTS = {
  APP_ENV: "production",
  APP_VERSION: "0.1.0",
  ALLOWED_HOSTS: "gleanit.plutokeating.beer,quetzal.plutokeating.beer",
  CORS_ORIGINS: "https://gleanit.plutokeating.beer,https://quetzal.plutokeating.beer",
  CAUSALLY_ISSUER: "https://id.causally.xyz",
  CAUSALLY_CLIENT_IDS: "gleanit-runtime,gleanit-web",
} as const;

export const csv = (value: string | undefined): string[] =>
  (value ?? "")
    .split(",")
    .map((item) => item.trim())
    .filter(Boolean);
