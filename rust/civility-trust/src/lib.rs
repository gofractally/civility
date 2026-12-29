//! The replicated service and the isolated demo use the same transition and
//! query code. Signed authority is supplied by the service, never by Edit.
use psio::{JsonText, PsszPack, PsszUnpack, ToPsszSchema};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
macro_rules! wire {($name:ident {$($key:ident:$t:ty),*})=>{
 #[derive(Clone,Debug,Default,PartialEq,Eq,PsszPack,PsszUnpack,ToPsszSchema,JsonText)]
 pub struct $name { $(pub $key:$t),* }
}}
wire!(Edit {
    kind: u8,
    account: String,
    value: u8,
    note: String,
    citation: String
});
wire!(Link {
    account: String,
    weight: u8,
    moderator: bool
});
wire!(Rating {
    account: String,
    stars: u8
});
// Service-populated attachment. Neither Edit nor a client draft carries it.
// The parent report already binds the author (subject) and exact post URL.
wire!(ChatEvidence {
    via: String,
    sent: u32,
    text: String,
    transaction: Vec<u8>,
    proof: Option<Vec<u8>>
});
// A session message has no public URL. Only the application that owns
// the session can attest its seat, author and exact message bytes.
wire!(LiveEvidence {
    app: String,
    context: String,
    text: String,
    proof: Vec<u8>
});
wire!(Report {
    author: String,
    subject: String,
    reason: u8,
    note: String,
    at: u32,
    safety: bool,
    citation: String,
    restricted: bool,
    chat: Option<ChatEvidence>,
    live: Option<LiveEvidence>
});
wire!(Recommendation {
    account: String,
    score: u8,
    voices: u32,
    findings: u32
});
wire!(ReportCounts {
    reports: u32,
    reporters: u32,
    testimony: u32,
    findings: u32
});
wire!(Opinion {
    judge: String,
    stars: u8,
    findings: u32,
    matched: bool
});
wire!(Finding {
    account: String,
    reason: u8,
    at: u32,
    citation: String
});
wire!(Panel{links:Vec<Link>,ratings:Vec<Rating>,sent:Vec<Report>,inbox:Vec<Report>,signals:Vec<Recommendation>,limited:bool,decisions:Vec<Finding>});
wire!(Links{links:Vec<Link>,ratings:Vec<Rating>,decisions:Vec<Finding>});
wire!(Reports{sent:Vec<Report>,inbox:Vec<Report>});
pub const FOLLOW: u8 = 1;
pub const APPOINT: u8 = 2;
pub const RATE: u8 = 3;
pub const REPORT: u8 = 4;
pub const DISMISS: u8 = 5;
pub const SAFETY: u8 = 6;
pub const CONFIRM: u8 = 7;
pub const RETRACT: u8 = 8;
pub const ESCALATE: u8 = 9;
pub const TESTIMONY: u8 = 10;
pub const SHARE_RATE: u8 = 11;
pub const SHARE_CONFIRM: u8 = 12;
pub const DEFAULT_REPORT: u8 = 13;
const MAX_JUDGES: usize = 32;
const TEAM: &str = "civility";
const MAX_NODES: usize = 64;
const MAX_LINKS: usize = 16;
const MAX_RATINGS: usize = 64;
const MAX_MODS: usize = 5;
pub trait Store {
    /// Synchronous lookup on this chain only. The offline demo cannot attest posts.
    fn chat_message(&self, _owner: &str, _room: &str, _id: u64) -> Option<(String, ChatEvidence)> {
        None
    }
    /// Return the registered author, exact verified message, and session
    /// identifier. The offline demo has no service that can verify a proof.
    fn explain_chat(&self, _proof: &[u8]) -> Option<(String, String, String)> {
        None
    }
    /// Current active block producers, supplied by the service on every request.
    fn producers(&self) -> Vec<String> {
        Vec::new()
    }
    fn load(&self, key: &str) -> Option<Vec<u8>>;
    fn put(&self, key: &str, data: &[u8]);
}
fn read<T: Default + psio::pssz::PsszPack<psio::Pssz> + psio::pssz::PsszUnpack<psio::Pssz>>(
    db: &dyn Store,
    k: &str,
) -> T {
    db.load(k)
        .map(|b| psio::from_pssz(&b).expect("invalid Civility record"))
        .unwrap_or_default()
}
// Consensus bounds the producer roster with a u8 count. Only an active
// producer's own appointments count. Nobody inherits this authority from
// a second hop, an ordinary follow, or an address book.
fn default_set(db: &dyn Store) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for producer in db.producers().into_iter().take(u8::MAX as usize) {
        if producer.is_empty() || producer.len() > 64 {
            continue;
        }
        names.insert(producer.clone());
        names.extend(
            links(db, &producer)
                .links
                .into_iter()
                .filter(|e| e.moderator)
                .map(|e| e.account),
        );
    }
    names
}

pub fn defaults(db: &dyn Store, viewer: &str) -> Vec<String> {
    if viewer.is_empty() {
        return vec![];
    }
    default_set(db).into_iter().collect()
}

fn moderators(own: &Links, mut defaults: BTreeSet<String>, viewer: &str) -> BTreeSet<String> {
    defaults.extend(
        own.links
            .iter()
            .filter(|e| e.moderator)
            .map(|e| e.account.clone()),
    );
    defaults.remove(viewer);
    defaults
}

fn links(db: &dyn Store, u: &str) -> Links {
    read(db, &format!("l/{u}"))
}
fn reports(db: &dyn Store, u: &str) -> Reports {
    read(db, &format!("r/{u}"))
}
fn put_reports(db: &dyn Store, u: &str, r: &Reports) {
    db.put(&format!("r/{u}"), &psio::to_pssz(r))
}
fn can_review(db: &dyn Store, me: &str, r: &Report) -> bool {
    if me == r.subject || me == r.author {
        return false;
    }
    let principal = if r.safety { TEAM } else { r.author.as_str() };
    (r.safety && me == TEAM)
        || links(db, principal)
            .links
            .iter()
            .any(|l| l.account == me && l.moderator)
}
fn safety_team(db: &dyn Store, author: &str, subject: &str) -> Vec<String> {
    let mut team = vec![TEAM.to_string()];
    team.extend(
        links(db, TEAM)
            .links
            .into_iter()
            .filter(|l| l.moderator)
            .map(|l| l.account),
    );
    team.retain(|u| u != author && u != subject);
    team
}
// Shared triage uses an indexed FIFO. Opening a case costs a constant number
// of lookups, including removal from the middle. Reuse released slots after
// erasing the case. No legacy personal or safety report seeds this queue.
wire!(Delivery { previous:u64, next:u64, entry:Report, restricted:Vec<String> });
wire!(Queue {
    first: u64,
    last: u64,
    sequence: u64,
    free: u64
});
const QUEUE: &str = "q/default";
const WINDOW: usize = 32;
const MAX_SUBJECT_PENDING: u32 = 128;
fn same_item(a: &Report, b: &Report) -> bool {
    a.author == b.author
        && a.subject == b.subject
        && a.citation == b.citation
        && a.safety == b.safety
}
fn position(author: &str, subject: &str, link: &str) -> String {
    format!(
        "q/i/{}/{}/{author}{subject}{link}",
        author.len(),
        subject.len()
    )
}
fn slot(id: u64) -> String {
    format!("q/s/{id}")
}
fn put_slot(db: &dyn Store, id: u64, row: &Delivery) {
    db.put(&slot(id), &psio::to_pssz(row));
}
fn close(db: &dyn Store, id: u64, row: &Delivery) {
    let mut queue: Queue = read(db, QUEUE);
    if row.previous == 0 {
        queue.first = row.next;
    } else {
        let mut previous: Delivery = read(db, &slot(row.previous));
        previous.next = row.next;
        put_slot(db, row.previous, &previous);
    }
    if row.next == 0 {
        queue.last = row.previous;
    } else {
        let mut next: Delivery = read(db, &slot(row.next));
        next.previous = row.previous;
        put_slot(db, row.next, &next);
    }
    put_slot(
        db,
        id,
        &Delivery {
            next: queue.free,
            ..Default::default()
        },
    );
    queue.free = id;
    db.put(QUEUE, &psio::to_pssz(&queue));
    let r = &row.entry;
    db.put(
        &position(&r.author, &r.subject, &r.citation),
        &psio::to_pssz(&0u64),
    );
    let key = format!("q/n/{}", r.subject);
    let count: u32 = read(db, &key);
    db.put(&key, &psio::to_pssz(&(count - 1)));
}
fn route_default(db: &dyn Store, entry: &Report, send: bool) -> Result<(), &'static str> {
    let key = position(&entry.author, &entry.subject, &entry.citation);
    let id: u64 = read(db, &key);
    if id != 0 {
        let mut row: Delivery = read(db, &slot(id));
        if send {
            row.entry = entry.clone();
            put_slot(db, id, &row);
        } else {
            close(db, id, &row);
        }
    } else if send {
        let subject = format!("q/n/{}", entry.subject);
        let count: u32 = read(db, &subject);
        if count >= MAX_SUBJECT_PENDING {
            return Err("This account has too many pending reviews. Use personal reporting or formal intake.");
        }
        let mut queue: Queue = read(db, QUEUE);
        let id = if queue.free == 0 {
            queue.sequence = queue
                .sequence
                .checked_add(1)
                .ok_or("Review slots exhausted.")?;
            queue.sequence
        } else {
            let id = queue.free;
            queue.free = read::<Delivery>(db, &slot(id)).next;
            id
        };
        if queue.last == 0 {
            queue.first = id;
        } else {
            let mut previous: Delivery = read(db, &slot(queue.last));
            previous.next = id;
            put_slot(db, queue.last, &previous);
        }
        put_slot(
            db,
            id,
            &Delivery {
                previous: queue.last,
                entry: entry.clone(),
                ..Default::default()
            },
        );
        queue.last = id;
        db.put(QUEUE, &psio::to_pssz(&queue));
        db.put(&key, &psio::to_pssz(&id));
        db.put(&subject, &psio::to_pssz(&(count + 1)));
    }
    Ok(())
}

