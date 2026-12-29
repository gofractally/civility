//! This module is the shared decision policy. Scores are bytes, thresholds
//! are percentages. History and Contacts affect incoming decisions only.
use psio::{JsonText, PsszPack, PsszUnpack, ToPsszSchema};

pub const ALLOW: u8 = 0;
pub const WARN: u8 = 1;
pub const REVEAL: u8 = 2;
pub const HIDE: u8 = 3;
pub const UNAVAILABLE: u8 = 4;
pub const TRUST: u8 = 1;
pub const STRICT: u8 = 2;
/// Explicitly use normal filtering even if Contacts would trust this author.
pub const STANDARD: u8 = 3;
pub const MODEL_VERSION: u32 = 1;
pub const MAX_PEERS: usize = 256;
pub const WINDOW: usize = 64;
pub const MAX_RULES: usize = 512;
pub const CATEGORIES: usize = 8;

macro_rules! row {($name:ident {$($field:ident : $type:ty),+ $(,)?}) => {
    #[derive(Clone,Debug,PartialEq,Eq,PsszPack,PsszUnpack,ToPsszSchema,JsonText)]
    pub struct $name {$(pub $field:$type),+}
}}
row!(Rule {
    app: String,
    author: String,
    mode: u8
});
row!(Settings {
    version:u32, enabled:bool, action:u8, thresholds:Vec<u8>, gray:u8,
    remember:bool, adaptive:bool, model:String, guidance:String,
    external:bool, rules:Vec<Rule>
});
row!(Reputation {
    known: bool,
    score: u8,
    voices: u32,
    findings: u32,
    limited: bool
});
row!(Verdict {action:u8,categories:u32,scores:Vec<u8>,policy_version:u32,model_version:u32});
row!(Person {
    app:String,author:String,count:u32,filtered:u32,averages:Vec<u8>,risk:u8,last:u32
});
row!(Observation {id:u64,digest:u64,scores:Vec<u8>,filtered:bool,day:u32});
row!(Directory {owner:String,revision:u32,people:Vec<Person>});
row!(Samples {key:String,observations:Vec<Observation>});
row!(Profile {
    owner: String,
    prefs: Settings
});
row!(Snapshot {account:String,prefs:Settings,people:Vec<Person>});
impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            enabled: true,
            action: REVEAL,
            thresholds: vec![85, 79, 66, 72, 79, 80, 87, 77],
            gray: 23,
            remember: true,
            adaptive: false,
            model: "apple-on-device".into(),
            guidance: String::new(),
            external: false,
            rules: vec![],
        }
    }
}
pub fn account(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-.+_".contains(&b))
}
pub fn valid(p: &Settings) -> bool {
    matches!(p.action, REVEAL | HIDE)
        && p.thresholds.len() == CATEGORIES
        && p.thresholds
            .iter()
            .all(|n| *n == 0 || (20..=100).contains(n))
        && p.gray <= 40
        && p.model.len() <= 192
        && !p.model.chars().any(char::is_control)
        && p.guidance.len() <= 2048
        && (p.model.is_empty() || p.model == "apple-on-device" || p.external)
        && p.rules.len() <= MAX_RULES
        && p.rules.iter().all(|r| {
            (r.app.is_empty() || account(&r.app))
                && account(&r.author)
                && matches!(r.mode, TRUST | STRICT | STANDARD)
        })
}
pub fn mode(p: &Settings, app: &str, author: &str) -> u8 {
    let mut all = 0;
    for r in &p.rules {
        if r.author == author {
            if r.app == app {
                return r.mode;
            }
            if r.app.is_empty() {
                all = r.mode;
            }
        }
    }
    all
}
pub fn summarize(app: &str, author: &str, observations: &[Observation]) -> Person {
    let mut totals = [0u32; CATEGORIES];
    let mut risk = 0u32;
    let mut filtered = 0;
    let mut last = 0;
    for o in observations {
        for (a, b) in totals.iter_mut().zip(&o.scores) {
            *a += *b as u32;
        }
        risk += o.scores.iter().max().copied().unwrap_or(0) as u32;
        filtered += u32::from(o.filtered);
        last = last.max(o.day);
    }
    let n = observations.len() as u32;
    Person {
        app: app.into(),
        author: author.into(),
        count: n,
        filtered,
        averages: totals.into_iter().map(|x| (x / n.max(1)) as u8).collect(),
        risk: (risk / n.max(1)) as u8,
        last,
    }
}
pub(crate) fn percent(score: u8) -> u8 {
    ((u32::from(score) * 100 + 127) / 255) as u8
}
pub fn ambiguous(p: &Settings, scores: &[u8]) -> (u32, u32) {
    let (mut strong, mut gray) = (0, 0);
    for (i, (&score, &limit)) in scores.iter().zip(&p.thresholds).enumerate() {
        if limit == 0 {
            continue;
        }
        let percent = percent(score);
        if percent >= limit {
            strong |= 1 << i;
        } else if percent >= limit.saturating_sub(p.gray).max(10) {
            gray |= 1 << i;
        }
    }
    (strong, gray)
}
pub fn result(p: &Settings, action: u8, categories: u32, scores: Vec<u8>) -> Verdict {
    Verdict {
        action,
        categories,
        scores,
        policy_version: p.version,
        model_version: MODEL_VERSION,
    }
}
/// Borderline conversational language can get the benefit of the doubt.
/// Bit positions match the model schema. Every other category, including
/// harassment, threats and violence, keeps its normal policy even in gray.
pub(crate) const CONVERSATIONAL: u32 = (1 << 0) | (1 << 1) | (1 << 6);
const CONTACT_MARGIN: u8 = 10;
const HIGH_CONFIDENCE: u8 = 95;
pub(crate) fn adaptive_strict(p: &Settings, prior: &[Observation]) -> bool {
    p.remember
        && p.adaptive
        && prior.len() >= 8
        && prior
            .iter()
            .filter(|o| ambiguous(p, &o.scores).0 != 0)
            .count()
            * 100
            >= prior.len() * 40
}

