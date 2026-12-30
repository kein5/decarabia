use super::*;

const PACKAGE: &str = "demo/ja-asr";
const DEPENDENCY: &str = "demo/logmel";
const MODEL: &str = "demo/ja-asr/asr/model.onnx";

fn fixture(name: &str) -> (Demo, String, PathBuf, PathBuf) {
    let d = Demo::new(name);
    let generation = d.import("a", &d.resolve(), 0);
    let root = d.0.join("a");
    let view = root.join("views").join(&generation).join(MODEL);
    let blob = store::blob_path(&root, &Sha256Digest::from_bytes(&fs::read(&view).unwrap()));
    (d, generation, view, blob)
}

#[test]
fn rebuilds_a_separate_generation_without_the_original_inputs() {
    let (d, old, view, _) = fixture("repair-view");
    d.run("a", &["tag", "add", PACKAGE, "local"], 0);
    let query = [
        "list",
        "--tag",
        "local",
        "--task",
        "asr",
        "--language",
        "ja",
    ];
    let tagged = d.run("a", &query, 0);
    assert!(tagged.contains(PACKAGE));
    for source in ["import", "catalog", "terms"] {
        fs::remove_dir_all(d.0.join(source)).unwrap();
    }
    fs::remove_file(d.0.join("lock")).unwrap();
    fs::remove_file(d.0.join("project")).unwrap();
    fs::write(&view, b"damaged").unwrap();
    d.run("a", &["verify", DEPENDENCY], 5);
    d.run("a", &["repair", DEPENDENCY], 0);
    assert_eq!(fs::read(&view).unwrap(), b"damaged");
    let verified = d.run("a", &["verify", PACKAGE], 0);
    assert!(!verified.ends_with(&old));
    assert_eq!(d.run("a", &["verify", DEPENDENCY], 0), verified);
    let new = verified.split_whitespace().last().unwrap();
    assert_eq!(d.run("a", &query, 0), tagged.replace(&old, new));
    d.run("a", &["repair", PACKAGE], 0);
    assert_eq!(d.run("a", &["verify", PACKAGE], 0), verified);
    assert_eq!(fs::read_dir(d.0.join("a/views")).unwrap().count(), 2);
    assert_eq!(d.run("a", &["doctor"], 0), "ok");
    d.run("a", &["gc"], 0);
    assert!(!view.exists());
    d.run("a", &["verify", PACKAGE], 0);
}

#[test]
fn restores_a_missing_or_corrupt_blob_and_keeps_the_verified_view() {
    let (d, generation, view, blob) = fixture("repair-blob");
    let original = fs::read(&view).unwrap();
    let bad = vec![0; original.len()];
    fs::write(&blob, &bad).unwrap();
    for _ in 0..2 {
        d.run("a", &["repair", PACKAGE], 0);
        assert_eq!(fs::read(&blob).unwrap(), original);
        assert!(d.run("a", &["verify", PACKAGE], 0).ends_with(&generation));
        fs::remove_file(&blob).unwrap();
    }
    d.run("a", &["repair", PACKAGE], 0);
    assert_eq!(fs::read(&blob).unwrap(), original);
    assert_eq!(fs::read_dir(d.0.join("a/views")).unwrap().count(), 1);
    let notice = "excluded from gc: trash/quarantine (1)";
    assert_eq!(d.run("a", &["doctor"], 0), notice);
    d.run("a", &["gc"], 0);
    assert_eq!(d.run("a", &["doctor"], 0), notice);
    let mut trash = fs::read_dir(d.0.join("a/trash/quarantine")).unwrap();
    let saved = trash.next().unwrap().unwrap();
    assert!(trash.next().is_none());
    assert_eq!(fs::read(saved.path()).unwrap(), bad);
    fs::remove_file(saved.path()).unwrap();
    assert_eq!(d.run("a", &["doctor"], 0), "ok");
}

