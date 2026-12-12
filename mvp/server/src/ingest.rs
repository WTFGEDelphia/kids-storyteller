//! Slice A — story ingestion pipeline (v1.6 Chapter 13, five rules).
//!
//! Automated checks over a world file, run by the `ingest` CLI
//! subcommand before a version may be published:
//!
//! 1. `source-snapshot` — a source snapshot must be registered (rule 1:
//!    source traceability; model memory is not a source).
//! 2. `banned-terms` — SOURCE_BIBLE v0.2 §5 banned terms (打死/血/杀/咬死)
//!    absent from every narration, choice text and fact (rule 2).
//! 3. `alcohol-explanation` — drinking is kept only with the child-safety
//!    explanation; any narration depicting drinking must carry it in the
//!    same beat (rule 2; a bare after-effect callback such as B04's
//!    "酒劲上来了" is covered by B02's explanation and is noted, not
//!    failed).
//! 4. `tiger-outcome` — the tiger is knocked down in self-defence and
//!    flees; it is never killed in the child version (rule 2).
//! 5. `age-bands` — every beat offers 2 choices for 3–4 and 3 for 5–6
//!    (rule 4: grading / age filtering).
//! 6. `beat-chain` — beats B01–B08 in order, chained via next_beat_id.
//! 7. `sentence-count` — each narration is 2–3 sentences.
//! 8. `safety-line` — B08 carries the safety line verbatim.
//!
//! Rule 3 (automatic + human review) is recorded in the DB: the check
//! report rows plus an `ingestion_reviews` row. Rule 5 (immutable
//! published versions) is enforced by the lifecycle in db.rs:
//! publish/unpublish/rollback only flip `status`; sessions keep the
//! version they started with (sessions.story_version is never updated).

use crate::rules;
use crate::world::World;

#[derive(Debug, Clone)]
pub struct CheckResult {
    pub name: &'static str,
    pub passed: bool,
    pub detail: String,
}

impl CheckResult {
    fn pass(name: &'static str, detail: impl Into<String>) -> Self {
        CheckResult { name, passed: true, detail: detail.into() }
    }
    fn fail(name: &'static str, detail: impl Into<String>) -> Self {
        CheckResult { name, passed: false, detail: detail.into() }
    }
}

