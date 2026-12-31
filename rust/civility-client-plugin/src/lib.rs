//! Civility owns all preferences. Other apps receive only the verdict on
//! their own text. Sensitive settings and observations never become actions.
mod annotations;
use annotations::ContactPublication;
mod contact_settings;
mod contacts;
mod per_contact;
use contact_settings::Stored;
mod policy;
mod reports;
mod signals;
use contacts::ContactChoice;
use policy::*;
use psibase_client_plugin::{
    self as pcp, command::Progress, envelope, host, live::Live, method, table, table::Batch, Error,
    Remote, Result, Signal, Table,
};
use reports::Drafts;
use sha2::{Digest, Sha256};
use signals::SignalChoice;
use std::cell::Cell;

mod interface {
    use super::{Live, Progress, Reputation, Settings, Snapshot, Verdict};
    use civility_trust::ReportCounts;
    psibase_client_plugin::interface! {
        pub trait Api = "civility" {
            fn login(user:String,service:String,chain:String);
            /// A local, read-only classifier entry. The broker supplies the app's identity.
            fn moderate(text:String,author:String,scope:String,item:String,outgoing:bool) -> Verdict;
            fn open_report(author:String,scope:String,item:String,description:String)->bool;
            fn dashboard() -> Snapshot;
            fn network() -> civility_trust::Panel;
            /// Viewer-specific recommendation. No reports or personal settings.
            fn reputation(author:String) -> Reputation;
            /// Active report totals and viewer-specific findings. Use an empty
            /// string for the unused filter. No identities or notes are returned.
            fn report_counts(author:String,link:String) -> ReportCounts;
            fn change(edit:civility_trust::Edit);
            fn screen(request:Vec<u8>)->Vec<u8>;
            fn save(prefs:Settings) -> u32;
            fn forget(app:String,author:String);
            fn preview(text:String,app:String,author:String) -> Verdict;
            fn models() -> Vec<String>;
            fn review(text:String) -> u8;
            fn live(query:Vec<u8>) -> Live;
            fn summary() -> Vec<String>;
            fn cmd_status() -> Progress;
            fn cmd_help() -> Progress;
        }
    }
}
table!(Profile, persistent, String, |row| row.owner.clone());
table!(Directory, persistent, String, |row| row.owner.clone());
table!(Samples, persistent, String, |row| row.key.clone());

struct Civility;
const NAME: &str = "civility";
const RETRIES: usize = 12;
const RETRY: &str = "Your preferences changed. Refresh Civility and try again.";
thread_local! {
    static CHANGE:Signal=Signal::new();
    static SEQUENCE:Cell<u32>=const { Cell::new(0) };
}
#[derive(psio::GraphqlObject)]
struct Revision {
    revision: u32,
}
fn touch() {
    contact_settings::changed();
    SEQUENCE.with(|v| v.set(v.get().wrapping_add(1)));
    CHANGE.with(Signal::notify_all);
}
fn own() -> bool {
    host::service() == NAME
        && host::origin() == NAME
        && host::sender() == envelope::view_address(NAME)
}
fn viewer() -> String {
    format!("{}:{}", host::chain(), host::user())
}
fn day() -> u32 {
    (pcp::now_ms() / 86_400_000) as u32
}
fn key(owner: &str, app: &str, author: &str) -> String {
    format!("{owner}/{app}/{author}")
}
fn same(owner: &str) -> Result<()> {
    if viewer() != owner {
        return Err(Error::new("Account changed."));
    }
    Ok(())
}
async fn profile(owner: &String) -> Result<Option<Profile>> {
    if host::user().is_empty() {
        return Ok(None);
    }
    Table::<Profile>::new().get(owner).await
}
fn prefs(profile: &Option<Profile>) -> Settings {
    profile
        .as_ref()
        .map(|p| p.prefs.clone())
        .unwrap_or_default()
}
async fn directory(owner: &String) -> Result<Option<Directory>> {
    if host::user().is_empty() {
        return Ok(None);
    }
    Table::<Directory>::new().get(owner).await
}
fn tag(parts: &[&str]) -> u64 {
    let mut hash = Sha256::new();
    for p in parts {
        hash.update((p.len() as u32).to_le_bytes());
        hash.update(p.as_bytes());
    }
    let d = hash.finalize();
    u64::from_le_bytes(d[..8].try_into().unwrap())
}