#[test]
fn recovers_the_current_view_and_blob_from_an_older_view_protected_by_gc() {
    let (d, _, prior, blob) = fixture("repair-prior");
    let original = fs::read(&prior).unwrap();
    let hash = Sha256Digest::from_bytes(&fs::read(d.0.join("lock")).unwrap());
    let live = d.import("a", &hash.to_string(), 0);
    fs::remove_dir_all(d.0.join("a/views").join(&live)).unwrap();
    fs::remove_file(&blob).unwrap();
    d.run("a", &["gc"], 2);
    d.run("a", &["repair", PACKAGE], 0);
    assert_eq!(fs::read(&prior).unwrap(), original);
    assert_eq!(fs::read(&blob).unwrap(), original);
    assert!(!d.run("a", &["verify", PACKAGE], 0).ends_with(&live));
    d.run("a", &["gc"], 0);
    assert!(!prior.exists());
    d.run("a", &["verify", PACKAGE], 0);
    assert_eq!(d.run("a", &["doctor"], 0), "ok");
}

#[test]
fn retries_after_repair_is_killed_between_view_publication_and_commit() {
    let (d, donor, prior, blob) = fixture("repair-killed");
    let original = fs::read(&prior).unwrap();
    let hash = Sha256Digest::from_bytes(&fs::read(d.0.join("lock")).unwrap());
    let live = d.import("a", &hash.to_string(), 0);
    let before = d.run("a", &["list"], 0);
    fs::remove_dir_all(d.0.join("a/views").join(&live)).unwrap();
    fs::remove_file(&blob).unwrap();

    let abandoned = kill_repair_after_publication(&d, &donor);
    assert_eq!(d.run("a", &["list"], 0), before);
    let diagnosis = d.run("a", &["doctor"], 0);
    for item in ["unregistered view", "staging"] {
        assert!(
            diagnosis.contains(&format!("{item} \"{abandoned}\"")),
            "{diagnosis}"
        );
    }
    let published = d.0.join("a/views").join(&abandoned).join(MODEL);
    assert_eq!(fs::read(published).unwrap(), original);
    assert_eq!(fs::read(&blob).unwrap(), original);
    for args in [&["gc", "--dry-run"][..], &["gc"]] {
        assert!(d.run("a", args, 2).contains(&live));
        assert_eq!(fs::read(&prior).unwrap(), original);
    }

    d.run("a", &["repair", PACKAGE], 0);
    let verified = d.run("a", &["verify", PACKAGE], 0);
    let current = verified.strip_prefix("verified 3 files in ").unwrap();
    assert_ne!(current, abandoned);
    assert_ne!(current, live);
    assert_eq!(d.run("a", &["repair", DEPENDENCY], 0), verified);
    d.run("a", &["gc"], 0);
    assert!(!prior.exists());
    assert_eq!(d.run("a", &["verify", DEPENDENCY], 0), verified);
}

