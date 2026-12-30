# Decarabia の開発手順

[初版設計書](design.md)の §8 にある6件の決定を前提に、§7 の受け入れ条件を小さな PR に分けて実装する。現時点で動く範囲は [README](../README.md) と対象ブランチのコード・テストで確認する。

## 1. 要件を確認する

`interrogate` で仕様の曖昧な点を洗い出す。例えば「ID を検証する」なら、パッケージとバリアントで区切り文字をどう扱うか、不正な入力を補正するかを確認する。`in-your-own-words` で目的、対象外、成功例と失敗例を言い直し、依頼内容と照合する。

## 2. 設計を固める

`architect` で Rust の型、公開関数、ライブラリと CLI の責務を整理し、`arena` で複数案を同じ受け入れ条件に照らして比較する。前提に無理があれば `sharpen` で問いを絞り、`reframe` で別の捉え方を試す。§8 の決定を変える必要が生じたら、理由と影響を明記して合意を得てから設計を更新する。

## 3. 変更前に影響範囲を確認する

`blast-radius` で変更箇所から呼び出し元、保存済みデータ、利用者に見える挙動までたどり、壊れ得る前提と確認方法を記す。必要に応じて `how` で現在の処理経路を、`why` で過去の判断の根拠を調べる。

## 4. 小さな PR を積み上げる

一つの挙動とそのテストを一緒にレビューできる単位に切る。先行 PR に依存する場合は、依存先とレビュー順を本文に書き、今回の差分を区別する。採用案と理由、見送った案、未決事項、検証結果を本文に残す。`unslop` で説明を推敲するときも判断の根拠は残す。

### コミットの件名

マージコミットを除き、件名は Conventional Commits の `type(scope): 説明` に合わせる。type は `feat`、`fix`、`docs`、`test`、`refactor`、`perf`、`build`、`ci`、`chore`、`style`、`revert` のいずれか。scope は省略できる。破壊的変更ではコロンの直前に `!` を付ける。コロンの後に半角スペースを置き、空白だけの説明は使わない。

- `docs: 開発手順を更新する`
- `fix(manifest): 空の ID を拒否する`
- `feat(cli)!: 出力形式を変更する`

