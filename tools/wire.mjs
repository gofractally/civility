import {
  record as rec,
  list,
  u8,
  u32,
  i32,
  u64,
  bool,
  bytes,
  utf8 as str,
  tuple,
  optional,
} from "psio";
const Rule = rec("Rule", { app: str, author: str, mode: u8 });
const Settings = rec("Settings", {
  version: u32,
  enabled: bool,
  action: u8,
  thresholds: bytes,
  gray: u8,
  remember: bool,
  adaptive: bool,
  model: str,
  guidance: str,
  external: bool,
  rules: list(Rule),
});
const Verdict = rec("Verdict", {
  action: u8,
  categories: u32,
  scores: bytes,
  policy_version: u32,
  model_version: u32,
});
const Person = rec("Person", {
  app: str,
  author: str,
  count: u32,
  filtered: u32,
  averages: bytes,
  risk: u8,
  last: u32,
});
const Snapshot = rec("Snapshot", {
  account: str,
  prefs: Settings,
  people: list(Person),
});
const Link = rec("Link", { account: str, weight: u8, moderator: bool });
const Rating = rec("Rating", { account: str, stars: u8 });
const ChatEvidence = rec("ChatEvidence", {
  via: str,
  sent: u32,
  text: str,
  transaction: bytes,
  proof: optional(bytes),
});
const LiveEvidence = rec("LiveEvidence", {
  app: str, context: str, text: str, proof: bytes,
});
const Report = rec("Report", {
  author: str,
  subject: str,
  reason: u8,
  note: str,
  at: u32,
  safety: bool,
  citation: str,
  restricted: bool,
  chat: optional(ChatEvidence),
  live: optional(LiveEvidence),
});
const Signal = rec("Recommendation", {
  account: str,
  score: u8,
  voices: u32,
  findings: u32,
});
const Finding = rec("Finding", {
  account: str,
  reason: u8,
  at: u32,
  citation: str,
});
const Panel = rec("Panel", {
  links: list(Link),
  ratings: list(Rating),
  sent: list(Report),
  inbox: list(Report),
  signals: list(Signal),
  limited: bool,
  decisions: list(Finding),
});
const Edit = rec("Edit", {
  kind: u8,
  account: str,
  value: u8,
  note: str,
  citation: str,
});
const Draft = rec("Draft", {
  id: str,
  app: str,
  author: str,
  scope: str,
  item: str,
  description: str,
  signature: u64,
  expires: u64,
  decision: u8,
  text: optional(str),
  proof: optional(bytes),
  source: optional(str),
});
const Wrap = tuple(str, bytes);
const Counts = rec("ReportCounts", {
  reports: u32,
  reporters: u32,
  testimony: u32,
  findings: u32,
});
const Context = rec("Context", {
  consulted: bool,
  unavailable: bool,
  linked: bool,
  score: u8,
  voices: u32,
  findings: u32,
  reporters: u32,
  confirmed: bool,
  advisers: u32,
  margin: i32,
  benefit: bool,
  tightened: bool,
  contact: bool,
});
const methods = {
  test_context: [tuple(str, str, str, str), tuple(Verdict, Context)],
  signal_status: [null, bool],
  use_signals: [bool, null],
  refresh_signals: [null, null],
  default_moderators: [null, list(str)],
  counts: [tuple(str, str), Counts],
  contact_status: [null, u8],
  contact_trust: [bool, null],
  save: [Settings, u32],
  dashboard: [null, Snapshot],
  forget: [tuple(str, str), null],
  preview: [tuple(str, str, str), Verdict],
  explain: [tuple(str, str, str), tuple(Verdict, bool)],
  models: [null, list(str)],
  review: [str, u8],
  network: [null, Panel],
  change: [Edit, null],
  draft: [str, Draft],
  submit_draft: [tuple(str, Edit), null],
  finish: [tuple(str, bool), null],
};
export const codec = {
  request(method, args) {
    const t = methods[method][0];
    return Wrap.encode([method, t ? t.encode(args) : new Uint8Array()]);
  },
  result(method, data) {
    const t = methods[method][1];
    return t ? t.decode(data) : undefined;
  },
  revision: new Uint8Array([112, 1, 0, 0, 1, 0, 0, 0, 0, 0]),
};
const Write = rec("Write", {
  table: str,
  key: bytes,
  value: optional(bytes),
  check: bool,
  expect: optional(bytes),
});
const State = list(tuple(str, bytes));
export const demoCodec = {
  state: State,
  env: rec("Envelope", {
    instance: u64,
    request: u64,
    in_reply_to: optional(u64),
    from: str,
    to: str,
    method: str,
    body: bytes,
    on_behalf_of: optional(u64),
    origin: optional(str),
  }),
  login: tuple(str, str, str),
  get: tuple(str, bytes),
  apply: rec("Apply", { writes: list(Write) }),
  found: optional(bytes),
  str,
  bytes,
  bool,
  strings: list(str),
  one: rec("Text", { text: str }),
  screen: rec("Screen", { request: bytes }),
  moderate: tuple(str, str, str, str, bool),
  accountCheck: tuple(str),
  verdict: Verdict,
  open: tuple(str, str, str, str),
  sandbox: tuple(
    str,
    u32,
    optional(Edit),
    State,
    optional(tuple(str, str)),
    optional(bytes),
  ),
  counts: Counts,
  answer: tuple(Panel, State),
};