fn merge_default_inbox(db: &dyn Store, me: &str, inbox: &mut Vec<Report>) {
    let mut id = read::<Queue>(db, QUEUE).first;
    let mut shown = 0;
    // At most 48 of my own submissions and MAX_SUBJECT_PENDING about
    // me may precede eligible cases. Finished cases leave this list.
    for _ in 0..WINDOW + 48 + MAX_SUBJECT_PENDING as usize {
        if id == 0 || shown == WINDOW {
            break;
        }
        let row: Delivery = read(db, &slot(id));
        id = row.next;
        let mut entry = row.entry;
        if me == entry.author || me == entry.subject || entry.safety {
            continue;
        }
        entry.restricted |= row.restricted.iter().any(|u| u == me);
        if let Some(copy) = inbox.iter_mut().find(|copy| same_item(copy, &entry)) {
            copy.restricted |= entry.restricted;
        } else {
            inbox.push(entry);
        }
        shown += 1;
    }
}

fn enqueue(
    db: &dyn Store,
    recipient: &str,
    entry: &Report,
    remove: bool,
) -> Result<(), &'static str> {
    let mut r = reports(db, recipient);
    // An update replaces only this reporter's submission for this exact
    // item in this queue. Keep a prior downgrade on a re-submission.
    let mut copy = entry.clone();
    if let Some(i) = r.inbox.iter().position(|row| same_item(row, entry)) {
        let previous = r.inbox.remove(i);
        // A personal escalation and a direct safety report can reach the
        // same queue independently. Do not overwrite a different proof.
        if previous.live != entry.live {
            return Err("A different message is already awaiting review here.");
        }
        copy.restricted |= previous.restricted;
    }
    if !remove {
        if r.inbox.len() >= 128
            || r.inbox
                .iter()
                .filter(|row| row.author == entry.author)
                .count()
                >= 24
        {
            return Err("Moderator inbox full. Use formal intake for urgent cases.");
        }
        r.inbox.insert(0, copy);
    }
    put_reports(db, recipient, &r);
    Ok(())
}
fn remove_inbox(db: &dyn Store, who: &str, sender: &str, subject: Option<&str>) {
    let mut r = reports(db, who);
    let n = r.inbox.len();
    r.inbox
        .retain(|e| e.safety || e.author != sender || subject.is_some_and(|x| x != e.subject));
    if n != r.inbox.len() {
        put_reports(db, who, &r);
    }
}
/// A link is a claim about accessibility, never proof. No fetching occurs in
/// the service. Require a direct HTTPS locator and an independent moderator's
/// explicit confirmation of that exact locator. The UI further limits links
/// to the local app domain and checks the broker-supplied sender on drafts.
pub fn valid_citation(link: &str) -> bool {
    if link.len() > 512
        || !link
            .bytes()
            .all(|b| b.is_ascii_graphic() && !b"\\<>\"\x27\x60".contains(&b))
    {
        return false;
    }
    let Some((host, route)) = link
        .strip_prefix("https://")
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    if host.len() > 253
        || !host.contains('.')
        || !host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
    {
        return false;
    }
    if route.starts_with('/') || !route.bytes().any(|b| b.is_ascii_alphanumeric()) {
        return false;
    }
    if route
        .split(['?', '#'])
        .next()
        .unwrap_or("")
        .split('/')
        .any(|p| matches!(p, "." | ".."))
    {
        return false;
    }
    for pair in route.split(['?', '&', '#']) {
        if let Some((key, _)) = pair.split_once('=') {
            if matches!(
                key.to_ascii_lowercase().as_str(),
                "token"
                    | "access_token"
                    | "password"
                    | "secret"
                    | "session"
                    | "signature"
                    | "auth"
                    | "key"
                    | "invite"
            ) {
                return false;
            }
        }
    }
    true
}
/// A direct public Chat item. Never interpret a private thread ID, secret,
/// arbitrary URL, or a truncated/rounded post number as public evidence.
pub fn chat_post(link: &str) -> Option<(&str, &str, u64)> {
    if !link.starts_with("https://chat.") || !valid_citation(link) {
        return None;
    }
    let (_, path) = link.strip_prefix("https://")?.split_once('/')?;
    chat_post_path(path)
}

/// Validate only a relative room permalink. The caller must independently
/// check the host when accepting a complete URL.
pub fn chat_post_path(path: &str) -> Option<(&str, &str, u64)> {
    let (owner, item) = path.strip_prefix("rooms/")?.split_once('/')?;
    let (room, id) = item.split_once("#post-")?;
    let slug = |v: &str| {
        !v.starts_with('-')
            && !v.ends_with('-')
            && !v.contains("--")
            && v.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    if !(1..=24).contains(&owner.len())
        || !slug(owner)
        || !(3..=32).contains(&room.len())
        || !room.as_bytes()[0].is_ascii_lowercase()
        || !slug(room)
        || id.starts_with('0')
        || !id.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    Some((owner, room, id.parse().ok()?))
}

// Materialized totals use only the sender's bounded sent list to calculate
// deltas. No report text, identity lists or unbounded submitter sets are
// collected for a lookup. The length prefix keeps compound keys unambiguous.
fn bucket(author: &str, link: &str) -> String {
    format!("c/{}/{author}{link}", author.len())
}

fn update_counts(db: &dyn Store, sent: &[Report], row: &Report, add: bool) {
    let subject = &row.subject;
    let link = &row.citation;
    // Called after removing the old submission in the selected queue.
    // A second queue for the same reporter and item does not add another vote.
    if sent
        .iter()
        .any(|r| r.subject == *subject && r.citation == *link)
    {
        return;
    }
    let delta = |n: u32| {
        if add {
            n.saturating_add(1)
        } else {
            n.saturating_sub(1)
        }
    };
    let by_author = bucket(subject, "");
    let mut a: ReportCounts = read(db, &by_author);
    if link.is_empty() {
        a.testimony = delta(a.testimony);
    } else {
        a.reports = delta(a.reports);
        if !sent
            .iter()
            .any(|r| r.subject == *subject && !r.citation.is_empty())
        {
            a.reporters = delta(a.reporters);
        }
        let item = bucket(subject, link);
        let mut t: ReportCounts = read(db, &item);
        t.reports = delta(t.reports);
        t.reporters = t.reports;
        db.put(&item, &psio::to_pssz(&t));
        let by_link = bucket("", link);
        let mut l: ReportCounts = read(db, &by_link);
        l.reports = delta(l.reports);
        if !sent.iter().any(|r| r.citation == *link) {
            l.reporters = delta(l.reporters);
        }
        db.put(&by_link, &psio::to_pssz(&l));
    }
    db.put(&by_author, &psio::to_pssz(&a));
}

pub fn counts(db: &dyn Store, viewer: &str, author: &str, link: &str) -> ReportCounts {
    if viewer.is_empty()
        || (author.is_empty() && link.is_empty())
        || author.len() > 64
        || (!link.is_empty() && !valid_citation(link))
    {
        return ReportCounts::default();
    }
    let mut result: ReportCounts = read(db, &bucket(author, link));
    // Findings are subjective. Use the viewer's current personal and default
    // moderators. Never scan the chain or enumerate raw reports here.
    let mut findings = BTreeSet::new();
    for judge in moderators(&links(db, viewer), default_set(db), viewer) {
        for d in links(db, &judge).decisions {
            if !d.citation.is_empty()
                && (author.is_empty() || d.account == author)
                && (link.is_empty() || d.citation == link)
            {
                findings.insert((d.account, d.citation));
            }
        }
    }
    result.findings = findings.len() as u32;
    result
}

// Only SHARE_RATE and SHARE_CONFIRM publish judgments. Do not derive the
// index from the trust graph, the queue, or any previous private decisions.
// The per-subject summary and the exact-item membership bucket each fit at
// most MAX_JUDGES signers, independent of the total number of submissions.
enum Sharing<'a> {
    Stars(u8),
    Decision(&'a str, bool),
}
fn update_shared(
    db: &dyn Store,
    judge: &str,
    subject: &str,
    change: Sharing<'_>,
) -> Result<(), &'static str> {
    let publish = matches!(change, Sharing::Stars(1..) | Sharing::Decision(_, true));
    if publish && (judge == subject || judge.len() > 64) {
        return Err("Choose another account.");
    }
    let key = format!("o/{subject}");
    let mut rows: Vec<Opinion> = read(db, &key);
    let index =
        match rows.binary_search_by(|row| row.judge.as_str().cmp(judge)) {
            Ok(i) => i,
            Err(_) if !publish => return Ok(()),
            // Never evict another signer's existing row. Updating or retracting
            // an existing entry remains possible when this subject is full.
            Err(_) if rows.len() >= MAX_JUDGES => return Err(
                "Sharing limit for this account reached. You can still record a private judgment.",
            ),
            Err(i) => {
                rows.insert(
                    i,
                    Opinion {
                        judge: judge.to_string(),
                        ..Default::default()
                    },
                );
                i
            }
        };
    let row = &mut rows[index];
    match change {
        Sharing::Stars(stars) => row.stars = stars,
        Sharing::Decision(url, share) => {
            let item = format!("f/{}/{subject}{url}", subject.len());
            let mut judges: Vec<String> = read(db, &item);
            match judges.binary_search_by(|j| j.as_str().cmp(judge)) {
                Ok(i) if !share => {
                    judges.remove(i);
                    row.findings -= 1;
                }
                Err(i) if share => {
                    judges.insert(i, judge.to_string());
                    row.findings += 1;
                }
                _ => return Ok(()),
            }
            db.put(&item, &psio::to_pssz(&judges));
        }
    }
    if row.stars == 0 && row.findings == 0 {
        rows.remove(index);
    }
    db.put(&key, &psio::to_pssz(&rows));
    Ok(())
}

/// Signed-in viewers may see only expressly shared judgments. A caller can
/// test a known URL, but cannot obtain the URLs or any underlying reports.
pub fn opinions(db: &dyn Store, viewer: &str, author: &str, link: &str) -> Vec<Opinion> {
    if viewer.is_empty()
        || author.is_empty()
        || author.len() > 64
        || (!link.is_empty() && !valid_citation(link))
    {
        return Vec::new();
    }
    let mut rows: Vec<Opinion> = read(db, &format!("o/{author}"));
    if !rows.is_empty() {
        let excluded = moderators(&links(db, viewer), default_set(db), viewer);
        rows.retain(|r| r.judge != viewer && !excluded.contains(&r.judge));
    }
    if !link.is_empty() && !rows.is_empty() {
        let judges: Vec<String> = read(db, &format!("f/{}/{author}{link}", author.len()));
        for row in &mut rows {
            row.matched = judges.binary_search(&row.judge).is_ok();
        }
    }
    rows
}

