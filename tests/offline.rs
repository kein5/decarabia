use decarabia::{integrity::Sha256Digest, store};
#[cfg(unix)]
use std::os::unix::fs::symlink;
#[cfg(windows)]
use std::os::windows::fs::symlink_file as symlink;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

struct Demo(PathBuf);
impl Drop for Demo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Demo {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("decarabia-{name}-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(
            dir.join("project"),
            r#"schema_version = 1
[project]
id = "voice"
[[requirements]]
id = "demo/ja-asr"
variant = "onnx-cpu"
version = "^1"
"#,
        )
        .unwrap();
        for file in [
            "catalog/ja-asr.toml",
            "catalog/logmel.toml",
            "terms/ja-asr.txt",
            "terms/logmel.txt",
            "import/ja-asr/asr/config.json",
            "import/ja-asr/asr/model.onnx",
            "import/logmel/frontend.onnx",
        ] {
            let dest = dir.join(file);
            fs::create_dir_all(dest.parent().unwrap()).unwrap();
            fs::copy(Path::new("tests/fixtures/demo").join(file), dest).unwrap();
        }
        Self(dir)
    }
    fn run(&self, home: &str, args: &[&str], code: i32) -> String {
        self.run_with(Path::new(env!("CARGO_BIN_EXE_decarabia")), home, args, code)
    }
    fn run_with(&self, bin: &Path, home: &str, args: &[&str], code: i32) -> String {
        let out = Command::new(bin)
            .current_dir(&self.0)
            .env("DECARABIA_HOME", self.0.join(home))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{bin:?} {args:?} {out:?}");
        String::from_utf8(if code == 0 { out.stdout } else { out.stderr })
            .unwrap()
            .trim()
            .into()
    }
    fn resolve(&self) -> String {
        let output = self.run(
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
        for item in [
            "demo/ja-asr 1.2.0",
            "demo/logmel 1.0.3",
            "67109006",
            "Compatible",
            "CONSENT_REQUIRED demo/ja-asr",
        ] {
            assert!(output.contains(item), "{output}");
        }
        let hash = Sha256Digest::from_bytes(&fs::read(self.0.join("lock")).unwrap()).to_string();
        assert!(output.contains(&hash));
        hash
    }
    fn resolve_second_project(&self) -> String {
        fs::remove_file(self.0.join("lock")).unwrap();
        let project = self.0.join("project");
        let text = fs::read_to_string(&project).unwrap();
        fs::write(project, text.replace("voice", "second")).unwrap();
        self.resolve()
    }
    fn import(&self, home: &str, hash: &str, code: i32) -> String {
        self.run(
            home,
            &["import", "project", ".", "lock", "import", "--accept", hash],
            code,
        )
    }
}
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn import_preserves_v0_1_0_lock_and_verifies_both_packages() {
    let d = Demo::new("legacy-lock");
    let original = include_bytes!("fixtures/v0.1.0-linux-x86_64.lock");
    let lock = d.0.join("lock");
    fs::write(&lock, original).unwrap();
    let hash = Sha256Digest::from_bytes(original).to_string();
    d.import("a", &hash, 0);
    for package in ["demo/ja-asr", "demo/logmel"] {
        d.run("a", &["verify", package], 0);
    }
    assert_eq!(fs::read(lock).unwrap().as_slice(), original);
}

