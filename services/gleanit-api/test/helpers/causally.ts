// 本地假 CausallyID：发现文档、访问令牌 JWKS 与 security-events JWKS 各一个端点。
// 访问令牌 RS256、删除事件 ES256，与 CausallyID 的形状一致；测试只依赖真实签名，不 mock 验签。
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { exportJWK, generateKeyPair, SignJWT } from "jose";

export const ACCOUNT_PURGED = "https://schemas.openid.net/secevent/risc/event-type/account-purged";

export type EventOptions = {
  iss?: string;
  typ?: string;
  aud?: string;
  key?: CryptoKey;
  jti?: string;
  sub?: string;
};

export interface FakeIssuer {
  issuer: string;
  signAccess(sub: string, scopes?: string[], clientId?: string, audience?: string): Promise<string>;
  signEvent(options?: EventOptions): Promise<string>;
  otherEventKey: CryptoKey;
  close(): Promise<void>;
}

export async function startFakeIssuer(): Promise<FakeIssuer> {
  const access = await generateKeyPair("RS256");
  const event = await generateKeyPair("ES256");
  const otherEvent = await generateKeyPair("ES256");

  let issuer = "";
  const accessJwks = JSON.stringify({
    keys: [{ ...(await exportJWK(access.publicKey)), kid: "access", alg: "RS256", use: "sig" }],
  });
  const eventJwks = JSON.stringify({
    keys: [{ ...(await exportJWK(event.publicKey)), kid: "event", alg: "ES256", use: "sig" }],
  });

  const server: Server = createServer((req, res) => {
    if (req.url === "/.well-known/openid-configuration") {
      res.setHeader("Content-Type", "application/json");
      res.end(JSON.stringify({ issuer: `${issuer}/`, jwks_uri: `${issuer}/.well-known/jwks.json` }));
      return;
    }
    if (req.url === "/.well-known/jwks.json") {
      res.setHeader("Content-Type", "application/json");
      res.end(accessJwks);
      return;
    }
    if (req.url === "/security-events/jwks.json") {
      res.setHeader("Content-Type", "application/json");
      res.end(eventJwks);
      return;
    }
    res.statusCode = 404;
    res.end();
  });

  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  issuer = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;

  return {
    issuer,
    otherEventKey: otherEvent.privateKey,
    async signAccess(
      sub,
      scopes = ["gleanit.devices.read", "gleanit.devices.write"],
      clientId = "gleanit-runtime",
      audience?: string,
    ) {
      let jwt = new SignJWT({ sub, client_id: clientId, scp: scopes })
        .setProtectedHeader({ alg: "RS256", kid: "access" })
        .setIssuer(`${issuer}/`)
        .setIssuedAt()
        .setExpirationTime("1h");
      if (audience) jwt = jwt.setAudience(audience);
      return jwt.sign(access.privateKey);
    },
    async signEvent(options = {}) {
      const sub = options.sub ?? "user-1";
      return new SignJWT({
        jti: options.jti ?? "event-1",
        events: {
          [ACCOUNT_PURGED]: {
            subject: { subject_type: "iss-sub", iss: options.iss ?? issuer, sub },
          },
        },
      })
        .setProtectedHeader({ alg: "ES256", typ: options.typ ?? "secevent+jwt", kid: "event" })
        .setIssuer(options.iss ?? `${issuer}/`)
        .setAudience(options.aud ?? "gleanit-runtime")
        .setIssuedAt()
        .setExpirationTime("5m")
        .sign(options.key ?? event.privateKey);
    },
    close: () => new Promise<void>((resolve) => server.close(() => resolve())),
  };
}
