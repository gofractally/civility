//! Local opt-in only. Contacts owns the independent, revocable grant and
//! resolves current account membership. Never persist a membership answer.
use super::*;
use psio::{JsonText, PsszPack, PsszUnpack, ToPsszSchema};

#[derive(Clone, Debug, PartialEq, Eq, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct ContactChoice {
    pub owner: String,
    pub enabled: bool,
}
table!(ContactChoice, persistent, String, |row| row.owner.clone());

async fn ask(method: &str, body: Vec<u8>) -> Result<bool> {
    let timeout = if method == "request_trust" {
        120_000
    } else {
        3_000
    };
    let answer = Remote::new("contacts")
        .timeout(timeout)
        .call_raw(method, body)
        .await?;
    Ok(psio::from_pssz(&answer)?)
}

/// Blocking is the explicit "Block with Civility" choice on this device.
/// No author identifier goes to Contacts before the user has set a block.
/// No address, reason, private text or list is exchanged. As with other local
/// signals, a missing or incompatible Contacts plugin leaves ordinary
/// classification available.
pub async fn blocked(owner: &String, author: &str) -> Result<bool> {
    if host::user().is_empty() || author.is_empty() || author == host::user() {
        return Ok(false);
    }
    let active = ask("has_blocks", psio::to_pssz(&())).await.unwrap_or(false);
    same(owner)?;
    if !active {
        return Ok(false);
    }
    let denied = ask("is_blocked", psio::to_pssz(&(author,)))
        .await
        .unwrap_or(false);
    same(owner)?;
    Ok(denied)
}

pub async fn status() -> Result<u8> {
    if host::user().is_empty() {
        return Ok(1);
    }
    let owner = viewer();
    let choice = Table::<ContactChoice>::new().get(&owner).await?;
    let value = match choice {
        None => 0,
        Some(c) if !c.enabled => 1,
        Some(_)
            if ask("trust_allowed", psio::to_pssz(&()))
                .await
                .unwrap_or(false) =>
        {
            2
        }
        _ => 3,
    };
    same(&owner)?;
    Ok(value)
}

// Only the private Civility screen can request consent. A background
// classification never triggers a permission sheet or requests a list.
pub async fn configure(enabled: bool) -> Result<()> {
    if !own() || host::user().is_empty() {
        return Err(Error::new("Sign in to Civility to change Contacts access."));
    }
    let owner = viewer();
    let table = Table::<ContactChoice>::new();
    let old = table.get(&owner).await?;
    if enabled && !ask("request_trust", psio::to_pssz(&())).await? {
        return Err(Error::new(
            "Contacts access was not granted. Regular filtering remains available.",
        ));
    }
    same(&owner)?;
    if !table
        .put_if(&ContactChoice { owner, enabled }, old.as_ref())
        .await?
    {
        return Err(Error::new(RETRY));
    }
    touch();
    Ok(())
}

pub async fn trusted(owner: &String, author: &str) -> Result<bool> {
    if host::user().is_empty() || author.is_empty() || author == host::user() {
        return Ok(false);
    }
    let table = Table::<ContactChoice>::new();
    let choice = table.get(owner).await?;
    if !choice.as_ref().is_some_and(|c| c.enabled) {
        return Ok(false);
    }
    same(owner)?;
    if !ask("is_contact", psio::to_pssz(&(author,)))
        .await
        .unwrap_or(false)
    {
        return Ok(false);
    }
    // A user may have paused Contacts during the remote lookup.
    let still_enabled = table.get(owner).await? == choice;
    same(owner)?;
    Ok(still_enabled)
}