/// Check whether the verdict can change before disclosing even an account
/// identifier to Contacts. A gray-only result with no reviewer already passes.
pub fn contact_candidate(
    p: &Settings,
    flags: u8,
    outgoing: bool,
    prior: &[Observation],
    scores: &[u8],
) -> bool {
    if !p.enabled || flags != 0 || outgoing || p.gray == 0 || scores.len() != CATEGORIES {
        return false;
    }
    let (high, gray) = ambiguous(p, scores);
    let hits = high | gray;
    if hits == 0
        || hits & !CONVERSATIONAL != 0
        || (high == 0 && p.model.is_empty())
        || adaptive_strict(p, prior)
    {
        return false;
    }
    scores.iter().enumerate().all(|(i, &score)| {
        if hits & (1 << i) == 0 {
            return true;
        }
        let ceiling = p.thresholds[i]
            .saturating_add(p.gray.min(CONTACT_MARGIN))
            .min(HIGH_CONFIDENCE);
        percent(score) < ceiling
    })
}

/// A message view can request a visible hint on an unresolved gray match.
/// Keep explicit clearance and contextual trust quiet. Never change visibility.
pub fn message_hint(verdict: &mut Verdict, high: u32, gray: u32, benefit: bool, review: u8) {
    if verdict.action == ALLOW && high == 0 && gray != 0 && !benefit && review == 0 {
        verdict.action = WARN;
    }
}

