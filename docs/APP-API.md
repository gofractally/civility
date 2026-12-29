# Use Civility in a Psibase app

## Honor local blocks

Supply the actual author account on incoming checks and honor the returned hide action. Contacts stores blocks separately from its address book. With an installed declaration and explicit card permission for block checks, the Civility client checks for a block before applying trust rules and skips classification on a match. This path does not submit a report. Outgoing messages continue through normal moderation. If the host cannot reach Contacts, normal moderation still runs. See [the contact implementation](../rust/civility-client-plugin/src/contacts.rs) for the local API.

## Publish local controls in Contacts

See the [contact settings implementation](../rust/civility-client-plugin/src/contact_settings.rs) and [Civility declaration](../profile.json). Home discovers providers through the signed-in user’s installed app profiles. A provider can read its own data. After the user allows card access, Contacts can request account-specific settings and render read-only annotations. The host keeps these operations local. Civility refreshes its own viewer-authorized PQL summaries separately. Its moderator link opens the user's review for that account. The four public methods below remain separate from it. The percentage weight on a contact applies to a published opinion after membership consent. Changing it does not edit a service record, follow a user or grant access to reports.

## Look up a record

The signed-in user can check an account, one post, or the intersection. Use the exact stable link from the Report action. The app should generate a public permalink from its own content IDs, preserving fragment routes such as comment IDs. Never add credentials, access tokens or private content to a link. The shared browser helper restricts link queries to the calling app's own HTTPS origin.

```js
const author = "bob";
const link = new URL("/#listing/42", location.origin).href;
const record = await Civility.reputation(author);
const byItem = await Civility.reportCounts({ link });
const byAuthor = await Civility.reportCounts({ author });
const exact = await Civility.reportCounts({ author, link });
```

These helpers require the opt-in client plugin gateway. The [shared browser library](../common/civility.js) checks the result type, length and session.

| Field | Meaning |
| --- | --- |
| `reports` | Number of active linked submissions. Repeated reports by the same reporter for the same subject and exact link count once across both destinations. |
| `reporters` | Number of distinct accounts behind those linked submissions. A person reporting two posts by an account adds two reports and one reporter. |
| `testimony` | Uncited submissions, deduplicated per reporter and subject. Returned only when looking up an account without a link. |
| `findings` | Distinct subject and item pairs independently confirmed by the current producers, their direct appointees or the viewer’s personal moderators. Two of those moderators confirming one post count once. |

The first three values are network totals for signed-in users. A link-only query includes reports naming different subjects at that link. Specify both filters to constrain authorship. Items remain in the totals until the sender withdraws them. Dismissing a queue item, marking a link inaccessible, or escalating it changes that review workflow. It does not rewrite the original submission. A reviewer who marks evidence unavailable cannot confirm it. Retracting a finding is a separate operation. Off-chain notices never feed these counts.

Treat raw counts as allegations. A single person can control multiple accounts. A URL might be inaccessible or point to a later edit. Show the link to a human reviewer in a normal signed-in session before confirmation. A confirmed finding is an assessment by a current network or personal moderator. It is not an adjudication. Apps should present errors as unavailable and avoid inferring that an unsuccessful query returned zero.

`reputation` returns `known`, `score` (0–100), `voices`, `findings` and `limited`. Scores use explicit follow weights and current network and personal moderators. Use `voices` to distinguish a rating from a neutral fallback of 50 with no votes. `limited` indicates that the graph budget (64 nodes, expanded to include every direct reviewer and follow) or 256-account output hit a bound. Findings are independent of the rating. An account can have a finding and no votes.

## Binary interface

Cross-plugin calls use the normal PSSZ interface. The broker supplies the calling app. A client method can invoke the API with a typed proxy or a packed tuple as shown in the Dev Store example.

| Method | PSSZ parameters, in order | Result |
| --- | --- | --- |
| `moderate` | text, author, scope, item, outgoing | Verdict with action, category mask, up to eight score bytes and policy/model versions |
| `open_report` | author, scope, item, description | Decision after explicit user review |
| `reputation` | author | Personalized record |
| `report_counts` | author, link | Four unsigned 32-bit counts |

For `report_counts` use an empty string for one unused parameter. The packed result has one fixed-section length byte followed by four little-endian u32 values, **17 bytes before outer envelopes**. Arguments are ordinary UTF-8 strings. The view and plugin exchange bytes, without hex, base64, or a JSON document containing the result. The application shell, provider-specific interfaces and development fixtures may use other standard encodings.

The service updates counts by account, URL and pair when a signed report changes. It deduplicates over the sender's bounded set of active reports. A lookup reads the selected aggregate, the viewer’s personal and current network moderator lists and their findings. It never scans the network's reports. Templates are compiled into prepared PQL with binary parameter values. See [the trust library](../rust/civility-trust/src/lib.rs) and [the client](../rust/civility-client-plugin/src/lib.rs).

## Gray-zone evidence

For public content use the same canonical URL as the Report action in the `item` field of `moderate`. The client allowlist includes Forum topics and posts, Wiki pages and comments, Tickets events, Dev Store listings and App Store reviews. Both the browser helper and the Rust plugin validate the source and route. For private messages keep using opaque local item IDs. Pass an empty author only when authorship is unavailable. The caller remains responsible for correct attribution.

On eligible incoming checks, the prepared `records` query takes no parameters. The plugin matches an author locally against a short-lived viewer-specific projection. The service skips all report and queue reads for this query. For a supported public item the plugin queries `counts` with the exact URL, adding the author when available. Authorized Contacts users can also query `opinions` for explicit shares on that subject. These requests reveal the public link and author to the query host. No private message body, item ID or contacts list is sent. The client consults Contacts locally per judge. Missing evidence leaves the normal checks in effect. [Policy and defaults](../README.md#borderline-messages)

The `defaults` selection returns the network moderator roster as a packed string vector. The `opinions` selection returns explicitly published judgments to signed-in viewers. Each row contains the judge, star rating (zero for none), shared finding count and a Boolean for whether the requested URL matches a finding. The current viewer and their personal and network moderators are excluded from that projection to avoid duplicate weighting. These viewer queries are separate from the four public client methods.

## Report a post

Use the shared Report button on marked content. A new app can supply the stable link as `item` in `open_report`. Civility checks the app host on the draft and asks the reporter to confirm general signed-in access. Normal UI approval is required. A draft ID is opaque and expires after 15 minutes. Only the decision returns to the app. Without a public item, use testimony or the off-chain guest form. Never copy a private message into a URL.

Community submissions now use signed edit 13 for shared network review plus available personal copies. Edit 4 retains personal-only routing for older clients. Withdrawing through either removes a pending network copy. Edit 6 keeps its separate safety audience. The new routing never imports prior reports. Only the current reporter, eligible recipients and the recovery paths described in the app can see their respective records through supported queries. The subject and reporter cannot review that report. The public plugin’s record and count methods expose aggregates only. Actions 11 and 12 explicitly publish a rating or a finding for use in contact judgments. Ordinary actions 3 and 7 create no public judgment entry. **This is query-level privacy.** Signed actions replicate their data, including report notes and the identity of the signer. Raw data inspection or small-count changes can reveal information. Keep sensitive information off chain. Operators can provide a separate private report service at `/report`.
