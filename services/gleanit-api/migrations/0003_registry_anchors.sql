-- Public pin provisioned only from material independently confirmed by the owner.
-- There is deliberately no token-authenticated enrollment / replacement API.
CREATE TABLE registry_anchors (
  sub_hash TEXT NOT NULL,
  agent_id TEXT NOT NULL,
  root_key TEXT NOT NULL,
  PRIMARY KEY (sub_hash, agent_id)
);
