//! A draft is a request to show a form, never authority to submit a report.
//! No description, author or item identifier travels in the approval URL.
use super::*;
use psio::{JsonText, PsszPack, PsszUnpack, ToPsszSchema};
#[derive(Default, Clone, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct Draft {
    pub id: String,
    pub app: String,
    pub author: String,
    pub scope: String,
    pub item: String,
    pub description: String,
    pub signature: u64,
    pub expires: u64,
    pub decision: u8,
    // Local preview only. The service authenticates the evidence on submission.
    pub text: Option<String>,
    pub proof: Option<Vec<u8>>,
    pub source: Option<String>,
}
#[derive(Default, Clone, PsszPack, PsszUnpack, ToPsszSchema, JsonText)]
pub struct Drafts {
    pub owner: String,
    pub rows: Vec<Draft>,
}
table!(Drafts, persistent, String, |row| row.owner.clone());

fn request_id() -> Result<String> {
    #[cfg(target_arch = "wasm32")]
    {
        #[link(wasm_import_module = "wasi_snapshot_preview1")]
        extern "C" {
            fn random_get(buf: *mut u8, len: usize) -> i32;
        }
        let mut bytes = [0u8; 16];
        if unsafe { random_get(bytes.as_mut_ptr(), bytes.len()) } != 0 {
            return Err(Error::new("Cannot open a private request."));
        }
        Ok(format!("r{:032x}", u128::from_le_bytes(bytes)))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        Ok(format!("r{}", pcp::now_ms()))
    }
}

pub async fn open(
    author: String,
    scope: String,
    item: String,
    description: String,
) -> Result<bool> {
    let app = host::sender();
    if !account(&app)
        || app == NAME
        || host::origin() != app
        || app == envelope::HOST
        || (!author.is_empty() && !account(&author))
        || scope.len() > 256
        || item.len() > 512
        || description.len() > 2048
    {
        return Err(Error::new("Check the report source and description."));
    }
    present(Draft {
        app,
        author,
        scope,
        item,
        description,
        ..Default::default()
    })
    .await
}

fn invalid() -> Error {
    Error::new("Check the original message, author and app before reporting.")
}

// No delegated app supplies a URL, origin or quoted public text. The trusted
// Civility view supplies its own network's hostname on the final, signed edit.
fn chat_draft(
    sender: &str,
    app: &str,
    author: String,
    room: String,
    target: u64,
    text: String,
    proof: Vec<u8>,
) -> Result<Draft> {
    if sender != "chat"
        || app == NAME
        || app == envelope::HOST
        || !account(app)
        || pcp::AccountNumber::from_text(app).is_none()
        || !account(&author)
        || pcp::AccountNumber::from_text(&author).is_none()
    {
        return Err(invalid());
    }
    let mut d = Draft {
        app: app.into(),
        source: Some("chat".into()),
        author,
        ..Default::default()
    };
    if !room.is_empty() {
        if target == 0 || room.len() > 32 || !text.is_empty() || !proof.is_empty() {
            return Err(invalid());
        }
        d.scope = "message".into();
        d.item = format!("/rooms/{app}/{room}#post-{target}");
        if civility_trust::chat_post_path(&d.item[1..]) != Some((app, room.as_str(), target)) {
            return Err(invalid());
        }
    } else {
        if target != 0
            || app != "oply"
            || text.len() > 1536
            || text.trim().is_empty()
            || proof.len() > 2048
        {
            return Err(invalid());
        }
        d.scope = "live-message".into();
        if !proof.is_empty() {
            // This checks only what would be displayed. Signature and seat
            // ownership are checked by the service in the report transaction.
            if civility_trust::live_text(app, &proof).as_deref() != Some(text.as_str()) {
                return Err(invalid());
            }
            d.proof = Some(proof);
        }
        d.text = Some(text);
    }
    Ok(d)
}

pub async fn open_chat(
    author: String,
    room: String,
    target: u64,
    text: String,
    proof: Vec<u8>,
) -> Result<bool> {
    let request = chat_draft(
        &host::sender(),
        &host::origin(),
        author,
        room,
        target,
        text,
        proof,
    )?;
    present(request).await
}

