//! A local projection for the Contacts UI. The only writers are successful
//! signed Civility reads. No contact lookup invokes a service, reads a report
//! or grants a moderator access. Keep the two independently fetched snapshots
//! in separate rows, each replaced atomically in the current viewer's table.
use super::*;
use civility_trust::{Panel, Recommendation};
use contact_settings::{account_id, Value};
use psio::{JsonText, PsszPack, PsszUnpack, ToPsszSchema};

const TTL: u64 = 120_000;
const PERSONAL: u8 = 0;
const DEFAULTS: u8 = 1;
const REFRESH: &str = "Refresh the trust network in Civility";
#[derive(Default, Clone, Debug, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct PublishedRating {
    id: u64,
    score: u8,
    voices: u32,
    findings: u32,
}
#[derive(Default, Clone, Debug, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct ContactPublication {
    viewer: String,
    source: u8,
    at: u64,
    ratings: Vec<PublishedRating>,
    limited: bool,
    moderators: Vec<u64>,
}
table!(ContactPublication, persistent, (String, u8), |row| (
    row.viewer.clone(),
    row.source
));

impl ContactPublication {
    fn fresh(&self, owner: &str, source: u8, now: u64) -> bool {
        self.viewer == owner && self.source == source && now.wrapping_sub(self.at) < TTL
    }
    fn panel(viewer: &str, at: u64, panel: &Panel) -> Option<Self> {
        if panel.signals.len() > 256 || panel.links.len() > 16 {
            return None;
        }
        let mut rows = Vec::with_capacity(panel.signals.len());
        for r in &panel.signals {
            if r.score > 100 {
                return None;
            }
            rows.push(PublishedRating {
                id: account_id(&r.account).ok()?,
                score: r.score,
                voices: r.voices,
                findings: r.findings,
            });
        }
        let moderators = panel
            .links
            .iter()
            .filter(|l| l.moderator)
            .map(|l| account_id(&l.account).ok())
            .collect::<Option<Vec<_>>>()?;
        Some(Self {
            viewer: viewer.to_owned(),
            source: PERSONAL,
            at,
            ratings: rows,
            limited: panel.limited,
            moderators,
        })
    }
}

thread_local! {
    static EPOCH: Cell<u64> = const { Cell::new(0) };
    static TIMERS: [Cell<u64>;3] = const { [Cell::new(0),Cell::new(0),Cell::new(0)] };
}
pub fn epoch() -> u64 {
    EPOCH.with(Cell::get)
}
pub fn reset() {
    EPOCH.with(|e| e.set(e.get().wrapping_add(1)));
    TIMERS.with(|timers| {
        for t in timers {
            t.set(0)
        }
    });
    contact_settings::changed();
}
pub async fn clear(owner: &str) {
    if host::user().is_empty() || same(owner).is_err() {
        return;
    }
    reset();
    let _ = Batch::new()
        .erase::<ContactPublication>(&(owner.to_owned(), PERSONAL))
        .erase::<ContactPublication>(&(owner.to_owned(), DEFAULTS))
        .commit()
        .await;
    contact_settings::changed();
}