/// Decode a bounded preview only. This does not authenticate a sender or
/// even establish that the session exists. Only the service can attest it.
pub fn live_text(app: &str, proof: &[u8]) -> Option<String> {
    if app != "oply" || proof.is_empty() || proof.len() > 2048 {
        return None;
    }
    type VaultLine = ([u8; 4], [u8; 32], u8, u64, [u8; 16], String, Vec<u8>);
    if let Ok(line) = psio::from_pssz::<VaultLine>(proof) {
        if line.0 == *b"VK02" {
            if line.6.len() != 68 || line.3 == 0 || line.2 >= 4 || line.5.is_empty()
                || line.5.len() > 1080 || line.5.trim() != line.5 || psio::to_pssz(&line) != proof
            {
                return None;
            }
            return Some(line.5);
        }
    }
    // Older receipts used the seat key and do not carry a format tag.
    type TableProof = ([u8; 32], u8, [u8; 16], [u8; 64], String);
    let (_, _, _, _, text) = psio::from_pssz::<TableProof>(proof).ok()?;
    (!text.trim().is_empty() && text.len() <= 1536).then_some(text)
}

/// Submit an uncited session message with an application proof. A caller
/// cannot attach an arbitrary quote, author, session label or evidence URL.
pub fn live_report(
    db: &dyn Store,
    me: &str,
    e: Edit,
    app: String,
    proof: Vec<u8>,
    at: u32,
) -> Result<(), &'static str> {
    if !matches!(e.kind, REPORT | DEFAULT_REPORT | SAFETY) || e.value == 0 || !e.citation.is_empty()
    {
        return Err("Choose a report reason and leave the public link empty.");
    }
    apply_edit(db, me, e, at, Some((app, proof)))
}

pub fn change(db: &dyn Store, me: &str, e: Edit, at: u32) -> Result<(), &'static str> {
    apply_edit(db, me, e, at, None)
}

fn apply_edit(
    db: &dyn Store,
    me: &str,
    e: Edit,
    at: u32,
    attachment: Option<(String, Vec<u8>)>,
) -> Result<(), &'static str> {
    let Edit {
        kind,
        account,
        value,
        note,
        citation,
    } = e;
    if !citation.is_empty()
        && (!matches!(
            kind,
            REPORT
                | DEFAULT_REPORT
                | SAFETY
                | CONFIRM
                | SHARE_CONFIRM
                | DISMISS
                | ESCALATE
                | RETRACT
                | TESTIMONY
        ) || !valid_citation(&citation))
    {
        return Err("Use a permanent HTTPS link to a specific item without credentials.");
    }
    if me.is_empty() || account.is_empty() || account == me || account.len() > 64 || value > 5 {
        return Err("Choose another account and a valid value.");
    }
    if !matches!(
        kind,
        REPORT | DEFAULT_REPORT | SAFETY | DISMISS | CONFIRM | SHARE_CONFIRM | ESCALATE | TESTIMONY
    ) && !note.is_empty()
    {
        return Err("Only reports have notes.");
    }
    let mut graph = links(db, me);
    match kind {
        FOLLOW | APPOINT => {
            let mut edge = graph
                .links
                .iter()
                .find(|x| x.account == account)
                .cloned()
                .unwrap_or(Link {
                    account: account.clone(),
                    ..Default::default()
                });
            graph.links.retain(|x| x.account != account);
            if kind == FOLLOW {
                edge.weight = value;
            } else {
                if value > 1 {
                    return Err("Invalid appointment.");
                }
                if value == 1 && graph.links.iter().filter(|e| e.moderator).count() >= MAX_MODS {
                    return Err("Choose up to five moderators.");
                }
                if value == 0 && edge.moderator {
                    remove_inbox(db, &account, me, None);
                    if me == TEAM {
                        let mut r = reports(db, &account);
                        r.inbox.retain(|item| !item.safety);
                        put_reports(db, &account, &r);
                    }
                }
                edge.moderator = value == 1;
            }
            if edge.weight != 0 || edge.moderator {
                graph.links.push(edge);
            }
            if graph.links.len() > MAX_LINKS {
                return Err("Choose up to sixteen direct trust links.");
            }
            graph.links.sort_by(|a, b| a.account.cmp(&b.account));
        }
        RATE | SHARE_RATE => {
            graph.ratings.retain(|r| r.account != account);
            if value != 0 {
                graph.ratings.push(Rating {
                    account: account.clone(),
                    stars: value,
                });
            }
            if graph.ratings.len() > MAX_RATINGS {
                return Err("Remove a rating before adding another.");
            }
            update_shared(
                db,
                me,
                &account,
                Sharing::Stars(if kind == SHARE_RATE { value } else { 0 }),
            )?;
        }
        REPORT | DEFAULT_REPORT | SAFETY => {
            if note.len() > 512 || note.chars().any(|c| c.is_control() && c != '\n') {
                return Err("Use up to 512 UTF-8 bytes for the note.");
            }
            let mut own = reports(db, me);
            let safety = kind == SAFETY;
            let prior = own
                .sent
                .iter()
                .find(|r| r.subject == account && r.safety == safety && r.citation == citation);
            // Reports without a permalink have one slot per reporter, subject
            // and queue. Never silently overwrite another message or testimony.
            let live = if let Some((app, proof)) = attachment {
                let preview = live_text(&app, &proof).ok_or("Invalid game chat proof.")?;
                if let Some(previous) = prior {
                    if !previous
                        .live
                        .as_ref()
                        .is_some_and(|l| l.app == app && l.proof == proof)
                    {
                        return Err("Withdraw your earlier report without a link before reporting another message here.");
                    }
                }
                let (author, text, context) = db
                    .explain_chat(&proof)
                    .ok_or("Could not verify the signed game message.")?;
                if author != account {
                    return Err("The reported account did not author this game message.");
                }
                if text != preview || context.trim().is_empty() || context.len() > 128 {
                    return Err("The verified game message or session did not match.");
                }
                Some(LiveEvidence {
                    app,
                    context,
                    text,
                    proof,
                })
            } else {
                // The reporter can edit the note or withdraw after a session
                // ends. Never re-derive the quote from an editable note.
                prior.and_then(|r| r.live.clone())
            };
            // Snapshot the record from the trusted service, never a caller's
            // quotation. An existing snapshot survives edits after room expiry.
            // Withdrawing a report must never depend on Chat being available.
            let chat = if value != 0 && citation.starts_with("https://chat.") {
                let (owner, room, id) = chat_post(&citation).ok_or("Choose a public Chat post.")?;
                let existing = prior.and_then(|r| r.chat.clone());
                Some(if let Some(saved) = existing {
                    saved
                } else {
                    let (author, message) = db.chat_message(owner, room, id).ok_or(
                        "The public Chat post is no longer available. No report was sent.",
                    )?;
                    if author != account {
                        return Err("The reported account did not author this Chat post.");
                    }
                    message
                })
            } else {
                None
            };
            let previous_count = own.sent.len();
            own.sent
                .retain(|r| r.subject != account || r.safety != safety || r.citation != citation);
            let existed = previous_count != own.sent.len();
            if !existed && value == 0 {
                return Err("The report to withdraw was not found.");
            }
            let recipients = if safety {
                safety_team(db, me, &account)
            } else {
                graph
                    .links
                    .iter()
                    .filter(|x| x.moderator && x.account != account)
                    .map(|x| x.account.clone())
                    .collect()
            };
            let shared = kind == DEFAULT_REPORT && value != 0;
            let has_defaults = shared && default_set(db).iter().any(|u| u != me && *u != account);
            if value != 0 && recipients.is_empty() && !has_defaults {
                return Err("Appoint a moderator other than the subject before reporting.");
            }
            if value != 0 && own.sent.len() >= 48 {
                return Err("Withdraw an old report first.");
            }
            let entry = Report {
                author: me.into(),
                subject: account.clone(),
                reason: value,
                note,
                at,
                safety,
                citation,
                restricted: false,
                chat,
                live,
            };
            // A private replacement or withdrawal removes the old shared
            // copy. A full personal inbox cannot suppress default delivery.
            if shared && has_defaults {
                route_default(db, &entry, true)?;
            }
            for recipient in recipients {
                if let Err(err) = enqueue(db, &recipient, &entry, value == 0) {
                    if !has_defaults {
                        return Err(err);
                    }
                }
            }
            if !safety && !(shared && has_defaults) {
                route_default(db, &entry, shared)?;
            }
            if existed != (value != 0) {
                update_counts(db, &own.sent, &entry, value != 0);
            }
            if value != 0 {
                own.sent.insert(0, entry.clone());
            }
            put_reports(db, me, &own);
            return Ok(());
        }
        DISMISS | CONFIRM | SHARE_CONFIRM | ESCALATE | TESTIMONY => {
            if value > 1 {
                return Err("Unknown queue.");
            }
            // account is the submitting account. note identifies the subject.
            if note.is_empty() || note.len() > 64 {
                return Err("Report unavailable.");
            }
            let mut inbox = reports(db, me);
            let matches = |r: &Report| {
                r.author == account
                    && r.subject == note
                    && r.safety == (value == 1)
                    && r.citation == citation
            };
            let index = inbox
                .inbox
                .iter()
                .position(|r| matches(r) && can_review(db, me, r));
            let mut personal = index.map(|i| inbox.inbox.remove(i));
            let mut save = None;
            // Only a currently authorized default reviewer can act for
            // the shared queue. Otherwise a personal decision stays personal.
            if value == 0 && me != account && me != note && default_set(db).contains(me) {
                let id: u64 = read(db, &position(&account, &note, &citation));
                if id != 0 {
                    let row: Delivery = read(db, &slot(id));
                    if matches(&row.entry) {
                        personal.get_or_insert_with(|| row.entry.clone()).restricted |=
                            row.restricted.iter().any(|u| u == me);
                        save = Some((id, row));
                    }
                }
            }
            let mut entry = personal.ok_or("Report unavailable.")?;
            if kind == TESTIMONY {
                if entry.citation.is_empty() || entry.restricted {
                    return Err("Already testimony.");
                }
                entry.restricted = true;
                if let Some(index) = index {
                    inbox.inbox.insert(index, entry);
                }
            } else if matches!(kind, CONFIRM | SHARE_CONFIRM) {
                if citation.is_empty() || entry.restricted || citation != entry.citation {
                    return Err("Confirm the exact accessible evidence link. Testimony cannot create a finding.");
                }
                graph
                    .decisions
                    .retain(|d| d.account != entry.subject || d.citation != citation);
                if graph.decisions.len() >= 64 {
                    return Err("Retract an obsolete decision first.");
                }
                update_shared(
                    db,
                    me,
                    &entry.subject,
                    Sharing::Decision(&citation, kind == SHARE_CONFIRM),
                )?;
                graph.decisions.insert(
                    0,
                    Finding {
                        account: entry.subject,
                        reason: entry.reason,
                        citation,
                        at,
                    },
                );
            } else if kind == ESCALATE {
                if entry.safety {
                    return Err("Already escalated.");
                }
                entry.safety = true;
                let team = safety_team(db, &account, &note);
                if !team.iter().any(|u| u != me) {
                    return Err("Use the formal reporting route.");
                }
                for u in team {
                    if u != me {
                        enqueue(db, &u, &entry, false)?;
                    }
                }
            }
            if let Some((id, mut row)) = save {
                if kind == TESTIMONY {
                    if row.restricted.len() >= (MAX_MODS + 1) * u8::MAX as usize {
                        let active = default_set(db);
                        row.restricted.retain(|m| active.contains(m));
                    }
                    row.restricted.push(me.to_string());
                    put_slot(db, id, &row);
                } else {
                    close(db, id, &row);
                }
            }
            if index.is_some() {
                put_reports(db, me, &inbox);
            }
        }
        RETRACT => {
            if citation.is_empty() {
                return Err("Choose the specific finding to retract.");
            }
            graph
                .decisions
                .retain(|d| d.account != account || d.citation != citation);
            update_shared(db, me, &account, Sharing::Decision(&citation, false))?;
        }
        _ => return Err("Unknown Civility action."),
    }
    db.put(&format!("l/{me}"), &psio::to_pssz(&graph));
    Ok(())
}

