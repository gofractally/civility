//! Optional evidence during an incoming check. Nothing in this explanation
//! crosses the public verdict API. Never send private item IDs or message text.
use super::*;
use civility_trust::{Opinion, Recommendation, ReportCounts};
use psio::{JsonText, PsszPack, PsszUnpack, ToPsszSchema};
use std::cell::RefCell;

#[derive(Clone, Debug, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct SignalChoice {
    pub owner: String,
    pub enabled: bool,
}
table!(SignalChoice, persistent, String, |row| row.owner.clone());
#[derive(Default, Debug, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct Context {
    pub consulted: bool,
    pub unavailable: bool,
    pub linked: bool,
    pub score: u8,
    pub voices: u32,
    pub findings: u32,
    pub reporters: u32,
    pub confirmed: bool,
    pub advisers: u32,
    pub margin: i32,
    pub benefit: bool,
    pub tightened: bool,
    pub contact: bool,
}
pub async fn enabled(owner: &String) -> Result<bool> {
    if host::user().is_empty() {
        return Ok(false);
    }
    let choice = Table::<SignalChoice>::new().get(owner).await?;
    same(owner)?;
    Ok(choice.map_or(true, |c| c.enabled))
}
pub async fn configure(value: bool) -> Result<()> {
    if !own() || host::user().is_empty() {
        return Err(Error::new("Sign in to change your settings."));
    }
    let owner = viewer();
    let table = Table::<SignalChoice>::new();
    let old = table.get(&owner).await?;
    same(&owner)?;
    if !table
        .put_if(
            &SignalChoice {
                owner,
                enabled: value,
            },
            old.as_ref(),
        )
        .await?
    {
        return Err(Error::new(RETRY));
    }
    reset();
    touch();
    Ok(())
}

// Only this service's prepared, binary, single-field selections.
pub async fn fetch(owner: &str, query: Vec<u8>) -> Result<Vec<u8>> {
    same(owner)?;
    let reply = host::api::Proxy(Remote::new(envelope::HOST).timeout(1500))
        .read(host::Query::pql(query))
        .await?;
    same(owner)?;
    use psio::graphql::prepared::{self, Answer::Data};
    match prepared::read::<(Vec<u8>,)>(&reply.body) {
        Ok(Data {
            data: Some((bytes,)),
            errors,
        }) if errors.is_empty() => Ok(bytes),
        _ => Err(Error::new("Civility records are temporarily unavailable.")),
    }
}
const RECORDS: &[u8] = &[
    60, 94, 246, 105, 138, 203, 217, 113, 112, 1, 0, 0, 1, 0, 0, 0, 0, 0,
];
struct SnapshotCache {
    owner: String,
    at: u64,
    items: Vec<Recommendation>,
    limited: bool,
}
thread_local! {
    static CACHE:RefCell<Option<SnapshotCache>>=const {RefCell::new(None)};
    static GENERATION:Cell<u64>=const {Cell::new(0)};
}
pub fn reset() {
    GENERATION.with(|n| n.set(n.get().wrapping_add(1)));
    CACHE.with(|v| v.replace(None));
    contact_settings::changed();
}
pub fn cached(owner: &str, author: &str, now: u64) -> Option<(u64, Option<Recommendation>, bool)> {
    CACHE.with(|v| {
        v.borrow()
            .as_ref()
            .filter(|c| c.owner == owner && now.wrapping_sub(c.at) < 30_000)
            .map(|c| {
                (
                    c.at,
                    c.items.iter().find(|r| r.account == author).cloned(),
                    c.limited,
                )
            })
    })
}
pub async fn record(
    owner: &str,
    author: &str,
    fresh: bool,
) -> Result<(Option<Recommendation>, bool)> {
    let now = pcp::now_ms();
    let pick = |s: &SnapshotCache| {
        (
            s.items.iter().find(|r| r.account == author).cloned(),
            s.limited,
        )
    };
    if !fresh {
        if let Some(hit) = CACHE.with(|v| {
            v.borrow()
                .as_ref()
                .filter(|c| c.owner == owner && now.wrapping_sub(c.at) < 30_000)
                .map(pick)
        }) {
            return Ok(hit);
        }
    }
    let epoch = GENERATION.with(Cell::get);
    // Fetch the same bounded projection for every author. Private account IDs
    // and internal message identifiers are never query parameters.
    let bytes = fetch(owner, RECORDS.to_vec()).await?;
    let (items, limited) = psio::from_pssz(&bytes)?;
    let s = SnapshotCache {
        owner: owner.into(),
        at: now,
        items,
        limited,
    };
    let answer = pick(&s);
    if epoch == GENERATION.with(Cell::get) {
        CACHE.with(|v| v.replace(Some(s)));
        annotations::records_updated(owner, now.saturating_add(30_000));
    }
    Ok(answer)
}
pub async fn totals(owner: &str, author: &String, link: &String) -> Result<ReportCounts> {
    let q = civility_trust::counts_request(author, link).map_err(Error::new)?;
    Ok(psio::from_pssz(&fetch(owner, q).await?)?)
}
async fn opinions(owner: &str, author: &String, link: &String) -> Result<Vec<Opinion>> {
    let q = civility_trust::opinions_request(author, link).map_err(Error::new)?;
    Ok(psio::from_pssz(&fetch(owner, q).await?)?)
}