// One timer for each projection, started from the ordinary PQL operation.
// The panel itself only performs local reads. Even if the process closed or
// the timer was unavailable, every reader independently checks expiry.
fn schedule(owner: &str, source: u8, until: u64) {
    let prior = TIMERS.with(|t| t[source as usize].replace(until));
    if prior != 0 {
        return;
    }
    let owner = owner.to_owned();
    let generation = epoch();
    pcp::rt::spawn(async move {
        loop {
            if generation != epoch() || same(&owner).is_err() {
                return Ok(());
            }
            let end = TIMERS.with(|t| t[source as usize].get());
            let now = pcp::now_ms();
            if now >= end {
                break;
            }
            if host::sleep((end - now).min(60_000) as u32).await.is_err() || pcp::now_ms() <= now {
                if generation == epoch() {
                    TIMERS.with(|t| t[source as usize].set(0));
                }
                return Ok(());
            }
        }
        TIMERS.with(|t| t[source as usize].set(0));
        contact_settings::changed();
        if source <= DEFAULTS {
            let table = Table::<ContactPublication>::new();
            let key = (owner.clone(), source);
            if let Ok(Some(row)) = table.get(&key).await {
                if generation == epoch()
                    && same(&owner).is_ok()
                    && !row.fresh(&owner, source, pcp::now_ms())
                {
                    let _ = table.erase_if(&key, &row).await;
                }
            }
        }
        Ok(())
    });
}
pub fn records_updated(owner: &str, until: u64) {
    schedule(owner, 2, until);
    contact_settings::changed();
}
async fn publish(row: ContactPublication, generation: u64) {
    let key = (row.viewer.clone(), row.source);
    let table = Table::<ContactPublication>::new();
    for _ in 0..3 {
        let Ok(prev) = table.get(&key).await else {
            return;
        };
        if generation != epoch()
            || same(&row.viewer).is_err()
            || host::user().is_empty()
            || !row.fresh(&row.viewer, row.source, pcp::now_ms())
            || prev
                .as_ref()
                .is_some_and(|v| v.at > row.at && v.at <= pcp::now_ms())
        {
            return;
        }
        match table.put_if(&row, prev.as_ref()).await {
            Err(_) => return,
            Ok(false) => continue,
            Ok(true) => {
                if same(&row.viewer).is_err() {
                    return;
                }
                if generation != epoch() {
                    let _ = table.erase_if(&key, &row).await;
                    return;
                }
                schedule(&row.viewer, row.source, row.at.saturating_add(TTL));
                contact_settings::changed();
                return;
            }
        }
    }
}
pub async fn panel(owner: &str, at: u64, generation: u64, panel: &Panel) {
    if let Some(row) = ContactPublication::panel(owner, at, panel) {
        publish(row, generation).await;
    }
}
pub async fn defaults(owner: &str, at: u64, generation: u64, names: &[String]) {
    // At most 255 producers, each with up to five direct appointments.
    if names.len() > 255 * 6 {
        return;
    }
    let Some(moderators) = names
        .iter()
        .map(|n| account_id(n).ok())
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    publish(
        ContactPublication {
            viewer: owner.into(),
            source: DEFAULTS,
            at,
            moderators,
            ..Default::default()
        },
        generation,
    )
    .await;
}

