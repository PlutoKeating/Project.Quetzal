import { makeApp } from "./app";
import type { Env } from "./config";

export default {
  fetch(request: Request, env: Env, ctx: ExecutionContext): Promise<Response> {
    return Promise.resolve(makeApp(env).fetch(request, env, ctx));
  },
};