PR の `commit-conventions` は [Cocogitto 7.0.0](https://github.com/cocogitto/cocogitto/releases/tag/7.0.0) でベース側にないコミットを検査する。上記の11種類はこの版の既定値で、[cog.toml](../cog.toml) でマージコミットを除外する。

公式配布物の `cog` を PATH に置き、リポジトリ直下で次を実行する。`cog --version` の出力は `cog 7.0.0`。別のブランチへの PR では `origin/main` を対象ブランチに置き換える。

```sh
cog --version
git fetch origin
cog check origin/main..HEAD
```

コミット時にも検査する場合は、リポジトリ直下で `cog install-hook commit-msg` を一度実行する。以降は Git の `commit-msg` フックが `cog verify --file "$1"` を実行し、規約に合わないメッセージを拒否する。既存のフックがある場合は上書きせず、そのフックに検査を組み込む。

## 5. 受け入れ条件を検証する

`create-verification-skill` の考え方に沿って、各条件を「前提・入力 → 操作 → 観測できる結果」で書く。例えば設計書 §1.2 の ID 規則は、[識別子テスト](../tests/identifiers.rs)を使って次のように確認できる。

- `demo/ja-asr` を `PackageId` に変換し、文字列に戻すと入力に一致する。
- `a/b/c` を `PackageId` に変換すると `InvalidId::Package`、`a/b` を `VariantId` に変換すると `InvalidId::Variant` が返る。

リポジトリ直下で `cargo test --locked --test identifiers` を実行し、全ケースの成功を確認する。全体の回帰確認には `cargo test --locked` を使う。§7 のシナリオは実装に合わせて合成データで試し、Linux と Windows の結果を未検証分も含めて区別する。

仕様や操作が変わったらテストと手順を一緒に更新する。プロジェクト用の検証スキルを作成した後は、`maintain-verification-skill` で対象機能の一覧と実際の挙動を突き合わせ、古い手順や検証漏れを直す。

### リポジトリの検査

リポジトリ直下で [mise.toml](../mise.toml) を確認し、次を実行する。

```sh
mise trust
mise install actionlint shellcheck gitleaks osv-scanner hk
mise run check:repo
```

[CI](../.github/workflows/repo-checks.yml) と同じく、履歴を省略していないクローンを使う。hk の設定を検証し、actionlint がワークフローとその中のシェルを、ShellCheck がシェルスクリプトを検査する。gitleaks はステージ済みの差分と HEAD までの履歴を調べる。OSV-Scanner は Cargo.lock の依存を osv.dev に問い合わせる。[例外](../osv-scanner.toml)には理由と期限を記録し、期限までに依存を見直す。

コミット時にも検査する場合は、既存のフックを確認してからクローンごとに一度 `mise run setup:hooks` を実行する。コミット時は mise のツールを PATH に通す。gitleaks はステージ済みの内容を、actionlint と ShellCheck は対象ファイルの作業ツリー上の内容を読む。

### マニフェストの検査

[パッケージマニフェスト v1](proposal.md#7-パッケージマニフェスト-schema-v1) は、リポジトリ直下で次のように確認する。Linux では Python 3.11 以上と `venv` を使う。検査用のパッケージを入れた後は、両方の試験をモデルやアカウントなしで実行できる。

```sh
python3 -m venv target/manifest-schema
python=target/manifest-schema/bin/python
"$python" -m pip install --only-binary=:all: -r tests/requirements-schema.txt
"$python" tests/test_manifest_schema.py -v
cargo test --locked --test catalog_examples
```

[Python の試験](../tests/test_manifest_schema.py)は JSON Schema 自体と、[実モデルの例](../examples/manifests/)と[デモ](../tests/fixtures/demo/catalog/)の TOML を検査する。必須キーを欠く例や、旧草案のキーを加えた例が通ると失敗する。

[Rust の試験](../tests/catalog_examples.rs)は実モデルの例を同じ `ManifestPins` に登録し、リポジトリ、コミット、ファイル名、サイズ、SHA-256 を取得時の記録と照合する。どちらの試験もモデルをダウンロードせず、利用条件への同意を記録しない。

### 旧ストアを退避して復元を試す

1. ストアを使う全プロセスを終了し、再起動しないようにする。旧版の実行ファイルとプロジェクトの lock を確保する。旧版で登録内容と各パッケージの検証結果を記録する。
2. 旧版の終了後に `DECARABIA_HOME` 全体を退避する。DB とビュー、blob、規約の対応を保つため、退避したストアを丸ごと別の空の場所に複製する。退避先を現行版で開かない。
3. 複製先を `DECARABIA_HOME` に指定して現行版で `list`、`doctor`、各パッケージの `verify` を実行する。登録と世代を手順1の記録と照合する。
4. 失敗時は全プロセスを停止し、失敗したストアを調査用に残す。退避したストア全体を別の空の場所に復元し、旧版で `list` と `verify` の結果を再確認する。更新後の DB に旧版で書き込まない。

[CI](../.github/workflows/rust.yml) は v0.1.0 の実行ファイルを別にビルドする。手元で再現するには、その実行ファイルの絶対パスを `DECARABIA_V010_BIN` に設定し、次を実行する。

```sh
cargo test --locked --test offline -- --ignored --exact legacy_store_roundtrip
```

試験では一時ストアの複製先だけに SQL エラーを起こし、初期化の取り消しと旧版での復帰を確認する。電源断や他プロセスが書き込み中の複製は対象外。

### Linux で import 中の容量不足を再現する

[手動試験](disk-full.py)は専用の 256 MiB ボリュームを実際に満杯にする。Linux x86-64、Python 3、findmnt、strace（delay_exit 対応）が必要。一般ユーザーでリポジトリ直下から実行する。ソースとトレース用の一時ディレクトリは試験ボリュームの外に置く。

管理者が用意した空の ext4 を使う場合は、マウント直下に試験ユーザーが書き込めることを確認し、次のパスを置き換える。共用領域は使わない。

```sh
cargo build --locked --offline
python3 docs/disk-full.py /mnt/decarabia-test target/debug/decarabia
```

非特権ユーザー名前空間が使える環境では、同じバイナリで tmpfs も試せる。結果はファイルシステム別に記録する。

```sh
volume=$(mktemp -d)
unshare -Ucm --keep-caps sh -ec '
    mount -t tmpfs -o size=256m tmpfs "$1"
    exec python3 docs/disk-full.py "$1" target/debug/decarabia
' sh "$volume"
rmdir "$volume"
```

空のストアと検証済みのストアで、まず空きを 80 MiB にして事前拒否を確認する。次に空きを戻し、見積もり後に staging の作業ディレクトリができた時点で別ファイルを確保する。strace は mkdir の復帰を遅らせるだけで、エラーは注入しない。残り 8 MiB で初回の blob、40 MiB で追加時の 32 MiB の blob に続くビューの複製を途中で失敗させる。

合格には次のすべてが必要。試験が終了コード 0 で終わり、両方の `retry verified` が出たことを確認する。

- 事前拒否と書き込み失敗がともに終了コード 4 で、`NO_SPACE`、対象パス、再実行の案内を表示する。途中失敗では同じ宛先で正の書き込みバイト数に続いて ENOSPC が出る。
- SQLite の登録、list、path が変わらず、既存世代の verify が通る。未完成のビューや作業ファイルが残らず、残った blob と規約文のハッシュが一致する。
- 空きを戻すと同じ import で両パッケージが新しい世代を指し、verify が通る。

## 6. 配布用アーカイブを作る

依存、機能フラグ、対象環境、Rust 版の変更時と配布前に、固定版の Rust でリポジトリ直下から `cargo fetch --locked`、`python3 docs/notices.py`（Python 3.11 以上）を実行する。Linux GNU と Windows GNU・MSVC（いずれも x86-64）の `cargo tree --locked --features hub --target <target> -e normal` と [第三者告知](../THIRD-PARTY-NOTICES.txt) を照合する。新しいクレートの原文、追加の権利表示、Unicode データの版、[Rust 標準ライブラリの告知](../COPYRIGHT-library.html)と例外条項を確認し、必要なら生成処理を直して再生成する。両ファイルの差分を依存や Rust 版の変更と一緒にコミットする。

### 下書きを作るまで

1. `Cargo.toml` の版を上げ、同じ版の `docs/release-notes-<version>.md` を用意する。変更が `main` に入ったら、GitHub Actions の [Release](../.github/workflows/release.yml) で `main` を選んで手動で実行する。通常の PR 検査ではこの処理は動かない。
2. `notices` は上記の告知を再生成し、コミットした内容と異なれば停止する。続いて Linux GNU と Windows GNU の x86-64 版を`--features hub` でビルドする。[配布用の検査](../.github/workflows/distribution.yml)は Linux の libcurl.so.4 と Windows の DLL 依存を調べ、不正な revision を通信前に拒否できることを確認する。Windows では固定した WinLibs の SHA-256 とリンカーの場所を確かめる。
3. `release` は同じ版のリリースが見つかった場合や、リリースノートがない場合に停止する。梱包前に各 OS の同梱文書を `cmp -s` でリポジトリのファイルと照合し、改行を含めて違いがあれば停止する。

両方に `LICENSE`、`THIRD-PARTY-NOTICES.txt`、`COPYRIGHT-library.html` を含める。各 OS の追加告知とビルド直後の実行ファイルは次のとおり。

| 配布物 | 追加告知 | 実行ファイル |
| --- | --- | --- |
| Linux tar.gz | `LINUX-RUNTIME-NOTICES.txt` | `target/release/decarabia` |
| Windows ZIP | `COPYING.MinGW-w64-runtime.txt` | `target/x86_64-pc-windows-gnu/release/decarabia.exe` |

[改行の設定](../.gitattributes)でテキストの改行を LF に固定し、HTML は変換せずに保つ。Linux 版は梱包前に実行ファイルの権限を 0755 に戻す。

### 公開を承認する前に

`release` は両アーカイブのビルド来歴を証明し、下書きに両アーカイブと `SHA256SUMS` を添付する。自動検査では下書きの状態と添付数が3件であることを確認する。

実行前に GitHub の環境 `release` で承認者の設定を確認しておく。`publish` が承認を待っている間に、配布担当者が次を確認する。

1. 下書きから3件を同じ空のディレクトリにダウンロードする。そこで `sha256sum -c SHA256SUMS` を実行し、両アーカイブのハッシュが一致することを確かめる。
2. 同じディレクトリで、両アーカイブのビルド来歴を次の手順で検証する。
3. 対象ごとに別の空ディレクトリに展開する。表の追加告知を含む文書4件が対象コミットと一致し、`tests/fixtures` が入っていないことを確かめる。実際にリンクしたランタイムの告知も確認する。Windows GNU では WinLibs の MinGW-w64 CRT の採用オブジェクトを同じ版のソースと照合する。
4. 各対象環境で展開した実行ファイルの `--version` と[オフラインデモ](../README.md#offline-demo)を確認する。デモの入力はソースツリーから用意する。

#### ビルド来歴の検証

ハッシュの一致だけでは、どのコミットとワークフローを使ってビルドしたかは分からない。GitHub Actions で今回の Release 実行を開き、実行時のコミットが配布対象と一致することを確認する。Bash で `SOURCE_SHA` にそのコミットの完全な SHA、`VERSION` に先頭の `v` を除いた版番号を設定する。

```bash
(
  : "${SOURCE_SHA:?}" "${VERSION:?}"
  for archive in "decarabia-$VERSION-x86_64-unknown-linux-gnu.tar.gz" \
                 "decarabia-$VERSION-x86_64-pc-windows-gnu.zip"; do
    gh attestation verify "$archive" --repo kein5/decarabia \
      --signer-workflow kein5/decarabia/.github/workflows/release.yml \
      --source-digest "$SOURCE_SHA" || exit 1
  done
)
```

両方で検証に成功したら手順3に進む。

証明が見つからない場合や検証に失敗した場合は、対象コミットと `release` ジョブの証明生成ログを確認する。`SHA256SUMS` は証明の対象に含まれない。

確認が済むまで承認しない。承認すると `publish` が下書きを公開する。

## スキルの出典

poteto-modeを含むpstackのスキルを使う作業を始めるたびに、[エージェント用のツール](agent-tools.md)に記載した固定版を取得する。