async fn score(text: &str) -> Result<Vec<u8>> {
    let mut scores = vec![0u8; CATEGORIES];
    let mut start = 0;
    while start < text.len() {
        let mut end = (start + 16384).min(text.len());
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        let body = Remote::new("ai")
            .timeout(115_000)
            .call_raw("moderate_text", psio::to_pssz(&(&text[start..end],)))
            .await?;
        let v: Vec<u8> = psio::from_pssz(&body)?;
        if v.len() != CATEGORIES {
            return Err(Error::new("Unexpected classifier response."));
        }
        for (a, b) in scores.iter_mut().zip(v) {
            *a = (*a).max(b);
        }
        if end == text.len() {
            break;
        }
        start = end - 96;
        while !text.is_char_boundary(start) {
            start += 1;
        }
    }
    Ok(scores)
}
async fn review(text: &str, p: &Settings) -> Result<u8> {
    if text.is_empty()
        || text.len() > 8192
        || p.model.is_empty()
        || (p.model != "apple-on-device" && !p.external)
    {
        return Err(Error::new(
            "Select a reviewer and use at most 8 KiB of text.",
        ));
    }
    let answer = Remote::new("ai")
        .timeout(90_000)
        .call_raw("review_text", psio::to_pssz(&(text, &p.model, &p.guidance)))
        .await?;
    let code: u8 = psio::from_pssz(&answer)?;
    if code > 3 {
        return Err(Error::new("Unknown review result."));
    }
    Ok(code)
}
async fn evaluate(
    text: String,
    app: String,
    author: String,
    scope: String,
    item: String,
    outgoing: bool,
    preview: bool,
) -> Result<(Verdict, signals::Context)> {
    if text.len() > 65_536
        || scope.len() > 256
        || item.len() > 512
        || !account(&app)
        || (!author.is_empty() && !account(&author))
    {
        return Err(Error::new("Invalid source or message size."));
    }
    let owner = viewer();
    // The view may opt in to a gray-zone advisory using the existing typed
    // scope. Normalize before sampling so changing views never double-counts.
    let hint = !outgoing && !preview && !item.is_empty() && scope == "message:advisory";
    let scope = if hint { "message".to_owned() } else { scope };
    let mut detected: Option<Vec<u8>> = None;
    let mut reviewed: Option<(u32, u8)> = None;
    for _ in 0..RETRIES {
        same(&owner)?;
        let profile_old = profile(&owner).await?;
        let p = prefs(&profile_old);
        // Personal blocks precede trusted exceptions, classifier preferences
        // and history. A ban is not evidence of an abusive message.
        if !outgoing && contacts::blocked(&owner, &author).await? {
            return Ok((result(&p, HIDE, 0, vec![]), Default::default()));
        }
        let flags = mode(&p, &app, &author);
        if text.trim().is_empty() || !p.enabled || (!outgoing && flags == TRUST) {
            return Ok((result(&p, ALLOW, 0, vec![]), Default::default()));
        }
        let track = !outgoing
            && p.remember
            && !host::user().is_empty()
            && !author.is_empty()
            && author != host::user();
        let personal = key(&owner, &app, &author);
        let table = Table::<Samples>::new();
        let old = if track {
            table.get(&personal).await?
        } else {
            None
        };
        let mut samples = old.clone().unwrap_or(Samples {
            key: personal,
            observations: vec![],
        });
        let today = day();
        samples
            .observations
            .retain(|o| today.saturating_sub(o.day) <= 30);
        let id = tag(&[&owner, &app, &author, &scope, &item]);
        let digest = tag(&[
            &owner,
            &app,
            &author,
            &scope,
            &item,
            &text,
            &MODEL_VERSION.to_string(),
        ]);
        let retain = track && !item.is_empty() && !preview;
        let cached = samples
            .observations
            .iter()
            .find(|o| retain && o.id == id && o.digest == digest);
        let already = cached.is_some();
        let scores = if let Some(o) = cached {
            o.scores.clone()
        } else if let Some(s) = &detected {
            s.clone()
        } else {
            match score(&text).await {
                Ok(s) => {
                    detected = Some(s.clone());
                    s
                }
                Err(_) => return Ok((result(&p, UNAVAILABLE, 0, vec![]), Default::default())),
            }
        };
        same(&owner)?;
        samples.observations.retain(|o| o.id != id);
        let (high, gray) = ambiguous(&p, &scores);
        let context = signals::gather(
            &owner,
            &app,
            &author,
            &item,
            &p,
            flags,
            outgoing,
            &samples.observations,
            &scores,
            text.len() <= 8192,
        )
        .await?;
        let assessment = if !context.benefit
            && !context.confirmed
            && high == 0
            && gray != 0
            && !p.model.is_empty()
            && text.len() <= 8192
        {
            if let Some((version, answer)) = reviewed.filter(|(v, _)| *v == p.version) {
                let _ = version;
                answer
            } else {
                // Never send text to a previously authorized provider after a preference change.
                if profile(&owner).await? != profile_old {
                    continue;
                }
                let answer = review(&text, &p).await.unwrap_or(0);
                reviewed = Some((p.version, answer));
                answer
            }
        } else {
            0
        };
        let mut verdict = if context.tightened && (context.confirmed || assessment != 1) {
            result(&p, p.action, high | gray, scores.clone())
        } else if context.benefit {
            // Preserve the original category mask and scores. The membership
            // explanation is private to Civility's own message tester.
            result(&p, ALLOW, high | gray, scores.clone())
        } else {
            decide(
                &p,
                flags,
                outgoing,
                &samples.observations,
                scores.clone(),
                assessment,
            )
        };
        if hint {
            message_hint(&mut verdict, high, gray, context.benefit, assessment);
        }
        same(&owner)?;
        if profile(&owner).await? != profile_old {
            continue;
        }
        if !retain || already {
            return Ok((verdict, context));
        }
        upsert(
            &mut samples.observations,
            Observation {
                id,
                digest,
                scores,
                filtered: matches!(verdict.action, REVEAL | HIDE),
                day: today,
            },
        );
        let previous = directory(&owner).await?;
        let mut dir = previous.clone().unwrap_or(Directory {
            owner: owner.clone(),
            revision: 0,
            people: vec![],
        });
        dir.people.retain(|r| r.app != app || r.author != author);
        dir.people
            .insert(0, summarize(&app, &author, &samples.observations));
        dir.revision = dir.revision.wrapping_add(1);
        let mut batch = Batch::new();
        if dir.people.len() > MAX_PEERS {
            if let Some(dropped) = dir.people.pop() {
                batch = batch.erase::<Samples>(&key(&owner, &dropped.app, &dropped.author));
            }
        }
        let saved = Profile {
            owner: owner.clone(),
            prefs: p,
        };
        same(&owner)?;
        if batch
            .put_if(&saved, profile_old.as_ref())
            .put_if(&dir, previous.as_ref())
            .put_if(&samples, old.as_ref())
            .commit()
            .await?
        {
            touch();
            return Ok((verdict, context));
        }
    }
    Err(Error::new("Too many changes at once. Try again."))
}
async fn clear(app: &str, author: &str, updated: Option<Settings>) -> Result<u32> {
    if host::user().is_empty() {
        return Err(Error::new("Sign in to save personal preferences."));
    }
    let owner = viewer();
    for _ in 0..RETRIES {
        let old = profile(&owner).await?;
        let previous = directory(&owner).await?;
        let mut p = prefs(&old);
        if let Some(update) = &updated {
            if update.version != p.version {
                return Err(Error::new(RETRY));
            }
            if !valid(update) {
                return Err(Error::new(
                    "Check your model, thresholds, account rules and instruction length.",
                ));
            }
            p = update.clone();
        }
        p.version = p
            .version
            .checked_add(1)
            .ok_or_else(|| Error::new("Version exhausted"))?;
        let mut batch = Batch::new();
        if updated.is_none() || !p.remember {
            if let Some(mut dir) = previous.clone() {
                let mut keep = vec![];
                for who in dir.people {
                    if (app.is_empty() || app == who.app)
                        && (author.is_empty() || author == who.author)
                    {
                        batch = batch.erase::<Samples>(&key(&owner, &who.app, &who.author));
                    } else {
                        keep.push(who);
                    }
                }
                dir.people = keep;
                dir.revision = dir.revision.wrapping_add(1);
                batch = batch.put_if(&dir, previous.as_ref());
            }
        }
        let version = p.version;
        same(&owner)?;
        if batch
            .put_if(
                &Profile {
                    owner: owner.clone(),
                    prefs: p,
                },
                old.as_ref(),
            )
            .commit()
            .await?
        {
            touch();
            return Ok(version);
        }
    }
    Err(Error::new(RETRY))
}
impl interface::ApiHandler for Civility {
    async fn login(&self, _user: String, _service: String, _chain: String) -> Result<()> {
        if host::sender() != envelope::HOST {
            return Err(Error::new("Only the host can sign in."));
        }
        signals::reset();
        annotations::reset();
        Ok(())
    }
    async fn moderate(
        &self,
        text: String,
        author: String,
        scope: String,
        item: String,
        outgoing: bool,
    ) -> Result<Verdict> {
        let source = host::sender();
        let origin = host::origin();
        if source != origin
            || source == NAME
            || source == envelope::HOST
            || envelope::is_view(&source)
        {
            return Err(Error::new(
                "Only a direct application plugin can submit text.",
            ));
        }
        Ok(evaluate(text, source, author, scope, item, outgoing, false)
            .await?
            .0)
    }
    async fn open_report(
        &self,
        author: String,
        scope: String,
        item: String,
        description: String,
    ) -> Result<bool> {
        reports::open(author, scope, item, description).await
    }
    async fn reputation(&self, author: String) -> Result<Reputation> {
        if !account(&author)
            || (!own()
                && (host::origin() != host::sender()
                    || !account(&host::sender())
                    || host::sender() == envelope::HOST))
        {
            return Err(Error::new("A direct app and valid account are required."));
        }
        let mut result = Reputation {
            known: false,
            score: 50,
            voices: 0,
            findings: 0,
            limited: false,
        };
        if host::user().is_empty() {
            return Ok(result);
        }
        let owner = viewer();
        let (row, limited) = signals::record(&owner, &author, true).await?;
        result.limited = limited;
        if let Some(r) = row {
            result.known = true;
            result.score = r.score;
            result.voices = r.voices;
            result.findings = r.findings;
        }
        Ok(result)
    }
    async fn report_counts(
        &self,
        author: String,
        link: String,
    ) -> Result<civility_trust::ReportCounts> {
        let caller = host::sender();
        if (!own()
            && (host::origin() != caller
                || !account(&caller)
                || caller == envelope::HOST
                || (!link.is_empty() && !link.starts_with(&format!("https://{caller}.")))))
            || (author.is_empty() && link.is_empty())
            || (!author.is_empty() && !account(&author))
            || (!link.is_empty() && !civility_trust::valid_citation(&link))
        {
            return Err(Error::new(
                "Supply an account, a direct HTTPS link from your app, or both.",
            ));
        }
        if host::user().is_empty() {
            return Err(Error::new("Sign in to check reports."));
        }
        let owner = viewer();
        signals::totals(&owner, &author, &link).await
    }
    async fn network(&self) -> Result<civility_trust::Panel> {
        if host::user().is_empty() {
            return Err(Error::new("Sign in to use the trust network."));
        }
        let owner = viewer();
        let stamp = (pcp::now_ms(), annotations::epoch());
        // Prepared against civility_trust::Query, verified by the compile_panel test.
        let query = vec![
            245, 138, 216, 120, 221, 226, 131, 155, 112, 1, 0, 0, 1, 0, 0, 0, 1, 0,
        ];
        let reply = host::proxy().read(host::Query::pql(query)).await?;
        same(&owner)?;
        #[derive(psio::PsszPack, psio::PsszUnpack, psio::ToPsszSchema)]
        struct Answer {
            panel: Vec<u8>,
        }
        use psio::graphql::prepared::{self, Answer::Data};
        match prepared::read::<Answer>(&reply.body) {
            Ok(Data {
                data: Some(a),
                errors,
            }) if errors.is_empty() => {
                let panel: civility_trust::Panel = psio::from_pssz(&a.panel)?;
                annotations::panel(&owner, stamp.0, stamp.1, &panel).await;
                same(&owner)?;
                Ok(panel)
            }
            _ => Err(Error::new("The private network query was not available.")),
        }
    }
    async fn change(&self, edit: civility_trust::Edit) -> Result<()> {
        submit_change(edit, None).await
    }
    // The web bridge treats byte values as transferables. Keep addresses and
    // arguments PSSZ across the whole bridge, including nested scores.
    async fn screen(&self, request: Vec<u8>) -> Result<Vec<u8>> {
        let (method, args): (String, Vec<u8>) = psio::from_pssz(&request)?;
        // Map private view intents to an explicit set of typed operations.
        match method.as_str() {
            "signal_status" => Ok(psio::to_pssz(&signals::enabled(&viewer()).await?)),
            "use_signals" => {
                signals::configure(psio::from_pssz(&args)?).await?;
                Ok(vec![])
            }
            "refresh_signals" => {
                signals::reset();
                annotations::clear(&viewer()).await;
                Ok(vec![])
            }
            "default_moderators" => {
                let owner = viewer();
                let stamp = (pcp::now_ms(), annotations::epoch());
                let bytes = signals::fetch(&owner, civility_trust::defaults_request()).await?;
                if !host::user().is_empty() {
                    let names = psio::from_pssz::<Vec<String>>(&bytes)?;
                    annotations::defaults(&owner, stamp.0, stamp.1, &names).await;
                    same(&owner)?;
                }
                Ok(bytes)
            }
            "test_context" => {
                let (text, app, author, link): (String, String, String, String) =
                    psio::from_pssz(&args)?;
                if !link.is_empty() && !signals::public_link(&app, &link) {
                    return Err(Error::new(
                        "Use a supported public permalink from the source app.",
                    ));
                }
                let checked = evaluate(text, app, author, String::new(), link, false, true).await?;
                Ok(psio::to_pssz(&checked))
            }
            "contact_status" => Ok(psio::to_pssz(&contacts::status().await?)),
            "contact_trust" => {
                contacts::configure(psio::from_pssz(&args)?).await?;
                Ok(vec![])
            }
            "draft" => Ok(psio::to_pssz(
                &reports::draft(&psio::from_pssz::<String>(&args)?).await?,
            )),
            "submit_draft" => {
                let (id, edit): (String, civility_trust::Edit) = psio::from_pssz(&args)?;
                reports::submit(&id, edit).await?;
                Ok(vec![])
            }
            "finish" => {
                let (id, accepted) = psio::from_pssz(&args)?;
                reports::finish(id, accepted).await?;
                Ok(vec![])
            }
            "dashboard" => Ok(psio::to_pssz(&self.dashboard().await?)),
            "save" => Ok(psio::to_pssz(&self.save(psio::from_pssz(&args)?).await?)),
            "forget" => {
                let (app, author) = psio::from_pssz(&args)?;
                self.forget(app, author).await?;
                Ok(vec![])
            }
            "models" => Ok(psio::to_pssz(&self.models().await?)),
            "review" => Ok(psio::to_pssz(&self.review(psio::from_pssz(&args)?).await?)),
            "explain" => {
                let (text, app, author) = psio::from_pssz(&args)?;
                let checked =
                    evaluate(text, app, author, String::new(), String::new(), false, true).await?;
                Ok(psio::to_pssz(&(
                    checked.0,
                    checked.1.benefit && checked.1.contact,
                )))
            }
            "preview" => {
                let (text, app, author) = psio::from_pssz(&args)?;
                Ok(psio::to_pssz(&self.preview(text, app, author).await?))
            }
            "counts" => {
                let (author, link) = psio::from_pssz(&args)?;
                Ok(psio::to_pssz(&self.report_counts(author, link).await?))
            }
            "network" => Ok(psio::to_pssz(&self.network().await?)),
            "change" => {
                self.change(psio::from_pssz(&args)?).await?;
                Ok(vec![])
            }
            _ => Err(Error::new("Unknown Civility operation.")),
        }
    }