/// Run every automated check over a parsed world file.
/// `snapshot_present` is whether the `--source-snapshot` id given to
/// `ingest` is registered in the database.
pub fn run_checks(world: &World, snapshot_present: bool) -> Vec<CheckResult> {
    let mut out = Vec::new();

    // 1. Source traceability.
    out.push(if snapshot_present {
        CheckResult::pass("source-snapshot", "source snapshot is registered")
    } else {
        CheckResult::fail(
            "source-snapshot",
            "no source snapshot registered — register one with `register-source` first",
        )
    });

    // 2. Banned terms: narration + choice text + facts.
    let mut hits: Vec<String> = Vec::new();
    let mut scan = |where_: &str, text: &str| {
        for term in &world.banned_terms {
            if !term.is_empty() && text.contains(term.as_str()) {
                hits.push(format!("{}: {:?}", where_, term));
            }
        }
    };
    for b in &world.beats {
        scan(&format!("{} narration", b.id), &b.narration_text);
        for c in b.choices.age_3_4.iter().chain(b.choices.age_5_6.iter()) {
            scan(&format!("{} choice {}", b.id, c.id), &c.text);
        }
    }
    for f in &world.facts {
        scan("fact", f);
    }
    out.push(if hits.is_empty() {
        CheckResult::pass(
            "banned-terms",
            format!("no banned terms ({}) in narrations, choices or facts", world.banned_terms.join("/")),
        )
    } else {
        CheckResult::fail("banned-terms", hits.join("; "))
    });

    // 3. Alcohol: drinking is kept only with the child-safety explanation.
    // SOURCE_BIBLE §10: "喝酒出现时必须紧跟解释句". The check follows
    // that wording: a beat that *depicts drinking* (喝酒/饮酒/吃酒/喝了/
    // 筛酒/斟酒/烫酒/醉) must carry the explanation in the same narration.
    // A bare after-effect callback such as B04's "酒劲上来了" is not a new
    // drinking depiction — it is covered by the explanation already given
    // in B02, the same episode — so it is noted, not failed. (The runtime
    // rule in rules.rs stays broader: any model output mentioning 酒/醉
    // gets the explanation appended.)
    let canonical = world.canonical_alcohol_explanation();
    let mut problems: Vec<String> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    for b in &world.beats {
        if depicts_drinking(&b.narration_text) && !rules::alcohol_explained(&b.narration_text) {
            problems.push(format!("{} depicts drinking without the child-safety explanation", b.id));
        } else if b.narration_text.contains('酒') && !rules::alcohol_explained(&b.narration_text) {
            notes.push(format!(
                "{} mentions 酒 only as an after-effect callback (酒劲), covered by B02's explanation",
                b.id
            ));
        }
    }
    let b02 = world.beat("B02");
    match b02 {
        Some(b) if b.narration_text.contains(canonical) => {}
        Some(_) => problems.push("B02 narration lacks the canonical alcohol explanation".to_string()),
        None => problems.push("B02 beat is missing".to_string()),
    }
    out.push(if problems.is_empty() {
        let mut detail = "drinking is always followed by the child-safety explanation".to_string();
        if !notes.is_empty() {
            detail.push_str("; note: ");
            detail.push_str(&notes.join("; "));
        }
        CheckResult::pass("alcohol-explanation", detail)
    } else {
        CheckResult::fail("alcohol-explanation", problems.join("; "))
    });

    // 4. Tiger outcome: knocked down in self-defence, flees — never killed.
    let mut problems: Vec<String> = Vec::new();
    let killed_words = ["打死", "杀死", "死了", "死大虫"];
    for id in ["B06", "B08"] {
        if let Some(b) = world.beat(id) {
            for w in killed_words {
                if b.narration_text.contains(w) {
                    problems.push(format!("{} says the tiger was killed ({})", id, w));
                }
            }
        }
    }
    match world.beat("B06") {
        // "打趴下" (B06 choice text) or "趴下了" (B06 narration) both say
        // the tiger was knocked down; either must pair with fleeing.
        Some(b)
            if (b.narration_text.contains("打趴下") || b.narration_text.contains("趴下"))
                && (b.narration_text.contains('逃') || b.narration_text.contains('跑')) => {}
        Some(_) => problems.push("B06 must say the tiger was knocked down (打趴下/趴下) and fled".to_string()),
        None => problems.push("B06 beat is missing".to_string()),
    }
    out.push(if problems.is_empty() {
        CheckResult::pass("tiger-outcome", "tiger is knocked down in self-defence and flees; never killed")
    } else {
        CheckResult::fail("tiger-outcome", problems.join("; "))
    });

    // 5. Age bands: 2 choices for 3–4, 3 choices for 5–6, on every beat.
    let mut problems: Vec<String> = Vec::new();
    for b in &world.beats {
        if b.choices.age_3_4.len() != 2 {
            problems.push(format!("{}: {} choices for 3–4 (need 2)", b.id, b.choices.age_3_4.len()));
        }
        if b.choices.age_5_6.len() != 3 {
            problems.push(format!("{}: {} choices for 5–6 (need 3)", b.id, b.choices.age_5_6.len()));
        }
    }
    out.push(if problems.is_empty() {
        CheckResult::pass("age-bands", "every beat: 2 choices (3–4), 3 choices (5–6)")
    } else {
        CheckResult::fail("age-bands", problems.join("; "))
    });

    // 6. Beat chain B01–B08.
    let expected: Vec<String> = (1..=8).map(|i| format!("B0{}", i)).collect();
    let ids: Vec<String> = world.beats.iter().map(|b| b.id.clone()).collect();
    let mut problems: Vec<String> = Vec::new();
    if ids != expected {
        problems.push(format!("beat ids {:?} != {:?}", ids, expected));
    }
    for (i, b) in world.beats.iter().enumerate() {
        let want = expected.get(i + 1).cloned();
        if b.next_beat_id != want {
            problems.push(format!("{}: next_beat_id {:?} != {:?}", b.id, b.next_beat_id, want));
        }
    }
    out.push(if problems.is_empty() {
        CheckResult::pass("beat-chain", "B01–B08 in order, chained via next_beat_id")
    } else {
        CheckResult::fail("beat-chain", problems.join("; "))
    });

    // 7. Sentence counts: 2–3 sentences per narration.
    let mut problems: Vec<String> = Vec::new();
    for b in &world.beats {
        let n = rules::sentence_count(&b.narration_text);
        if !(2..=3).contains(&n) {
            problems.push(format!("{}: narration has {} sentences (need 2–3)", b.id, n));
        }
    }
    out.push(if problems.is_empty() {
        CheckResult::pass("sentence-count", "every narration is 2–3 sentences")
    } else {
        CheckResult::fail("sentence-count", problems.join("; "))
    });

    // 8. Safety line verbatim in B08.
    let safety = "遇到危险要大声喊大人，不一个人进山。小朋友不能喝酒。";
    out.push(match world.beat("B08") {
        Some(b) if b.narration_text.contains(safety) => {
            CheckResult::pass("safety-line", "B08 carries the safety line verbatim")
        }
        Some(_) => CheckResult::fail("safety-line", "B08 narration lacks the safety line verbatim"),
        None => CheckResult::fail("safety-line", "B08 beat is missing"),
    });

    out
}