// Mirror common/civility.js. An arbitrary URL, slug, query, or private ID
// cannot opt a source app into a network lookup.
pub fn public_link(app: &str, item: &str) -> bool {
    if !civility_trust::valid_citation(item) {
        return false;
    }
    let Some((host, path)) = item
        .strip_prefix("https://")
        .and_then(|s| s.split_once('/'))
    else {
        return false;
    };
    if host.split('.').next() != Some(app) {
        return false;
    }
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let id = |s: &str| digits(s) && !s.starts_with('0');
    let slug = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    };
    let parts: Vec<_> = path.split('/').collect();
    match (app, parts.as_slice()) {
        ("chat", _) => civility_trust::chat_post(item).is_some(),
        ("forum", ["c", s, "t", t]) => slug(s) && id(t),
        ("forum", ["c", s, "t", t, p]) => slug(s) && id(t) && id(p),
        ("wiki", ["#s", s, "p", p]) => id(s) && id(p),
        ("wiki", ["#s", s, "p", p, "discussion", c]) => id(s) && id(p) && id(c),
        ("tickets", ["#event", e]) | ("devstore", ["#listing", e]) => id(e),
        ("appstore", ["app", a, u, n]) => {
            a.strip_suffix("#review").is_some_and(slug) && account(u) && digits(n)
        }
        _ => false,
    }
}

// The personal projection weighs moderators at 90%. Shared contact votes
// default to 50% and can be adjusted locally. The service excludes moderators
// from the separate contact query so one person cannot vote twice.
const NETWORK_WEIGHT: i32 = 90;
#[cfg(test)]
const CONTACT_WEIGHT: i32 = 50;
fn apply(ctx: &mut Context, p: &Settings, scores: &[u8], votes: i32, relief: bool) {
    let (high, gray) = ambiguous(p, scores);
    let hits = high | gray;
    let gap = scores
        .iter()
        .zip(&p.thresholds)
        .enumerate()
        .filter(|(i, _)| hits & (1 << i) != 0)
        .map(|(_, (&score, &limit))| i32::from(limit) - i32::from(percent(score)))
        .min()
        .unwrap_or(100);
    // A single unsupported complaint has no effect. Repeated submissions by
    // the same person, alternate queues and uncited testimony confer no bonus.
    let complaints = 2 * ctx.reporters.saturating_sub(1).min(3) as i32;
    let preference = if ctx.contact { 10 } else { 0 };
    let network = if ctx.voices == 0 {
        0
    } else {
        let direction = match ctx.score {
            0..=30 => -1,
            70..=100 => 1,
            _ => 0,
        };
        direction * NETWORK_WEIGHT
    };
    let confidence = (network * ctx.voices.min(2) as i32 + votes).clamp(-150, 150);
    let rating = confidence.signum() * ((confidence.abs() * 6 + 50) / 100);
    let prior = 3 * ctx.findings.min(2) as i32;
    let max = i32::from(p.gray);
    ctx.margin = (preference + rating - prior - complaints).clamp(-max.min(12), max.min(10));
    ctx.tightened = ctx.confirmed || (ctx.margin < 0 && gap <= -ctx.margin);
    ctx.benefit = !ctx.tightened
        && relief
        && ctx.margin > 0
        && gap > -ctx.margin
        && (high == 0 || ctx.contact);
}