// A Personalized PageRank vector is computed anew for this viewer. Restart at
// that account with probability 0.35. Dangling mass returns there too. Reports
// never enter this computation. Fixed point, deterministic bounded traversal.
pub fn panel(db: &dyn Store, me: &str) -> Panel {
    projection(db, me, true)
}

fn projection(db: &dyn Store, me: &str, with_reports: bool) -> Panel {
    if me.is_empty() {
        return Panel::default();
    }
    let own = links(db, me);
    let defaults = default_set(db);
    // Background reputation checks never open a report table or queue.
    let Reports { sent, mut inbox } = if with_reports {
        reports(db, me)
    } else {
        Reports::default()
    };
    if with_reports {
        // Recheck the current permission even for an already queued item.
        inbox.retain(|r| can_review(db, me, r));
        if defaults.contains(me) {
            merge_default_inbox(db, me, &mut inbox);
        }
    }
    let reviewers = moderators(&own, defaults, me);
    // Build only virtual edges for active defaults. The user's stored
    // follows and appointments, and thus their permissions, stay unchanged.
    let mut root = own.clone();
    for judge in &reviewers {
        if let Some(edge) = root.links.iter_mut().find(|e| &e.account == judge) {
            edge.moderator = true;
        } else {
            root.links.push(Link {
                account: judge.clone(),
                moderator: true,
                weight: 9,
            });
        }
    }
    let limit = MAX_NODES.max(root.links.len() + 1);
    let mut seen = BTreeSet::from([me.to_string()]);
    let mut todo = VecDeque::from([me.to_string()]);
    let mut nodes = BTreeMap::new();
    let mut limited = false;
    while let Some(u) = todo.pop_front() {
        let row = if u == me { root.clone() } else { links(db, &u) };
        for l in &row.links {
            if seen.contains(&l.account) {
                continue;
            }
            if seen.len() >= limit {
                limited = true;
                continue;
            }
            seen.insert(l.account.clone());
            todo.push_back(l.account.clone());
        }
        nodes.insert(u, row);
    }
    let strength = |edge: &Link| {
        if edge.moderator {
            9
        } else {
            u64::from(edge.weight.max(1))
        }
    };
    const MASS: u64 = 1_000_000_000;
    let mut weight = BTreeMap::from([(me.to_string(), MASS)]);
    for _ in 0..32 {
        let mut next = BTreeMap::new();
        let mut sent = 0;
        for (name, n) in &nodes {
            let total: u64 = n.links.iter().map(strength).sum();
            for l in &n.links {
                if !nodes.contains_key(&l.account) {
                    continue;
                }
                let give =
                    weight.get(name).copied().unwrap_or(0) * 65 * strength(l) / (100 * total);
                *next.entry(l.account.clone()).or_default() += give;
                sent += give;
            }
        }
        *next.entry(me.to_string()).or_default() += MASS - sent;
        weight = next;
    }
    // Only ratings from reachable accounts contribute. No rating by its own
    // subject, reporter list, global average, public trust graph or raw vote log.
    let mut opinions = BTreeMap::<String, (u64, u64, u32, u32)>::new();
    // Multiple moderators can review the same item. One item is still
    // only one finding for a given subject in the viewer's projection.
    let mut confirmed = BTreeSet::new();
    for (name, node) in nodes {
        let power = weight.get(&name).copied().unwrap_or(0);
        if name == me || power == 0 {
            continue;
        }
        if reviewers.contains(&name) {
            for d in node.decisions {
                if d.account != name
                    && !d.citation.is_empty()
                    && confirmed.insert((d.account.clone(), d.citation))
                {
                    opinions.entry(d.account).or_default().3 += 1;
                }
            }
        }
        for r in node.ratings {
            if r.account == me || r.account == name {
                continue;
            }
            let t = opinions.entry(r.account).or_default();
            t.0 += power * (r.stars.saturating_sub(1) as u64) * 25;
            t.1 += power;
            t.2 += 1;
        }
    }
    // Small neutral prior limits the influence of remote, low-weight opinions.
    let mut signals: Vec<_> = opinions
        .into_iter()
        .map(
            |(account, (total, weight, voices, findings))| Recommendation {
                findings,
                account,
                score: ((total + 50 * (MASS / 50)) / (weight + MASS / 50)) as u8,
                voices,
            },
        )
        .collect();
    signals.sort_by(|a, b| b.voices.cmp(&a.voices).then(a.account.cmp(&b.account)));
    if signals.len() > 256 {
        signals.truncate(256);
        limited = true;
    }
    Panel {
        decisions: own.decisions,
        links: own.links,
        ratings: own.ratings,
        sent,
        inbox,
        signals,
        limited,
    }
}

// One viewer-scoped PQL selection, always PSSZ. No viewer name in the query.
// Prepared from Query below, pinned by compile_panel. Only parameter values
// change for each lookup, so no query parser is needed in the client.
pub const COUNT_SIGNATURE: u64 = 17973438214661648670;
pub const COUNT_PQL: &[u8] = &[
    112, 1, 0, 2, 3, 0, 0, 0, 2, 32, 0, 3, 1, 135, 1, 0, 0, 0, 1, 0, 0, 0,
];
pub fn counts_request(author: &String, link: &String) -> Result<Vec<u8>, &'static str> {
    use psio::graphql::prepared::{request, Values};
    let mut params = Values::new(2);
    params.value(author);
    params.value(link);
    Ok(request(COUNT_SIGNATURE, COUNT_PQL, &params.finish()?))
}

pub const OPINIONS_SIGNATURE: u64 = 9412320934006593043;
pub const OPINIONS_PQL: &[u8] = &[
    112, 1, 0, 2, 3, 0, 0, 0, 3, 32, 0, 3, 1, 135, 1, 0, 0, 0, 1, 0, 0, 0,
];
pub fn opinions_request(author: &String, link: &String) -> Result<Vec<u8>, &'static str> {
    use psio::graphql::prepared::{request, Values};
    let mut params = Values::new(2);
    params.value(author);
    params.value(link);
    Ok(request(OPINIONS_SIGNATURE, OPINIONS_PQL, &params.finish()?))
}

pub fn defaults_request() -> Vec<u8> {
    vec![
        108, 219, 172, 30, 211, 80, 54, 162, 112, 1, 0, 0, 1, 0, 0, 0, 4, 0,
    ]
}

