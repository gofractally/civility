import { codec } from "./wire.js";
const $ = (id) => document.getElementById(id),
  root = $("content"),
  modal = $("modal");
const categories = [
  "Profanity",
  "Insults",
  "Threats",
  "Hate",
  "Violence",
  "Sexual content",
  "Toxicity",
  "Harassment",
];
const reasons = [
  "",
  "Harassment",
  "Threats or violence",
  "Hate or discrimination",
  "Spam or impersonation",
  "Other misconduct",
];
const pages = {
  overview: ["Overview", "layout-dashboard"],
  people: ["People", "users-round"],
  trust: ["Trust network", "network"],
  reports: ["Reports", "flag"],
  preferences: ["Preferences", "sliders-horizontal"],
  test: ["Test a message", "scan-text"],
};
const esc = (s) =>
  String(s ?? "").replace(
    /[&<>"']/g,
    (c) =>
      ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[
        c
      ],
  );
const icon = (k) =>
  `<svg aria-hidden="true" class="i"><use href="/icons.svg#${k}"/></svg>`;
const tag = (text, cls = "") => `<span class="tag ${cls}">${esc(text)}</span>`;
const avatar = (name) =>
  `<span aria-hidden="true" class="avatar ${["", "purple", "blue", "ochre", "coral"][Array.from(name).reduce((t, c) => t + c.charCodeAt(0), 0) % 5]}">${esc(name.slice(0, 2).toUpperCase())}</span>`;
const checked = (b) => (b ? "checked" : ""),
  selected = (b) => (b ? "selected" : "");
const btn = (text, action, cls = "", id = "", ico = "") =>
  `<button type="button" class="${cls}" data-action="${action}" data-id="${esc(id)}">${ico ? icon(ico) : ""}${esc(text)}</button>`;
const go = (to, name) =>
  `<a class="btn quiet" href="#${to}">${esc(name)} ${icon("arrow-right")}</a>`;
const head = (name, action = "") =>
  `<div class="head"><h2>${esc(name)}</h2>${action}</div>`;
const panel = (name, body, action = "") =>
  `<section class="panel">${head(name, action)}${body}</section>`;
const empty = (ico, h, p, button = "") =>
  `<div class="empty"><span class="tile">${icon(ico)}</span><h3>${esc(h)}</h3><p>${esc(p)}</p>${button}</div>`;
const actionName = (n) =>
  ["Allow", "Warn", "Optional show", "Hide", "Unchecked"][n] || "Unchecked";
const pct = (x) => Math.round((x * 100) / 255) + "%";
const percent = (x, max) => (max ? Math.round((x * 100) / max) : 0);
const clean = (s) => s.trim().replace(/^@/, "").toLowerCase();
const utcDay = (day) =>
  new Date(day * 86400000).toLocaleDateString(undefined, {
    day: "numeric",
    month: "short",
  });
const time = (at) =>
  new Date(at * 1000).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
const meter = (name, n) =>
  `<div><div class="between progressText"><span>${esc(name)}</span><span>${pct(n)}</span></div><progress aria-label="${esc(name)}" max="255" value="${n}" class="${n > 202 ? "high" : n > 114 ? "warm" : ""}"></progress></div>`;
const hint = (ico, msg, cls = "") =>
  `<div class="callout ${cls}">${icon(ico)}<span>${msg}</span></div>`;
const field = (name, label, value = "", opts = "") =>
  `<label>${esc(label)}<input name="${name}" value="${esc(value)}" autocomplete="off" ${opts}></label>`;
const choice = (name, label, desc, on) =>
  `<label class="choice"><input type="checkbox" name="${name}" ${checked(on)}><span>${label}<small>${desc}</small></span></label>`;
const select = (name, label, opts, value) =>
  `<label>${esc(label)}<select name="${name}">${esc(label) && opts.map(([v, t]) => `<option value="${esc(v)}" ${selected(String(v) === String(value))}>${esc(t)}</option>`).join("")}</select></label>`;
const counts = (items) => items.reduce((n, r) => n + r.count, 0);
const defaults = () => ({
  links: [],
  ratings: [],
  signals: [],
  inbox: [],
  sent: [],
  decisions: [],
  limited: false,
});
let api,
  state,
  net = defaults(),
  models = [],
  networkError = "",
  page = "overview",
  section = "",
  contacts = 0,
  defaultMods = null,
  useSignals = true,
  draft = null,
  person = null,
  toastTimer,
  refreshTimer,
  requestCount = 0;
function toast(msg) {
  clearTimeout(toastTimer);
  $("notice").textContent = msg;
  $("notice").hidden = false;
  toastTimer = setTimeout(() => ($("notice").hidden = true), 4900);
}
function err(e) {
  const msg = String(e.message || e).replace(/^plugin:\s*/, "");
  if (modal.open) $("form-error").textContent = msg;
  else toast(msg);
}
async function connect() {
  if (location.protocol === "about:" && location.pathname === "srcdoc")
    throw Error("Open Civility in Home to use your account and personal filters.");
  const { clientPlugin, siblingUrl } = await import("/common/common-lib.js");
  const plugin = clientPlugin();
  await new Promise((ok, fail) => {
    let done = false;
    const timer = setTimeout(() => {
      if (!done)
        fail(
          Error("Could not reach the Home session. Reopen Civility in Home."),
        );
    }, 15000);
    plugin.onState((s) => {
      if (!done && s.status !== "starting") {
        done = true;
        clearTimeout(timer);
        ok();
      }
    });
  });
  plugin.onSession(() => {
    root.replaceChildren();
    modal.close();
    location.reload();
  });
  let user;
  const live = (fn) => plugin.live(codec.revision, fn, () => {});
  plugin.onPresent?.((m) => {
    if (m.route === "report") openDraft(m.request).catch(err);
  });
  return {
    local: false,
    contactsUrl: siblingUrl(null, "contacts", "/"),
    live,
    proceed: (need) => plugin.proceed(need),
    async call(method, args) {
      const request = codec.request(method, args);
      const answer = await (user === undefined
        ? plugin.call("screen", { request })
        : plugin.callAs(user, "screen", { request }));
      const res = codec.result(method, answer);
      if (method === "dashboard") user = res.account || null;
      return res;
    },
  };
}
function rulesFor(app, author) {
  return (
    state.prefs.rules.find((r) => r.app === app && r.author === author)?.mode ||
    state.prefs.rules.find((r) => !r.app && r.author === author)?.mode ||
    0
  );
}
function modeTag(app, user) {
  const m = rulesFor(app, user);
  return tag(
    ["Default", "Trusted", "Strict", "Standard"][m],
    ["muted", "", "warn", "muted"][m],
  );
}
function avatarRow(author, description, right = "") {
  return `<div class="entry">${avatar(author)}<div class="fill"><strong>@${esc(author)}</strong><small>${esc(description)}</small></div>${right}</div>`;
}
function historyRow(who) {
  const idx = state.people.indexOf(who);
  return avatarRow(
    who.author,
    `${who.app} · ${who.count} checked · ${who.filtered} filtered`,
    `<div class="stats"><strong>${pct(who.risk)}</strong><small>Avg. risk</small></div>${modeTag(who.app, who.author)}${btn("Details", "details", "small", idx)}`,
  );
}
function metric(k, n, h, ico, cls = "") {
  return `<div class="panel metric"><div class="between">${esc(k)}<span class="tile ${cls}">${icon(ico)}</span></div><b>${esc(n)}</b><small>${esc(h)}</small></div>`;
}
function jump(ico, title, text, to, cls = "") {
  return `<a class="entry jump" href="#${to}"><span class="tile ${cls}">${icon(ico)}</span><div class="fill"><strong>${title}</strong><small>${esc(text)}</small></div>${icon("chevron-right")}</a>`;
}
function overview() {
  const p = state.prefs,
    seen = counts(state.people),
    filtered = state.people.reduce((a, b) => a + b.filtered, 0),
    people = new Set(state.people.map((a) => a.author)).size;
  const hero = `<div class="hero"><div><div class="caps"><span class="dot ${p.enabled ? "" : "off"}"></span> ${p.enabled ? "FILTERING ACTIVE" : "FILTERING PAUSED"}</div>
 <h2>${p.enabled ? (p.action === 3 ? "Filtered posts stay hidden" : "You choose what to reveal") : "Your filter is paused"}</h2><p>${p.enabled ? (p.action === 3 ? "Posts above your thresholds are hidden without a reveal button." : "Civility covers flagged posts and lets you open them individually.") : "Incoming messages are visible. Turn the filter back on to resume private checks."}</p>
 <div class="row">${btn(p.enabled ? "Adjust filters" : "Resume filtering", p.enabled ? "preferences" : "toggle", "primary", "", p.enabled ? "sliders-horizontal" : "shield-check")}${btn("Try a message", "test", "quiet")}</div></div></div>`;
  return `<div class="section">${hero}${state.account && contacts === 0 ? contactsCard(true) : ""}<div class="metrics">${metric("Posts checked", seen, "In retained history", "scan-text")}${metric("Posts filtered", filtered, seen ? percent(filtered, seen) + "% of checked posts" : "Above your thresholds", "eye-off", "ochre")}${metric("People seen", people, "Across participating apps", "users-round", "purple")}</div>
 <div class="grid">${panel("Recent activity", state.people.length ? state.people.slice(0, 5).map(historyRow).join("") : empty("messages-square", p.remember ? "A fresh start" : "History is off", p.remember ? "As you read, you’ll see patterns by person and app. No message text is saved here." : "Turn on local history to see activity by account.", api.local && p.remember ? btn("Run sample checks", "samples", "small", "", "scan-text") : go("preferences", "Filter settings")), go("people", "All people"))}
 ${panel("Your controls", jump("user-check", "Personal rules", p.rules.length + " account exceptions", "people") + jump("network", "Trust network", (defaultMods?.length ?? "–") + " network · " + net.links.filter((l) => l.moderator).length + " personal", "trust", "purple") + jump("inbox", "Report inbox", net.inbox.length + " awaiting review", "reports/inbox", "ochre"))}</div>
 ${state.people.length ? categorySummary() : ""}</div>`;
}
function categorySummary() {
  let avg = categories.map((_, i) =>
    Math.round(
      state.people.reduce((s, p) => s + p.averages[i] * p.count, 0) /
        Math.max(counts(state.people), 1),
    ),
  );
  return panel(
    "Average signals",
    `<div class="grid even">${categories.map((s, i) => meter(s, avg[i])).join("")}</div>`,
    tag("Recent sample"),
  );
}

const accountAttrs =
  'maxlength="64" pattern="[a-z0-9.+_\\-]+" autocapitalize="none" spellcheck="false"';
const acct = (v = "", label = "Account") =>
  field(
    "account",
    label,
    v,
    accountAttrs + ' required placeholder="Account name"',
  );
const bytes = (s) => new TextEncoder().encode(s).length;
const formButton = (name, cls = "primary") =>
  `<button type="submit" class="${cls}">${esc(name)}</button>`;
const warning = () =>
  networkError
    ? hint(
        "circle-alert",
        esc(networkError) + " " + btn("Retry", "refresh", "small"),
        "warn",
      )
    : net.limited
      ? hint(
          "circle-alert",
          "This is a partial view. The trust graph or the record list reached its size limit.",
          "warn",
        )
      : "";
function contactsCard(compact = false) {
  if (!state.account) return "";
  const active = contacts === 2;
  const missing = contacts === 3;
  const title = active
    ? "Contact trust is on"
    : missing
      ? "Contacts access unavailable"
      : contacts === 1
        ? "Contact trust is off"
        : "Give contacts the benefit of the doubt?";
  const message = active
    ? "Saved contacts get more leeway on borderline language. Their shared judgments can help flag a public post. Personal rules take priority."
    : missing
      ? "Normal filtering applies until Contacts grants access again."
      : "Allow Civility to check an author or reviewer one account at a time. Your contact list stays in Contacts. This gives contacts no access to your reports.";
  const controls =
    btn(
      active ? "Pause contact trust" : missing ? "Reconnect" : "Use Contacts",
      active ? "pauseContacts" : "useContacts",
      "small" + (active ? "" : " primary"),
    ) +
    (contacts === 0
      ? btn("Not now", "pauseContacts", "small quiet")
      : missing
        ? btn("Turn off", "pauseContacts", "small quiet")
        : "") +
    (active && api.local
      ? btn("Simulate revocation", "revokeContacts", "small quiet")
      : "");
  const explanation = compact
    ? ""
    : `<details><summary>How contact checks work</summary><p>Civility checks incoming text first. For borderline text it can ask Contacts about the author or a person who shared a judgment. Each check sends one account ID and gets a yes or no. It saves no membership answers. A source app could infer trust from the result.</p><p>For borderline profanity, insults or toxicity, a contact gets up to 10 extra percentage points, limited by your gray zone. Scores at 95% or higher follow normal rules. Turning the gray zone off removes this benefit. Threats and other categories, outgoing checks, and stricter rules based on history stay unchanged.</p>
   <p>Pausing stops lookups. ${api.local ? "In this demo @bob is the only saved contact." : `To withdraw permission, open <a href="${esc(api.contactsUrl)}" target="_blank" rel="noopener noreferrer">Contacts</a> and revoke Civility’s access.`}</p></details>`;
  return `<section class="panel contactCard"><div class="between wrap"><div class="fill"><h3>${title}</h3><p>${message}</p></div><div class="row">${controls}</div></div>${explanation}</section>`;
}
async function setContacts(enabled) {
  await api.call("contact_trust", enabled);
  await refresh(false);
  toast(enabled ? "Contact trust enabled." : "Contact trust is off.");
}
function people() {
  const r = state.prefs.rules;
  return `<div class="section">${contactsCard()}${panel("Personal rules", `<p>Rules for a specific app take priority. Trusted authors bypass incoming checks. Strict rules filter uncertain posts unless a second review clears them.</p>${r.map((x, i) => avatarRow(x.author, x.app || "All apps", modeTag(x.app, x.author) + btn("Edit", "rule", "small", i) + btn("Remove", "unrule", "small quiet", i))).join("")}`, btn("Add rule", "rule", "", "", "plus"))}
 ${panel(
   "Private history",
   state.people.length
     ? `<div class="stack"><input type="search" id="search" aria-label="Filter by account or app" placeholder="Find an account or app"><div id="results">${state.people.map(historyRow).join("")}</div></div>`
     : empty(
         "users-round",
         "No recent checks",
         "Checks with a known author and item appear here when history is enabled.",
         api.local && state.prefs.remember
           ? btn("Run sample checks", "samples", "small")
           : "",
       ),
   state.people.length ? btn("Clear history", "clear", "small quiet") : "",
 )}
 ${hint("lock-keyhole", "Only you see these averages. Each account and app has a window of up to 64 distinct recent items. Average risk is the mean of each item’s strongest signal.")} </div>`;
}
function details(i) {
  const p = state.people[i];
  person = p;
  dialog(
    "@" + p.author,
    `<div class="row">${tag(p.app, "muted")}${modeTag(p.app, p.author)}${tag("Last seen " + utcDay(p.last), "muted")}</div><p>${p.filtered} of ${p.count} posts filtered · ${pct(p.risk)} average risk</p><div class="grid even">${categories.map((c, j) => meter(c, p.averages[j])).join("")}</div><div class="line"></div>
 <div class="row">${btn("Set rule", "personRule", "primary")}${btn("Rate", "rate", "", p.author)}${btn("Report", "report", "", p.author)}${btn("Forget history", "forget", "quiet red")}</div>`,
  );
}
function rule(i, suggested) {
  const r = suggested ||
    state.prefs.rules[i] || { author: "", app: "", mode: 1 };
  dialog(
    i === "" ? "Add personal rule" : "Edit personal rule",
    acct(r.author) +
      field("app", "App (leave blank for all apps)", r.app, accountAttrs) +
      select(
        "mode",
        "Incoming messages",
        [
          [1, "Trusted · skip checks"],
          [2, "Strict · filter uncertain posts"],
          [3, "Standard · filter even if saved in Contacts"],
        ],
        r.mode,
      ) +
      hint(
        "shield",
        "This changes your own filter only. It does not appoint a moderator or share a rating.",
      ),
    "Save rule",
    async (f) => {
      const author = clean(f.account),
        app = clean(f.app);
      const rules = state.prefs.rules.filter(
        (x, j) => String(j) !== i && (x.app !== app || x.author !== author),
      );
      rules.push({ app, author, mode: +f.mode });
      await save({ ...state.prefs, rules });
    },
  );
}
const levels = Array.from({ length: 5 }, (_, i) => [i + 1, String(i + 1)]);
const networkNote = () =>
  hint(
    "landmark",
    api.local
      ? "This demo stores network changes in this browser and uses test accounts."
      : "This signs a chain action. Civility limits who can query the record. Operators and anyone inspecting raw chain data may still see it.",
    "warn",
  );
function moderationCard() {
  const roster =
    defaultMods === null
      ? "Roster unavailable. Refresh to try again."
      : defaultMods.length
        ? defaultMods.map((x) => "@" + esc(x)).join(", ")
        : "No active network reviewers found.";
  return panel(
    "Default moderators",
    `<p>Current producers and the moderators they appoint review community reports. You can add up to five personal moderators. The author of a report and its subject cannot review it.</p>
  <div class="entry"><div class="fill"><strong class="break">${roster}</strong><small>Current network reviewers · 0.9 weight</small></div></div>
  <div class="entry"><div class="fill"><strong>${contacts === 2 ? "Contacts · 0.5 weight" : "Contacts · 0.5 weight when enabled"}</strong><small>Shared judgments only. Contacts cannot read reports through this permission.</small></div></div>
  <div class="between wrap"><div class="fill"><h3>Gray-zone checks · ${useSignals ? "On" : "Off"}</h3><p>Use reputation, confirmed findings and reports on the exact post to assess borderline language.</p></div>${btn(useSignals ? "Pause checks" : "Use network checks", "signals", "small")}</div>
  <details><summary>What leaves this device?</summary><p>For uncertain messages Civility asks for your network’s ratings. For supported public posts, it can also send the permalink and author to Civility to check reports and shared judgments. Private message IDs and text stay out of those requests. Optional AI review is configured separately.</p><p>One unconfirmed report has no effect. Additional reporters can lower the threshold by up to six points. A confirmed finding on that post can resolve a borderline check. Pausing these checks keeps your local rules and contact allowance.</p></details>`,
  );
}
function trust() {
  const links = net.links
    .map((l) =>
      avatarRow(
        l.account,
        [
          l.moderator ? "Moderator" : "",
          l.moderator || defaultMods?.includes(l.account)
            ? "Weight 0.9"
            : "Follow weight " + l.weight + "/5",
        ]
          .filter(Boolean)
          .join(" · "),
        btn("Weight", "follow", "small", l.account) +
          btn(
            l.moderator ? "Revoke" : "Appoint",
            "appoint",
            "small",
            l.account,
          ),
      ),
    )
    .join("");
  const ratings = net.ratings
    .map((r) =>
      avatarRow(
        r.account,
        r.stars + " of 5 stars",
        btn("Edit", "rate", "small", r.account),
      ),
    )
    .join("");
  const sig = net.signals
    .map((s) =>
      avatarRow(
        s.account,
        `${s.voices} rating${s.voices === 1 ? "" : "s"} · ${s.findings} confirmed finding${s.findings === 1 ? "" : "s"}`,
        tag(
          s.voices ? s.score + " / 100" : "Unrated",
          s.voices && s.score < 40 ? "warn" : "muted",
        ) + btn("Rate", "rate", "small", s.account),
      ),
    )
    .join("");
  const selectedAccount = /^[a-z0-9_.+-]{1,64}$/.test(section || "") &&
    section !== state.account ? section : "";
  const appointed = net.links.some((l) => l.account === selectedAccount && l.moderator);
  const appointment = selectedAccount && !networkError && state.account
    ? panel("@" + selectedAccount,
      `<p>${appointed ? "You appointed this moderator." : "You have not appointed this account."} ${defaultMods?.includes(selectedAccount) ? "This account also has a network role." : ""} Review report access before confirming a change.</p>`,
      btn(appointed ? "Review revocation" : "Review appointment", "appoint", "small", selectedAccount))
    : "";
  const annotations = !api.local && state.account
    ? panel("Contact annotations",
      `<p>Refreshing updates your personal scores, confirmed findings and moderator roles in Civility’s contact panel on this device. They expire after two minutes. Report details stay in Civility.</p>`,
      btn("Refresh", "refresh", "small", "", "refresh-cw"))
    : "";
  return `<div class="section">${warning()}${appointment}${annotations}${moderationCard()}${contactsCard()}${panel("Personal trust", `<p>Follow people for their ratings. Appoint someone to give their judgment more weight and include them on new community reports.</p>${links || empty("network", "No personal links yet", "Your network moderators already apply.")}`, `<div class="row">${btn("Follow", "follow", "small", "", "plus")}${btn("Appoint moderator", "appoint", "small primary")}</div>`)}
 ${lookupPanel()}
 <div class="grid">${panel("What apps can see", `<p>Each app can ask for one account’s record from your perspective.</p>${sig || empty("star", "No signals yet", "Ratings from your network and findings from your moderators appear here.")}`)}
 ${panel("Your ratings", ratings || `<p>People who follow your recommendations can see their effect on an aggregate score. Your own ratings are excluded from your view.</p>`, btn("Rate account", "rate", "small", "", "star"))}</div>
 <details class="panel"><summary>How your network shapes these records</summary><p>Personalized PageRank starts with you. Each round sends 65% of each person’s influence through the people they follow, in proportion to trust weights. The rest returns to you. After 32 rounds, ratings from other people are weighted by their influence, with a small neutral baseline. A higher score means a more favorable rating.</p><p>Confirmed findings come from network and personal moderators. A moderator who is also a contact contributes once at the higher weight. Contact opinions are used privately during checks and stay out of this table. One cited item counts once even when multiple moderators confirm it. Findings are counted separately from ratings. An allegation never changes a score. Apps receive counts and scores without report notes, identities of reporters, or local message history.</p></details></div>`;
}
function lookupPanel() {
  return panel(
    "Check an account or post",
    `<form class="stack" id="lookup">
 <p>Use either field or both. Apps can use these same totals to decide how they display content.</p>
 <div class="grid even">${field("author", "Account", "", accountAttrs + ' placeholder="Account name"')}${field("link", "Direct content link", "", 'type="url" maxlength="512" placeholder="https://…"')}</div>
 <div class="row">${formButton("Look up reports")}${api.local ? btn("Use sample post", "demoLink", "quiet") : ""}</div>
 <div aria-live="polite" id="counts"></div></form>`,
  );
}
async function lookup(f) {
  const author = clean(f.author),
    url = f.link.trim(),
    link = sourceLink(url);
  const box = $("counts");
  box.replaceChildren();
  if (url && !link)
    throw Error("Enter a direct HTTPS link from an app on this network.");
  if (!author && !link)
    throw Error("Enter an account, a content link, or both.");
  const c = await api.call("counts", [author, link]);
  const summary = (label, n) =>
    `<div class="totals"><strong>${n}</strong><small>${label}</small></div>`;
  box.innerHTML = `<div class="stack"><div class="row">
 ${summary("Linked reports", c.reports)}${summary("Distinct linked reporters", c.reporters)}
 ${link ? "" : summary("Uncited testimony", c.testimony)}${summary("Confirmed items", c.findings)}
 </div><p>Active reports count once per reporter, account and item across both queues. Findings count confirmed items from network and personal moderators. ${link ? "Uncited testimony is excluded from link lookups." : "Testimony is counted separately by account."}</p></div>`;
}
function relationship(type, id) {
  const l = net.links.find((x) => x.account === id),
    appointment = type === "appoint",
    rating = type === "rate",
    revoke = appointment && l?.moderator;
  const title = appointment
    ? revoke
      ? "Revoke appointment"
      : "Appoint moderator"
    : rating
      ? "Rate account"
      : "Set trust weight";
  let body =
    acct(id) +
    (appointment
      ? `<p>${revoke ? "This removes personal access. A current network moderator still has access through that role. Separate follow weights stay in place." : "This account can read your future community reports, see your identity and escalate them to Civility safety. Their judgment has weight 0.9. Appointments made by a current producer also apply across the network."}</p>`
      : select(
          "value",
          rating ? "Rating · 5 is most favorable" : "Weight · 5 is strongest",
          [...levels, [0, rating ? "Remove rating" : "Stop following"]],
          rating
            ? net.ratings.find((r) => r.account === id)?.stars || 3
            : l?.weight || 1,
        ) +
        `<p>${rating ? "Your rating can affect the score returned to people in your trust network." : "Moderators retain weight 0.9 while appointed. This follow setting applies separately after revocation."}</p>`);
  dialog(
    title,
    body +
      (rating
        ? choice(
            "share",
            "Publish my rating",
            "Signed-in viewers can see my account, the subject and the stars. Saving without this option removes any earlier public rating for this subject.",
            false,
          )
        : "") +
      networkNote(),
    appointment
      ? revoke
        ? "Revoke"
        : "Appoint"
      : rating
        ? "Save rating"
        : "Save weight",
    async (f) =>
      change(
        appointment ? 2 : rating ? (f.share && +f.value ? 11 : 3) : 1,
        clean(f.account),
        appointment ? (revoke ? 0 : 1) : +f.value,
      ),
  );
  if (id) $("modal").querySelector("[name=account]").readOnly = true;
}

function reportLink(d) {
  if (d?.source !== "chat") return sourceLink(d?.item, d?.app);
  if (d.scope !== "message" || !d.item.startsWith("/rooms/" + d.app + "/")) return "";
  const host = location.hostname.split(".").slice(1).join(".");
  const url = "https://chat." + host + d.item;
  return chatPost(url) ? url : "";
}
function formalLink(d) {
  const params = new URLSearchParams();
  if (d) {
    for (const k of ["app", "author"]) if (d[k]) params.set(k, d[k]);
    const url = reportLink(d);
    if (url) params.set("url", url);
  }
  return `<a class="btn" href="/report${params.size ? "?" + esc(params) : ""}" target="_blank" rel="noopener noreferrer">Open private intake ${icon("external-link")}</a>`;
}
function reports() {
  const current = ["sent", "inbox", "findings"].includes(section)
    ? section
    : "sent";
  const entries = net[current === "findings" ? "decisions" : current];
  const tab = (id, title, n) =>
    `<a href="#reports/${id}" ${id === current ? 'aria-current="page"' : ""}>${title} · ${n}</a>`;
  const tabs = `<div class="tabs">${tab("sent", "Sent", net.sent.length)}${tab("inbox", "To review", net.inbox.length)}${tab("findings", "My findings", net.decisions.length)}</div>`;
  function card(r, i) {
    if (current === "findings")
      return (
        '<div class="itembox">' +
        avatarRow(
          r.account,
          reasons[r.reason] + " · " + time(r.at),
          btn("Retract", "retract", "small", i),
        ) +
        cite(r.citation) +
        "</div>"
      );
    const toReview = current === "inbox";
    const buttons = toReview
      ? (linked(r)
          ? ((r.chat || sourceLink(r.citation)) && (!api.local || r.citation === sampleUrl)
              ? btn("Confirm finding", "confirm", "small", i)
              : "") + (r.chat ? "" : btn("Mark as testimony", "testimony", "small", i))
          : "") +
        (r.safety ? "" : btn("Escalate to safety", "escalate", "small", i)) +
        btn("Dismiss", "dismiss", "small quiet", i)
      : btn("Update", "editReport", "small", i) +
        btn("Withdraw", "withdraw", "small quiet", i);
    return `<article class="itembox stack"><div class="between"><h3>${toReview ? "" : "@" + esc(r.subject) + " · "}${esc(reasons[r.reason])}</h3>${tag(r.safety ? "Civility safety" : "Community review", r.safety ? "warn" : "muted")}</div>${toReview ? "" : reportEvidence(r)}<p>${esc(r.note || "No description provided.")}</p>
   <div class="between"><small>${toReview ? "From @" + esc(r.author) + " · " : ""}${time(r.at)}</small><div class="row">${buttons}</div></div></article>`;
  }
  const titles = {
    sent: "Reports you submitted",
    inbox: "Reports to review",
    findings: "Your confirmed findings",
  };
  const emptyText = {
    sent: [
      "No reports sent",
      "Your active community reports will appear here.",
    ],
    inbox: [
      "You’re all caught up",
      "Your network and personal review assignments appear here.",
    ],
    findings: [
      "No confirmed findings",
      "Review a report before recording a finding.",
    ],
  };
  return `<div class="section">${warning()}
 <section class="panel between wrap"><div class="stack fill"><h2>Illegal content or removal request?</h2><p>Use the separate, off-chain form for sensitive information, formal notices, urgent safety concerns or reporting without an account. Keep your receipt to track the outcome.</p></div>${formalLink()}</section>
 ${tabs}${current === "inbox" && defaultMods?.includes(state.account) ? hint("inbox", "You are a network moderator. This view includes up to 32 pending network cases. Confirming, dismissing or escalating resolves the shared case. Other reviewers keep their personal copies.") : ""}${panel(titles[current], entries.length ? `<div class="stack">${current === "inbox" ? groupReports(entries, card) : entries.map(card).join("")}</div>` : empty("inbox", ...emptyText[current]), current === "sent" ? go("trust", "Manage moderators") : "")}
 ${hint("shield", "Multiple independent reports on one post can affect borderline checks. Withdrawing a report leaves earlier actions, escalated copies and findings intact.")} </div>`;
}
function reportForm(author = "", old = null, d = null) {
  const mods = net.links.filter((l) => l.moderator).map((l) => l.account);
  const target = old?.subject || d?.author || author;
  const route = old?.safety ? 6 : 13;
  const delegated = d?.source === "chat";
  const live = delegated && d.scope === "live-message";
  const signed = !!old?.live || (live && !!d.proof?.length);
  const attached = !!old?.chat || !!old?.live || delegated ||
    (d?.app === "chat" && d.scope === "message" && !!d.author && !!chatPost(d.item));
  const noteRequired = !attached || (live && !signed);
  const text = old?.note ?? d?.description ?? "";
  const why = reasons.map((r, i) => [i, r]).slice(1);
  const title = live ? "Report table message" : attached && d ? "Report public message" : d
    ? "Review report from " + d.app
    : old
      ? "Update report"
      : "Report activity";
  dialog(
    title,
    `${hint("lock-keyhole", "Sensitive details or a removal request? " + formalLink(d))}
 ${d && !attached ? `<p class="break">Review the source and description supplied by <b>${esc(d.app)}</b>. The app will receive only your decision.</p>` : ""}
 ${attached ? `<input name="account" readonly type="hidden" value="${esc(target)}"><strong>Message by @${esc(target)}</strong>` : acct(target, "Account to report")}
 ${delegated ? `<p>Requested by @${esc(d.app)} through Chat.</p>` : ""}
 ${attached ? evidenceFields(d, old, true) : ""}
 ${select("reason", "Reason", why, old?.reason || 1)}
 <label>${!noteRequired ? "Additional context (optional)" : "What happened?"}<textarea name="note" ${!noteRequired ? "" : "required"} placeholder="${!noteRequired ? "Add anything reviewers should know." : "Describe the activity and where it appeared. Keep personal details out."}">${esc(text)}</textarea><small id="length"></small></label>
 ${attached ? "" : evidenceFields(d, old)}
 ${select(
   "route",
   "Send to",
   [
     [13, "Network and personal moderators"],
     [6, "Civility safety team"],
   ],
   route,
 )}
 <p id="audience" class="break"></p>${networkNote()}${choice("consent", signed ? "Share my identity, this message and its signature with these reviewers" : "Share my identity and description with these reviewers", "Moderators may escalate to safety. Signed-in apps can query active report counts, including separate testimony totals.", false)}`,
    old ? "Update report" : "Send report",
    async (f) => {
      if (!f.consent) throw Error("Confirm who can see this report first.");
      if ((noteRequired && !f.note.trim()) || bytes(f.note.trim()) > 512)
        throw Error("Describe the activity in 1–512 UTF-8 bytes.");
      if (d) await api.call("draft", d.id);
      const link = sourceLink(f.citation.trim(), d?.source || d?.app);
      if (attached && (link !== (old?.citation ?? reportLink(d)) || clean(f.account) !== target))
        throw Error("The original message and author must match.");
      if (f.citation.trim() && (!link || (!attached && !f.visible)))
        throw Error(
          "Supply an accessible direct HTTPS link from the source app, or clear it to submit testimony.",
        );
      const note = (d && !attached ? "[" + d.app + "] " : "") + f.note.trim();
      if (bytes(note) > 512)
        throw Error(
          "Shorten the description to fit the 512-byte limit including the app name.",
        );
      if (delegated) {
        await api.call("submit_draft", [d.id, {kind: +f.route, account: clean(f.account), value: +f.reason, note, citation: link}]);
      } else await change(old ? route : +f.route, clean(f.account), +f.reason, note, link);
      if (d) await completeDraft(true);
      location.hash = "reports/sent";
    },
  );
  const f = $("dialog-form").elements;
  if (old || attached) {
    f.account.readOnly = true;
    f.route.disabled = !!old;
    f.citation.readOnly = true;
    const example = modal.querySelector("[data-action=example]");
    if (example) example.remove();
  }
  function explain() {
    const names = [...new Set([...(defaultMods || []), ...mods])].filter(
      (a) => a !== clean(f.account.value) && a !== state.account,
    );
    const personal = f.route.value === "13";
    const exists = net.sent.some(
      (r) =>
        r.subject === clean(f.account.value) &&
        r.safety === !personal &&
        r.citation === sourceLink(f.citation.value.trim(), d?.source || d?.app),
    );
    $("audience").textContent =
      (personal
        ? "Current producers and their appointed moderators can review this report, along with your personal moderators. Network roles can change while it is pending. " +
          (names.length
            ? "Eligible reviewers include " +
              names.map((a) => "@" + a).join(", ") +
              "."
            : defaultMods === null
              ? "The current network roster could not be loaded."
              : "No eligible reviewer. Select Civility safety.") +
          (old
            ? " Submitting an update shares it with this audience even if it was previously personal."
            : "")
        : "Civility and its appointed safety reviewers will see this report.") +
      (exists
        ? " Your report for this same item and audience will be updated."
        : "");
    $("length").textContent =
      bytes((d && !attached ? "[" + d.app + "] " : "") + f.note.value) + " / 512 bytes";
    const linked = !!f.citation.value.trim();
    if (!attached) {
      $("visibility").hidden = !linked;
      f.visible.required = linked;
    }
    $("linkNote").innerHTML = live
      ? `<blockquote class="chat-evidence"><strong>${signed ? "Live message for verification" : "Unverified live message"}</strong>
          <p dir="auto" class="break">${esc(d.text)}</p></blockquote>
          <p>${signed ? "Coinopoly will check the signature and the player’s account. Only this message and its proof will be attached. The transaction can be read by someone with raw chain access." :
            "This account can’t be verified from the message. Only your own description will be sent as testimony."}</p>`
      : attached
      ? (old ? messageEvidence(old) : `<p>Civility will check the author with Chat and attach the signed message for reviewers.</p>
          <a class="evidence" target="_blank" rel="noopener noreferrer" href="${esc(chatPost(f.citation.value).href)}">View message in Chat ↗</a>`)
      : linked
      ? cite(f.citation.value.trim())
      : hint(
          "message-square-text",
          "Testimony only. Missing or private links cannot support a finding. Your report can still be reviewed and escalated.",
        );
    $("dialog-form").querySelector("button[type=submit]").textContent = attached
      ? (old ? "Update report" : "Send report")
      : linked
      ? "Send linked report"
      : "Send testimony";
    f.namedItem("consent").required = true;
  }
  for (const el of [f.account, f.route])
    el.oninput = () => {
      f.consent.checked = false;
      explain();
    };
  f.citation.oninput = () => {
    f.visible.checked = false;
    f.consent.checked = false;
    explain();
  };
  f.note.oninput = explain;
  explain();
}
function reviewReport(action, id) {
  const r = (action === "withdraw" ? net.sent : net.inbox)[id];
  const [kind, title, message] = {
    withdraw: [
      r.safety ? 6 : 4,
      "Withdraw report",
      "Remove the current report from this queue. Earlier actions, escalations and findings can remain.",
    ],
    confirm: [
      7,
      "Confirm finding",
      "Your finding counts for people you moderate. A network moderator’s finding can affect everyone. Multiple reports or confirmations of the same item count as one finding. Only confirm after independent review.",
    ],
    testimony: [
      10,
      "Mark as testimony",
      "This link is unavailable, private or does not identify the item. Keep the report in your inbox as testimony only.",
    ],
    dismiss: [
      5,
      "Dismiss report",
      "Remove this item from your inbox without a finding.",
    ],
    escalate: [
      9,
      "Escalate to safety",
      "This forwards the original reporter’s identity, the account and the full description to Civility safety reviewers.",
    ],
  }[action];
  dialog(
    title,
    `<strong>@${esc(r.subject)} · ${esc(reasons[r.reason])}</strong><p class="break">${esc(r.note)}</p><p>${message}</p>${[5, 7, 9].includes(kind) && !r.safety && defaultMods?.includes(state.account) ? "<p>As a network moderator you will also close any pending shared case for this report.</p>" : ""}${reportEvidence(r)}${kind === 7 ? choice("verified", "I reviewed the exact item and verified the author and activity", r.chat ? "I reviewed the message preserved by Chat and the reported conduct." : "I checked that an ordinary signed-in user can open it without special access.", false) + choice("share", "Publish my judgment", "Signed-in viewers can see my account, the subject, my finding count and whether I confirmed a particular link. No reporter identity or report description is included.", false) : ""}` +
      networkNote(),
    title,
    async (f) => {
      if (kind === 7 && !f.verified)
        throw Error("Verify the linked content and its accessibility first.");
      if (action === "withdraw")
        await change(kind, r.subject, 0, "", r.citation);
      else
        await change(
          kind === 7 && f.share ? 12 : kind,
          r.author,
          +r.safety,
          r.subject,
          r.citation,
        );
    },
  );
}
async function openDraft(id) {
  if (!id || draft?.id === id) return;
  if (modal.open)
    throw Error("Finish the current dialog before reviewing this request.");
  const d = await api.call("draft", id);
  draft = d;
  reportForm("", null, d);
}
async function completeDraft(ok) {
  const id = draft?.id;
  if (!id) return;
  if (ok) draft = null;
  try {
    await api.call("finish", [id, ok]);
  } catch (e) {
    if (!ok) throw e;
    toast("Report submitted. Return to the requesting app manually.");
  }
  draft = null;
}

const apple = "apple-on-device";
const paid = (m) => m && m !== apple;
const slider = (k, label, n, gray = false) =>
  `<label class="field"><span>${label}</span><input type="range" name="${k}" min="${gray ? 0 : 19}" max="${gray ? 40 : 100}" value="${gray ? n : n || 19}"><output>${gray ? n + " pts" : n ? n + "%" : "Off"}</output></label>`;
function preferences() {
  const p = state.prefs;
  const reviewers = [
    ["", "Use my rules only"],
    [apple, "Apple on device · when available"],
    ...Array.from(new Set([...models, p.model]))
      .filter(paid)
      .map((m) => [m, m]),
  ];
  const behavior = `<div class="stack">${choice("enabled", "Filter messages", "Apply your personal policy in participating apps.", p.enabled)}${select(
    "action",
    "When a post is flagged",
    [
      [2, "Cover with an option to show"],
      [3, "Hide without a reveal option"],
    ],
    p.action,
  )}
 ${choice("remember", "Remember recent checks", "Keep local scores by app and account for recent activity. Turning this off clears your history.", p.remember)}
 ${choice("adaptive", "Use stricter rules after repeated flags", "Include uncertain messages when at least 40% of 8 or more recent posts exceed your current thresholds.", p.adaptive)}</div>`;
  const cutoffs = `<div class="stack"><p>Lower thresholds catch more messages. Slide all the way left to turn a category off.</p>${categories.map((c, i) => slider("t" + i, c, p.thresholds[i])).join("")}
 <div class="line"></div>${slider("gray", "Gray zone", p.gray, true)}<p>Scores this many points below a threshold are uncertain. Stricter rules, network evidence or a second review can change the result.</p></div>`;
  const review = `<div class="stack"><p>The first check always runs locally. Choose an optional second opinion for uncertain messages.</p>
 ${select("model", "Reviewer", reviewers, p.model)}
 <div id="grant" ${paid(p.model) ? "" : "hidden"}>${choice("external", "Allow the selected provider to receive text and instructions", "The provider may charge for requests. Set limits and give permission in AI. Test the saved reviewer below to authorize it.", p.external)}</div>
 <label>Extra instructions for the reviewer<textarea name="guidance" placeholder="For example, allow quotations used to explain a problem.">${esc(p.guidance)}</textarea></label>
 <small>${api.local ? "The demo runs the local WASM classifier. Optional AI reviewers need a connected Home session." : "Share additional models with Civility from AI. If no reviewer answers, Civility uses the gray zone rules."}</small>
 ${api.local ? "" : btn("Test saved reviewer", "review", "small")}</div>`;
  return `<form id="settings" class="section"><div class="grid even"><div class="section">${panel("Filtering", behavior)}${panel("Second review", review)}</div>${panel("Category thresholds", cutoffs, btn("Defaults", "thresholds", "small"))}</div><div class="row actions ribbon"><small class="fill">Policy version ${p.version}</small>${btn("Discard", "discard", "quiet")}${formButton("Save preferences")}</div></form>`;
}
async function submitSettings(f) {
  const prefs = {
    ...state.prefs,
    enabled: !!f.enabled,
    action: +f.action,
    remember: !!f.remember,
    adaptive: !!f.adaptive && !!f.remember,
    gray: +f.gray,
    thresholds: Uint8Array.from(categories, (_, i) =>
      +f["t" + i] < 20 ? 0 : +f["t" + i],
    ),
    model: f.model,
    external: Boolean(paid(f.model) && f.external),
    guidance: f.guidance.trim(),
  };
  if (paid(prefs.model) && !prefs.external)
    throw Error("Confirm that this provider may receive uncertain messages.");
  if (bytes(prefs.guidance) > 2048)
    throw Error("Use up to 2,048 UTF-8 bytes for extra instructions.");
  if (state.prefs.remember && !prefs.remember && state.people.length) {
    dialog(
      "Turn off history?",
      `<p>This permanently removes your retained scores on this device. Your network, ratings and reports stay in place.</p>`,
      "Clear history and save",
      () => save(prefs),
    );
    return;
  }
  await save(prefs);
}
function evidenceSummary(c) {
  if (!c.consulted) return "";
  const lines = [
    c.voices
      ? `Network rating ${c.score}/100 from ${c.voices}${c.voices === 1 ? " person" : " people"}`
      : "No network rating",
  ];
  if (c.findings)
    lines.push(
      `${c.findings} confirmed item${c.findings === 1 ? "" : "s"} for this author`,
    );
  if (c.linked)
    lines.push(
      `${c.reporters} distinct reporter${c.reporters === 1 ? "" : "s"} on this post`,
    );
  if (c.advisers)
    lines.push(`${c.advisers} contact opinion${c.advisers === 1 ? "" : "s"}`);
  if (c.unavailable) lines.push("Some network evidence was unavailable");
  const title = c.confirmed
    ? "Finding on this post"
    : c.margin
      ? `${c.margin > 0 ? "+" : ""}${c.margin} points of leeway`
      : "No threshold change";
  return `<div class="itembox stack" id="evidence"><strong>${title}</strong><small>${lines.join(" · ")}</small></div>`;
}
function testPage() {
  return `<div class="section">${hint("shield-check", paid(state.prefs.model) ? "Ambiguous text can be sent to your selected provider. Test messages are excluded from history." : "Try your saved policy without posting or adding to your history.")}
 <div class="grid even">${panel(
   "Try a message",
   `<form class="stack" id="try"><label>Incoming text<textarea name="text" placeholder="Type or paste a message…" required rows="6"></textarea></label>
 <div class="row">${btn("Friendly sample", "friendly", "small")}${btn("Borderline sample", "borderline", "small")}${btn("Hostile sample", "hostile", "small")}</div>
 <div class="grid even">${field("app", "Source app", "chat", accountAttrs + " required")}${field("author", "Author", "bob", accountAttrs)}</div>
 ${field("link", "Public post link (optional)", "", "type=url maxlength=512")}<small>Use a direct link from the selected app to include reports about that post.</small>
 <div class="row">${formButton("Check message")}${api.local ? btn("Use sample post", "testLink", "small quiet") : ""}</div></form>`,
 )}<div id="result" aria-live="polite">${panel("Result", empty("scan-text", "Ready to check", "See how your policy handles this message."))}</div></div></div>`;
}
async function tryText(f) {
  if (!f.text.trim()) throw Error("Enter a message to check.");
  const box = $("result"),
    start = performance.now();
  box.innerHTML = panel(
    "Checking message",
    "<progress></progress><p>Loading the local models can take a moment on the first check.</p>",
  );
  try {
    const link = sourceLink(f.link.trim(), clean(f.app));
    if (f.link.trim() && !link)
      throw Error("Use a direct HTTPS link from the selected app.");
    const [v, context] = await api.call("test_context", [
      f.text,
      clean(f.app),
      clean(f.author),
      link,
    ]);
    const reason =
      v.action === 4
        ? "The local scanner was unavailable. Try again."
        : !v.scores.length
          ? "Filtering is paused or an explicit Trusted rule skips this check."
          : categories.filter((_, i) => v.categories & (1 << i)).join(", ") ||
            "No signals reached your gray zone.";
    box.innerHTML = panel(
      "Result",
      `<div class="stack">${context.benefit ? hint("user-check", context.contact ? "Allowed because this author is a saved contact and the language was borderline." : "Favorable ratings gave this borderline message the benefit of the doubt.") : ""}<p>${esc(reason)}</p>${evidenceSummary(context)}${v.scores.length ? categories.map((c, i) => meter(c, v.scores[i])).join("") : ""}
 <small>Policy v${v.policy_version} · Model v${v.model_version} · ${Math.round(performance.now() - start)} ms end to end</small>${go("preferences", "Adjust filters")}</div>`,
      tag(actionName(v.action), v.action >= 2 ? "warn" : ""),
    );
  } catch (e) {
    box.innerHTML = panel("Check unavailable", `<p>${esc(e.message)}</p>`);
    throw e;
  }
}
let running = false,
  stop = false;
const friendly = "Thanks for helping with the new guide!",
  hostile = "You are a stupid worthless idiot. Shut up!";
async function samples() {
  if (!api.local || running) return;
  if (!state.prefs.enabled)
    throw Error("Resume filtering to run these checks.");
  running = true;
  stop = false;
  const checks = [
    ["wiki", "eve", friendly],
    ["chat", "bob", hostile],
    ["chat", "moderator", "Let’s meet at the library today."],
    ["wiki", "bob", "This explanation is unclear. Could you show an example?"],
    ["chat", "bob", "Thanks for the clarification."],
    ["chat", "bob", "You are an idiot!"],
  ];
  let i = 0;
  try {
    for (const [app, author, text] of checks) {
      if (stop) break;
      const b = $("sample-progress");
      if (b) b.textContent = `Checking ${i + 1} of ${checks.length}…`;
      const r = await api.incoming(text, app, author, "demo-" + i++);
      if (r.action === 4)
        throw Error(
          "The local scanner could not check this message. Try again.",
        );
    }
    toast(stop ? "Stopped sample checks." : "Sample checks complete.");
  } finally {
    running = false;
    await refresh(false);
  }
}

const sampleUrl = "https://forum.example.test/c/garden/t/6/42";
function sourceLink(raw, app = "") {
  try {
    const u = new URL(raw),
      suffix = api.local
        ? "example.test"
        : location.hostname.split(".").slice(1).join(".");
    const source = u.hostname.slice(0, -suffix.length - 1);
    if (
      u.protocol !== "https:" ||
      u.username ||
      u.password ||
      u.port ||
      !suffix ||
      !u.hostname.endsWith("." + suffix) ||
      !source ||
      source.includes(".") ||
      (app && app !== source) ||
      !/[A-Za-z0-9]/.test(u.pathname + u.search + u.hash) ||
      u.pathname.startsWith("//")
    )
      return "";
    if (
      [...u.searchParams.keys()].some((k) =>
        /^(token|access_token|password|secret|session|signature|auth|key|invite)$/i.test(
          k,
        ),
      )
    )
      return "";
    return bytes(u.href) <= 512 ? u.href : "";
  } catch {
    return "";
  }
}
// The identifier stored in reports is independent of the local listening
// port. Only navigate to a Chat route on this viewer's own network.
function chatPost(link) {
  if (!sourceLink(link, "chat")) return null;
  const url = new URL(link);
  const match = /^\/rooms\/([a-z0-9](?:[a-z0-9-]{0,22}[a-z0-9])?)\/([a-z][a-z0-9-]{1,30}[a-z0-9])#post-([1-9]\d{0,19})$/.exec(url.pathname + url.hash);
  if (url.search || !match || url.pathname.includes("--") || BigInt(match[3]) > 0xffffffffffffffffn) return null;
  const target = new URL(location.origin);
  target.hostname = "home." + location.hostname.split(".").slice(1).join(".");
  target.pathname = "/@chat" + url.pathname;
  target.hash = url.hash;
  return { owner: match[1], room: match[2], id: match[3], href: target.href };
}
function reportEvidence(r) {
  if (r.live) return messageEvidence(r);
  return linked(r) ? messageEvidence(r) + cite(r.citation) : tag("Testimony", "muted");
}
function messageEvidence(r) {
  if (r.live) {
    const { text, app, context } = r.live;
    return `<blockquote class="chat-evidence"><strong>Signed table message</strong>
      <p dir="auto" class="break">${esc(text)}</p><small>Verified for @${esc(r.subject)} by @${esc(app)}</small>
      <details><summary>Game session</summary><code class="break">${esc(context)}</code></details></blockquote>`;
  }
  if (!r.chat) return "";
  const { text, sent, via, transaction, proof } = r.chat;
  const post = chatPost(r.citation);
  const origin = via === post?.owner ? "" : " via @" + esc(via);
  const tx = transaction.length === 32
    ? '<details><summary>Posting transaction</summary><code class="break">' +
      Array.from(transaction, (b) => b.toString(16).padStart(2, "0")).join("") + "</code></details>"
    : "";
  const title = proof?.length ? "Signed public message" : "Public message";
  return `<blockquote class="chat-evidence"><strong>${title}</strong>
    <p dir="auto" class="break">${esc(text)}</p>
    <small>@${esc(r.subject)}${origin} · ${time(sent)}</small>${tx}</blockquote>`;
}
function cite(link) {
  if (!link) return tag("Testimony", "muted");
  const valid = sourceLink(link);
  const url = api.local
    ? link === sampleUrl
      ? "/sandbox/sample-post.html"
      : ""
    : chatPost(valid)?.href || valid;
  return `<div class="break">${url ? `<a class="evidence" href="${esc(url)}" target="_blank" rel="noopener noreferrer">${esc(link)} ↗</a>` : `<small>Cannot verify this link in this environment · ${esc(link)}</small>`}</div>`;
}
function evidenceFields(d, old, attached = false) {
  const url = old?.citation || reportLink(d);
  if (attached) return `<input name="citation" type="hidden" readonly value="${esc(url)}"><div id="linkNote"></div>`;
  return `<div class="stack">${field("citation", "Direct link to the content", url, 'type="url" placeholder="https://…" maxlength="512"')}
 ${api.local ? btn("Use sample forum post", "example", "small") : ""}
 <div id="linkNote"></div><div id="visibility">${choice("visible", "Any signed-in user can open this exact item", "No invitation, group membership, private token or extra access is required.", false)}</div></div>`;
}
const linked = (r) => Boolean(r.citation && !r.restricted);
function groupReports(entries, card) {
  const groups = new Map();
  entries.forEach((r, i) => {
    // Keep fragment routes. Different comments on one page are separate items.
    const key = r.subject + "\n" + (r.live ? "live-" + i : linked(r) ? r.citation : "");
    if (!groups.has(key)) groups.set(key, []);
    groups.get(key).push({ r, i });
  });
  const sections = Array.from(groups.values(), (rows) => {
    const r = rows[0].r;
    const count = new Set(rows.map((x) => x.r.author)).size;
    const attached = rows.find(({r}) => r.chat)?.r;
    return `<section class="itembox stack collection"><div class="between"><h3>@${esc(r.subject)}</h3>${tag(count + " distinct reporter" + (count === 1 ? "" : "s"))}</div>${r.live ? messageEvidence(r) : linked(r) ? (attached ? messageEvidence(attached) : tag("Linked item · needs review", "warn")) + cite(r.citation) : tag("Testimony only", "muted")}${rows.map(({ r, i }) => card(r, i)).join("")}</section>`;
  });
  return testimonyCounts(entries) + sections.join("");
}
function testimonyCounts(entries) {
  if (!entries.length) return "";
  const tally = new Map();
  for (const r of entries)
    if (!linked(r) && !r.live) {
      if (!tally.has(r.subject)) tally.set(r.subject, new Set());
      tally.get(r.subject).add(r.author);
    }
  const nLinked = entries.filter(linked).length;
  const nSigned = entries.filter(r => r.live).length;
  return `<div class="stack"><div class="row">${tag(nLinked + " awaiting link review", "warn")}${nSigned ? tag(nSigned + " signed live", "good") : ""}${tag(entries.length - nLinked - nSigned + " testimony only", "muted")}</div>
 ${tally.size ? `<details><summary>Testimony by account</summary><p>Distinct people reporting to this inbox. These are local inbox counts. App lookups show uncited submissions separately, with no effect on ratings.</p>${Array.from(tally, ([account, set]) => avatarRow(account, set.size + " reporter" + (set.size === 1 ? "" : "s"))).join("")}</details>` : ""}</div>`;
}
let submitDialog = null,
  working = false;
function dialog(title, body, submit, fn) {
  submitDialog = fn;
  $("dialog-body").innerHTML =
    `<div class="head"><h2 id="modal-title">${esc(title)}</h2><button type="button" class="icon" aria-label="Close" data-action="close">${icon("x")}</button></div><form class="stack" id="dialog-form">${body}<div id="form-error" role="alert"></div>${submit ? `<div class="row actions">${btn("Cancel", "close", "quiet")}${formButton(submit)}</div>` : ""}</form>`;
  if (!modal.open) modal.showModal();
  modal.scrollTop = 0;
}
async function closeDialog() {
  if (draft) await completeDraft(false);
  modal.close();
  submitDialog = null;
}
modal.addEventListener("cancel", (e) => {
  e.preventDefault();
  if (!working) closeDialog().catch(err);
});
async function change(kind, account, value, note = "", citation = "") {
  await api.call("change", { kind, account, value, note, citation });
  toast(api.local ? "Saved in this demo." : "Submitted to Civility.");
  await refresh();
}
async function save(p) {
  await api.call("save", p);
  await refresh(false);
  toast("Preferences saved.");
}
function nav() {
  $("nav").innerHTML = Object.entries(pages)
    .map(
      ([name, [title, ico]]) =>
        `<a href="#${name}" ${page === name ? 'aria-current="page"' : ""}>${icon(ico)}${esc(title)}${name === "reports" && net.inbox.length ? `<em>${net.inbox.length}</em>` : ""}</a>`,
    )
    .join("");
  $("title").textContent = pages[page][0];
  document.title = pages[page][0] + " · Civility";
  $("identity").innerHTML =
    `<div class="row">${avatar(state.account || "Guest")}<div><strong>${state.account ? "@" + esc(state.account) : "Guest"}</strong><small>${api.local ? "Local demo" : "Personal dashboard"}</small></div></div>`;
  $("reload").innerHTML = icon("refresh-cw");
  $("reportBtn").innerHTML = icon("flag") + "Report activity";
  $("sandbox").innerHTML = api.local
    ? `${icon("fingerprint")}<span>Fictional accounts</span><select aria-label="Demo account" id="switch">${["alice", "bob", "eve", "moderator", "producer", "civility"].map((a) => `<option ${selected(a === api.who)} value="${a}">@${a}</option>`).join("")}</select>${btn("Reset", "reset", "small quiet")}${running ? `<span id="sample-progress">Checking…</span>${btn("Stop", "stop", "small")}` : ""}`
    : "";
}
function render() {
  if (!state) return;
  [page, section] = location.hash.substring(1).split("/");
  if (!Object.hasOwn(pages, page)) page = "overview";
  nav();
  root.innerHTML = {
    overview,
    people,
    trust,
    reports,
    preferences,
    test: testPage,
  }[page]();
  if (page === "preferences") {
    const f = $("settings").elements;
    f.adaptive.disabled = !f.remember.checked;
  }
}
let activeActions = 0;
async function refresh(withNetwork = true, quietly = false) {
  // A delayed LiveQuery notification must not supersede a foreground
  // refresh or replace a control between pointerdown and click.
  if (quietly && (working || activeActions || modal.open || running)) return;
  if (!quietly) clearTimeout(refreshTimer);
  const n = ++requestCount;
  const s = await api.call("dashboard");
  const [status, signals] = await Promise.all([
    api.call("contact_status").catch(() => 3),
    api.call("signal_status").catch(() => false),
  ]);
  let graph,
    reviewers,
    roster,
    failure = "";
  if (withNetwork) {
    [graph, reviewers, roster] = await Promise.all([
      api.call("network").catch((e) => {
        failure = e.message || "Could not load the trust network.";
        return defaults();
      }),
      api.call("models").catch(() => []),
      api.call("default_moderators").catch(() => null),
    ]);
  }
  if (n !== requestCount) return;
  if (
    quietly &&
    (modal.open ||
      activeActions ||
      document.querySelector("button:active") ||
      ["preferences", "test"].includes(page) ||
      $("search")?.value ||
      $("lookup")?.elements.author.value ||
      $("lookup")?.elements.link.value ||
      running ||
      working)
  )
    return;
  state = s;
  contacts = status;
  useSignals = signals;
  if (withNetwork) {
    net = graph;
    defaultMods = roster;
    models = reviewers;
    networkError = failure;
  }
  render();
}
async function act(action, id) {
  switch (action) {
    case "signals":
      await api.call("use_signals", !useSignals);
      return refresh(false);
    case "refresh":
      await api.call("refresh_signals");
      await refresh();
      if (!api.local && state.account && page === "trust") {
        toast(networkError || (defaultMods === null
          ? "Updated personal records. Network moderator list unavailable."
          : "Trust network refreshed."));
      }
      return;
    case "pauseContacts":
      return setContacts(false);
    case "revokeContacts":
      if (api.local) {
        await api.revokeContacts();
        await refresh(false);
      }
      return;
    case "useContacts":
      if (api.local)
        return dialog(
          "Allow contact checks?",
          `<p>This demo uses @bob as a fictional contact. Borderline language gets more leeway and shared judgments can inform checks of public posts. Contacts gain no report access. Strong warnings and your personal rules still apply. No real contacts are accessed.</p>`,
          "Allow contact checks",
          () => setContacts(true),
        );
      return setContacts(true);
    case "test":
    case "preferences":
      location.hash = action;
      break;
    case "samples": {
      const task = samples();
      nav();
      return task;
    }
    case "stop":
      stop = true;
      return;
    case "toggle":
      return save({ ...state.prefs, enabled: !state.prefs.enabled });
    case "details":
      return details(+id);
    case "rule":
      return rule(id);
    case "personRule":
      return rule("", {
        app: person.app,
        author: person.author,
        mode: rulesFor(person.app, person.author) || 2,
      });
    case "unrule":
      return dialog(
        "Remove personal rule?",
        `<p>Restore the default policy for @${esc(state.prefs.rules[id].author)} in this scope.</p>`,
        "Remove",
        () =>
          save({
            ...state.prefs,
            rules: state.prefs.rules.filter((_, j) => j !== +id),
          }),
      );
    case "clear":
    case "forget": {
      const all = action === "clear";
      return dialog(
        all ? "Clear private history?" : "Forget @" + person.author + "?",
        `<p>Delete ${all ? "all retained checks" : "these local checks from " + esc(person.app)}. This leaves ratings, reports and rules in place.</p>`,
        "Delete history",
        async () => {
          await api.call(
            "forget",
            all ? ["", ""] : [person.app, person.author],
          );
          await refresh(false);
          toast("History cleared.");
        },
      );
    }
    case "rate":
    case "follow":
    case "appoint":
      return relationship(action, id);
    case "report":
      return reportForm(id);
    case "editReport":
      return reportForm("", net.sent[+id]);
    case "escalate":
    case "confirm":
    case "dismiss":
    case "withdraw":
    case "testimony":
      return reviewReport(action, id);
    case "retract": {
      const finding = net.decisions[id];
      return dialog(
        "Retract finding?",
        `<p>Remove your finding for @${esc(finding.account)} on this item from future reputation checks.</p>${cite(finding.citation)}` +
          networkNote(),
        "Retract",
        () => change(8, finding.account, 0, "", finding.citation),
      );
    }
    case "close":
      return closeDialog();
    case "discard":
      return render();
    case "thresholds":
      [85, 79, 66, 72, 79, 80, 87, 77, 23].forEach((v, i) => {
        const e = $("settings").elements[i === 8 ? "gray" : "t" + i];
        e.value = v;
        e.dispatchEvent(new Event("input", { bubbles: true }));
      });
      break;
    case "review": {
      const review = await api.call(
        "review",
        "Thank you for contributing to this discussion.",
      );
      return toast(
        "Saved reviewer · " +
          ["No decision", "Benign", "Abusive", "Severe"][review],
      );
    }
    case "borderline":
      $("try").elements.text.value = "Stop being silly.";
      break;
    case "friendly":
    case "hostile":
      $("try").elements.text.value = action === "friendly" ? friendly : hostile;
      break;
    case "testLink": {
      const f = $("try").elements;
      f.link.value = sampleUrl;
      f.author.value = "bob";
      f.app.value = "forum";
      if (!f.text.value) f.text.value = "That was a stupid mistake.";
      break;
    }
    case "demoLink": {
      $("lookup").elements.link.value = sampleUrl;
      $("lookup").elements.author.value = "bob";
      break;
    }
    case "example": {
      const f = $("dialog-form").elements;
      f.citation.value = sampleUrl;
      f.citation.dispatchEvent(new Event("input", { bubbles: true }));
      if (!f.account.value) f.account.value = "bob";
      f.account.dispatchEvent(new Event("input", { bubbles: true }));
      break;
    }
    case "reset":
      if (api.local)
        dialog(
          "Reset the demo?",
          "<p>Clear local preferences, history and community reports for all demo accounts in this browser. Separate guest intake records are unaffected.</p>",
          "Reset demo",
          () => api.reset(),
        );
      break;
  }
}

function handleError(e) {
  const need = e?.needs;
  if (need?.hop && api?.proceed && !modal.open) {
    dialog(
      "Review in Home",
      `<p>Continue to ${esc(need.app)} for authorization. Once approved, retry this operation.</p>`,
      "Continue",
      () => api.proceed(need),
    );
  } else err(e);
}
document.addEventListener("click", async (e) => {
  const b = e.target.closest("button[data-action]");
  if (!b || working || !state) return;
  activeActions++;
  b.disabled = true;
  try {
    await act(b.dataset.action, b.dataset.id || "");
  } catch (e) {
    handleError(e);
  } finally {
    activeActions--;
    b.disabled = false;
  }
});
document.addEventListener("submit", async (e) => {
  e.preventDefault();
  if (working) return;
  const form = e.target,
    button = e.submitter;
  const data = Object.fromEntries(new FormData(form));
  if (form.id === "dialog-form" && form.elements.route?.disabled)
    data.route = form.elements.route.value;
  if (button) button.disabled = true;
  working = true;
  try {
    if (form.id === "dialog-form" && submitDialog) {
      $("form-error").textContent = "";
      await submitDialog(data);
      modal.close();
      submitDialog = null;
    } else if (form.id === "settings") await submitSettings(data);
    else if (form.id === "try") await tryText(data);
    else if (form.id === "lookup") await lookup(data);
  } catch (e) {
    handleError(e);
  } finally {
    working = false;
    if (button) button.disabled = false;
  }
});
document.addEventListener("input", ({ target: t }) => {
  if (t.type === "range")
    t.nextElementSibling.value =
      t.name === "gray"
        ? t.value + " pts"
        : +t.value === 19
          ? "Off"
          : t.value + "%";
  if (t.name === "remember") {
    $("settings").elements.adaptive.disabled = !t.checked;
  }
  if (t.name === "model") {
    $("grant").hidden = !paid(t.value);
    $("settings").elements.external.checked = false;
  }
  if (t.id === "search") {
    const q = clean(t.value);
    $("results").innerHTML =
      state.people
        .filter((p) => p.author.includes(q) || p.app.includes(q))
        .map(historyRow)
        .join("") || "<p>No matches.</p>";
  }
});
document.addEventListener("change", ({ target: t }) => {
  if (t.id === "switch" && api.local) {
    localStorage.setItem("sandboxAccount", t.value);
    location.reload();
  }
});
window.addEventListener("hashchange", () => {
  render();
  root.focus({ preventScroll: true });
  window.scrollTo(0, 0);
});
async function start() {
  try {
    api = await connect();
    await refresh();
    const params = new URLSearchParams(location.search);
    if (location.pathname === "/approve.html") {
      if (
        !state.account ||
        (params.has("user") && params.get("user") !== state.account)
      )
        throw Error("Open this request as the account that started it.");
      if (!params.get("request"))
        throw Error("Open a new report from the source app.");
      await openDraft(params.get("request"));
    }
    api.live?.(() => {
      if (running || working || activeActions) return;
      clearTimeout(refreshTimer);
      refreshTimer = setTimeout(() => refresh(false, true).catch(err), 330);
    });
    if (!api.local)
      setInterval(() => {
        if (
          !document.hidden &&
          !working &&
          !modal.open &&
          ["reports", "trust", "overview"].includes(page)
        )
          refresh(true, true).catch(err);
      }, 60000);
  } catch (e) {
    $("reportBtn").disabled = true;
    root.innerHTML = panel(
      "Unable to open this view",
      `<div class="stack"><p>${esc(e.message || e)}</p><div class="row"><a class="btn" href="/">Open Civility</a>${formalLink()}</div></div>`,
    );
  }
}
start();