pub async fn gather(
    owner: &String,
    app: &str,
    author: &String,
    item: &String,
    p: &Settings,
    flags: u8,
    outgoing: bool,
    prior: &[Observation],
    scores: &[u8],
    short: bool,
) -> Result<Context> {
    let mut ctx = Context::default();
    let (high, gray) = ambiguous(p, scores);
    if flags != 0
        || outgoing
        || p.gray == 0
        || host::user().is_empty()
        || author == &host::user()
        || high | gray == 0
        || adaptive_strict(p, prior)
    {
        return Ok(ctx);
    }
    let relief = contact_candidate(p, flags, outgoing, prior, scores) && (high != 0 || short);
    if high != 0 && !relief {
        return Ok(ctx);
    }
    if relief {
        ctx.contact = contacts::trusted(owner, author).await?;
    }
    if high != 0 && !ctx.contact {
        return Ok(ctx);
    }
    let linked = public_link(app, item);
    let mut votes = 0;
    if (!author.is_empty() || linked) && enabled(owner).await? {
        ctx.consulted = true;
        if !author.is_empty() {
            match record(owner, author, false).await {
                Ok((Some(r), false)) => {
                    ctx.score = r.score;
                    ctx.voices = r.voices;
                    ctx.findings = r.findings;
                }
                Ok((None, false)) => {}
                _ => ctx.unavailable = true,
            }
        }
        if linked {
            match totals(owner, author, item).await {
                Ok(counts) => {
                    ctx.linked = true;
                    ctx.reporters = counts.reporters;
                    ctx.confirmed = counts.findings != 0;
                }
                Err(_) => ctx.unavailable = true,
            }
            if !author.is_empty() && contacts::status().await? == 2 {
                match opinions(owner, author, item).await {
                    Ok(judgments) => {
                        let start = pcp::now_ms();
                        let mut seen = std::collections::BTreeSet::new();
                        for j in judgments.into_iter().take(32) {
                            if pcp::now_ms().saturating_sub(start) > 1500 {
                                ctx.unavailable = true;
                                break;
                            }
                            if j.judge == *author
                                || !account(&j.judge)
                                || !seen.insert(j.judge.clone())
                                || mode(p, app, &j.judge) == STRICT
                                || !contacts::trusted(owner, &j.judge).await?
                            {
                                continue;
                            }
                            let Ok(weight) = super::per_contact::weight(&j.judge).await else {
                                ctx.unavailable = true;
                                continue;
                            };
                            if weight == 0 {
                                continue;
                            }
                            ctx.advisers += 1;
                            // One opinion per contact. A shared finding is evidence,
                            // never authority to resolve the viewer's case.
                            votes += if j.matched {
                                -weight
                            } else {
                                match j.stars {
                                    1 | 2 => -weight,
                                    _ if j.findings > 0 => -(weight / 2),
                                    4 | 5 => weight,
                                    _ => 0,
                                }
                            };
                        }
                    }
                    Err(_) => ctx.unavailable = true,
                }
            }
        }
        same(owner)?;
        if (ctx.contact || ctx.advisers > 0) && contacts::status().await? != 2 {
            ctx.contact = false;
            ctx.advisers = 0;
            votes = 0;
        }
        if !enabled(owner).await? {
            ctx = Context {
                contact: ctx.contact,
                ..Default::default()
            };
            votes = 0;
        }
    }
    apply(&mut ctx, p, scores, votes, relief);
    Ok(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scoped_links_only() {
        for (app, path) in [
            ("forum", "c/garden/t/6/42"),
            ("wiki", "#s/2/p/33/discussion/7"),
            ("devstore", "#listing/47"),
            ("tickets", "#event/5"),
            ("appstore", "app/abc#review/sam/0"),
        ] {
            let url = format!("https://{app}.example.test/{path}");
            assert!(public_link(app, &url));
            assert!(!public_link("chat", &url));
            for extra in ["?token=42", "/", "/private", "#secret"] {
                assert!(!public_link(app, &format!("{url}{extra}")));
            }
        }
        assert!(!public_link("forum", "dm/42"));
    }
    #[test]
    fn chat_links_identify_one_public_post() {
        let item = "https://chat.example.test/rooms/oply/lobby#post-18446744073709551615";
        assert!(public_link("chat", item));
        assert!(!public_link("oply", item));
        assert!(!public_link("chat", &item.replace("chat.", "oply.")));
        for path in [
            "messages/42",
            "rooms/oply/lobby",
            "rooms/oply/lobby?secret=42#post-1",
            "rooms/oply/lobby#post-0",
            "rooms/oply/lobby#post-01",
            "rooms/oply/lobby#post-18446744073709551616",
            "rooms/oply/lobby#post-1/more",
        ] {
            assert!(!public_link("chat", &format!("https://chat.example.test/{path}")));
        }
    }
    #[test]
    fn weighted_borderline() {
        let p = Settings::default();
        let mut scores = [0; 8];
        scores[1] = 198;
        let mut c = Context {
            reporters: 1,
            ..Default::default()
        };
        apply(&mut c, &p, &scores, 0, true);
        assert!(!c.tightened);
        c.reporters = 2;
        apply(&mut c, &p, &scores, 0, true);
        assert!(c.tightened);
        c.voices = 1;
        c.score = 85;
        apply(&mut c, &p, &scores, 0, true);
        assert!(c.benefit);
        c.reporters = 0;
        apply(&mut c, &p, &scores, -CONTACT_WEIGHT, true);
        assert!(c.benefit);
        c.score = 15;
        apply(&mut c, &p, &scores, CONTACT_WEIGHT, true);
        assert!(c.tightened);
        c.voices = 0;
        apply(&mut c, &p, &scores, -CONTACT_WEIGHT, true);
        assert_eq!(c.margin, -3);
        c.confirmed = true;
        c.contact = true;
        apply(&mut c, &p, &scores, CONTACT_WEIGHT, true);
        assert!(c.tightened && !c.benefit);
        c.confirmed = false;
        c.contact = false;
        c.reporters = u32::MAX;
        apply(&mut c, &p, &scores, 0, true);
        assert_eq!(c.margin, -6);
        scores[1] = 170;
        apply(&mut c, &p, &scores, 0, true);
        assert!(!c.tightened);
        scores[1] = 207;
        c.reporters = 0;
        apply(&mut c, &p, &scores, CONTACT_WEIGHT, true);
        assert!(!c.benefit);
    }
}