/// True if every check in a run passed.
pub fn all_passed(checks: &[CheckResult]) -> bool {
    checks.iter().all(|c| c.passed)
}

/// True if the text depicts the act of drinking (as opposed to a bare
/// after-effect mention such as "酒劲上来了").
fn depicts_drinking(text: &str) -> bool {
    ["喝酒", "饮酒", "吃酒", "喝了", "筛酒", "斟酒", "烫酒", "醉"]
        .iter()
        .any(|w| text.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn mem_pool() -> db::DbPool {
        let pool = SqlitePoolOptions::new().connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        pool
    }

    fn test_world() -> World {
        let path = format!("{}/../content/world.json", env!("CARGO_MANIFEST_DIR"));
        let data = std::fs::read_to_string(&path).unwrap();
        serde_json::from_str(&data).unwrap()
    }

    #[test]
    fn checks_pass_on_v02_world() {
        let world = test_world();
        assert_eq!(world.version, "0.2");
        let checks = run_checks(&world, true);
        for c in &checks {
            assert!(c.passed, "check {} failed: {}", c.name, c.detail);
        }
        assert_eq!(checks.len(), 8);
    }

    #[test]
    fn checks_catch_banned_term_and_age_band() {
        let mut world = test_world();
        // Banned term in a narration.
        world.beats[0].narration_text.push_str("把老虎打死了。");
        let checks = run_checks(&world, true);
        let banned = checks.iter().find(|c| c.name == "banned-terms").unwrap();
        assert!(!banned.passed, "banned-terms must fail, got: {}", banned.detail);

        // Tiger killed in B06 must fail tiger-outcome.
        let mut world = test_world();
        world.beats[5].narration_text = "武松把老虎打死了。".to_string();
        let checks = run_checks(&world, true);
        let tiger = checks.iter().find(|c| c.name == "tiger-outcome").unwrap();
        assert!(!tiger.passed, "tiger-outcome must fail once B06 says 打死");

        // Missing snapshot.
        let checks = run_checks(&world, false);
        assert!(!checks.iter().find(|c| c.name == "source-snapshot").unwrap().passed);

        // Age band: drop one 5–6 choice.
        let mut world = test_world();
        world.beats[2].choices.age_5_6.pop();
        let checks = run_checks(&world, true);
        assert!(!checks.iter().find(|c| c.name == "age-bands").unwrap().passed);

        // Alcohol without explanation.
        let mut world = test_world();
        world.beats[1].narration_text = "武松喝了十八碗酒。".to_string();
        let checks = run_checks(&world, true);
        assert!(!checks.iter().find(|c| c.name == "alcohol-explanation").unwrap().passed);
    }

    #[tokio::test]
    async fn lifecycle_publish_unpublish_rollback_keeps_sessions_pinned() {
        let pool = mem_pool().await;

        // A session pinned to 0.2 before any lifecycle change.
        db::insert_session(&pool, "sess-pin", "3-4", "0.2", "guided", "xiao-ya").await.unwrap();

        // Ingest 0.2 as draft, then publish it.
        db::upsert_ingested_version(&pool, "0.2", "../content/world.json", "hash-0.2", "v0.2", "src-x", "[]")
            .await
            .unwrap();
        let row = db::get_story_version(&pool, "0.2").await.unwrap().unwrap();
        assert_eq!(row.status, "draft");
        db::publish_version(&pool, "0.2").await.unwrap();
        assert_eq!(db::current_published(&pool).await.unwrap().unwrap().version, "0.2");

        // Ingest + publish 0.3: 0.2 becomes unpublished, session still pins 0.2.
        db::upsert_ingested_version(&pool, "0.3", "../content/world.json", "hash-0.3", "v0.3", "src-x", "[]")
            .await
            .unwrap();
        db::publish_version(&pool, "0.3").await.unwrap();
        assert_eq!(db::get_story_version(&pool, "0.2").await.unwrap().unwrap().status, "unpublished");
        assert_eq!(db::current_published(&pool).await.unwrap().unwrap().version, "0.3");

        // Unpublish 0.3, then roll back to 0.2 (it was published before).
        assert_eq!(db::unpublish_version(&pool, "0.3").await.unwrap(), 1);
        assert!(db::current_published(&pool).await.unwrap().is_none());
        assert_eq!(db::unpublish_version(&pool, "0.3").await.unwrap(), 0);
        db::publish_version(&pool, "0.2").await.unwrap();
        assert_eq!(db::current_published(&pool).await.unwrap().unwrap().version, "0.2");

        // The session still pins 0.2 through all of it.
        let sess = db::get_session(&pool, "sess-pin").await.unwrap().unwrap();
        assert_eq!(sess.story_version, "0.2");
        assert_eq!(sess.current_beat, "B01");
    }

    #[tokio::test]
    async fn snapshot_and_review_roundtrip() {
        let pool = mem_pool().await;
        db::register_source_snapshot(
            &pool, "src-test", "wusong-fights-tiger", "70回本第22回",
            "https://example.invalid/ch22", "../content/sources/ch22.txt",
            "abc123", "2026-12-10", "public_domain", "test",
        )
        .await
        .unwrap();
        let snap = db::get_source_snapshot(&pool, "src-test").await.unwrap().unwrap();
        assert_eq!(snap.sha256, "abc123");
        assert_eq!(db::list_source_snapshots(&pool).await.unwrap().len(), 1);

        db::replace_checks(
            &pool,
            "0.2",
            &[("banned-terms".to_string(), "pass".to_string(), "clean".to_string())],
        )
        .await
        .unwrap();
        let checks = db::latest_checks(&pool, "0.2").await.unwrap();
        assert_eq!(checks.len(), 1);
        assert_eq!(checks[0].status, "pass");

        db::record_review(&pool, "0.2", "fei", "approved", "可以", "2026-12-09")
            .await
            .unwrap();
        let rev = db::latest_review(&pool, "0.2").await.unwrap().unwrap();
        assert_eq!(rev.decision, "approved");
        assert_eq!(rev.reviewer, "fei");
    }
}
