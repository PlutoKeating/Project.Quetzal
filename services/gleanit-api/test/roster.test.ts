import { describe, expect, it } from "vitest";
import vector from "../../../spec/vectors/roster_v1.json";
import { verifyEntry } from "../src/roster";

describe("public Rust-compatible roster entries", () => {
  it("checks both root signatures and binds the account and agent", () => {
    for (const entry of vector.entries) {
      expect(verifyEntry(entry, vector.sub_hash, vector.agent_id, vector.root)).not.toBeNull();
      for (const bad of [
        { ...entry, parent: "aa".repeat(32) },
        { ...entry, change: { ...entry.change, epoch: 99 } },
        { ...entry, change: { ...entry.change, sealed_key: "canary" } },
      ]) {
        expect(verifyEntry(bad, vector.sub_hash, vector.agent_id, vector.root)).toBeNull();
      }
      expect(verifyEntry(entry, "ab".repeat(32), vector.agent_id, vector.root)).toBeNull();
    }
    expect(verifyEntry(vector.entries.at(-1), vector.sub_hash, vector.agent_id, vector.root)?.tip).toBe(
      vector.tip,
    );
  });
});