pub struct Query<'a> {
    pub db: &'a dyn Store,
    pub user: &'a str,
}
#[psio::graphql_object]
impl Query<'_> {
    fn records(&self) -> Vec<u8> {
        let p = projection(self.db, self.user, false);
        psio::to_pssz(&(p.signals, p.limited))
    }
    fn panel(&self) -> Vec<u8> {
        psio::to_pssz(&panel(self.db, self.user))
    }
    fn counts(&self, author: String, link: String) -> Vec<u8> {
        psio::to_pssz(&counts(self.db, self.user, &author, &link))
    }
    fn opinions(&self, author: String, link: String) -> Vec<u8> {
        psio::to_pssz(&opinions(self.db, self.user, &author, &link))
    }
    fn defaults(&self) -> Vec<u8> {
        psio::to_pssz(&defaults(self.db, self.user))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    #[derive(Default)]
    struct Db(RefCell<BTreeMap<String, Vec<u8>>>);
    impl Store for Db {
        fn producers(&self) -> Vec<String> {
            read(self, "test/roster")
        }
        fn chat_message(&self, owner: &str, room: &str, id: u64) -> Option<(String, ChatEvidence)> {
            read(self, &format!("test/post/{owner}/{room}/{id}"))
        }
        fn explain_chat(&self, proof: &[u8]) -> Option<(String, String, String)> {
            let expected: Vec<u8> = read(self, "test/proof");
            if proof != expected {
                return None;
            }
            read(self, "test/explanation")
        }
        fn load(&self, k: &str) -> Option<Vec<u8>> {
            self.0.borrow().get(k).cloned()
        }
        fn put(&self, k: &str, v: &[u8]) {
            self.0.borrow_mut().insert(k.into(), v.to_vec());
        }
    }
    fn apply(db: &Db, a: &str, k: u8, b: &str, v: u8) -> Result<(), &'static str> {
        change(
            db,
            a,
            Edit {
                kind: k,
                account: b.into(),
                value: v,
                note: String::new(),
                citation: String::new(),
            },
            115,
        )
    }
    #[test]
    fn permissions() {
        let db = Db::default();
        assert!(apply(&db, "a", REPORT, "b", 1).is_err());
        apply(&db, "a", APPOINT, "mod", 1).unwrap();
        apply(&db, "a", APPOINT, "b", 1).unwrap();
        apply(&db, "a", REPORT, "b", 2).unwrap();
        assert_eq!(panel(&db, "mod").inbox[0].subject, "b");
        for who in ["b", "x", ""] {
            assert_eq!(panel(&db, who), Panel::default());
        }
        apply(&db, "a", APPOINT, "new", 1).unwrap();
        assert!(panel(&db, "new").inbox.is_empty());
        apply(&db, "a", APPOINT, "mod", 0).unwrap();
        assert!(panel(&db, "mod").inbox.is_empty());
        apply(&db, "a", APPOINT, "mod", 1).unwrap();
        assert!(panel(&db, "mod").inbox.is_empty());
        apply(&db, "a", REPORT, "b", 3).unwrap();
        apply(&db, "a", REPORT, "b", 0).unwrap();
        assert!(panel(&db, "mod").inbox.is_empty());
    }
    #[test]
    fn personal_not_global() {
        let db = Db::default();
        for (who, k, whom, x) in [
            ("m", RATE, "target", 1),
            ("n", RATE, "target", 5),
            ("a", FOLLOW, "m", 4),
            ("b", FOLLOW, "n", 2),
            ("c", FOLLOW, "a", 5),
            ("m", FOLLOW, "c", 1),
        ] {
            apply(&db, who, k, whom, x).unwrap();
        }
        assert!(panel(&db, "a").signals[0].score < 50);
        assert!(panel(&db, "b").signals[0].score > 50);
        assert!(panel(&db, "c").signals[0].score < 50);
        assert!(panel(&db, "outsider").signals.is_empty());
        assert!(apply(&db, "a", RATE, "a", 4).is_err());
        apply(&db, "a", FOLLOW, "m", 0).unwrap();
        assert!(panel(&db, "a").signals.is_empty());
    }
    const LOCATOR: &str = "https://wiki.example.org/page/123#v2";
    #[test]
    fn citation_policy() {
        for url in [
            LOCATOR,
            "https://profiles.example.com/#alice",
            "https://forum.example.org/?post=123",
        ] {
            assert!(valid_citation(url));
        }
        for url in [
            "https://wiki.example/",
            "https://wiki.example/#",
            "http://wiki.example/page",
            "https://someone@wiki.example/1",
            "https://wiki.example/../",
            "https://wiki.example/1?token=foo",
            "https://wiki.example//example.net/",
            "https://wiki.example/2\n3",
            "file:///tmp/path",
        ] {
            assert!(!valid_citation(url), "{url}");
        }
        let db = Db::default();
        let submit = |kind, sender: &str, account: &str, note: &str, citation: &str| {
            change(
                &db,
                sender,
                Edit {
                    kind,
                    account: account.into(),
                    value: if kind == REPORT { 1 } else { 0 },
                    note: note.into(),
                    citation: citation.into(),
                },
                81,
            )
        };
        apply(&db, "a", APPOINT, "m", 1).unwrap();
        assert!(submit(REPORT, "a", "b", "activity", "https://wiki.example/").is_err());
        submit(REPORT, "a", "b", "activity", LOCATOR).unwrap();
        assert!(submit(
            CONFIRM,
            "m",
            "a",
            "b",
            "https://wiki.example.org/page/other"
        )
        .is_err());
        submit(TESTIMONY, "m", "a", "b", LOCATOR).unwrap();
        assert!(panel(&db, "m").inbox[0].restricted);
        assert!(submit(CONFIRM, "m", "a", "b", LOCATOR).is_err());
        assert!(panel(&db, "a").signals.is_empty());
    }
    #[test]
    fn visibility_levels() {
        let db = Db::default();
        let decide = |sender: &str, kind: u8, queue: u8| {
            change(
                &db,
                sender,
                Edit {
                    account: "alice".into(),
                    note: "bob".into(),
                    citation: if kind == CONFIRM {
                        LOCATOR.into()
                    } else {
                        String::new()
                    },
                    value: queue,
                    kind,
                },
                101,
            )
        };
        apply(&db, "alice", APPOINT, "mod", 1).unwrap();
        apply(&db, "alice", REPORT, "bob", 1).unwrap();
        assert!(decide("unrelated", CONFIRM, 0).is_err());
        assert!(panel(&db, "alice").signals.is_empty());
        decide("mod", ESCALATE, 0).unwrap();
        assert_eq!(panel(&db, TEAM).inbox.len(), 1);
        assert!(panel(&db, "bob").inbox.is_empty());
        apply(&db, "alice", REPORT, "bob", 3).unwrap();
        assert!(decide("mod", CONFIRM, 0).is_err());
        change(
            &db,
            "alice",
            Edit {
                kind: REPORT,
                account: "bob".into(),
                value: 3,
                note: "A comment".into(),
                citation: LOCATOR.into(),
            },
            111,
        )
        .unwrap();
        decide("mod", CONFIRM, 0).unwrap();
        assert_eq!(panel(&db, "alice").signals[0].findings, 1);
        assert_eq!(panel(&db, "mod").decisions[0].citation, LOCATOR);
        assert!(panel(&db, "unrelated").signals.is_empty());
        change(
            &db,
            "mod",
            Edit {
                kind: RETRACT,
                account: "bob".into(),
                citation: LOCATOR.into(),
                ..Default::default()
            },
            120,
        )
        .unwrap();
        assert!(panel(&db, "alice").signals.is_empty());
        apply(&db, "guest1", SAFETY, "bob", 4).unwrap();
        assert_eq!(panel(&db, TEAM).inbox.len(), 2);
    }
    #[test]
    fn separate_items_and_unique_findings() {
        let db = Db::default();
        let second = "https://wiki.example.org/page/124";
        let send = |who: &str, kind: u8, account: &str, note: &str, link: &str, value: u8| {
            change(
                &db,
                who,
                Edit {
                    kind,
                    account: account.into(),
                    value,
                    note: note.into(),
                    citation: link.into(),
                },
                101,
            )
            .unwrap()
        };
        for reporter in ["a", "b"] {
            for reviewer in ["m", "n"] {
                apply(&db, reporter, APPOINT, reviewer, 1).unwrap();
            }
            for link in [LOCATOR, second, LOCATOR] {
                send(reporter, REPORT, "x", "description", link, 2);
            }
            assert_eq!(panel(&db, reporter).sent.len(), 2);
        }
        assert_eq!(panel(&db, "m").inbox.len(), 4);
        let check = |who: &str, author: &str, link: &str, r: u32, p: u32, t: u32, f: u32| {
            assert_eq!(
                counts(&db, who, author, link),
                ReportCounts {
                    reports: r,
                    reporters: p,
                    testimony: t,
                    findings: f
                }
            );
        };
        check("outsider", "x", "", 4, 2, 0, 0);
        check("outsider", "", LOCATOR, 2, 2, 0, 0);
        check("", "x", LOCATOR, 0, 0, 0, 0);
        check("a", "", "", 0, 0, 0, 0);
        send("a", SAFETY, "x", "also safety", LOCATOR, 2);
        check("a", "x", LOCATOR, 2, 2, 0, 0);
        send("a", SAFETY, "x", "", LOCATOR, 0);
        send("b", SAFETY, "x", "raw", "", 1);
        check("a", "x", "", 4, 2, 1, 0);
        check("a", "", LOCATOR, 2, 2, 0, 0);
        send("b", SAFETY, "x", "", "", 0);
        send("a", REPORT, "x", "", second, 0);
        assert_eq!(panel(&db, "m").inbox.len(), 3);
        check("b", "x", second, 1, 1, 0, 0);
        check("b", "x", "", 3, 2, 0, 0);
        for reviewer in ["m", "n"] {
            for reporter in ["a", "b"] {
                send(reviewer, CONFIRM, reporter, "x", LOCATOR, 0);
            }
            assert_eq!(panel(&db, reviewer).decisions.len(), 1);
        }
        assert_eq!(panel(&db, "a").signals[0].findings, 1);
        send("m", CONFIRM, "b", "x", second, 0);
        assert_eq!(panel(&db, "a").signals[0].findings, 2);
        check("a", "x", "", 3, 2, 0, 2);
        check("a", "", LOCATOR, 2, 2, 0, 1);
        check("outsider", "x", LOCATOR, 2, 2, 0, 0);
        send("m", RETRACT, "x", "", second, 0);
        send("a", REPORT, "x", "", LOCATOR, 0);
        check("a", "x", "", 2, 1, 0, 1);
        assert_eq!(panel(&db, "a").signals[0].findings, 1);
        assert_eq!(panel(&db, "m").decisions[0].citation, LOCATOR);
    }
    fn query_opinions(db: &Db, viewer: &str, author: &str, link: &str) -> Vec<Opinion> {
        use psio::graphql::{prepared, service, Limits};
        #[derive(PsszPack, PsszUnpack, ToPsszSchema)]
        struct Response {
            opinions: Vec<u8>,
        }
        let q = opinions_request(&author.to_string(), &link.to_string()).unwrap();
        let answer = service::answer(&Query { db, user: viewer }, &q, &Limits::default());
        let prepared::Answer::Data {
            data: Some(response),
            errors,
        } = prepared::read::<Response>(&answer).unwrap()
        else {
            panic!("Prepared opinion lookup failed")
        };
        assert!(errors.is_empty());
        for text in ["reporter", "private-note", "https://"] {
            assert!(!answer
                .windows(text.len())
                .any(|bytes| bytes == text.as_bytes()));
        }
        psio::from_pssz(&response.opinions).unwrap()
    }

    fn edit_item(
        db: &Db,
        signer: &str,
        kind: u8,
        account: &str,
        note: &str,
        link: &str,
        value: u8,
    ) -> Result<(), &'static str> {
        change(
            db,
            signer,
            Edit {
                kind,
                account: account.into(),
                note: note.into(),
                citation: link.into(),
                value,
            },
            130,
        )
    }

    #[test]
    fn authenticated_report_binds_one_public_post() {
        let db = Db::default();
        let url = "https://chat.example.test/rooms/oply/lobby#post-9007199254740993";
        for bad in [
            "rooms/oply/lobby#post-00",
            "rooms/oply/lobby#post-1?x",
            "rooms/oply/dm#post-2",
            "rooms/-app/lobby#post-3",
            "rooms/oply/ab--cd#post-3",
            "messages/42",
            "rooms/oply/lobby#post-18446744073709551616",
        ] {
            assert!(chat_post(&format!("https://chat.example.test/{bad}")).is_none());
        }
        let key = "test/post/oply/lobby/9007199254740993";
        let quote = ChatEvidence {
            via: "courier".into(),
            sent: 42,
            text: "Exact signed text".into(),
            transaction: vec![3; 32],
            proof: Some(psio::to_pssz(&(12u64, vec![2u8; 97]))),
        };
        let submit = |who, url, reason| {
            edit_item(
                &db,
                "reader",
                DEFAULT_REPORT,
                who,
                "a different note",
                url,
                reason,
            )
        };
        apply(&db, "reader", APPOINT, "mod", 1).unwrap();
        roster(&db, &["producer"]);
        assert!(submit("alice", url, 2).is_err());
        db.put(
            key,
            &psio::to_pssz(&Some(("alice".to_string(), quote.clone()))),
        );
        assert!(submit("eve", url, 2).is_err());
        assert!(submit("alice", "https://chat.example.test/dm/42", 2).is_err());
        assert!(panel(&db, "mod").inbox.is_empty());
        submit("alice", url, 3).unwrap();
        db.put(key, &psio::to_pssz(&None::<(String, ChatEvidence)>));
        submit("alice", url, 4).unwrap();
        for reviewer in ["mod", "producer"] {
            let view = panel(&db, reviewer);
            assert_eq!(view.inbox.len(), 1);
            assert_eq!(view.inbox[0].chat.as_ref(), Some(&quote));
            assert_eq!(view.inbox[0].note, "a different note");
        }
        assert!(panel(&db, "alice").inbox.is_empty());
        assert!(panel(&db, "other").inbox.is_empty());
        assert_eq!(counts(&db, "other", "alice", url).reports, 1);
        assert_eq!(counts(&db, "other", "alice", url).findings, 0);
        edit_item(&db, "mod", ESCALATE, "reader", "alice", url, 0).unwrap();
        assert_eq!(panel(&db, TEAM).inbox[0].chat.as_ref(), Some(&quote));
        submit("alice", url, 0).unwrap();
        assert!(panel(&db, "reader").sent.is_empty());
        assert!(submit("alice", url, 1).is_err());
    }
    fn game_proof(text: &str) -> Vec<u8> {
        psio::to_pssz(&([1u8; 32], 2u8, [3u8; 16], [4u8; 64], text.to_owned()))
    }
    fn explain(db: &Db, proof: &[u8], author: &str, text: &str, context: &str) {
        db.put("test/proof", &psio::to_pssz(&proof.to_vec()));
        db.put(
            "test/explanation",
            &psio::to_pssz(&Some((
                author.to_string(),
                text.to_string(),
                context.to_string(),
            ))),
        );
    }
    fn game_edit() -> Edit {
        Edit {
            account: "alice".into(),
            kind: DEFAULT_REPORT,
            value: 2,
            note: "Reporter's own words".into(),
            ..Default::default()
        }
    }

    #[test]
    fn preview_vault_table_statement() {
        let mut line = (*b"VK02", [1u8; 32], 1u8, 2u64, [3u8; 16], "Hello".to_owned(), vec![9u8; 68]);
        let data = psio::to_pssz(&line);
        assert_eq!(live_text("oply", &data).as_deref(), Some("Hello"));
        assert!(live_text("other", &data).is_none());
        line.6.pop();
        assert!(live_text("oply", &psio::to_pssz(&line)).is_none());
        assert!(live_report(&Db::default(), "reader", game_edit(), "oply".into(), data, 119).is_err());
    }

    #[test]
    fn signed_session_report_is_bound_to_one_author_message_and_app() {
        let db = Db::default();
        roster(&db, &["producer"]);
        let text = "Exact signed game text";
        let proof = game_proof(text);
        let submit = |edit: Edit, app: &str, bytes: &[u8]| {
            live_report(&db, "reader", edit, app.into(), bytes.to_vec(), 119)
        };
        assert_eq!(live_text("oply", &proof).as_deref(), Some(text));
        // A decodable preview is insufficient. The service must verify it.
        assert!(submit(game_edit(), "oply", &proof).is_err());
        for (author, approved, context) in [
            ("eve", text, "table"),
            ("alice", "different", "table"),
            ("alice", text, ""),
            ("alice", text, &"x".repeat(129)),
        ] {
            explain(&db, &proof, author, approved, context);
            assert!(submit(game_edit(), "oply", &proof).is_err());
        }
        explain(&db, &proof, "alice", text, "session");
        assert!(submit(game_edit(), "other", &proof).is_err());
        for bad in [
            vec![],
            vec![1; 2049],
            game_proof(" "),
            game_proof(&"é".repeat(769)),
        ] {
            assert!(live_text("oply", &bad).is_none());
            assert!(submit(game_edit(), "oply", &bad).is_err());
        }
        let mut altered = proof.clone();
        altered[60] ^= 1;
        assert!(submit(game_edit(), "oply", &altered).is_err());
        for bad in [
            Edit {
                citation: LOCATOR.into(),
                ..game_edit()
            },
            Edit {
                kind: RATE,
                ..game_edit()
            },
            Edit {
                value: 0,
                ..game_edit()
            },
            Edit {
                value: 6,
                ..game_edit()
            },
        ] {
            assert!(submit(bad, "oply", &proof).is_err());
        }
        assert!(panel(&db, "producer").inbox.is_empty());
        assert!(panel(&db, "reader").sent.is_empty());
        submit(game_edit(), "oply", &proof).unwrap();
        let entry = panel(&db, "reader").sent.remove(0);
        assert_eq!(
            entry.live,
            Some(LiveEvidence {
                app: "oply".into(),
                context: "session".into(),
                text: text.into(),
                proof: proof.clone()
            })
        );
        assert!(entry.citation.is_empty() && entry.chat.is_none());
        assert_eq!(entry.note, game_edit().note);
        assert_eq!(panel(&db, "producer").inbox, vec![entry.clone()]);
        for viewer in ["", "alice", "other"] {
            assert!(panel(&db, viewer).inbox.is_empty());
        }
        assert_eq!(
            counts(&db, "other", "alice", ""),
            ReportCounts {
                testimony: 1,
                ..Default::default()
            }
        );
        assert!(edit_item(&db, "producer", CONFIRM, "reader", "alice", "", 0).is_err());
        let other = game_proof("second signed message");
        explain(&db, &other, "alice", "second signed message", "session");
        assert!(submit(game_edit(), "oply", &other).is_err());
        assert_eq!(panel(&db, "reader").sent, vec![entry]);
    }

    #[test]
    fn signed_session_edits_and_withdrawal_do_not_depend_on_a_live_table() {
        let db = Db::default();
        apply(&db, "reader", APPOINT, "mod", 1).unwrap();
        let proof = game_proof("original");
        explain(&db, &proof, "alice", "original", "table");
        let submit = |kind| {
            live_report(
                &db,
                "reader",
                Edit {
                    kind,
                    ..game_edit()
                },
                "oply".into(),
                proof.clone(),
                101,
            )
        };
        apply(&db, "reader", REPORT, "alice", 1).unwrap();
        assert!(submit(REPORT).is_err());
        assert!(panel(&db, "mod").inbox[0].live.is_none());
        apply(&db, "reader", REPORT, "alice", 0).unwrap();
        submit(REPORT).unwrap();
        apply(&db, "reader", SAFETY, "alice", 2).unwrap();
        assert!(edit_item(&db, "mod", ESCALATE, "reader", "alice", "", 0).is_err());
        assert!(panel(&db, TEAM).inbox[0].live.is_none());
        assert!(panel(&db, "mod").inbox[0].live.is_some());
        apply(&db, "reader", SAFETY, "alice", 0).unwrap();
        submit(SAFETY).unwrap();
        assert_eq!(counts(&db, "other", "alice", "").testimony, 1);
        db.put("test/proof", &psio::to_pssz(&Vec::<u8>::new()));
        edit_item(&db, "reader", REPORT, "alice", "updated note", "", 4).unwrap();
        let entry = panel(&db, "mod").inbox.remove(0);
        assert_eq!(entry.note, "updated note");
        assert_eq!(entry.reason, 4);
        assert_eq!(entry.live.as_ref().unwrap().proof, proof);
        assert_eq!(entry.live.as_ref().unwrap().text, "original");
        apply(&db, "reader", SAFETY, "alice", 0).unwrap();
        assert!(panel(&db, TEAM).inbox.is_empty());
        assert_eq!(counts(&db, "other", "alice", "").testimony, 1);
        edit_item(&db, "mod", ESCALATE, "reader", "alice", "", 0).unwrap();
        assert_eq!(panel(&db, TEAM).inbox[0].live, entry.live);
        apply(&db, "reader", REPORT, "alice", 0).unwrap();
        assert!(panel(&db, "reader").sent.is_empty());
        assert!(panel(&db, "mod").inbox.is_empty());
        assert_eq!(counts(&db, "other", "alice", ""), ReportCounts::default());
    }
    #[test]
    fn public_quotes_before_independent_signatures_keep_the_transaction_only() {
        wire!(BeforeProof {
            via: String,
            sent: u32,
            text: String,
            transaction: Vec<u8>
        });
        let old = BeforeProof {
            via: "oply".into(),
            sent: 42,
            text: "existing public quote".into(),
            transaction: vec![3; 32],
        };
        let quote: ChatEvidence = psio::from_pssz(&psio::to_pssz(&old)).unwrap();
        assert_eq!(quote.transaction, old.transaction);
        assert_eq!(quote.text, old.text);
        assert!(quote.proof.is_none());
    }

    #[test]
    fn existing_chat_quote_decodes_without_a_session_attachment() {
        wire!(BeforeLive {
            author: String,
            subject: String,
            reason: u8,
            note: String,
            at: u32,
            safety: bool,
            citation: String,
            restricted: bool,
            chat: Option<ChatEvidence>
        });
        let old = BeforeLive {
            chat: Some(ChatEvidence {
                text: "existing public quote".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let row: Report = psio::from_pssz(&psio::to_pssz(&old)).unwrap();
        assert_eq!(row.chat, old.chat);
        assert!(row.live.is_none());
    }

    #[test]
    fn pre_evidence_reports_decode_without_a_quote() {
        wire!(OldReport {
            author: String,
            subject: String,
            reason: u8,
            note: String,
            at: u32,
            safety: bool,
            citation: String,
            restricted: bool
        });
        let bytes = psio::to_pssz(&OldReport {
            author: "alice".into(),
            subject: "bob".into(),
            reason: 1,
            note: "prior report".into(),
            ..Default::default()
        });
        let r: Report = psio::from_pssz(&bytes).unwrap();
        assert_eq!(r.note, "prior report");
        assert!(r.chat.is_none() && r.live.is_none());
    }

    #[test]
    fn explicit_sharing_and_withdrawal() {
        let db = Db::default();
        let read = || query_opinions(&db, "viewer", "target", "");
        assert!(apply(&db, "", SHARE_RATE, "target", 5).is_err());
        assert!(apply(&db, "judge", SHARE_RATE, "judge", 5).is_err());
        assert!(apply(&db, "judge", SHARE_RATE, "target", 6).is_err());
        assert!(edit_item(&db, "judge", SHARE_RATE, "target", "other-signer", "", 3).is_err());
        assert!(edit_item(&db, "judge", SHARE_RATE, "target", "", LOCATOR, 3).is_err());
        apply(&db, "judge", RATE, "target", 4).unwrap();
        apply(&db, "reader", FOLLOW, "judge", 3).unwrap();
        let original = panel(&db, "reader");
        assert!(read().is_empty());
        apply(&db, "judge", SHARE_RATE, "target", 4).unwrap();
        assert_eq!(panel(&db, "reader"), original);
        assert_eq!(
            read(),
            vec![Opinion {
                judge: "judge".into(),
                stars: 4,
                findings: 0,
                matched: false
            }]
        );
        for (viewer, author, item) in [
            ("", "target", ""),
            ("viewer", "", LOCATOR),
            ("viewer", "target", "invalid"),
            ("viewer", "other", LOCATOR),
        ] {
            assert!(query_opinions(&db, viewer, author, item).is_empty());
        }
        apply(&db, "judge", SHARE_RATE, "target", 2).unwrap();
        assert_eq!(read()[0].stars, 2);
        apply(&db, "judge", RATE, "target", 2).unwrap();
        assert!(read().is_empty());
        assert_eq!(panel(&db, "judge").ratings[0].stars, 2);
        for kind in [RATE, SHARE_RATE] {
            apply(&db, "judge", SHARE_RATE, "target", 5).unwrap();
            apply(&db, "judge", kind, "target", 0).unwrap();
            assert!(read().is_empty());
            assert!(panel(&db, "judge").ratings.is_empty());
        }
    }

    #[test]
    fn publishing_a_decision_does_not_grant_report_access() {
        let db = Db::default();
        let second = "https://wiki.example.org/page/124";
        let submit = |who: &str, url: &str| {
            edit_item(&db, who, REPORT, "target", "private-note", url, 3).unwrap()
        };
        let decide =
            |kind, who: &str, url: &str| edit_item(&db, "judge", kind, who, "target", url, 0);
        let read = |link: &str| query_opinions(&db, "viewer", "target", link);
        for who in ["reporter", "reporter2"] {
            apply(&db, who, APPOINT, "judge", 1).unwrap();
        }
        submit("reporter", LOCATOR);
        assert!(edit_item(
            &db,
            "outsider",
            SHARE_CONFIRM,
            "reporter",
            "target",
            LOCATOR,
            0
        )
        .is_err());
        assert!(edit_item(&db, "judge", SHARE_CONFIRM, "reporter", "other", LOCATOR, 0).is_err());
        assert!(edit_item(
            &db,
            "judge",
            SHARE_CONFIRM,
            "reporter",
            "target",
            LOCATOR,
            1
        )
        .is_err());
        assert!(decide(SHARE_CONFIRM, "reporter", second).is_err());
        decide(CONFIRM, "reporter", LOCATOR).unwrap();
        assert!(read(LOCATOR).is_empty());
        for who in ["reporter", "reporter2"] {
            submit(who, LOCATOR);
            decide(SHARE_CONFIRM, who, LOCATOR).unwrap();
        }
        assert_eq!(
            read(LOCATOR),
            vec![Opinion {
                judge: "judge".into(),
                stars: 0,
                findings: 1,
                matched: true
            }]
        );
        assert!(!read("")[0].matched);
        assert!(!read(second)[0].matched);
        assert_eq!(panel(&db, "viewer"), Panel::default());
        assert_eq!(counts(&db, "viewer", "target", LOCATOR).findings, 0);
        assert_eq!(counts(&db, "reporter", "target", LOCATOR).findings, 1);
        apply(&db, "judge", SHARE_RATE, "target", 3).unwrap();
        submit("reporter", second);
        decide(SHARE_CONFIRM, "reporter", second).unwrap();
        assert_eq!(read(LOCATOR)[0].findings, 2);
        submit("reporter", LOCATOR);
        decide(CONFIRM, "reporter", LOCATOR).unwrap();
        assert!(!read(LOCATOR)[0].matched);
        assert_eq!(
            read(second),
            vec![Opinion {
                judge: "judge".into(),
                stars: 3,
                findings: 1,
                matched: true
            }]
        );
        assert_eq!(panel(&db, "judge").decisions.len(), 2);
        apply(&db, "judge", RATE, "target", 0).unwrap();
        assert_eq!(read(second)[0].stars, 0);
        edit_item(&db, "other", RETRACT, "target", "", second, 0).unwrap();
        assert!(read(second)[0].matched);
        edit_item(&db, "judge", RETRACT, "target", "", second, 0).unwrap();
        assert!(read(second).is_empty());
        submit("reporter", "");
        assert!(decide(SHARE_CONFIRM, "reporter", "").is_err());
        submit("reporter", second);
        decide(TESTIMONY, "reporter", second).unwrap();
        assert!(decide(SHARE_CONFIRM, "reporter", second).is_err());
        apply(&db, "reporter", APPOINT, "judge", 0).unwrap();
        assert!(decide(SHARE_CONFIRM, "reporter", second).is_err());
        assert!(read(second).is_empty());
    }

    #[test]
    fn bounded_shares_preserve_existing_judgments() {
        let db = Db::default();
        for i in (0..MAX_JUDGES).rev() {
            apply(&db, &format!("judge{i:02}"), SHARE_RATE, "target", 1).unwrap();
        }
        let read = || query_opinions(&db, "reader", "target", LOCATOR);
        let first = read();
        assert_eq!(first.len(), MAX_JUDGES);
        assert!(first.windows(2).all(|pair| pair[0].judge < pair[1].judge));
        apply(&db, "extra", RATE, "target", 2).unwrap();
        assert!(apply(&db, "extra", SHARE_RATE, "target", 4).is_err());
        assert_eq!(read(), first);
        assert_eq!(panel(&db, "extra").ratings[0].stars, 2);
        apply(&db, "reporter", APPOINT, "extra", 1).unwrap();
        edit_item(
            &db,
            "reporter",
            REPORT,
            "target",
            "private-note",
            LOCATOR,
            3,
        )
        .unwrap();
        let share = || {
            edit_item(
                &db,
                "extra",
                SHARE_CONFIRM,
                "reporter",
                "target",
                LOCATOR,
                0,
            )
        };
        assert!(share().is_err());
        assert_eq!(panel(&db, "extra").inbox.len(), 1);
        apply(&db, "judge01", SHARE_RATE, "target", 5).unwrap();
        assert_eq!(read()[1].stars, 5);
        apply(&db, "judge01", RATE, "target", 0).unwrap();
        share().unwrap();
        let final_rows = read();
        assert_eq!(final_rows.len(), MAX_JUDGES);
        assert_eq!(final_rows[0].judge, "extra");
        assert_eq!(final_rows[0].stars, 0);
        assert!(final_rows[0].matched);
        assert!(final_rows[1..].iter().all(|r| !r.matched));
    }

    // Rotate this test service's producer roster without altering any
    // appointment, report, rating or decision in the persistent tables.
    fn roster(db: &Db, names: &[&str]) {
        let names: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        db.put("test/roster", &psio::to_pssz(&names));
    }

    #[test]
    fn default_queue_is_opt_in_dynamic_and_independent() {
        let db = Db::default();
        let send = |kind, value| {
            edit_item(
                &db,
                "reporter",
                kind,
                "target",
                "private-note",
                LOCATOR,
                value,
            )
        };
        let review = |who: &str, kind| edit_item(&db, who, kind, "reporter", "target", LOCATOR, 0);
        let queue = |who: &str| panel(&db, who).inbox;
        assert!(send(DEFAULT_REPORT, 1).is_err());
        apply(&db, "reporter", APPOINT, "personal", 1).unwrap();
        send(REPORT, 1).unwrap();
        roster(&db, &["producer", "producer"]);
        apply(&db, "producer", APPOINT, "delegate", 1).unwrap();
        apply(&db, "producer", APPOINT, "reporter", 1).unwrap();
        apply(&db, "producer", APPOINT, "target", 1).unwrap();
        apply(&db, "delegate", APPOINT, "next", 1).unwrap();
        assert!(defaults(&db, "").is_empty());
        assert_eq!(
            defaults(&db, "viewer"),
            ["delegate", "producer", "reporter", "target"]
        );
        assert!(queue("producer").is_empty());
        assert!(review("delegate", CONFIRM).is_err());
        send(DEFAULT_REPORT, 2).unwrap();
        assert_eq!(counts(&db, "viewer", "target", LOCATOR).reporters, 1);
        for who in ["reporter", "target", "next", "viewer", ""] {
            assert!(queue(who).is_empty());
            assert!(review(who, DISMISS).is_err());
        }
        for who in ["producer", "delegate", "personal"] {
            assert_eq!(queue(who).len(), 1);
        }
        review("delegate", TESTIMONY).unwrap();
        assert!(review("delegate", CONFIRM).is_err());
        assert!(!queue("producer")[0].restricted);
        review("producer", DISMISS).unwrap();
        assert!(queue("producer").is_empty());
        assert!(review("producer", CONFIRM).is_err());
        assert!(queue("delegate").is_empty());
        assert_eq!(queue("personal").len(), 1);
        send(DEFAULT_REPORT, 3).unwrap();
        assert_eq!(queue("producer")[0].reason, 3);
        assert!(!queue("delegate")[0].restricted);
        apply(&db, "producer", APPOINT, "delegate", 0).unwrap();
        assert!(queue("delegate").is_empty());
        assert!(review("delegate", DISMISS).is_err());
        roster(&db, &["new"]);
        assert!(queue("producer").is_empty());
        assert!(review("producer", CONFIRM).is_err());
        assert_eq!(queue("new").len(), 1);
        send(REPORT, 4).unwrap();
        assert!(queue("new").is_empty());
        assert_eq!(queue("personal")[0].reason, 4);
        send(DEFAULT_REPORT, 0).unwrap();
        assert!(queue("personal").is_empty());
        apply(&db, "reporter", APPOINT, "personal", 0).unwrap();
        send(DEFAULT_REPORT, 2).unwrap();
        assert_eq!(queue("new").len(), 1);
        send(REPORT, 0).unwrap();
        assert!(queue("new").is_empty());
        assert_eq!(counts(&db, "viewer", "target", LOCATOR).reports, 0);
        send(SAFETY, 4).unwrap();
        assert_eq!(queue(TEAM).len(), 1);
        assert!(queue("new").is_empty());
    }

    #[test]
    fn default_judgments_are_counted_once_and_follow_the_current_roster() {
        let db = Db::default();
        roster(&db, &["producer"]);
        apply(&db, "producer", APPOINT, "judge", 1).unwrap();
        apply(&db, "reporter", APPOINT, "judge", 1).unwrap();
        apply(&db, "judge", SHARE_RATE, "target", 5).unwrap();
        apply(&db, "reader", FOLLOW, "friend", 5).unwrap();
        apply(&db, "friend", RATE, "target", 1).unwrap();
        let signal = |reader: &str| {
            panel(&db, reader)
                .signals
                .into_iter()
                .find(|r| r.account == "target")
                .unwrap()
        };
        assert!(signal("reader").score > 50);
        assert_eq!(signal("reader").voices, 2);
        assert_eq!(signal("reporter").voices, 1);
        assert_eq!(panel(&db, "reporter").links.len(), 1);
        assert!(query_opinions(&db, "reader", "target", "").is_empty());
        assert!(query_opinions(&db, "judge", "target", "").is_empty());
        edit_item(
            &db,
            "reporter",
            DEFAULT_REPORT,
            "target",
            "private-note",
            LOCATOR,
            2,
        )
        .unwrap();
        assert_eq!(panel(&db, "judge").inbox.len(), 1);
        for name in ["judge", "producer"] {
            if name == "producer" {
                assert!(panel(&db, name).inbox.is_empty());
                edit_item(
                    &db,
                    "reporter",
                    DEFAULT_REPORT,
                    "target",
                    "replacement",
                    LOCATOR,
                    2,
                )
                .unwrap();
            }
            edit_item(&db, name, SHARE_CONFIRM, "reporter", "target", LOCATOR, 0).unwrap();
            assert!(panel(&db, name).inbox.is_empty());
            assert_eq!(signal("reader").findings, 1);
            assert_eq!(counts(&db, "reader", "target", LOCATOR).findings, 1);
        }
        roster(&db, &["new"]);
        assert_eq!(signal("reader").findings, 0);
        assert_eq!(signal("reader").voices, 1);
        assert!(signal("reader").score < 50);
        assert_eq!(counts(&db, "reader", "target", LOCATOR).findings, 0);
        assert_eq!(signal("reporter").findings, 1);
        assert_eq!(query_opinions(&db, "reader", "target", LOCATOR).len(), 2);
        assert_eq!(query_opinions(&db, "reporter", "target", LOCATOR).len(), 1);
        apply(&db, "reader", APPOINT, "judge", 1).unwrap();
        assert!(signal("reader").score > 50);
        assert_eq!(signal("reader").voices, 2);
        assert_eq!(signal("reader").findings, 1);
    }

    #[test]
    fn personal_inbox_limit_does_not_block_default_review() {
        let db = Db::default();
        roster(&db, &["producer"]);
        apply(&db, "reporter", APPOINT, "personal", 1).unwrap();
        for i in 0..24 {
            apply(&db, "reporter", REPORT, &format!("target{i}"), 1).unwrap();
        }
        assert!(apply(&db, "reporter", REPORT, "target", 2).is_err());
        apply(&db, "reporter", DEFAULT_REPORT, "target", 2).unwrap();
        assert_eq!(panel(&db, "personal").inbox.len(), 24);
        assert_eq!(panel(&db, "producer").inbox.len(), 1);
        assert_eq!(counts(&db, "reader", "target", "").testimony, 1);
        edit_item(&db, "producer", ESCALATE, "reporter", "target", "", 0).unwrap();
        assert_eq!(panel(&db, TEAM).inbox.len(), 1);
        assert!(panel(&db, "producer").inbox.is_empty());
    }

    #[test]
    fn triage_window_advances_reuses_slots_and_preserves_private_copies() {
        let db = Db::default();
        roster(&db, &["producer", "other"]);
        apply(&db, "reporter", APPOINT, "personal", 1).unwrap();
        edit_item(
            &db,
            "reporter",
            DEFAULT_REPORT,
            "target",
            "private-note",
            LOCATOR,
            1,
        )
        .unwrap();
        edit_item(&db, "personal", DISMISS, "reporter", "target", LOCATOR, 0).unwrap();
        assert!(panel(&db, "personal").inbox.is_empty());
        assert_eq!(panel(&db, "producer").inbox.len(), 1);
        edit_item(&db, "producer", DISMISS, "reporter", "target", LOCATOR, 0).unwrap();
        assert!(panel(&db, "other").inbox.is_empty());
        let state = || read::<Queue>(&db, QUEUE);
        let count = 160;
        for n in 0..count {
            apply(
                &db,
                &format!("sender{n}"),
                DEFAULT_REPORT,
                &format!("target{n}"),
                1,
            )
            .unwrap();
        }
        assert_eq!(state().sequence, count);
        let window = || panel(&db, "producer").inbox;
        assert_eq!(window().len(), WINDOW);
        assert_eq!(window()[0].author, "sender0");
        assert_eq!(window()[WINDOW - 1].author, format!("sender{}", WINDOW - 1));
        for n in [159, 60, 12] {
            apply(&db, &format!("sender{n}"), REPORT, &format!("target{n}"), 0).unwrap();
        }
        apply(&db, "sender1", DEFAULT_REPORT, "target1", 3).unwrap();
        assert_eq!(window()[1].reason, 3);
        apply(&db, "reporter", DEFAULT_REPORT, "target", 2).unwrap();
        assert_eq!(state().sequence, count);
        for n in 0..count {
            if [159, 60, 12].contains(&n) {
                continue;
            }
            edit_item(
                &db,
                "other",
                DISMISS,
                &format!("sender{n}"),
                &format!("target{n}"),
                "",
                0,
            )
            .unwrap();
        }
        assert_eq!(window().len(), 1);
        assert_eq!(window()[0].author, "reporter");
        edit_item(&db, "producer", DISMISS, "reporter", "target", "", 0).unwrap();
        assert_eq!((state().first, state().last), (0, 0));
        assert!(window().is_empty());
        assert_eq!(panel(&db, "personal").inbox.len(), 1);
    }

    #[test]
    fn conflicts_never_block_the_first_eligible_case() {
        let db = Db::default();
        roster(&db, &["producer", "other"]);
        for n in 0..MAX_SUBJECT_PENDING {
            apply(&db, &format!("sender{n}"), DEFAULT_REPORT, "producer", 2).unwrap();
        }
        assert!(apply(&db, "more", DEFAULT_REPORT, "producer", 2).is_err());
        for n in 0..48 {
            apply(&db, "producer", DEFAULT_REPORT, &format!("subject{n}"), 2).unwrap();
        }
        apply(&db, "visible", DEFAULT_REPORT, "target", 2).unwrap();
        assert_eq!(panel(&db, "producer").inbox.len(), 1);
        assert_eq!(panel(&db, "producer").inbox[0].author, "visible");
        edit_item(&db, "other", DISMISS, "sender0", "producer", "", 0).unwrap();
        apply(&db, "more", DEFAULT_REPORT, "producer", 2).unwrap();
    }

    #[test]
    fn background_projection_does_not_read_private_reports() {
        struct Restricted<'a>(&'a Db);
        impl Store for Restricted<'_> {
            fn load(&self, key: &str) -> Option<Vec<u8>> {
                assert!(
                    !key.starts_with("q/") && !key.starts_with("r/"),
                    "unexpected access: {key}"
                );
                self.0.load(key)
            }
            fn put(&self, _: &str, _: &[u8]) {
                panic!("read only")
            }
            fn producers(&self) -> Vec<String> {
                self.0.producers()
            }
        }
        let db = Db::default();
        roster(&db, &["producer"]);
        apply(&db, "sender", APPOINT, "producer", 1).unwrap();
        apply(&db, "sender", DEFAULT_REPORT, "target", 2).unwrap();
        apply(&db, "producer", APPOINT, "judge", 1).unwrap();
        apply(&db, "judge", RATE, "target", 4).unwrap();
        let view = panel(&db, "producer");
        assert_eq!(view.inbox.len(), 1);
        let query = Query {
            db: &Restricted(&db),
            user: "producer",
        };
        assert_eq!(
            query.records(),
            psio::to_pssz(&(view.signals, view.limited))
        );
    }

    #[test]
    fn compile_panel() {
        let schema = psio::graphql::schema_of::<Query>().unwrap();
        let q = psio::graphql::Query::new(
            &schema,
            "{ panel }",
            None,
            &psio::graphql::Variables::new(),
            None,
        )
        .unwrap();
        let req = psio::graphql::service::request(&q).unwrap();
        println!("PANEL_BYTES={req:?}");
        let query = psio::graphql::Query::prepare(
            &schema,
            "query Counts($author: String!, $link: String!) { counts(author:$author,link:$link) }",
            None,
            &psio::graphql::Variables::new(),
            None,
        )
        .unwrap();
        assert_eq!(query.signature, COUNT_SIGNATURE);
        assert_eq!(query.pql, COUNT_PQL);
        let prepared = psio::graphql::Query::prepare(
            &schema,
            "query Opinions($author: String!, $link: String!) { opinions(author:$author,link:$link) }",
            None,
            &psio::graphql::Variables::new(),
            None,
        )
        .unwrap();
        assert_eq!(prepared.signature, OPINIONS_SIGNATURE);
        assert_eq!(prepared.pql, OPINIONS_PQL);
        let defaults = psio::graphql::Query::new(
            &schema,
            "{ defaults }",
            None,
            &psio::graphql::Variables::new(),
            None,
        )
        .unwrap();
        assert_eq!(
            defaults_request(),
            psio::graphql::service::request(&defaults).unwrap()
        );
        let records = psio::graphql::Query::new(
            &schema,
            "{ records }",
            None,
            &psio::graphql::Variables::new(),
            None,
        )
        .unwrap();
        println!(
            "RECORD_BYTES={:?}",
            psio::graphql::service::request(&records).unwrap()
        );
    }
}
