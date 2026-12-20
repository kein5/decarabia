//! Run the README's CLI arguments without requiring Bash on Windows.
#![cfg(all(target_arch = "x86_64", any(target_os = "linux", windows)))]

use decarabia::integrity::Sha256Digest;
use std::{fs, path::PathBuf, process::Command};

struct Work(PathBuf);

impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn readme_commands() {
    let readme = include_str!("../README.md").replace("\r\n", "\n");
    let build = readme.split_once("## Build and test\n").unwrap().1;
    let (build, demo) = build.split_once("## Offline demo\n").unwrap();
    let demo = demo.split_once("\n## ").unwrap().0;
    let version = build
        .lines()
        .filter_map(|line| line.strip_prefix("cargo run --locked --bin decarabia -- "))
        .next_back()
        .unwrap();
    let project = demo
        .split_once("cat > decarabia.toml <<'TOML'\n")
        .unwrap()
        .1
        .split_once("TOML\n")
        .unwrap()
        .0;
    let commands: Vec<_> = demo
        .lines()
        .filter(|line| line.starts_with("decarabia "))
        .collect();
    let [resolve, import, list, path, verify] = commands[..] else {
        panic!("expected five offline demo commands");
    };

    let dir = std::env::temp_dir().join(format!("decarabia-readme-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let work = Work(dir);
    let home = work.0.join("store");
    let project_path = work.0.join("decarabia.toml");
    let lock = work.0.join("decarabia.lock");
    fs::write(&project_path, project).unwrap();
    let bundle = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/demo");
    let resolve = resolve
        .replace("decarabia.toml", &format!("'{0}'", project_path.display()))
        .replace("\"$demo\"", &format!("'{bundle}'"))
        .replace("decarabia.lock", &format!("'{0}'", lock.display()));
    let os = std::env::consts::OS;
    let case = work.0.join("plan.trycmd");
    fs::write(
        &case,
        format!(
            r#"```trycmd
$ decarabia {version}
decarabia {}

$ {resolve}
catalog 68522784e54c572b0e62519f8890cb6928ed010c3eba12afeaeb30078aa63985
target onnxruntime 1.18.0 onnx
root demo/ja-asr 1.2.0 onnx-cpu {os} x86_64 Compatible
  asr/config.json config
  asr/model.onnx weights
  Package LicenseRef-Demo-ASR https://example.org/asr/terms-v2.txt Denied
Synthetic ja-asr terms for offline tests only.[ESCAPED_NEWLINE]
dependency demo/logmel 1.0.3 onnx-cpu {os} x86_64 Compatible
  frontend.onnx weights
  Package LicenseRef-Demo-Frontend https://example.org/logmel/LICENSE Unknown
Synthetic logmel terms for offline tests only.[ESCAPED_NEWLINE]
empty store: 67109006 bytes (71 blobs, 71 copies, 67108864 reserve)
CONSENT_REQUIRED demo/ja-asr Package
lock [..]

```
"#,
            env!("CARGO_PKG_VERSION")
        ),
    )
    .unwrap();
    let bin = std::path::Path::new(env!("CARGO_BIN_EXE_decarabia"));
    let home = home.to_str().unwrap();
    let cases = trycmd::TestCases::new();
    cases
        .insert_var("[ESCAPED_NEWLINE]", "\\n")
        .unwrap()
        .register_bin("decarabia", bin)
        .env("DECARABIA_HOME", home)
        .case(case)
        .run();

    // Stand in for the user approving this synthetic lock only.
    assert_eq!(
        import,
        r#"decarabia import decarabia.toml "$demo" decarabia.lock "$demo/import" --accept "$digest""#
    );
    let digest = Sha256Digest::from_bytes(&fs::read(lock).unwrap()).to_string();
    let output = Command::new(bin)
        .current_dir(&work.0)
        .env("DECARABIA_HOME", home)
        .args([
            "import",
            "decarabia.toml",
            bundle,
            "decarabia.lock",
            &format!("{bundle}/import"),
            "--accept",
            &digest,
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let generation = String::from_utf8(output.stdout).unwrap();
    let generation = generation.trim();
    assert!(!generation.is_empty());

    let case = work.0.join("installed.trycmd");
    fs::write(
        &case,
        format!(
            r#"```trycmd
$ {list}
demo/ja-asr 1.2.0 onnx-cpu {generation} language="ja" task="asr"
demo/logmel 1.0.3 onnx-cpu {generation} task="feature-extraction"

$ {path}
[STORE]/views/{generation}/demo/ja-asr

$ {verify}
verified 3 files in {generation}

```
"#
        ),
    )
    .unwrap();
    trycmd::TestCases::new()
        .register_bin("decarabia", bin)
        .env("DECARABIA_HOME", home)
        .insert_var("[STORE]", home.to_owned())
        .unwrap()
        .case(case)
        .run();
}