fn copy_store(src: &Path, dest: &Path) {
    fs::create_dir(dest).unwrap();
    for entry in fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let target = dest.join(entry.file_name());
        let kind = entry.file_type().unwrap();
        if kind.is_dir() {
            copy_store(&entry.path(), &target);
        } else {
            assert!(kind.is_file());
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
#[ignore = "requires DECARABIA_V010_BIN pointing to the v0.1.0 executable"]
fn legacy_store_roundtrip() {
    let old = PathBuf::from(std::env::var_os("DECARABIA_V010_BIN").unwrap());
    assert!(old.is_absolute());
    let d = Demo::new("legacy-store");
    let legacy = |args: &[&str]| d.run_with(&old, "a", args, 0);
    legacy(&[
        "resolve",
        "project",
        ".",
        "old.lock",
        "onnxruntime",
        "1.18.0",
        "onnx",
    ]);
    let original = fs::read(d.0.join("old.lock")).unwrap();
    let hash = Sha256Digest::from_bytes(&original).to_string();
    let import = [
        "import", "project", ".", "old.lock", "import", "--accept", &hash,
    ];
    let first = legacy(&import);
    assert!(!first.is_empty());
    let verify = ["verify", "demo/ja-asr"];

    let home = d.0.join("a");
    let backup = d.0.join("backup");
    fs::rename(&home, &backup).unwrap();
    copy_store(&backup, &home);
    let db = rusqlite::Connection::open(store::database_path(&home)).unwrap();
    db.execute_batch("CREATE VIEW owners AS SELECT package, generation FROM current WHERE 0;")
        .unwrap();
    drop(db);
    assert!(d.run("a", &["list"], 4).contains("owners"));
    let db = rusqlite::Connection::open(store::database_path(&home)).unwrap();
    let rolled_back: bool = db
        .query_row(
            "SELECT NOT EXISTS (SELECT 1 FROM sqlite_schema WHERE name='jobs')
             AND (SELECT count(*) FROM current WHERE generation=?
                  AND package IN ('demo/ja-asr','demo/logmel'))=2",
            [&first],
            |row| row.get(0),
        )
        .unwrap();
    assert!(rolled_back);
    drop(db);
    fs::rename(&home, d.0.join("failed")).unwrap();
    copy_store(&backup, &home);
    assert!(legacy(&verify).ends_with(&first));
    assert!(legacy(&["verify", "demo/logmel"]).ends_with(&first));
    assert!(d.run("a", &verify, 0).ends_with(&first));
    assert_eq!(d.resolve(), hash);
    assert_eq!(fs::read(d.0.join("lock")).unwrap(), original);
    let second = d.run("a", &import, 0);
    assert!(!second.is_empty());
    assert_ne!(first, second);
    assert!(d.run("a", &verify, 0).ends_with(&second));
    d.run("a", &["remove", "demo/ja-asr", "--project", "voice"], 0);
    d.run("a", &["gc"], 0);
    for package in ["demo/ja-asr", "demo/logmel"] {
        let args = ["verify", package];
        assert!(d.run("a", &args, 0).ends_with(&first));
        assert!(legacy(&args).ends_with(&first));
    }
    assert_eq!(fs::read(d.0.join("old.lock")).unwrap(), original);
}

#[test]
fn reproduce_and_check_two_independent_stores() {
    let d = Demo::new("roundtrip");
    let hash = d.resolve();
    for home in ["a", "b"] {
        assert!(
            d.run(home, &["import", "project", ".", "lock", "import"], 3)
                .contains("CONSENT_REQUIRED")
        );
        assert!(!d.0.join(home).join("blobs").exists());
        d.import(home, &hash, 0);
        let list = d.run(home, &["list"], 0);
        assert!(list.contains("demo/logmel 1.0.3") && list.contains("demo/ja-asr 1.2.0"));
        d.run(home, &["verify", "demo/ja-asr"], 0);
        for (name, file) in [
            ("ja-asr", "asr/model.onnx"),
            ("ja-asr", "asr/config.json"),
            ("logmel", "frontend.onnx"),
        ] {
            let dir = PathBuf::from(d.run(home, &["path", &format!("demo/{name}")], 0));
            assert!(dir.is_absolute());
            assert_eq!(
                fs::read(dir.join(file)).unwrap(),
                fs::read(d.0.join("import").join(name).join(file)).unwrap()
            );
        }
    }
    let view = PathBuf::from(d.run("a", &["path", "demo/logmel"], 0)).join("frontend.onnx");
    let mut bytes = fs::read(&view).unwrap();
    let blob = store::blob_path(&d.0.join("a"), &Sha256Digest::from_bytes(&bytes));
    bytes[0] ^= 1;
    fs::write(&view, &bytes).unwrap();
    assert_ne!(fs::read(&blob).unwrap(), bytes);
    assert!(
        d.run("a", &["verify", "demo/ja-asr"], 5)
            .contains("demo/logmel/frontend.onnx")
    );
    fs::write(&view, fs::read(&blob).unwrap()).unwrap();
    fs::write(blob, bytes).unwrap();
    assert!(d.run("a", &["verify", "demo/logmel"], 5).contains("blob"));
    d.run("b", &["verify", "demo/ja-asr"], 0);
}

#[test]
fn reimport_rebuilds_a_damaged_view_from_intact_blobs() {
    let d = Demo::new("view-recovery");
    let hash = d.resolve();
    let first = d.import("a", &hash, 0);
    let model_path =
        || PathBuf::from(d.run("a", &["path", "demo/ja-asr"], 0)).join("asr/model.onnx");
    let old = model_path();
    let bytes = fs::read(&old).unwrap();
    let mut damaged = bytes.clone();
    damaged[0] ^= 1;
    fs::write(&old, &damaged).unwrap();
    let blob = store::blob_path(&d.0.join("a"), &Sha256Digest::from_bytes(&bytes));
    assert_eq!(fs::read(blob).unwrap(), bytes);
    assert!(
        d.run("a", &["verify", "demo/ja-asr"], 5)
            .contains("model.onnx")
    );

    fs::remove_dir_all(d.0.join("import")).unwrap();
    fs::create_dir(d.0.join("import")).unwrap();
    d.import("empty", &hash, 4);
    let second = d.import("a", &hash, 0);
    assert_ne!(first, second);
    let current = model_path();
    assert_ne!(old, current);
    assert_eq!(fs::read(current).unwrap(), bytes);
    assert_eq!(fs::read(old).unwrap(), damaged);
    for package in ["demo/ja-asr", "demo/logmel"] {
        assert_eq!(
            d.run("a", &["verify", package], 0),
            format!("verified 3 files in {second}")
        );
    }
}

#[test]
fn recover_from_an_intact_view_when_the_blob_is_damaged() {
    let d = Demo::new("blob-recovery");
    let hash = d.resolve();
    let original = d.import("a", &hash, 0);
    let package = PathBuf::from(d.run("a", &["path", "demo/ja-asr"], 0));
    let model = package.join("asr/model.onnx");
    let bytes = fs::read(&model).unwrap();
    let digest = Sha256Digest::from_bytes(&bytes);
    let blob = store::blob_path(&d.0.join("a"), &digest);
    let mut damaged = bytes.clone();
    damaged[0] ^= 1;
    fs::write(&blob, &damaged).unwrap();
    assert!(d.import("a", &hash, 5).contains(&digest.to_string()));

    fs::rename(d.0.join("import"), d.0.join("aside")).unwrap();
    fs::create_dir(d.0.join("b")).unwrap();
    let source = package.parent().unwrap().to_str().unwrap();
    let recovered = d.run(
        "b",
        &["import", "project", ".", "lock", source, "--accept", &hash],
        0,
    );
    assert!(!recovered.is_empty());
    let listing = d.run("b", &["list"], 0);
    for id in ["demo/ja-asr", "demo/logmel"] {
        assert!(
            listing
                .lines()
                .any(|line| line.split_whitespace().next() == Some(id)
                    && line.split_whitespace().nth(3) == Some(recovered.as_str()))
        );
        assert_eq!(
            d.run("b", &["verify", id], 0),
            format!("verified 3 files in {recovered}")
        );
    }
    assert_eq!(d.run("b", &["doctor"], 0), "ok");
    assert_eq!(fs::read(&model).unwrap(), bytes);
    assert_eq!(fs::read(blob).unwrap(), damaged);
    assert!(d.run("a", &["doctor"], 0).contains(&original));
}

#[test]
fn verify_and_doctor_report_a_damaged_stored_lock() {
    let d = Demo::new("stored-lock");
    let hash = d.resolve();
    let generation = d.import("a", &hash, 0);
    let db = rusqlite::Connection::open(store::database_path(&d.0.join("a"))).unwrap();
    db.execute(
        "UPDATE generations SET lock_text = lock_text || '# private marker' WHERE generation = ?",
        [&generation],
    )
    .unwrap();

    let verify = d.run("a", &["verify", "demo/ja-asr"], 5);
    let doctor = d.run("a", &["doctor"], 0);
    assert!(doctor.contains(&generation));
    for report in [verify, doctor] {
        assert!(report.contains("stored lock digest mismatch"), "{report}");
        assert!(!report.contains("private marker"));
    }

    let view = PathBuf::from(d.run("a", &["path", "demo/logmel"], 0));
    fs::remove_file(view.join("frontend.onnx")).unwrap();
    let report = d.run("a", &["verify", "demo/ja-asr"], 5);
    assert!(report.contains("stored lock digest mismatch"));
    assert!(report.contains("demo/logmel/frontend.onnx"));
}

#[test]
fn bad_last_file_never_becomes_visible() {
    let d = Demo::new("bad");
    let hash = d.resolve();
    let file = d.0.join("import/logmel/frontend.onnx");
    let mut bytes = fs::read(&file).unwrap();
    let blob = store::blob_path(&d.0.join("a"), &Sha256Digest::from_bytes(&bytes));
    bytes[0] ^= 1;
    fs::write(file, bytes).unwrap();
    assert!(d.import("a", &hash, 5).contains("frontend.onnx"));
    assert!(!blob.exists());
    assert_eq!(d.run("a", &["list"], 0), "");
    d.run("a", &["path", "demo/ja-asr"], 2);
}

#[test]
fn import_checks_unregistered_blobs_before_reuse() {
    let d = Demo::new("unregistered-blob");
    let hash = d.resolve();
    let source = d.0.join("import/ja-asr/asr/config.json");
    let bytes = fs::read(&source).unwrap();
    let digest = Sha256Digest::from_bytes(&bytes);
    let seed = |home: &str, contents: &[u8]| {
        assert_eq!(d.run(home, &["list"], 0), "");
        let blob = store::blob_path(&d.0.join(home), &digest);
        fs::create_dir_all(blob.parent().unwrap()).unwrap();
        fs::write(&blob, contents).unwrap();
        let report = d.run(home, &["doctor"], 0);
        assert!(
            report.contains("unregistered blob") && report.contains(&digest.to_string()),
            "{report}"
        );
        blob
    };

    let mut damaged = bytes.clone();
    damaged[0] ^= 1;
    let blob = seed("damaged", &damaged);
    assert!(d.import("damaged", &hash, 5).contains(&digest.to_string()));
    assert_eq!(d.run("damaged", &["list"], 0), "");
    assert_eq!(fs::read(blob).unwrap(), damaged);

    seed("intact", &bytes);
    fs::remove_file(source).unwrap();
    assert!(d.import("empty", &hash, 4).contains("config.json"));
    let generation = d.import("intact", &hash, 0);
    assert_eq!(
        d.run("intact", &["verify", "demo/ja-asr"], 0),
        format!("verified 3 files in {generation}")
    );
    assert_eq!(d.run("intact", &["doctor"], 0), "ok");
}

#[test]
fn stale_inputs_and_wrong_approval_cannot_publish() {
    let d = Demo::new("stale");
    let hash = d.resolve();
    d.import("a", "wrong", 3);
    for file in ["lock", "project", "catalog/logmel.toml", "terms/ja-asr.txt"] {
        let path = d.0.join(file);
        let original = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{original}\n# changed")).unwrap();
        d.import("a", &hash, 2);
        fs::write(path, original).unwrap();
    }
    assert!(!d.0.join("a/blobs").exists());
    d.import("a", &hash, 0);
    d.run("a", &["import", "project", ".", "lock", "import"], 3);
}

#[test]
fn pickle_dependency_cannot_create_a_lock() {
    let d = Demo::new("pickle-dependency");
    let path = d.0.join("catalog/logmel.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    for changed in [
        manifest.replace("/frontend.onnx", "/frontend.pth"),
        manifest
            .replace("format = \"onnx\"", "format = 'other'")
            .replace("/frontend.onnx", "/frontend%2Ebin"),
    ] {
        fs::write(&path, changed).unwrap();
        let error = d.run(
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
            2,
        );
        assert!(error.contains("source.\"url\""), "{error}");
        assert!(!d.0.join("lock").exists());
    }
}

#[test]
fn incompatible_dependency_or_cycle_leaves_no_lock() {
    let d = Demo::new("incompatible");
    let path = d.0.join("catalog/logmel.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    for (changed, reason) in [
        (manifest.replace("x86_64", "other"), "Incompatible"),
        (manifest.replace(">=1.18.0", ">1.18.0"), "Incompatible"),
        (
            format!(
                "{manifest}\n[[variants.dependencies]]\nrole='back'\nid='demo/ja-asr'\nversion='^1'\nvariant='onnx-cpu'\n"
            ),
            "dependency cycle",
        ),
    ] {
        fs::write(&path, changed).unwrap();
        let error = d.run(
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
            2,
        );
        assert!(
            error.contains(reason) && error.contains("demo/logmel"),
            "{error}"
        );
        assert!(!d.0.join("lock").exists());
    }
}

#[test]
fn interrupted_registration_preserves_previous_generation() {
    let d = Demo::new("rollback");
    let hash = d.resolve();
    d.import("a", &hash, 0);
    let old = d.run("a", &["path", "demo/ja-asr"], 0);
    let list = d.run("a", &["list"], 0);
    // Force a transaction failure after the view rename, before registration.
    let db = rusqlite::Connection::open(store::database_path(&d.0.join("a"))).unwrap();
    db.execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON current BEGIN SELECT RAISE(ABORT,'interrupted'); END;").unwrap();
    assert!(d.import("a", &hash, 4).contains("interrupted"));
    assert_eq!(d.run("a", &["list"], 0), list);
    assert_eq!(d.run("a", &["path", "demo/ja-asr"], 0), old);
    d.run("a", &["verify", "demo/ja-asr"], 0);
}

#[test]
fn changed_release_cannot_replace_an_installed_pin() {
    let d = Demo::new("pins");
    let hash = d.resolve();
    d.import("a", &hash, 0);
    let old = d.run("a", &["list"], 0);
    fs::remove_file(d.0.join("lock")).unwrap();
    let path = d.0.join("catalog/logmel.toml");
    let changed = format!("{}\n# edited", fs::read_to_string(&path).unwrap());
    fs::write(path, changed).unwrap();
    let next = d.resolve();
    assert!(d.import("a", &next, 2).contains("demo/logmel"));
    assert_eq!(d.run("a", &["list"], 0), old);
}

#[test]
fn gc_preserves_manifest_pins_after_the_last_registration_is_removed() {
    let d = Demo::new("gc-pins");
    let hash = d.resolve();
    let first = d.import("a", &hash, 0);
    d.run("a", &["remove", "demo/ja-asr"], 0);
    assert_eq!(
        d.run("a", &["gc"], 0),
        "4 objects, views 71 bytes, blobs 71 bytes"
    );
    assert!(!d.0.join("a/views").join(&first).exists());

    let lock = d.0.join("lock");
    let saved = d.0.join("original.lock");
    fs::rename(&lock, &saved).unwrap();
    for (name, version) in [("ja-asr", "1.2.0"), ("logmel", "1.0.3")] {
        let path = d.0.join(format!("catalog/{name}.toml"));
        let manifest = fs::read_to_string(&path).unwrap();
        fs::write(&path, format!("{manifest}\n")).unwrap();
        let changed = d.resolve();
        assert_ne!(changed, hash);

        let package = format!("demo/{name}");
        let fresh = format!("fresh-{name}");
        let imported = d.import(&fresh, &changed, 0);
        assert_eq!(
            d.run(&fresh, &["verify", &package], 0),
            format!("verified 3 files in {imported}")
        );
        assert_eq!(
            d.import("a", &changed, 2),
            format!("manifest changed for {package} {version}")
        );
        assert!(d.run("a", &["list"], 0).is_empty());
        assert_eq!(d.run("a", &["doctor"], 0), "ok");
        fs::write(path, manifest).unwrap();
        fs::remove_file(&lock).unwrap();
    }

    fs::rename(saved, lock).unwrap();
    let restored = d.import("a", &hash, 0);
    assert_ne!(first, restored);
    for package in ["demo/ja-asr", "demo/logmel"] {
        assert_eq!(
            d.run("a", &["verify", package], 0),
            format!("verified 3 files in {restored}")
        );
    }
}

#[test]
fn file_terms_on_the_highest_matching_release_need_explicit_approval() {
    let d = Demo::new("scope");
    fs::write(d.0.join("project"),"schema_version=1\n[project]\nid='test'\n[[requirements]]\nid='demo/logmel'\nversion='^1'\nvariant='onnx-cpu'").unwrap();
    let original = fs::read_to_string(d.0.join("catalog/logmel.toml")).unwrap();
    let body = b"Terms for this file only";
    let digest = Sha256Digest::from_bytes(body);
    fs::write(d.0.join(format!("terms/{digest}.txt")), body).unwrap();
    fs::write(d.0.join("catalog/new.toml"),format!("{}\n[variants.artifacts.license]\nexpression='MIT'\nurl='https://example.org/file'\ntext_sha256='{digest}'\nrequires_acceptance=true\nredistribution='unknown'\n",original.replace("1.0.3","1.1.0"))).unwrap();
    fs::copy(d.0.join("terms/logmel.txt"), d.0.join("terms/new.txt")).unwrap();
    fs::rename(d.0.join("import/logmel"), d.0.join("import/new")).unwrap();
    let summary = d.run(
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
    assert!(summary.contains("demo/logmel 1.1.0") && summary.contains("Terms for this file only"));
    let denied = d.run("a", &["import", "project", ".", "lock", "import"], 3);
    assert!(denied.contains("frontend.onnx"));
    let hash = Sha256Digest::from_bytes(&fs::read(d.0.join("lock")).unwrap()).to_string();
    d.import("a", &hash, 0);
    assert!(d.run("a", &["list"], 0).contains("demo/logmel 1.1.0"));
    fs::write(
        store::terms_path(&d.0.join("a"), &digest),
        b"private marker",
    )
    .unwrap();
    for report in [
        d.run("a", &["verify", "demo/logmel"], 5),
        d.run("a", &["doctor"], 0),
    ] {
        assert!(
            report.contains("terms") && report.contains(&digest.to_string()),
            "{report}"
        );
        assert!(!report.contains("private marker"));
    }
}

#[cfg(unix)]
#[test]
fn store_link_cannot_redirect_a_blob_write() {
    let d = Demo::new("links");
    let hash = d.resolve();
    fs::create_dir(d.0.join("outside")).unwrap();
    fs::create_dir(d.0.join("a")).unwrap();
    std::os::unix::fs::symlink(d.0.join("outside"), d.0.join("a/blobs")).unwrap();
    d.import("a", &hash, 4);
    assert!(fs::read_dir(d.0.join("outside")).unwrap().next().is_none());
    d.run("a", &["list"], 4);
    assert!(!d.0.join("a/db.sqlite3").exists());
    fs::remove_file(d.0.join("a/blobs")).unwrap();
    assert!(d.run("a", &["list"], 0).is_empty());
}

#[test]
fn insufficient_space_precedes_staging_and_preserves_registrations() {
    let d = Demo::new("capacity");
    let hash = d.resolve();
    d.import("a", &hash, 0);
    let list = d.run("a", &["list"], 0);
    fs::remove_file(d.0.join("lock")).unwrap();
    let manifest = d.0.join("catalog/ja-asr.toml");
    let changed = fs::read_to_string(&manifest)
        .unwrap()
        .replace("1.2.0", "1.2.1")
        .replacen("size = 22", "size = 4000000000000000000", 1)
        .replace("27d14745", "37d14745");
    fs::write(manifest, changed).unwrap();
    let output = d.run(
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
    let hash = output.split_whitespace().last().unwrap();
    // Both stores need the new model twice and a copy of the other 49 bytes.
    // Only the fresh store also needs the two unchanged blobs.
    let required = 8_000_000_000_000_000_000_u64 + 64 * 1024 * 1024 + 49;
    for (home, bytes) in [("a", required), ("b", required + 49)] {
        let message = d.import(home, hash, 4);
        assert!(
            message.contains("NO_SPACE")
                && message.contains(&bytes.to_string())
                && message.contains("Free space and retry import"),
            "{message}"
        );
    }
    for name in ["terms", "blobs", "staging", "views"] {
        assert!(!d.0.join("b").join(name).exists());
    }
    assert!(d.run("b", &["list"], 0).is_empty());
    assert_eq!(d.run("a", &["list"], 0), list);
    d.run("a", &["verify", "demo/ja-asr"], 0);
}

#[test]
fn database_failure_is_a_store_error_for_every_reader() {
    let d = Demo::new("database");
    fs::create_dir_all(d.0.join("a/db.sqlite3")).unwrap();
    for args in [
        &["list"][..],
        &["path", "demo/ja-asr"],
        &["verify", "demo/ja-asr"],
        &["gc"],
        &["gc", "--dry-run"],
    ] {
        let error = d.run("a", args, 4);
        assert!(
            error.contains("invalid database file") && error.contains("db.sqlite3"),
            "{error}"
        );
    }
}

#[test]
fn gc_rejects_an_unsupported_store_version_without_changes() {
    let d = Demo::new("gc-version");
    let hash = d.resolve();
    let old = d.import("a", &hash, 0);
    let current = d.import("a", &hash, 0);
    assert_ne!(old, current);

    let home = d.0.join("a");
    let path = store::database_path(&home);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("PRAGMA user_version = 42").unwrap();
    drop(db);
    let before = fs::read(&path).unwrap();

    for args in [&["gc"][..], &["gc", "--dry-run"]] {
        let error = d.run("a", args, 4);
        assert!(error.contains(&path.display().to_string()), "{error}");
        assert!(
            error.contains("unsupported store database version 42"),
            "{error}"
        );
        assert!(fs::read(&path).unwrap() == before, "database changed");
        assert!(home.join("views").join(&old).is_dir());
        assert!(home.join("views").join(&current).is_dir());
    }
}

#[test]
fn gc_preview_reports_an_unreadable_database_without_changing_it() {
    let d = Demo::new("gc-database");
    let home = d.0.join("a");
    let preview = ["gc", "--dry-run"];
    assert_eq!(d.run("a", &preview, 2), "no store database");
    assert!(!home.exists());

    fs::create_dir(&home).unwrap();
    let db = store::database_path(&home);
    let damaged = b"not a SQLite database";
    fs::write(&db, damaged).unwrap();
    let error = d.run("a", &preview, 4);
    assert!(error.contains(&db.display().to_string()), "{error}");
    assert_eq!(fs::read(db).unwrap(), damaged);
    assert_eq!(fs::read_dir(home).unwrap().count(), 1);
}

#[cfg(unix)]
#[test]
fn gc_reports_a_failed_database_lookup() {
    let d = Demo::new("gc-lookup");
    let home = d.0.join("a");
    fs::write(&home, b"not a directory").unwrap();
    let db = store::database_path(&home);
    for args in [&["gc"][..], &["gc", "--dry-run"]] {
        let error = d.run("a", args, 4);
        assert!(error.contains(&db.display().to_string()), "{error}");
    }
}

#[cfg(unix)]
#[test]
fn gc_preview_rejects_a_link_to_a_valid_database() {
    let d = Demo::new("gc-link");
    d.run("a", &["list"], 0);
    let target = store::database_path(&d.0.join("a"));
    let before = fs::read(&target).unwrap();
    let home = d.0.join("b");
    fs::create_dir(&home).unwrap();
    let link = store::database_path(&home);
    std::os::unix::fs::symlink(&target, &link).unwrap();

    let error = d.run("b", &["gc", "--dry-run"], 4);
    assert!(error.contains(&link.display().to_string()), "{error}");
    assert_eq!(fs::read_link(link).unwrap(), target);
    assert!(
        fs::read(target).unwrap() == before,
        "preview changed the link target"
    );
}

#[cfg(any(unix, windows))]
#[test]
#[cfg_attr(windows, ignore = "requires permission to create symbolic links")]
fn gc_rejects_a_dangling_database_link() {
    let d = Demo::new("gc-dangling-db");
    let home = d.0.join("a");
    fs::create_dir(&home).unwrap();
    let link = store::database_path(&home);
    for args in [&["gc", "--dry-run"][..], &["gc"]] {
        assert_eq!(d.run("a", args, 2), "no store database");
    }

    let target = Path::new("..").join("missing");
    symlink(&target, &link).unwrap();
    for args in [&["gc", "--dry-run"][..], &["gc"], &["list"]] {
        let error = d.run("a", args, 4);
        assert!(error.contains(&link.display().to_string()), "{error}");
        assert_eq!(fs::read_link(&link).unwrap(), target);
        assert!(!d.0.join("missing").try_exists().unwrap());
    }
}

#[cfg(any(unix, windows))]
#[test]
#[cfg_attr(windows, ignore = "requires permission to create symbolic links")]
fn gc_rejects_a_dangling_lock() {
    let d = Demo::new("gc-dangling-lock");
    let hash = d.resolve();
    let old = d.import("a", &hash, 0);
    d.import("a", &hash, 0);
    let view = d.0.join("a/views").join(old);
    let locks = d.0.join("a").join("locks");
    fs::create_dir_all(&locks).unwrap();
    let lock = locks.join("gc");
    symlink("retired", &lock).unwrap();

    let preview = d.run("a", &["gc", "--dry-run"], 0);
    let error = d.run("a", &["gc"], 2);
    assert!(error.contains(&lock.display().to_string()), "{error}");
    assert_eq!(fs::read_link(&lock).unwrap(), Path::new("retired"));
    assert!(!locks.join("retired").try_exists().unwrap());
    assert!(view.is_dir());

    fs::remove_file(&lock).unwrap();
    assert_eq!(d.run("a", &["gc"], 0), preview);
    assert!(!view.try_exists().unwrap());
    d.run("a", &["verify", "demo/ja-asr"], 0);
}

#[cfg(all(feature = "hub", any(unix, windows)))]
#[test]
#[cfg_attr(windows, ignore = "requires permission to create symbolic links")]
fn sync_rejects_a_dangling_job_lock() {
    let d = Demo::new("sync-dangling-lock");
    let hash = d.resolve();
    d.import("a", &hash, 0);
    let before = d.run("a", &["path", "demo/ja-asr"], 0);
    let locks = d.0.join("a").join("locks");
    fs::create_dir_all(&locks).unwrap();
    let lock = locks.join(&hash);
    symlink("retired", &lock).unwrap();

    let args = ["sync", "project", ".", "lock", "--accept", &hash];
    let error = d.run("a", &args, 4);
    assert!(error.contains(&lock.display().to_string()), "{error}");
    assert_eq!(fs::read_link(&lock).unwrap(), Path::new("retired"));
    assert!(!locks.join("retired").try_exists().unwrap());
    assert_eq!(d.run("a", &["path", "demo/ja-asr"], 0), before);

    fs::remove_file(lock).unwrap();
    d.run("a", &args, 0);
    d.run("a", &["verify", "demo/ja-asr"], 0);
}

const DATABASE_SIDECARS: [&str; 3] = ["db.sqlite3-shm", "db.sqlite3-wal", "db.sqlite3-journal"];

#[test]
fn gc_preview_rejects_invalid_database_sidecars() {
    let d = Demo::new("gc-sidecars");
    d.run("a", &["list"], 0);
    let home = d.0.join("a");
    let db = store::database_path(&home);
    let before = fs::read(&db).unwrap();

    for name in DATABASE_SIDECARS {
        let path = home.join(name);
        fs::create_dir(&path).unwrap();
        for args in [&["gc", "--dry-run"][..], &["gc"]] {
            let error = d.run("a", args, 4);
            assert!(error.contains(&path.display().to_string()), "{error}");
        }
        fs::remove_dir(&path).unwrap();
        fs::write(&path, b"").unwrap();
        d.run("a", &["gc", "--dry-run"], 0);
        fs::remove_file(path).unwrap();
    }
    assert!(
        fs::read(db).unwrap() == before,
        "preview changed the database"
    );
}

#[cfg(any(unix, windows))]
#[test]
#[cfg_attr(windows, ignore = "requires permission to create symbolic links")]
fn gc_preview_rejects_linked_database_sidecars() {
    let d = Demo::new("gc-sidecar-links");
    d.run("a", &["list"], 0);
    let outside = d.0.join("outside");
    fs::write(&outside, b"untouched").unwrap();
    for name in DATABASE_SIDECARS {
        let link = d.0.join("a").join(name);
        for target in ["missing", "outside"] {
            let target = Path::new("..").join(target);
            symlink(&target, &link).unwrap();
            for args in [&["gc", "--dry-run"][..], &["gc"]] {
                let error = d.run("a", args, 4);
                assert!(error.contains(&link.display().to_string()), "{error}");
            }
            assert_eq!(fs::read_link(&link).unwrap(), target);
            fs::remove_file(&link).unwrap();
        }
    }
    assert!(!d.0.join("missing").try_exists().unwrap());
    assert_eq!(fs::read(outside).unwrap(), b"untouched");
}

#[cfg(windows)]
#[test]
fn gc_preview_reports_a_windows_sharing_violation() {
    use std::os::windows::fs::OpenOptionsExt;

    let d = Demo::new("gc-exclusive");
    d.run("a", &["list"], 0);
    let db = store::database_path(&d.0.join("a"));
    let guard = fs::File::options()
        .read(true)
        .share_mode(0)
        .open(&db)
        .unwrap();
    let cause = fs::File::open(&db).unwrap_err();
    assert_eq!(cause.raw_os_error(), Some(32));
    assert!(db.try_exists().unwrap());
    assert!(fs::symlink_metadata(&db).unwrap().is_file());
    let error = d.run("a", &["gc", "--dry-run"], 4);
    assert!(error.contains(&db.display().to_string()), "{error}");
    assert!(error.contains(&cause.to_string()), "{error}");
    drop(guard);
    d.run("a", &["gc", "--dry-run"], 0);
}

#[cfg(windows)]
#[test]
fn long_database_and_journal_paths_work() {
    let d = Demo::new("long");
    let home = ["a".repeat(100), "b".repeat(100), "c".repeat(100)].join("\\");
    let hash = d.resolve();
    let generation = d.import(&home, &hash, 0);
    assert!(d.0.join(&home).join("db.sqlite3").is_file());
    assert_eq!(
        d.run(&home, &["gc", "--dry-run"], 0),
        "0 objects, views 0 bytes, blobs 0 bytes"
    );
    assert!(
        d.run(&home, &["verify", "demo/ja-asr"], 0)
            .contains(&generation)
    );
}

#[cfg(windows)]
#[test]
fn excessive_component_length_is_distinct_from_denied_access() {
    let d = Demo::new("component");
    let error = d.run(&"x".repeat(256), &["list"], 4);
    assert!(error.contains("path component too long"), "{error}");
}

fn install_with_unknown_terms(d: &Demo) -> String {
    let p = d.0.join("catalog/ja-asr.toml");
    fs::write(
        &p,
        fs::read_to_string(&p)
            .unwrap()
            .replace("LicenseRef-Demo-ASR", "LicenseRef-Unknown")
            .replace("denied", "unknown")
            .replace(
                "role = \"weights\"",
                "role = \"weights\"\nsha256_origin = \"first-download\"",
            ),
    )
    .unwrap();
    let hash = d.resolve();
    assert!(
        fs::read_to_string(d.0.join("lock"))
            .unwrap()
            .contains("first-download")
    );
    assert!(d.import("a", &hash, 3).contains("UNKNOWN_TERMS"));
    d.run(
        "a",
        &[
            "import",
            "project",
            ".",
            "lock",
            "import",
            "--accept",
            &hash,
            "--accept-unknown",
            &hash,
        ],
        0,
    );
    hash
}

#[test]
fn first_download_and_unknown_terms_are_auditable() {
    let d = Demo::new("provenance");
    let hash = install_with_unknown_terms(&d);
    let db = rusqlite::Connection::open(d.0.join("a/db.sqlite3")).unwrap();
    assert_eq!(
        db.query_row("SELECT lock_hash FROM unknown_approvals", [], |r| r
            .get::<_, String>(0))
            .unwrap(),
        hash
    );
}

#[test]
fn tag_namespaces_and_generation_switch() {
    let d = Demo::new("tags");
    let p = d.0.join("catalog/ja-asr.toml");
    fs::write(
        &p,
        fs::read_to_string(&p)
            .unwrap()
            .replace("languages =", "hub_tags = [\"fr\"]\nlanguages ="),
    )
    .unwrap();
    let h = d.resolve();
    d.import("a", &h, 0);
    for _ in 0..2 {
        d.run("a", &["tag", "add", "demo/ja-asr", "配信用"], 0);
    }
    assert!(
        d.run(
            "a",
            &[
                "list",
                "--task",
                "asr",
                "--language",
                "ja",
                "--tag",
                "配信用",
                "--hub-tag",
                "fr"
            ],
            0
        )
        .contains("@demo/ja-asr@")
    );
    assert!(d.run("a", &["list", "--language", "fr"], 0).is_empty());
    d.import("a", &h, 0);
    assert_eq!(
        d.run("a", &["list", "--tag", "配信用"], 0)
            .matches("配信用")
            .count(),
        1
    );
    d.run("a", &["tag", "remove", "demo/ja-asr", "配信用"], 0);
    assert!(d.run("a", &["list", "--tag", "配信用"], 0).is_empty());
}

#[cfg(feature = "hub")]
#[test]
fn sync_uses_reviewed_lock_even_when_all_blobs_exist() {
    let d = Demo::new("sync");
    let hash = d.resolve();
    d.import("a", &hash, 0);
    let cmd = ["sync", "project", ".", "lock"];
    assert!(d.run("a", &cmd, 3).contains("CONSENT_REQUIRED"));
    d.run(
        "a",
        &["sync", "project", ".", "lock", "--accept", "wrong"],
        3,
    );
    d.run("a", &["sync", "project", ".", "lock", "--accept", &hash], 0);
    d.run("a", &["verify", "demo/ja-asr"], 0);
    let db = rusqlite::Connection::open(d.0.join("a/db.sqlite3")).unwrap();
    assert_eq!(db.query_row("SELECT count(*) FROM jobs JOIN current USING(generation) WHERE state='installed' AND reserved=0",[],|r|r.get::<_,i64>(0)).unwrap(),2);
}

#[test]
fn gc_allows_an_unpublished_checkpoint_but_recovers_available_trash() {
    let d = Demo::new("pending-checkpoint");
    d.run("a", &["list"], 0);
    let root = d.0.join("a");
    let db = rusqlite::Connection::open(store::database_path(&root)).unwrap();
    let digest = Sha256Digest::from_bytes(b"test");
    db.execute(
        "INSERT INTO jobs(id,state,reserved) VALUES('job','interrupted',0)",
        [],
    )
    .unwrap();
    db.execute(
        "INSERT INTO checkpoints(job,source,size,digest,n) VALUES('job','url',4,?,0)",
        [digest.to_string()],
    )
    .unwrap();
    let blob = store::blob_path(&root, &digest);
    let trash = root.join("trash").join(format!("blob-{digest}"));
    for available in [false, true] {
        db.execute("INSERT INTO garbage VALUES('blob',?)", [digest.to_string()])
            .unwrap();
        if available {
            fs::write(&trash, b"test").unwrap();
        }
        d.run("a", &["gc"], 0);
        assert_eq!(
            db.query_row("SELECT count(*) FROM garbage", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            db.query_row("SELECT n FROM checkpoints", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(blob.exists(), available);
    }
    assert_eq!(fs::read(blob).unwrap(), b"test");
}

#[test]
fn gc_keeps_the_pending_record_until_the_live_blob_is_verified() {
    let d = Demo::new("pending-blob");
    let hash = d.resolve();
    d.import("a", &hash, 0);
    let root = d.0.join("a");
    let bytes = fs::read(d.0.join("import/ja-asr/asr/model.onnx")).unwrap();
    let digest = Sha256Digest::from_bytes(&bytes);
    let blob = store::blob_path(&root, &digest);
    let db = rusqlite::Connection::open(store::database_path(&root)).unwrap();
    db.execute("INSERT INTO garbage VALUES('blob',?)", [digest.to_string()])
        .unwrap();
    let trash = root.join("trash").join(format!("blob-{digest}"));
    fs::create_dir_all(root.join("trash")).unwrap();

    fs::remove_file(&blob).unwrap();
    let pending = format!("pending collection blob {digest}");
    let expect_pending = || {
        let error = d.run("a", &["gc"], 2);
        assert!(error.contains(&digest.to_string()), "{error}");
        assert!(d.run("a", &["doctor"], 0).contains(&pending));
    };
    expect_pending();
    fs::write(&blob, vec![0; bytes.len()]).unwrap();
    expect_pending();
    fs::remove_file(&blob).unwrap();
    fs::write(&trash, &bytes).unwrap();
    d.run("a", &["gc"], 0);
    assert_eq!(fs::read(&blob).unwrap(), bytes);
    assert!(!trash.exists());
    assert_eq!(d.run("a", &["doctor"], 0), "ok");

    db.execute("INSERT INTO garbage VALUES('blob',?)", [digest.to_string()])
        .unwrap();
    d.run("a", &["gc"], 0);
    assert_eq!(d.run("a", &["doctor"], 0), "ok");
    d.run("a", &["verify", "demo/ja-asr"], 0);
}

#[test]
fn gc_keeps_the_previous_generation_until_the_current_view_is_complete() {
    let d = Demo::new("gc-missing-current");
    let hash = d.resolve();
    let old = d.import("a", &hash, 0);
    let live = d.import("a", &hash, 0);
    let root = d.0.join("a");
    let previous = root.join("views").join(&old);
    let current = root.join("views").join(&live);
    let file = "demo/logmel/frontend.onnx";
    let bytes = fs::read(previous.join(file)).unwrap();
    let saved = d.0.join("saved");
    for missing in [current.clone(), current.join(file)] {
        fs::rename(&missing, &saved).unwrap();
        for args in [&["gc"][..], &["gc", "--dry-run"]] {
            let error = d.run("a", args, 2);
            assert!(error.contains(&live) && error.contains("view"), "{error}");
            if missing != current {
                assert!(error.contains(file), "{error}");
            }
            assert_eq!(fs::read(previous.join(file)).unwrap(), bytes);
            assert!(!d.run("a", &["doctor"], 0).contains("pending collection"));
        }
        fs::rename(&saved, &missing).unwrap();
    }
    let preview = d.run("a", &["gc", "--dry-run"], 0);
    assert_eq!(d.run("a", &["gc"], 0), preview);
    assert!(!previous.exists());
    d.run("a", &["verify", "demo/ja-asr"], 0);
    assert_eq!(d.run("a", &["doctor"], 0), "ok");
}

#[test]
fn gc_preserves_a_pending_view_referenced_again_after_interruption() {
    let d = Demo::new("live-trash");
    let hash = d.resolve();
    let stale = d.import("a", &hash, 0);
    let generation = d.import("a", &hash, 0);
    let root = d.0.join("a");
    let db = rusqlite::Connection::open(store::database_path(&root)).unwrap();
    db.execute("INSERT INTO garbage VALUES('view',?)", [&generation])
        .unwrap();
    let view = root.join("views").join(&generation);
    let trash = root.join("trash").join(format!("view-{generation}"));
    fs::create_dir_all(root.join("trash")).unwrap();
    fs::rename(&view, &trash).unwrap();
    let before = d.run("a", &["doctor"], 0);
    assert!(before.contains("pending collection"));
    let error = d.run("a", &["gc", "--dry-run"], 2);
    assert!(error.contains(&generation), "{error}");
    for _ in 0..2 {
        let error = d.run("a", &["gc"], 2);
        assert!(error.contains(&generation), "{error}");
        assert!(trash.is_dir());
        assert_eq!(d.run("a", &["doctor"], 0), before);
        assert!(root.join("views").join(&stale).is_dir());
    }
    let saved = d.0.join("saved");
    fs::rename(trash, &saved).unwrap();
    for empty in [false, true] {
        if empty {
            fs::create_dir(&view).unwrap();
        }
        let error = d.run("a", &["gc"], 2);
        assert!(error.contains(&generation), "{error}");
        assert!(d.run("a", &["doctor"], 0).contains("pending collection"));
        assert!(root.join("views").join(&stale).is_dir());
    }
    fs::remove_dir(&view).unwrap();
    fs::rename(saved, view).unwrap();
    let model = PathBuf::from(d.run("a", &["path", "demo/ja-asr"], 0)).join("asr/model.onnx");
    let bytes = fs::read(&model).unwrap();
    fs::write(&model, vec![0; bytes.len()]).unwrap();
    let error = d.run("a", &["gc"], 2);
    assert!(error.contains(&generation), "{error}");
    assert!(d.run("a", &["doctor"], 0).contains("pending collection"));
    fs::write(&model, &bytes).unwrap();

    // The view can be intact while its blob still needs recovery in this GC.
    let digest = Sha256Digest::from_bytes(&bytes);
    db.execute("INSERT INTO garbage VALUES('blob',?)", [digest.to_string()])
        .unwrap();
    fs::rename(
        store::blob_path(&root, &digest),
        root.join("trash").join(format!("blob-{digest}")),
    )
    .unwrap();
    d.run("a", &["gc"], 0);
    d.run("a", &["verify", "demo/ja-asr"], 0);
    assert_eq!(d.run("a", &["doctor"], 0), "ok");
}

#[test]
fn doctor_reports_a_damaged_view_retained_by_another_project() {
    let d = Demo::new("retained-view");
    let first = d.import("a", &d.resolve(), 0);
    let dependency = d.run("a", &["path", "demo/logmel"], 0);
    let view = Path::new(&dependency).join("frontend.onnx");
    let second = d.import("a", &d.resolve_second_project(), 0);
    assert_ne!(first, second);
    assert_eq!(d.run("a", &["doctor"], 0), "ok");

    let mut bytes = fs::read(&view).unwrap();
    bytes[0] ^= 1;
    fs::write(&view, &bytes).unwrap();
    for id in ["demo/ja-asr", "demo/logmel"] {
        assert_eq!(
            d.run("a", &["verify", id], 0),
            format!("verified 3 files in {second}")
        );
    }
    let report = d.run("a", &["doctor"], 0);
    let damage = format!("damaged {first}");
    let file = "view demo/logmel/frontend.onnx";
    assert!(
        report.contains(&damage) && report.contains(file),
        "{report}"
    );
    assert!(!report.contains(&second), "{report}");

    d.run("a", &["remove", "demo/ja-asr", "--project", "second"], 0);
    assert_eq!(d.run("a", &["path", "demo/logmel"], 0), dependency);
    for id in ["demo/ja-asr", "demo/logmel"] {
        let error = d.run("a", &["verify", id], 5);
        assert!(error.contains(file), "{error}");
    }

    d.run("a", &["remove", "demo/ja-asr", "--project", "voice"], 0);
    assert_eq!(fs::read(view).unwrap(), bytes);
    let report = d.run("a", &["doctor"], 0);
    assert!(!report.contains(&damage), "{report}");
}

#[test]
fn retrying_remove_after_stdout_failure_keeps_the_other_project() {
    let d = Demo::new("remove-stdout");
    let first = d.import("a", &d.resolve(), 0);
    let second = d.import("a", &d.resolve_second_project(), 0);
    assert_ne!(first, second);
    let verify = ["verify", "demo/ja-asr"];
    assert_eq!(
        d.run("a", &verify, 0),
        format!("verified 3 files in {second}")
    );

    let remove = ["remove", "demo/ja-asr", "--project", "second"];
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = Command::new(env!("CARGO_BIN_EXE_decarabia"))
        .current_dir(&d.0)
        .env("DECARABIA_HOME", d.0.join("a"))
        .args(remove)
        .stdout(writer)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    let remaining = format!("verified 3 files in {first}");
    assert_eq!(d.run("a", &verify, 0), remaining);

    assert_eq!(d.run("a", &remove, 2), "no root registration");
    assert_eq!(d.run("a", &verify, 0), remaining);
    assert_eq!(d.run("a", &["verify", "demo/logmel"], 0), remaining);
    d.run("a", &["remove", "demo/ja-asr", "--project", "voice"], 0);
    assert!(d.run("a", &["list"], 0).is_empty());
}

#[test]
fn remove_keeps_shared_blobs_and_gc_obeys_dry_run() {
    let d = Demo::new("collection");
    let digest = d.resolve();
    d.import("a", &digest, 0);
    d.run("a", &["tag", "add", "demo/ja-asr", "saved"], 0);
    let second = d.resolve_second_project();
    d.import("a", &second, 0);
    d.run("a", &["remove", "demo/ja-asr"], 2);
    d.run("a", &["remove", "demo/ja-asr", "--project", "voice"], 0);
    let db = store::database_path(&d.0.join("a"));
    let before = fs::read(&db).unwrap();
    let preview = d.run("a", &["gc", "--dry-run"], 0);
    assert!(
        fs::read(&db).unwrap() == before,
        "preview changed the database"
    );
    assert!(preview.contains("blobs 0 bytes"), "{preview}");
    assert_eq!(fs::read_dir(d.0.join("a/views")).unwrap().count(), 2);
    assert_eq!(d.run("a", &["gc"], 0), preview);
    assert_eq!(fs::read_dir(d.0.join("a/views")).unwrap().count(), 1);
    d.run("a", &["verify", "demo/ja-asr"], 0);
    d.run("a", &["remove", "demo/ja-asr"], 0);
    assert!(d.run("a", &["list"], 0).is_empty());
    assert!(d.run("a", &["gc"], 0).contains("blobs 71 bytes"));
    d.import("a", &second, 0);
    assert!(
        d.run("a", &["list", "--tag", "saved"], 0)
            .contains("demo/ja-asr")
    );
    let view = d.run("a", &["path", "demo/ja-asr"], 0);
    fs::write(Path::new(&view).join("asr/model.onnx"), b"broken").unwrap();
    let report = d.run("a", &["doctor"], 0);
    assert!(
        report.contains("damaged") && !report.contains("blob demo/"),
        "{report}"
    );
}

#[cfg(feature = "hub")]
#[test]
fn interrupted_online_publish_rebuilds_only_the_pending_view() {
    let d = Demo::new("publish-job");
    let hash = d.resolve();
    d.import("a", &hash, 0);
    let before = d.run("a", &["path", "demo/ja-asr"], 0);
    let db = rusqlite::Connection::open(d.0.join("a/db.sqlite3")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_publish BEFORE INSERT ON current BEGIN SELECT RAISE(ABORT,'interrupt'); END;").unwrap();
    let args = ["sync", "project", ".", "lock", "--accept", &hash];
    d.run("a", &args, 4);
    assert_eq!(d.run("a", &["path", "demo/ja-asr"], 0), before);
    let abandoned: String = db
        .query_row(
            "SELECT generation FROM jobs WHERE state='interrupted' AND reserved=0",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let dir = d.0.join("a/views").join(&abandoned);
    assert!(dir.exists());
    assert!(d.run("a", &["doctor"], 0).contains(&abandoned));
    db.execute_batch("DROP TRIGGER fail_publish").unwrap();
    d.run("a", &args, 0);
    assert!(!dir.exists() && Path::new(&before).exists());
    assert_eq!(d.run("a", &["doctor"], 0), "ok");
}

#[test]
fn large_view_preserves_tail_and_isolates_writes() {
    use std::io::{Seek, SeekFrom, Write};

    const BLOCK: usize = 65_536;
    let d = Demo::new("large-view");
    let mut bytes = vec![0x5a; BLOCK];
    bytes.extend(1..=17);
    let digest = Sha256Digest::from_bytes(&bytes);
    fs::write(d.0.join("import/ja-asr/asr/model.onnx"), &bytes).unwrap();
    let catalog = d.0.join("catalog/ja-asr.toml");
    let mut manifest: toml::Table = fs::read_to_string(&catalog).unwrap().parse().unwrap();
    let model = &mut manifest["variants"][0]["artifacts"][0];
    assert_eq!(model["path"].as_str(), Some("asr/model.onnx"));
    model["size"] = (bytes.len() as i64).into();
    model["sha256"] = digest.to_string().into();
    fs::write(catalog, toml::to_string(&manifest).unwrap()).unwrap();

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
    let hash = Sha256Digest::from_bytes(&fs::read(d.0.join("lock")).unwrap()).to_string();
    d.import("a", &hash, 0);
    let view = PathBuf::from(d.run("a", &["path", "demo/ja-asr"], 0)).join("asr/model.onnx");
    assert_eq!(fs::read(&view).unwrap(), bytes);

    let mut file = fs::File::options().write(true).open(&view).unwrap();
    file.seek(SeekFrom::Start((BLOCK - 1) as u64)).unwrap();
    file.write_all(&[0, 0]).unwrap();
    drop(file);
    assert_eq!(&fs::read(view).unwrap()[BLOCK - 1..=BLOCK], &[0, 0]);
    let blob = store::blob_path(&d.0.join("a"), &digest);
    assert_eq!(fs::read(blob).unwrap(), bytes);
}

#[test]
fn verify_and_doctor_detect_missing_file_records() {
    let d = Demo::new("missing-record");
    let hash = d.resolve();
    let generation = d.import("a", &hash, 0);
    let db = rusqlite::Connection::open(store::database_path(&d.0.join("a"))).unwrap();
    assert_eq!(
        db.execute(
            "DELETE FROM files WHERE generation=? AND path='asr/model.onnx'",
            [&generation],
        )
        .unwrap(),
        1
    );
    let doctor = d.run("a", &["doctor"], 0);
    let verify = d.run("a", &["verify", "demo/ja-asr"], 5);
    for report in [verify, doctor] {
        assert!(report.contains("file index mismatch"), "{report}");
    }
}

#[test]
fn verify_rejects_a_substituted_file_even_if_both_copies_match_the_index() {
    let d = Demo::new("substituted-record");
    let hash = d.resolve();
    let generation = d.import("a", &hash, 0);
    let view = PathBuf::from(d.run("a", &["path", "demo/ja-asr"], 0)).join("asr");
    let config = fs::read(view.join("config.json")).unwrap();
    assert_ne!(fs::read(view.join("model.onnx")).unwrap(), config);
    fs::write(view.join("model.onnx"), &config).unwrap();
    let db = rusqlite::Connection::open(store::database_path(&d.0.join("a"))).unwrap();
    assert_eq!(
        db.execute(
            "UPDATE files SET digest=? WHERE generation=? AND path='asr/model.onnx'",
            [Sha256Digest::from_bytes(&config).to_string(), generation],
        )
        .unwrap(),
        1
    );
    let report = d.run("a", &["verify", "demo/ja-asr"], 5);
    assert!(report.contains("file index mismatch"), "{report}");
}

#[test]
fn gc_preserves_shared_blobs_when_the_live_index_is_incomplete() {
    let d = Demo::new("gc-incomplete");
    let hash = d.resolve();
    let old = d.import("a", &hash, 0);
    let live = d.import("a", &hash, 0);
    assert_ne!(old, live);
    let bytes = fs::read(d.0.join("import/ja-asr/asr/model.onnx")).unwrap();
    let blob = store::blob_path(&d.0.join("a"), &Sha256Digest::from_bytes(&bytes));
    let db = rusqlite::Connection::open(store::database_path(&d.0.join("a"))).unwrap();
    assert_eq!(
        db.execute(
            "DELETE FROM files WHERE generation=? AND path='asr/model.onnx'",
            [&live],
        )
        .unwrap(),
        1
    );
    for args in [&["gc", "--dry-run"][..], &["gc"][..]] {
        let report = d.run("a", args, 2);
        assert!(report.contains("file index mismatch"), "{report}");
    }
    assert_eq!(fs::read(blob).unwrap(), bytes);
    assert!(d.0.join("a/views").join(old).is_dir());
}

#[test]
fn verify_and_doctor_detect_lost_package_terms() {
    let d = Demo::new("missing-terms");
    let hash = d.resolve();
    d.import("a", &hash, 0);
    let digest = Sha256Digest::from_bytes(&fs::read(d.0.join("terms/ja-asr.txt")).unwrap());
    let path = store::terms_path(&d.0.join("a"), &digest);
    fs::remove_file(&path).unwrap();
    for report in [
        d.run("a", &["verify", "demo/ja-asr"], 5),
        d.run("a", &["doctor"], 0),
    ] {
        assert!(
            report.contains("terms") && report.contains(&digest.to_string()),
            "{report}"
        );
    }
    assert!(!path.exists());
}

#[test]
fn reimport_restores_missing_dependency_terms_but_rejects_damaged_text() {
    let d = Demo::new("reimport-terms");
    let hash = d.resolve();
    let first = d.import("a", &hash, 0);
    let original = fs::read(d.0.join("terms/logmel.txt")).unwrap();
    let digest = Sha256Digest::from_bytes(&original);
    let terms = |home: &str| store::terms_path(&d.0.join(home), &digest);

    copy_store(&d.0.join("a"), &d.0.join("missing"));
    fs::remove_file(terms("missing")).unwrap();
    let second = d.import("missing", &hash, 0);
    assert_ne!(first, second);
    assert_eq!(fs::read(terms("missing")).unwrap(), original);
    for package in ["demo/ja-asr", "demo/logmel"] {
        assert_eq!(
            d.run("missing", &["verify", package], 0),
            format!("verified 3 files in {second}")
        );
    }

    copy_store(&d.0.join("a"), &d.0.join("damaged"));
    let listing = d.run("damaged", &["list"], 0);
    let mut damaged = original;
    damaged[0] ^= 1;
    fs::write(terms("damaged"), &damaged).unwrap();
    let error = d.import("damaged", &hash, 5);
    assert!(error.contains(&digest.to_string()), "{error}");
    assert_eq!(d.run("damaged", &["list"], 0), listing);
    assert_eq!(fs::read(terms("damaged")).unwrap(), damaged);
}

#[test]
fn restore_a_store_backup_under_a_different_home() {
    let d = Demo::new("restore-home");
    let hash = d.resolve();
    let generation = d.import("a", &hash, 0);
    let listing = d.run("a", &["list"], 0);
    let home = d.0.join("a");
    let backup = d.0.join("backup");
    copy_store(&home, &backup);

    let db = store::database_path(&home);
    fs::remove_file(&db).unwrap();
    assert!(d.run("a", &["doctor"], 4).contains("db.sqlite3"));
    let restored = d.0.join("restored");
    copy_store(&backup, &restored);
    fs::rename(&home, d.0.join("damaged")).unwrap();
    fs::rename(&backup, d.0.join("saved")).unwrap();
    assert_eq!(d.run("restored", &["doctor"], 0), "ok");
    assert_eq!(d.run("restored", &["list"], 0), listing);
    for id in ["demo/ja-asr", "demo/logmel"] {
        let path = PathBuf::from(d.run("restored", &["path", id], 0));
        assert_eq!(path, restored.join("views").join(&generation).join(id));
        assert!(path.is_dir());
        assert_eq!(
            d.run("restored", &["verify", id], 0),
            format!("verified 3 files in {generation}")
        );
    }
    assert!(!home.exists());
}

#[test]
fn restored_store_reports_matching_damage_in_view_and_blob() {
    let d = Demo::new("restore-damage");
    let hash = d.resolve();
    let generation = d.import("a", &hash, 0);
    assert!(!generation.is_empty());
    let restored = d.0.join("restored");
    copy_store(&d.0.join("a"), &restored);
    let verify = ["verify", "demo/ja-asr"];
    assert!(d.run("restored", &verify, 0).ends_with(&generation));

    let view = PathBuf::from(d.run("restored", &["path", "demo/ja-asr"], 0)).join("asr/model.onnx");
    let mut bytes = fs::read(&view).unwrap();
    let blob = store::blob_path(&restored, &Sha256Digest::from_bytes(&bytes));
    assert_eq!(fs::read(&blob).unwrap(), bytes);
    *bytes.last_mut().unwrap() ^= 1;
    for path in [&view, &blob] {
        let modified = fs::metadata(path).unwrap().modified().unwrap();
        {
            use std::io::Write;
            let mut file = fs::File::create(path).unwrap();
            file.write_all(&bytes).unwrap();
            file.set_modified(modified).unwrap();
        }
        assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), modified);
    }

    let doctor = d.run("restored", &["doctor"], 0);
    assert!(doctor.contains(&generation), "{doctor}");
    for report in [doctor, d.run("restored", &verify, 5)] {
        for kind in ["view", "blob"] {
            assert!(
                report.contains(&format!("{kind} demo/ja-asr/asr/model.onnx")),
                "{report}"
            );
        }
    }
    assert!(d.run("a", &verify, 0).ends_with(&generation));
}

#[test]
fn missing_database_does_not_reset_a_populated_store() {
    let d = Demo::new("missing-db");
    let hash = d.resolve();
    let generation = d.import("a", &hash, 0);
    let db = store::database_path(&d.0.join("a"));
    let backup = d.0.join("saved.sqlite3");
    fs::rename(&db, &backup).unwrap();
    for args in [&["list"][..], &["doctor"]] {
        assert!(d.run("a", args, 4).contains("db.sqlite3"));
        assert!(!db.exists());
    }
    d.import("a", &hash, 4);
    assert!(!db.exists());
    fs::rename(backup, db).unwrap();
    assert!(
        d.run("a", &["verify", "demo/ja-asr"], 0)
            .ends_with(&generation)
    );
}

#[test]
fn empty_database_does_not_reset_a_populated_store() {
    let d = Demo::new("empty-db");
    let hash = d.resolve();
    d.import("a", &hash, 0);
    let db = store::database_path(&d.0.join("a"));
    fs::write(&db, []).unwrap();
    assert!(d.run("a", &["list"], 4).contains("db.sqlite3"));
    assert_eq!(fs::metadata(db).unwrap().len(), 0);
}

#[test]
fn empty_store_directories_allow_first_use() {
    let d = Demo::new("fresh-views");
    for dir in ["views", "blobs", "terms", "staging", "trash"] {
        fs::create_dir_all(d.0.join("a").join(dir)).unwrap();
    }
    assert!(d.run("a", &["list"], 0).is_empty());
}

#[test]
fn orphaned_store_data_blocks_database_creation() {
    let d = Demo::new("orphaned-data");
    for (dir, file) in [
        ("trash", "view-deadbeef/model.onnx"),
        ("staging", "job/partial"),
        ("terms", "sha256/text"),
        ("blobs", "sha256/ab/object"),
    ] {
        let root = d.0.join(dir);
        let path = root.join(dir).join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, b"keep").unwrap();
        let db = store::database_path(&root);
        for empty in [false, true] {
            if empty {
                fs::write(&db, []).unwrap();
            }
            let error = d.run(dir, &["list"], 4);
            assert!(
                error.contains("Restore") && error.contains(&format!("{dir} contains data")),
                "{error}"
            );
            assert_eq!(db.exists(), empty);
            if empty {
                assert_eq!(fs::metadata(&db).unwrap().len(), 0);
            }
            assert_eq!(fs::read(&path).unwrap(), b"keep");
        }
    }
}

#[path = "offline/repair.rs"]
mod repair;