fn fingerprint(owner: &str, d: &Draft) -> u64 {
    if d.source.is_none() {
        return tag(&[owner, &d.app, &d.author, &d.scope, &d.item, &d.description]);
    }
    // Separate delegated approvals from generic requests, including requests
    // made by the same app with an identical visible author and description.
    let input = psio::to_pssz(&(
        owner,
        &d.app,
        &d.author,
        &d.scope,
        &d.item,
        &d.description,
        &d.source,
        &d.text,
        &d.proof,
    ));
    let hash = Sha256::digest(input);
    u64::from_le_bytes(hash[..8].try_into().unwrap())
}

async fn present(mut request: Draft) -> Result<bool> {
    if host::user().is_empty() {
        return Err(Error::new(
            "Use the guest reporting form or sign in to Civility.",
        ));
    }
    let owner = viewer();
    let signature = fingerprint(&owner, &request);
    let app = request.app.clone();
    let table = Table::<Drafts>::new();
    for _ in 0..RETRIES {
        let old = table.get(&owner).await?;
        let mut d = old.clone().unwrap_or(Drafts {
            owner: owner.clone(),
            rows: vec![],
        });
        let now = pcp::now_ms();
        d.rows.retain(|x| x.expires > now);
        let existing = d
            .rows
            .iter()
            .find(|x| x.signature == signature && x.app == app);
        let id = if let Some(row) = existing {
            if row.decision != 0 {
                let accepted = row.decision == 1;
                d.rows.retain(|x| x.signature != signature || x.app != app);
                same(&owner)?;
                if table.put_if(&d, old.as_ref()).await? {
                    same(&owner)?;
                    return Ok(accepted);
                }
                continue;
            }
            row.id.clone()
        } else {
            if d.rows.len() >= 24 || d.rows.iter().filter(|r| r.app == app).count() >= 4 {
                return Err(Error::new("Finish an open report before starting another."));
            }
            let id = request_id()?;
            request.id = id.clone();
            request.signature = signature;
            request.expires = now + 900_000;
            d.rows.push(request.clone());
            same(&owner)?;
            if !table.put_if(&d, old.as_ref()).await? {
                continue;
            }
            id
        };
        same(&owner)?;
        let _ = host::present("report", id.clone()).await;
        return Err(Error::needs_user(
            NAME,
            &id,
            "Review this report in Civility.",
        ));
    }
    Err(Error::new(RETRY))
}
pub async fn draft(id: &str) -> Result<Draft> {
    let owner = viewer();
    let drafts = Table::<Drafts>::new().get(&owner).await?;
    same(&owner)?;
    drafts
        .unwrap_or_default()
        .rows
        .into_iter()
        .find(|r| r.id == id && r.expires > pcp::now_ms() && r.decision == 0)
        .ok_or_else(|| Error::new("The report was closed or has expired."))
}
fn approved(d: &Draft, edit: &civility_trust::Edit) -> bool {
    use civility_trust::{DEFAULT_REPORT, REPORT, SAFETY};
    if d.source.as_deref() != Some("chat")
        || !matches!(edit.kind, REPORT | DEFAULT_REPORT | SAFETY)
        || edit.value == 0
        || d.author != edit.account
    {
        return false;
    }
    match d.scope.as_str() {
        "message" => {
            !d.item.is_empty()
                && edit.citation.ends_with(&d.item)
                && civility_trust::chat_post(&edit.citation)
                    .is_some_and(|(owner, _, _)| owner == d.app)
        }
        "live-message" => {
            edit.citation.is_empty()
                && d.app == "oply"
                && (d.proof.is_some() || !edit.note.trim().is_empty())
        }
        _ => false,
    }
}

/// Only the trusted Civility view can submit. Never accept proof bytes from
/// the form or turn a rejected proof into testimony as a fallback.
pub async fn submit(id: &str, edit: civility_trust::Edit) -> Result<()> {
    let owner = viewer();
    let d = draft(id).await?;
    same(&owner)?;
    if d.signature != fingerprint(&owner, &d) || !approved(&d, &edit) {
        return Err(invalid());
    }
    let proof = d.proof.map(|proof| (d.app, proof));
    submit_change(edit, proof).await
}

