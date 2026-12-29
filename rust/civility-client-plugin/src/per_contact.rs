//! Civility adapts its existing private all-apps rule. The extra setting
//! controls only a contact's explicitly shared opinion, never appointments.
use super::{
    contact_settings::*,
    day, directory, host,
    policy::{valid, Profile, Rule},
    prefs, profile, same, viewer, Batch, Error, Result, Table,
};

pub fn schema() -> Schema {
    Schema{version:VERSION,fields:vec![
        Field{id:1,kind:CHOICE,label:"Incoming language".into(),help:"Across apps. A rule for a specific app takes precedence. Trusted skips incoming checks.".into(),
              choices:["Automatic","Trusted","Strict","Standard"].into_iter().map(String::from).collect(),..Default::default()},
        Field{id:2,kind:SLIDER,label:"Contact opinion weight (%)".into(),help:"Trust factor for this contact’s shared judgments when contact trust is enabled. Set zero to ignore them. Appointments are separate.".into(),min:0,max:100,step:5,..Default::default()},
        Field{id:3,kind:STATUS,label:"Average local risk (%)".into(),help:"Mean language risk across apps for retained checks.".into(),..Default::default()},
        Field{id:4,kind:STATUS,label:"Recent checks".into(),help:"This device only. The last 30 days of retained observations.".into(),..Default::default()},
        Field{id:5,kind:LINK,label:"Open Civility".into(),help:"Manage per-app rules and history.".into(),..Default::default()},
        Field{id:6,kind:STATUS,label:"Reputation in your network".into(),help:"A personalized score out of 100 from ratings in your network. Open Civility’s trust network to refresh.".into(),..Default::default()},
        Field{id:7,kind:STATUS,label:"Confirmed findings".into(),help:"Distinct cited items confirmed by your moderators. Reports alone do not count.".into(),..Default::default()},
        Field{id:8,kind:STATUS,label:"Moderator status".into(),help:"Personal appointments and network roles, as of the last refresh. These details expire after two minutes.".into(),..Default::default()},
        Field{id:9,kind:LINK,label:"Manage moderators".into(),help:"Review appointments and report access in Civility. No changes are made here.".into(),..Default::default()}
    ]}
}
const WEIGHT: u32 = 2;
fn weight_value(row: Option<&Stored>) -> Value {
    row.and_then(|r| r.values.iter().find(|v| v.id == WEIGHT))
        .cloned()
        .unwrap_or_else(|| Value::number(WEIGHT, 50))
}
pub async fn weight(judge: &str) -> Result<i32> {
    let row = Table::<Stored>::new().get(&account_id(judge)?).await?;
    Ok(weight_value(row.as_ref()).number.clamp(0, 100))
}
fn same_person(a: &str, b: &str) -> bool {
    a == b || matches!((account_id(a),account_id(b)),(Ok(x),Ok(y)) if x==y)
}
pub async fn snapshot(account: String) -> Result<Snapshot> {
    let owner = viewer();
    for _ in 0..super::RETRIES {
        let old = profile(&owner).await?;
        let p = prefs(&old);
        let rule = p
            .rules
            .iter()
            .find(|r| r.app.is_empty() && same_person(&account, &r.author));
        let mut mode = Value::number(1, rule.map_or(0, |r| r.mode.into()));
        mode.inherited = rule.is_none();
        let weight = Table::<Stored>::new().get(&account_id(&account)?).await?;
        let (mut n, mut hidden, mut total) = (0u64, 0u64, 0u64);
        if let Some(d) = directory(&owner).await? {
            for row in d
                .people
                .iter()
                .filter(|r| same_person(&account, &r.author) && day().saturating_sub(r.last) <= 30)
            {
                n += u64::from(row.count);
                hidden += u64::from(row.filtered);
                total += u64::from(row.count) * u64::from(row.risk);
            }
        }
        let [reputation, findings, role] = super::annotations::read(&owner, &account).await?;
        same(&owner)?;
        if profile(&owner).await? != old {
            continue;
        }
        let risk = if n == 0 {
            "No retained checks".to_owned()
        } else {
            format!("{}%", (total * 100 + n * 127) / (n * 255))
        };
        let status = if n == 0 {
            "No retained checks".into()
        } else {
            format!("{n} checked · {hidden} filtered")
        };
        return Ok(Snapshot {
            revision: u64::from(p.version),
            values: vec![
                mode,
                weight_value(weight.as_ref()),
                Value::text(3, risk),
                Value::text(4, status),
                Value::text(5, "/#people"),
                reputation,
                findings,
                role,
                Value::text(
                    9,
                    if account == host::user() {
                        "/#trust".to_owned()
                    } else {
                        format!("/#trust/{account}")
                    },
                ),
            ],
        });
    }
    Err(stale())
}
pub async fn save(edit: Edit) -> Result<Snapshot> {
    let owner = viewer();
    let old = profile(&owner).await?;
    let mut p = prefs(&old);
    if u64::from(p.version) != edit.revision {
        return Err(stale());
    }
    let mut batch = Batch::new();
    match edit.value.id {
        1 => {
            p.rules
                .retain(|r| !r.app.is_empty() || !same_person(&edit.account, &r.author));
            if !edit.value.inherited && edit.value.number != 0 {
                p.rules.push(Rule {
                    app: String::new(),
                    author: edit.account.clone(),
                    mode: edit.value.number as u8,
                });
            }
            if !valid(&p) {
                return Err(Error::new(
                    "Review your Civility account rules before adding another.",
                ));
            }
        }
        WEIGHT => {
            let id = account_id(&edit.account)?;
            let prev = Table::<Stored>::new().get(&id).await?;
            let row = Stored {
                account: id,
                revision: edit.revision + 1,
                values: if edit.value.inherited {
                    vec![]
                } else {
                    vec![edit.value]
                },
            };
            batch = batch.put_if(&row, prev.as_ref());
        }
        _ => return Err(Error::new("Read-only setting.")),
    }
    p.version = p.version.checked_add(1).ok_or_else(stale)?;
    same(&owner)?;
    if host::user().is_empty()
        || !batch
            .put_if(&Profile { owner, prefs: p }, old.as_ref())
            .commit()
            .await?
    {
        return Err(stale());
    }
    super::touch();
    snapshot(edit.account).await
}