    async fn dashboard(&self) -> Result<Snapshot> {
        let owner = viewer();
        let p = prefs(&profile(&owner).await?);
        let people = directory(&owner)
            .await?
            .map(|d| {
                d.people
                    .into_iter()
                    .filter(|r| day().saturating_sub(r.last) <= 30)
                    .collect()
            })
            .unwrap_or_default();
        same(&owner)?;
        Ok(Snapshot {
            account: host::user(),
            prefs: p,
            people,
        })
    }
    async fn save(&self, prefs: Settings) -> Result<u32> {
        clear("", "", Some(prefs)).await
    }
    async fn forget(&self, app: String, author: String) -> Result<()> {
        if !app.is_empty() && author.is_empty() {
            return Err(Error::new("Choose a person."));
        }
        clear(&app, &author, None).await.map(|_| ())
    }
    async fn preview(&self, text: String, app: String, author: String) -> Result<Verdict> {
        Ok(
            evaluate(text, app, author, String::new(), String::new(), false, true)
                .await?
                .0,
        )
    }
    async fn models(&self) -> Result<Vec<String>> {
        let reply = Remote::new("ai")
            .call_raw("moderation_models", psio::to_pssz(&()))
            .await?;
        Ok(psio::from_pssz(&reply)?)
    }
    async fn review(&self, text: String) -> Result<u8> {
        review(&text, &prefs(&profile(&viewer()).await?)).await
    }
    async fn live(&self, query: Vec<u8>) -> Result<Live> {
        if query.len() > 128 {
            return Err(Error::new("Invalid dashboard query."));
        }
        let signal = CHANGE.with(Clone::clone);
        pcp::live::serve(&signal, || async {
            let revision = SEQUENCE.with(Cell::get);
            let mut answer = vec![];
            let errors = psio::graphql::execute(&Revision { revision }, &query, &mut answer)
                .map_err(|_| Error::new("Invalid dashboard query."))?;
            if !errors.is_empty() {
                return Err(Error::new("Dashboard query failed."));
            }
            Ok(Live {
                block: revision,
                pending: false,
                followed: true,
                answer,
            })
        })
        .await
    }
    async fn summary(&self) -> Result<Vec<String>> {
        let snapshot = self.dashboard().await?;
        let mut lines = vec![
            format!(
                "{}   •   Policy {}   •   {} sources",
                if snapshot.prefs.enabled {
                    "Active"
                } else {
                    "Paused"
                },
                snapshot.prefs.version,
                snapshot.people.len()
            ),
            format!(
                "{}   •   {} personal rules",
                if snapshot.prefs.action == HIDE {
                    "Hide"
                } else {
                    "Optional show"
                },
                snapshot.prefs.rules.len()
            ),
        ];
        for p in snapshot.people.iter().take(50) {
            lines.push(format!(
                "@{}   {}   {} checked   {} filtered   {}% mean",
                p.author,
                p.app,
                p.count,
                p.filtered,
                p.risk as u32 * 100 / 255
            ));
        }
        Ok(lines)
    }
    async fn cmd_status(&self) -> Result<Progress> {
        Ok(Progress::done(self.summary().await?))
    }
    async fn cmd_help(&self) -> Result<Progress> {
        Ok(Progress::done(vec![
            "clpsi open civility    Private dashboard".into(),
            "clpsi civility status    Show local filter status".into(),
        ]))
    }
}
async fn submit_change(edit: civility_trust::Edit, live: Option<(String, Vec<u8>)>) -> Result<()> {
    if host::user().is_empty() || !own() {
        return Err(Error::new("Sign in to Civility first."));
    }
    let owner = viewer();
    let mut tx = host::transaction();
    if let Some((app, proof)) = live {
        tx.add(method!("liveReport"), psio::to_pssz(&(edit, app, proof)));
    } else {
        tx.add(method!("change"), psio::to_pssz(&(edit,)));
    }
    tx.submit().await?;
    same(&owner)?;
    signals::reset();
    annotations::clear(&owner).await;
    same(&owner)?;
    touch();
    Ok(())
}
async fn dispatch(m: pcp::Incoming) -> Result<Vec<u8>> {
    if contact_settings::handles(&m.method, &m.body) {
        return contact_settings::dispatch(
            &m.method,
            &m.body,
            per_contact::schema,
            per_contact::snapshot,
            per_contact::save,
        )
        .await;
    }
    if !matches!(
        m.method.as_str(),
        "login" | "moderate" | "open_report" | "reputation" | "report_counts"
    ) && !own()
    {
        return Err(Error::new("This action is private to Civility."));
    }
    // CR01 is the Chat evidence variant of open_report. Generic callers
    // retain the original four-string PSSZ contract. Reject bad receipts
    // outright, never reinterpret them as ordinary reports.
    if m.method == "open_report" && host::sender() == "chat" {
        if let Some(bytes) = m.body.strip_prefix(b"CR01") {
            type ChatRequest = (String, String, u64, String, Vec<u8>);
            let (author, room, target, text, proof) = psio::from_pssz::<ChatRequest>(bytes)
                .map_err(|_| Error::new("Invalid Chat evidence."))?;
            let ok = reports::open_chat(author, room, target, text, proof).await?;
            return Ok(psio::to_pssz(&ok));
        }
    }
    interface::api_dispatch(&Civility, &m.method, &m.body).await
}
pcp::export! { contract:4, interfaces:[interface::api::Tag,contact_settings::api::Tag],tables:[Stored,ContactPublication,Profile,Directory,Samples,Drafts,ContactChoice,SignalChoice],
dispatch: |m:pcp::Incoming| async move {dispatch(m).await}, }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn app_binary_abi() {
        let t = (
            "text".to_owned(),
            "alice".to_owned(),
            "room".to_owned(),
            "12".to_owned(),
            false,
        );
        let body = psio::to_pssz(&t);
        let args: interface::api::args::moderate = psio::from_pssz(&body).unwrap();
        assert_eq!(args.text, t.0);
        assert_eq!(args.author, t.1);
        assert_eq!(args.scope, t.2);
        assert_eq!(args.item, t.3);
        assert_eq!(args.outgoing, t.4);
    }
    #[test]
    fn compile_live() {
        use psio::graphql::{schema_of, Query, Variables};
        let schema = schema_of::<Revision>().unwrap();
        let q = Query::new(&schema, "{ revision }", None, &Variables::new(), None).unwrap();
        let mut out = Vec::new();
        assert!(
            psio::graphql::execute(&Revision { revision: 42 }, &q.pql, &mut out)
                .unwrap()
                .is_empty()
        );
        println!("LIVE_BYTES={:?}", q.pql);
    }
}