fn rating(row: Option<(u8, u32, u32)>, limited: bool) -> (String, String) {
    let Some((score, voices, findings)) = row else {
        return if limited {
            (
                "Outside the available results".into(),
                "Unknown · partial results".into(),
            )
        } else {
            ("No ratings in your network".into(), "None recorded".into())
        };
    };
    let suffix = if limited { " · partial results" } else { "" };
    let score = if voices == 0 {
        format!("Unrated{suffix}")
    } else {
        format!(
            "{score}/100 · {voices} rating{}{suffix}",
            if voices == 1 { "" } else { "s" }
        )
    };
    (
        score,
        format!(
            "{findings} confirmed item{}{suffix}",
            if findings == 1 { "" } else { "s" }
        ),
    )
}
fn role(personal: Option<bool>, network: Option<bool>) -> &'static str {
    match (personal, network) {
        (Some(true), Some(true)) => "Your appointee and a network moderator",
        (Some(true), _) => "Your appointed moderator",
        (_, Some(true)) => "Network moderator",
        (Some(false), Some(false)) => "No moderator role",
        (Some(false), None) => "No personal appointment · network unknown",
        (None, Some(false)) => "No network role · appointment unknown",
        (None, None) => REFRESH,
    }
}
pub async fn read(owner: &str, account: &str) -> Result<[Value; 3]> {
    let id = account_id(account)?;
    let table = Table::<ContactPublication>::new();
    let panel = table
        .get(&(owner.to_owned(), PERSONAL))
        .await
        .ok()
        .flatten();
    let roster = table
        .get(&(owner.to_owned(), DEFAULTS))
        .await
        .ok()
        .flatten();
    same(owner)?;
    let now = pcp::now_ms();
    let panel = panel.filter(|r| r.fresh(owner, PERSONAL, now));
    let roster = roster.filter(|r| r.fresh(owner, DEFAULTS, now));
    let status = role(
        panel.as_ref().map(|r| r.moderators.contains(&id)),
        roster.as_ref().map(|r| r.moderators.contains(&id)),
    );
    let (score, findings) = if let Some((_, row, limited)) = signals::cached(owner, account, now)
        .filter(|(at, _, _)| panel.as_ref().is_none_or(|p| *at >= p.at))
    {
        rating(
            row.map(|r: Recommendation| (r.score, r.voices, r.findings)),
            limited,
        )
    } else if let Some(panel) = panel {
        rating(
            panel
                .ratings
                .iter()
                .find(|r| r.id == id)
                .map(|r| (r.score, r.voices, r.findings)),
            panel.limited,
        )
    } else {
        (REFRESH.into(), REFRESH.into())
    };
    Ok([
        Value::text(6, score),
        Value::text(7, findings),
        Value::text(8, status),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use civility_trust::{Link, Report};

    #[test]
    fn compact_projection_excludes_private_records_and_expires_per_viewer() {
        let panel = Panel {
            links: vec![
                Link {
                    account: "bob".into(),
                    moderator: true,
                    weight: 9,
                },
                Link {
                    account: "eve".into(),
                    moderator: false,
                    weight: 3,
                },
            ],
            signals: vec![Recommendation {
                account: "mira".into(),
                score: 82,
                voices: 4,
                findings: 1,
            }],
            inbox: vec![Report {
                note: "private description".into(),
                author: "reporter".into(),
                ..Report::default()
            }],
            ..Panel::default()
        };
        let row = ContactPublication::panel("test:alice", 500, &panel).unwrap();
        assert_eq!(row.moderators, vec![account_id("bob").unwrap()]);
        assert_eq!(row.ratings[0].id, account_id("mira").unwrap());
        assert_eq!(row.ratings[0].voices, 4);
        let bytes = psio::to_pssz(&row);
        assert_eq!(psio::from_pssz::<ContactPublication>(&bytes).unwrap(), row);
        for value in ["reporter", "private description", "bob", "mira", "eve"] {
            assert!(!bytes.windows(value.len()).any(|w| w == value.as_bytes()));
        }
        assert!(row.fresh("test:alice", PERSONAL, 500 + TTL - 1));
        assert!(!row.fresh("other:alice", PERSONAL, 500));
        assert!(!row.fresh("test:bob", PERSONAL, 500));
        assert!(!row.fresh("test:alice", DEFAULTS, 500));
        assert!(!row.fresh("test:alice", PERSONAL, 499));
        assert!(!row.fresh("test:alice", PERSONAL, 500 + TTL));
    }

    #[test]
    fn statuses_distinguish_unrated_partial_and_unknown() {
        assert_eq!(
            rating(Some((82, 4, 1)), false),
            ("82/100 · 4 ratings".into(), "1 confirmed item".into())
        );
        assert_eq!(rating(Some((50, 0, 2)), false).0, "Unrated");
        assert!(rating(None, true).1.contains("Unknown"));
        assert!(rating(Some((100, 1, 1)), true).0.contains("partial"));
        assert_eq!(role(None, None), REFRESH);
        assert!(role(Some(false), None).contains("unknown"));
        assert_eq!(role(Some(false), Some(true)), "Network moderator");
        assert_eq!(role(Some(true), None), "Your appointed moderator");
        let schema = crate::per_contact::schema();
        schema.check().unwrap();
        for id in [3, 4, 5, 6, 7, 8, 9] {
            assert!(schema
                .validate_edit(&contact_settings::Edit {
                    account: "bob".into(),
                    value: Value::number(id, 0),
                    ..Default::default()
                })
                .is_err());
        }
    }
}