pub async fn finish(id: String, accepted: bool) -> Result<()> {
    let table = Table::<Drafts>::new();
    let owner = viewer();
    for _ in 0..RETRIES {
        let old = table.get(&owner).await?;
        let mut d = old.clone().unwrap_or_default();
        let Some(r) = d.rows.iter_mut().find(|r| r.id == id && r.decision == 0) else {
            return Err(Error::new("Report already closed."));
        };
        r.decision = if accepted { 1 } else { 2 };
        r.description.clear();
        r.scope.clear();
        r.item.clear();
        r.author.clear();
        r.text = None;
        r.proof = None;
        r.source = None;
        let app = r.app.clone();
        r.expires = pcp::now_ms() + 60_000;
        same(&owner)?;
        if !table.put_if(&d, old.as_ref()).await? {
            continue;
        }
        let _ = host::dismiss(id.clone()).await;
        let _ = host::dismiss_to(id, app, "/").await;
        return Ok(());
    }
    Err(Error::new(RETRY))
}

#[cfg(test)]
mod tests {
    use super::*;
    use civility_trust::{Edit, DEFAULT_REPORT};

    fn edit() -> Edit {
        Edit {
            kind: DEFAULT_REPORT,
            account: "alice".into(),
            value: 1,
            ..Default::default()
        }
    }

    #[test]
    fn public_room_uses_only_the_origin_and_exact_post() {
        let request = |sender, app, room: &str, target, text: &str, proof| {
            chat_draft(
                sender,
                app,
                "alice".into(),
                room.into(),
                target,
                text.into(),
                proof,
            )
        };
        let d = request("chat", "oply", "lobby", u64::MAX, "", vec![]).unwrap();
        assert_eq!(d.item, "/rooms/oply/lobby#post-18446744073709551615");
        assert_eq!(d.app, "oply");
        assert!(d.text.is_none() && d.proof.is_none());
        let mut e = edit();
        e.citation = format!("https://chat.example.test{}", d.item);
        assert!(approved(&d, &e));
        e.account = "bob".into();
        assert!(!approved(&d, &e));
        e.account = "alice".into();
        e.citation = e.citation.replace("oply", "shop");
        assert!(!approved(&d, &e));
        e.citation = "https://chat.example.test/rooms/oply/lobby#post-7".into();
        assert!(!approved(&d, &e));
        assert!(request("oply", "oply", "lobby", 9, "", vec![]).is_err());
        assert!(request("chat", "oply", "lobby/../abc", 9, "", vec![]).is_err());
        assert!(request("chat", "oply", "lobby", 0, "", vec![]).is_err());
        assert!(request("chat", "oply", "lobby", 9, "alleged", vec![]).is_err());
        assert!(request("chat", "oply", "lobby", 9, "", vec![0]).is_err());
    }

    #[test]
    fn only_the_exact_binary_message_can_be_reviewed() {
        // Mock structure for local preview, deliberately no valid signature.
        // A service must still verify it before creating evidence.
        let proof = psio::to_pssz(&([0u8; 32], 1u8, [2u8; 16], [3u8; 64], "hello".to_string()));
        let prepare = |app, text: &str, proof| {
            chat_draft(
                "chat",
                app,
                "alice".into(),
                String::new(),
                0,
                text.into(),
                proof,
            )
        };
        let d = prepare("oply", "hello", proof.clone()).unwrap();
        assert!(approved(&d, &edit()));
        assert_eq!(d.text.as_deref(), Some("hello"));
        let decoded: Draft = psio::from_pssz(&psio::to_pssz(&d)).unwrap();
        assert_eq!(decoded.proof.as_deref(), Some(proof.as_slice()));
        assert_eq!(decoded.source.as_deref(), Some("chat"));
        let mut changed = proof.clone();
        changed[55] ^= 1;
        let other = prepare("oply", "hello", changed).unwrap();
        assert_ne!(fingerprint("viewer", &other), fingerprint("viewer", &d));
        assert_ne!(fingerprint("another", &d), fingerprint("viewer", &d));
        assert!(prepare("shop", "hello", proof.clone()).is_err());
        assert!(prepare("oply", "different", proof).is_err());
        assert!(prepare("oply", "hello", vec![1]).is_err());
        assert!(prepare("oply", "hello", vec![1; 2049]).is_err());
        assert!(prepare("oply", &"a".repeat(1537), vec![]).is_err());
        let testimony = prepare("oply", "hello", vec![]).unwrap();
        assert!(testimony.proof.is_none());
        assert!(!approved(&testimony, &edit()));
        let mut e = edit();
        e.note = "I saw this at the table.".into();
        assert!(approved(&testimony, &e));
        e.value = 0;
        assert!(!approved(&testimony, &e));
    }
}