pub fn decide(
    p: &Settings,
    flags: u8,
    outgoing: bool,
    prior: &[Observation],
    scores: Vec<u8>,
    review: u8,
) -> Verdict {
    if !p.enabled || (!outgoing && flags == TRUST) {
        return result(p, ALLOW, 0, vec![]);
    }
    if scores.len() != CATEGORIES {
        return result(p, UNAVAILABLE, 0, vec![]);
    }
    let (strong, gray) = ambiguous(p, &scores);
    // Exclude the item under review. Use the current preferences to rescore prior
    // messages so changing thresholds does not permanently stigmatize an author.
    let strict = !outgoing && (flags == STRICT || adaptive_strict(p, prior));
    let action = if strong != 0 {
        p.action
    } else if gray == 0 {
        ALLOW
    } else if review == 1 {
        ALLOW
    } else if review == 2 || review == 3 || strict {
        p.action
    } else if outgoing {
        WARN
    } else {
        ALLOW
    };
    result(p, action, strong | gray, scores)
}
pub fn upsert(rows: &mut Vec<Observation>, o: Observation) {
    rows.retain(|prev| prev.id != o.id && o.day.saturating_sub(prev.day) <= 30);
    if rows.len() >= WINDOW {
        rows.remove(0);
    }
    rows.push(o);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn obs(id: u64, s: u8) -> Observation {
        Observation {
            id,
            digest: 42,
            scores: vec![s; 8],
            filtered: false,
            day: 700,
        }
    }
    #[test]
    fn hint_is_limited_to_unresolved_visible_gray_messages() {
        let p = Settings::default();
        for (action, high, gray, benefit, review, expected) in [
            (ALLOW, 0, 1, false, 0, WARN),
            (ALLOW, 0, 0, false, 0, ALLOW),
            (ALLOW, 0, 1, true, 0, ALLOW),
            (ALLOW, 0, 1, false, 1, ALLOW),
            (ALLOW, 1, 0, true, 0, ALLOW),
            (HIDE, 0, 1, false, 0, HIDE),
            (REVEAL, 0, 1, false, 0, REVEAL),
            (UNAVAILABLE, 0, 1, false, 0, UNAVAILABLE),
        ] {
            let mut v = result(&p, action, high | gray, vec![]);
            message_hint(&mut v, high, gray, benefit, review);
            assert_eq!(v.action, expected);
        }
    }
    #[test]
    fn rules_and_gray_zone() {
        let mut p = Settings::default();
        assert!(valid(&p));
        p.model = "external".into();
        assert!(!valid(&p));
        p.model.clear();
        p.rules = vec![
            Rule {
                author: "sam".into(),
                app: String::new(),
                mode: TRUST,
            },
            Rule {
                author: "sam".into(),
                app: "chat".into(),
                mode: STRICT,
            },
        ];
        assert_eq!(mode(&p, "chat", "sam"), STRICT);
        assert_eq!(mode(&p, "forum", "sam"), TRUST);
        p.rules.push(Rule {
            author: "sam".into(),
            app: "wiki".into(),
            mode: STANDARD,
        });
        assert!(valid(&p));
        assert_eq!(mode(&p, "wiki", "sam"), STANDARD);
        assert_eq!(
            decide(&p, STANDARD, false, &[], vec![255; 8], 0).action,
            REVEAL
        );
        assert_eq!(decide(&p, 0, false, &[], vec![135; 8], 0).action, ALLOW);
        assert_eq!(
            decide(&p, STRICT, false, &[], vec![135; 8], 0).action,
            REVEAL
        );
        assert_eq!(
            decide(&p, STRICT, false, &[], vec![135; 8], 1).action,
            ALLOW
        );
        assert_eq!(decide(&p, TRUST, false, &[], vec![255; 8], 0).action, ALLOW);
        p.action = HIDE;
        assert_eq!(decide(&p, 0, false, &[], vec![255; 8], 1).action, HIDE);
        assert_eq!(decide(&p, 0, false, &[], vec![], 0).action, UNAVAILABLE);
    }
    #[test]
    fn contact_policy_boundaries() {
        let mut p = Settings::default();
        let mut scores = [0u8; 8];
        assert!(!contact_candidate(&p, 0, false, &[], &scores));
        scores[1] = 207; // 81%, normally filtered at 79%
        assert_eq!(decide(&p, 0, false, &[], scores.to_vec(), 0).action, REVEAL);
        assert!(contact_candidate(&p, 0, false, &[], &scores));
        for mode in [STRICT, STANDARD, TRUST] {
            assert!(!contact_candidate(&p, mode, false, &[], &scores));
        }
        assert!(!contact_candidate(&p, 0, true, &[], &scores));
        scores[1] = 227; // exactly 89%, no relief
        assert!(!contact_candidate(&p, 0, false, &[], &scores));
        scores[1] = 207;
        p.gray = 2;
        assert!(!contact_candidate(&p, 0, false, &[], &scores));
        p.gray = 0;
        assert!(!contact_candidate(&p, 0, false, &[], &scores));
        p.gray = 23;
        p.adaptive = true;
        assert!(!contact_candidate(
            &p,
            0,
            false,
            &vec![obs(1, 255); 8],
            &scores
        ));
        p.thresholds[1] = 0;
        assert!(!contact_candidate(&p, 0, false, &[], &scores));
        scores[6] = 242; // rounded 95%
        assert!(!contact_candidate(&p, 0, false, &[], &scores));
        scores[6] = 234;
        assert!(contact_candidate(&p, 0, false, &[], &scores));
        for i in [2, 3, 4, 5, 7] {
            scores[i] = 250;
            assert!(!contact_candidate(&p, 0, false, &[], &scores));
            scores[i] = 172;
            assert!(!contact_candidate(&p, 0, false, &[], &scores));
            scores[i] = 0;
        }
        scores[6] = 180;
        assert!(contact_candidate(&p, 0, false, &[], &scores));
        p.model.clear();
        assert!(!contact_candidate(&p, 0, false, &[], &scores));
        assert!(!contact_candidate(&p, 0, false, &[], &[]));
    }
    #[test]
    fn adaptive_limits() {
        let mut p = Settings::default();
        p.adaptive = true;
        let rows = vec![obs(1, 255); 8];
        assert_eq!(
            decide(&p, 0, false, &rows[..7], vec![135; 8], 0).action,
            ALLOW
        );
        assert_eq!(decide(&p, 0, false, &rows, vec![135; 8], 0).action, REVEAL);
        assert_eq!(decide(&p, 0, false, &rows, vec![0; 8], 0).action, ALLOW);
        assert_eq!(decide(&p, 0, true, &rows, vec![135; 8], 0).action, WARN);
        p.thresholds.fill(0);
        assert_eq!(
            decide(&p, STRICT, false, &rows, vec![255; 8], 0).action,
            ALLOW
        );
    }
    #[test]
    fn bounded_unique_history() {
        let mut rows = vec![obs(7, 255)];
        upsert(&mut rows, obs(7, 0));
        assert_eq!(rows.len(), 1);
        for i in 1..130 {
            upsert(&mut rows, obs(i, 123));
        }
        assert_eq!(rows.len(), 64);
        assert_eq!(summarize("chat", "bob", &rows).risk, 123);
        let mut new = obs(400, 17);
        new.day = 731;
        upsert(&mut rows, new);
        assert_eq!(rows.len(), 1);
    }
}