fn kill_repair_after_publication(d: &Demo, donor: &str) -> String {
    use std::time::{Duration, Instant};

    let root = d.0.join("a");
    let views = root.join("views");
    // SQLite's rollback journal lets a writer start while a reader blocks commit.
    let reader = rusqlite::Connection::open(root.join("db.sqlite3")).unwrap();
    reader
        .execute_batch("BEGIN; SELECT generation FROM current;")
        .unwrap();
    let mut repair = Command::new(env!("CARGO_BIN_EXE_decarabia"))
        .current_dir(&d.0)
        .env("DECARABIA_HOME", &root)
        .args(["repair", PACKAGE])
        .spawn()
        .unwrap();
    let start = Instant::now();
    let published = loop {
        if let Some(status) = repair.try_wait().unwrap() {
            panic!("repair exited before interruption: {status}");
        }
        let other = fs::read_dir(&views)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .find(|name| name != donor);
        if other.is_some() || start.elapsed() > Duration::from_secs(15) {
            break other;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    repair.kill().unwrap();
    let status = repair.wait().unwrap();
    assert!(
        !status.success(),
        "repair completed before interruption: {status}"
    );
    published
        .expect("timed out waiting for a new view")
        .into_string()
        .unwrap()
}

#[test]
fn names_the_unrecoverable_digest_and_preserves_the_registration() {
    let (d, _, view, blob) = fixture("repair-offline");
    let digest = Sha256Digest::from_bytes(&fs::read(&blob).unwrap()).to_string();
    let registered = d.run("a", &["list"], 0);
    fs::write(&view, b"bad view").unwrap();
    fs::write(&blob, b"bad blob").unwrap();
    for _ in 0..2 {
        let error = d.run("a", &["repair", PACKAGE], 5);
        assert!(error.contains(&digest), "{error}");
        assert_eq!(d.run("a", &["list"], 0), registered);
        assert_eq!(fs::read(&view).unwrap(), b"bad view");
        assert!(!blob.exists());
    }
    assert_eq!(
        fs::read_dir(d.0.join("a/trash/quarantine"))
            .unwrap()
            .count(),
        1
    );
}

#[test]
fn keeps_the_newer_owner_of_a_dependency_current_even_after_refresh() {
    let (d, old, view, _) = fixture("repair-owners");
    fs::remove_file(d.0.join("lock")).unwrap();
    fs::write(
        d.0.join("project"),
        "schema_version=1\n[project]\nid='solo'\n[[requirements]]\nid='demo/logmel'\nversion='^1'\nvariant='onnx-cpu'",
    ).unwrap();
    d.run(
        "a",
        &[
            "resolve",
            "project",
            ".",
            "lock",
            "onnxruntime",
            "1.18.0",
            "onnx",
        ],
        0,
    );
    let solo = Sha256Digest::from_bytes(&fs::read(d.0.join("lock")).unwrap());
    let later = d.import("a", &solo.to_string(), 0);
    let db = rusqlite::Connection::open(d.0.join("a/db.sqlite3")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER protect_current BEFORE DELETE ON current
            WHEN OLD.package='demo/logmel' BEGIN SELECT RAISE(ABORT, 'unrelated record'); END;",
    )
    .unwrap();
    fs::remove_file(view).unwrap();
    d.run("a", &["repair", PACKAGE], 0);
    let rebuilt = d.run("a", &["verify", PACKAGE], 0);
    assert!(!rebuilt.ends_with(&old));
    assert!(d.run("a", &["verify", DEPENDENCY], 0).ends_with(&later));
    db.execute_batch("DROP TRIGGER protect_current").unwrap();
    d.run("a", &["remove", DEPENDENCY, "--project", "solo"], 0);
    assert_eq!(d.run("a", &["verify", DEPENDENCY], 0), rebuilt);
    d.run("a", &["remove", PACKAGE, "--project", "voice"], 0);
    assert_eq!(d.run("a", &["list"], 0), "");
}

#[test]
fn refuses_to_rebuild_from_a_changed_lock_or_incomplete_index() {
    for (name, sql, diagnosis) in [
        (
            "bad-lock",
            "UPDATE generations SET lock_text='changed'",
            "stored lock digest mismatch",
        ),
        (
            "bad-index",
            "DELETE FROM files WHERE path='frontend.onnx'",
            "file index mismatch",
        ),
        (
            "bad-pin",
            "UPDATE pins SET digest='wrong'",
            "manifest pin mismatch",
        ),
        (
            "no-approval",
            "UPDATE generations SET accepted_by=NULL",
            "missing approval",
        ),
        (
            "empty-approval",
            "UPDATE generations SET accepted_by=''",
            "missing approval",
        ),
    ] {
        let (d, _, view, blob) = fixture(name);
        let before = d.run("a", &["list"], 0);
        fs::remove_file(&view).unwrap();
        fs::write(&blob, b"damaged").unwrap();
        let db = rusqlite::Connection::open(d.0.join("a/db.sqlite3")).unwrap();
        db.execute(sql, []).unwrap();
        let error = d.run("a", &["repair", PACKAGE], 5);
        assert!(error.contains(diagnosis), "{error}");
        assert_eq!(d.run("a", &["list"], 0), before);
        assert!(!view.exists());
        assert_eq!(fs::read(&blob).unwrap(), b"damaged");
    }
}

#[test]
fn registration_failure_keeps_the_previous_view_and_allows_retry() {
    let (d, _, view, _) = fixture("repair-transaction");
    let before = d.run("a", &["list"], 0);
    fs::write(&view, b"damaged").unwrap();
    let db = rusqlite::Connection::open(d.0.join("a/db.sqlite3")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER stop_repair BEFORE UPDATE OF generation ON owners
        BEGIN SELECT RAISE(ABORT, 'registration failed'); END;",
    )
    .unwrap();
    let error = d.run("a", &["repair", PACKAGE], 4);
    assert!(error.contains("registration failed"), "{error}");
    assert_eq!(d.run("a", &["list"], 0), before);
    assert_eq!(fs::read(&view).unwrap(), b"damaged");
    db.execute_batch("DROP TRIGGER stop_repair;").unwrap();
    d.run("a", &["repair", PACKAGE], 0);
    d.run("a", &["verify", PACKAGE], 0);
    assert_eq!(d.run("a", &["doctor"], 0), "ok");
}

#[cfg(unix)]
#[test]
fn rejects_a_link_in_place_of_a_blob_or_a_view() {
    let (d, _, view, blob) = fixture("repair-link");
    let before = d.run("a", &["list"], 0);
    let saved = d.0.join("outside");
    for copy in [&view, &blob] {
        fs::rename(copy, &saved).unwrap();
        symlink(&saved, copy).unwrap();
        let error = d.run("a", &["repair", PACKAGE], 4);
        assert!(error.contains("link"), "{error}");
        assert!(copy.is_symlink());
        assert_eq!(d.run("a", &["list"], 0), before);
        fs::remove_file(copy).unwrap();
        fs::rename(&saved, copy).unwrap();
    }
    d.run("a", &["verify", PACKAGE], 0);
}

#[test]
fn does_not_infer_approval_or_ownership_without_a_database() {
    let (d, _, view, blob) = fixture("repair-no-db");
    let db = d.0.join("a/db.sqlite3");
    fs::remove_file(&db).unwrap();
    let original = fs::read(&view).unwrap();
    let error = d.run("a", &["repair", PACKAGE], 4);
    assert!(error.contains("database"), "{error}");
    assert!(!db.exists());
    assert_eq!(fs::read(view).unwrap(), original);
    assert_eq!(fs::read(blob).unwrap(), original);
}

#[test]
fn requires_valid_terms_and_reserved_space_before_replacing_a_blob() {
    let (d, _, view, blob) = fixture("repair-safety");
    let root = d.0.join("a");
    let db = rusqlite::Connection::open(root.join("db.sqlite3")).unwrap();
    fs::write(&blob, b"wrong bytes").unwrap();
    fs::create_dir_all(root.join("locks")).unwrap();
    let lock = fs::File::create_new(root.join("locks/gc")).unwrap();
    lock.try_lock().unwrap();
    assert!(d.run("a", &["repair", PACKAGE], 4).contains("lock"));
    drop(lock);
    db.execute_batch("INSERT INTO jobs VALUES('job','downloading',0,NULL);")
        .unwrap();
    assert!(d.run("a", &["repair", PACKAGE], 4).contains("active job"));
    db.execute_batch("UPDATE jobs SET state='interrupted',reserved=9223372036854775807;")
        .unwrap();
    assert!(d.run("a", &["repair", PACKAGE], 4).contains("NO_SPACE"));
    db.execute_batch("DELETE FROM jobs;").unwrap();
    let terms = fs::read_dir(root.join("terms/sha256"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let original = fs::read(&terms).unwrap();
    fs::write(&terms, b"invalid").unwrap();
    assert!(d.run("a", &["repair", PACKAGE], 5).contains("terms"));
    assert_eq!(fs::read(&blob).unwrap(), b"wrong bytes");
    fs::write(&terms, original).unwrap();
    let report = d.run("a", &["repair", PACKAGE], 0);
    assert!(report.contains("trash/quarantine"), "{report}");
    assert_eq!(fs::read(&blob).unwrap(), fs::read(view).unwrap());
}

#[test]
fn a_pinned_size_error_never_quarantines_a_healthy_shared_blob() {
    let (d, _, view, blob) = fixture("repair-size");
    let db = rusqlite::Connection::open(d.0.join("a/db.sqlite3")).unwrap();
    let text: String = db
        .query_row("SELECT lock_text FROM generations", [], |r| r.get(0))
        .unwrap();
    let mut lock: toml::Table = text.parse().unwrap();
    let artifact = lock["packages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .flat_map(|p| p["variant"]["artifacts"].as_array_mut().unwrap())
        .find(|a| a["path"].as_str() == Some("asr/model.onnx"))
        .unwrap();
    let incorrect = artifact["size"].as_integer().unwrap() + 1;
    artifact["size"] = toml::Value::Integer(incorrect);
    let updated = toml::to_string(&lock).unwrap();
    let hash = Sha256Digest::from_bytes(updated.as_bytes()).to_string();
    db.execute(
        "UPDATE generations SET lock_text=?,lock_hash=?",
        [updated, hash],
    )
    .unwrap();
    db.execute(
        "UPDATE files SET size=? WHERE path='asr/model.onnx'",
        [incorrect],
    )
    .unwrap();
    let original = fs::read(&view).unwrap();
    let error = d.run("a", &["repair", PACKAGE], 5);
    assert!(error.contains("size"), "{error}");
    assert_eq!(fs::read(&blob).unwrap(), original);
    assert!(!d.0.join("a/trash/quarantine").exists());
}

#[test]
fn can_use_a_verified_pending_gc_blob_when_the_current_view_is_missing() {
    let (d, _, view, blob) = fixture("repair-gc-blob");
    let root = d.0.join("a");
    let db = rusqlite::Connection::open(root.join("db.sqlite3")).unwrap();
    let bytes = fs::read(&blob).unwrap();
    let digest = Sha256Digest::from_bytes(&bytes).to_string();
    let pending = root.join("trash").join(format!("blob-{digest}"));
    fs::create_dir_all(pending.parent().unwrap()).unwrap();
    db.execute("INSERT INTO garbage VALUES('blob',?)", [digest])
        .unwrap();
    fs::rename(&blob, &pending).unwrap();
    fs::remove_file(view).unwrap();
    d.run("a", &["gc"], 2);
    d.run("a", &["repair", PACKAGE], 0);
    assert_eq!(fs::read(&pending).unwrap(), bytes);
    assert_eq!(fs::read(&blob).unwrap(), bytes);
    d.run("a", &["gc"], 0);
    assert!(!pending.exists());
    d.run("a", &["verify", PACKAGE], 0);
    assert_eq!(d.run("a", &["doctor"], 0), "ok");
}

#[test]
fn preserves_unknown_terms_evidence_and_never_recreates_missing_consent() {
    let d = Demo::new("repair-audit");
    let hash = install_with_unknown_terms(&d);
    let db = rusqlite::Connection::open(d.0.join("a/db.sqlite3")).unwrap();
    let evidence = || {
        db.query_row(
            "SELECT a.package,a.scope,a.lock_hash,a.actor,a.approved_at
         FROM unknown_approvals a JOIN current USING(package,generation)",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            },
        )
        .unwrap()
    };
    let original = evidence();
    assert_eq!(original.2, hash);
    let damage = || {
        let dir = PathBuf::from(d.run("a", &["path", PACKAGE], 0));
        fs::remove_file(dir.join("asr/model.onnx")).unwrap();
    };
    damage();
    d.run("a", &["repair", PACKAGE], 0);
    assert_eq!(evidence(), original);
    let before = d.run("a", &["list"], 0);
    damage();
    db.execute("DELETE FROM unknown_approvals", []).unwrap();
    assert!(
        d.run("a", &["repair", PACKAGE], 5)
            .contains("missing approval")
    );
    assert_eq!(d.run("a", &["list"], 0), before);
    assert_eq!(
        db.query_row("SELECT COUNT(*) FROM unknown_approvals", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        0
    );
}

#[test]
fn refuses_to_move_an_unowned_current_entry_to_the_new_generation() {
    let (d, old, view, _) = fixture("repair-ownership");
    fs::remove_file(view).unwrap();
    let db = rusqlite::Connection::open(d.0.join("a/db.sqlite3")).unwrap();
    db.execute("DELETE FROM owners WHERE package=?", [DEPENDENCY])
        .unwrap();
    let result = d.run("a", &["repair", PACKAGE], 5);
    assert!(result.contains("registration"), "{result}");
    assert_eq!(
        db.query_row(
            "SELECT generation FROM current WHERE package=?",
            [DEPENDENCY],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        old
    );
    assert_eq!(
        db.query_row(
            "SELECT COUNT(*) FROM owners WHERE package=?",
            [DEPENDENCY],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        0
    );
}

#[test]
fn uses_a_view_in_trash_only_when_gc_recorded_the_move() {
    let (d, generation, _, blob) = fixture("repair-gc-view");
    let root = d.0.join("a");
    let expected = fs::read(&blob).unwrap();
    let pending = root.join("trash").join(format!("view-{generation}"));
    fs::create_dir_all(pending.parent().unwrap()).unwrap();
    fs::rename(root.join("views").join(&generation), &pending).unwrap();
    fs::remove_file(&blob).unwrap();
    assert!(
        d.run("a", &["repair", PACKAGE], 5)
            .contains("MISSING_OFFLINE")
    );
    let db = rusqlite::Connection::open(root.join("db.sqlite3")).unwrap();
    db.execute("INSERT INTO garbage VALUES('view',?)", [generation])
        .unwrap();
    d.run("a", &["repair", PACKAGE], 0);
    assert_eq!(fs::read(&blob).unwrap(), expected);
    assert_eq!(fs::read(pending.join(MODEL)).unwrap(), expected);
    d.run("a", &["verify", PACKAGE], 0);
    d.run("a", &["gc"], 0);
    assert!(!pending.exists());
    assert_eq!(d.run("a", &["doctor"], 0), "ok");
}

#[test]
fn readme_repair_commands_recover_a_missing_view_file() {
    let readme = include_str!("../../README.md").replace("\r\n", "\n");
    let commands: Vec<_> = readme
        .split_once("### Repair a registered package\n")
        .unwrap()
        .1
        .split_once("```sh\n")
        .unwrap()
        .1
        .split_once("```")
        .unwrap()
        .0
        .lines()
        .map(|line| {
            line.strip_prefix("decarabia ")
                .unwrap()
                .split_whitespace()
                .collect::<Vec<_>>()
        })
        .collect();
    let [doctor, repair, verify, path] = commands.as_slice() else {
        panic!("expected four repair commands")
    };
    let (d, old, view, blob) = fixture("repair-readme");
    fs::remove_file(&view).unwrap();
    assert!(d.run("a", doctor, 0).contains(&old));
    assert!(d.run("a", repair, 0).contains(&old));
    let verified = d.run("a", verify, 0);
    let generation = verified.strip_prefix("verified 3 files in ").unwrap();
    assert_ne!(generation, old);
    let dir = PathBuf::from(d.run("a", path, 0));
    assert!(dir.ends_with(Path::new(generation).join(PACKAGE)));
    assert_eq!(
        fs::read(dir.join("asr/model.onnx")).unwrap(),
        fs::read(blob).unwrap()
    );
}
