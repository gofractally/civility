//! Replicated trust links and explicit reports. Visibility is enforced on the
//! query path. The chain necessarily carries the underlying signed actions.
use psibase::{native, DbId, KvHandle, KvMode, ServiceWrapper};
use std::cell::OnceCell;
pub struct Db {
    handle: KvHandle,
    prefix: Vec<u8>,
    producers: OnceCell<Vec<String>>,
}
impl Db {
    pub fn new(mode: KvMode) -> Self {
        let prefix = psio::to_key(&SERVICE);
        Self {
            handle: KvHandle::new(DbId::Service, &prefix, mode),
            prefix,
            producers: OnceCell::new(),
        }
    }
    fn key(&self, k: &str) -> Vec<u8> {
        [self.prefix.as_slice(), k.as_bytes()].concat()
    }
}
// Public PSSZ result from Chat's getAppPost action. Resolve a service name
// locally, never a URL host. No write authority or report data flows to Chat.
#[derive(psio::PsszPack, psio::PsszUnpack)]
struct AppPost {
    owner: psibase::AccountNumber,
    room: String,
    id: u64,
    author: psibase::AccountNumber,
    via: psibase::AccountNumber,
    sent: u32,
    text: String,
    transaction: Option<[u8; 32]>,
    proof: Option<Vec<u8>>,
}
impl civility_trust::Store for Db {
    fn chat_message(
        &self,
        owner: &str,
        room: &str,
        id: u64,
    ) -> Option<(String, civility_trust::ChatEvidence)> {
        use psibase::{AccountNumber, MethodNumber};
        let service = AccountNumber::from_exact(owner).ok()?;
        if service.value == 0 || service.to_string() != owner {
            return None;
        }
        let data = psio::to_pssz(&(service, room.to_owned(), id));
        let bytes = native::call(
            SERVICE,
            AccountNumber::from_exact("chat").ok()?,
            MethodNumber::from("getAppPost"),
            &data,
            0,
        )
        .ok()?;
        let post = psio::from_pssz::<Option<AppPost>>(&bytes).ok()??;
        if (post.owner, post.room.as_str(), post.id) != (service, room, id)
            || post.text.is_empty()
            || post.text.len() > 240
            || post.via.value == 0
        {
            return None;
        }
        // Chat checked the 84-byte Vault statement or the legacy 97-byte signature when posting. Keep the original bytes,
        // including the signed reply target, even after the room scrolls past it.
        if let Some(proof) = post.proof.as_deref() {
            let (parent, signed) = psio::from_pssz::<(u64, Vec<u8>)>(proof).ok()?;
            if parent >= id || !matches!(signed.len(), 84 | 97) || post.transaction.is_none() {
                return None;
            }
        }
        Some((
            principal(post.author)?,
            civility_trust::ChatEvidence {
                via: post.via.to_string(),
                sent: post.sent,
                text: post.text,
                transaction: post.transaction.map(Vec::from).unwrap_or_default(),
                proof: post.proof,
            },
        ))
    }

    fn explain_chat(&self, proof: &[u8]) -> Option<(String, String, String)> {
        // Never dispatch to a caller-selected service. Civility trusts only
        // Coinopoly's explainer for this format. Neither the reporter nor
        // the note appears in its arguments.
        use psibase::{AccountNumber, MethodNumber};
        let bytes = native::call(
            SERVICE,
            AccountNumber::from_exact("oply").ok()?,
            MethodNumber::from("explainChat"),
            &psio::to_pssz(&(proof.to_vec(),)),
            0,
        )
        .ok()?;
        let (author, text, context) =
            psio::from_pssz::<(AccountNumber, String, String)>(&bytes).ok()?;
        Some((principal(author)?, text, context))
    }

    fn producers(&self) -> Vec<String> {
        // getProducers reads the active consensus set. Keep this snapshot
        // only for the lifetime of the current action or PQL request.
        self.producers
            .get_or_init(|| {
                psibase::services::producers::Wrapper::call()
                    .getProducers()
                    .into_iter()
                    .filter_map(principal)
                    .collect()
            })
            .clone()
    }
    fn load(&self, k: &str) -> Option<Vec<u8>> {
        native::kv_get_bytes(&self.handle, &self.key(k))
    }
    fn put(&self, k: &str, v: &[u8]) {
        native::kv_put_bytes(&self.handle, &self.key(k), v);
    }
}
pub fn principal(account: psibase::AccountNumber) -> Option<String> {
    if account.value == 0 {
        return None;
    }
    if account.is_hashed() {
        psibase::services::accounts::numbered_name(account)
    } else {
        psibase::services::accounts::Wrapper::call().getAccount(account)?;
        Some(account.to_string())
    }
}
#[psibase::service(name = "civility")]
pub mod service {
    use psibase::*;
    /// Apply an explicit relationship change, rating or report from the signer.
    #[action]
    fn change(edit: civility_trust::Edit) {
        apply(edit, None);
    }

    /// Report an authenticated in-game message without a public link.
    /// Pass the same subject, reason, optional note and routing as change.
    /// Coinopoly verifies the original proof and supplies the author, exact
    /// message and session. Submitting puts the proof in chain history.
    /// Use change for later edits and withdrawal.
    #[action]
    fn liveReport(edit: civility_trust::Edit, app: String, proof: Vec<u8>) {
        apply(edit, Some((app, proof)));
    }

    fn apply(edit: civility_trust::Edit, attachment: Option<(String, Vec<u8>)>) {
        let Some(sender) = crate::principal(get_sender()) else {
            abort_message("Sign in to Civility.")
        };
        let registered = AccountNumber::from_exact(&edit.account)
            .ok()
            .and_then(crate::principal);
        if registered.as_deref() != Some(&edit.account) {
            abort_message("Use the registered account name.");
        }
        let at = seconds_of(services::transact::Wrapper::call().currentBlock().time).ticks() as u32;
        let db = crate::Db::new(KvMode::ReadWrite);
        let result = match attachment {
            Some((app, proof)) => civility_trust::live_report(&db, &sender, edit, app, proof, at),
            None => civility_trust::change(&db, &sender, edit, at),
        };
        if let Err(e) = result {
            abort_message(e);
        }
    }
}
