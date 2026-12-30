# Decarabia — ローカルAIモデルの統合パッケージマネージャー

> 来歴　2026-12-12 の初期草案（旧称 ModelHub）を、2026-12-13 の改称に合わせて編集した。[第7章](#7-パッケージマニフェスト-schema-v1)は現行の実装に合わせて確定した。ほかの章は提案時の構想を記す。初版の具体案は[設計書](design.md)を参照。

- ステータス: 第7章は schema v1 として確定。ほかの章は RFC / 初期草案 v0.1
- 作成日: 2026-12-12
- プロジェクト名・CLI名: Decarabia / `decarabia`
- ライセンス: MIT（ソフトウェア本体のみ。モデル・外部ライブラリの条件は別途適用）
- 対象: Linux / Windows を優先、macOS は後続
- 実装言語: Rust

## 1. 概要

Decarabia は LLM、ASR、TTS、音声変換、翻訳、OCR、画像生成などのモデル成果物を、推論エンジンやアプリケーションに依存せず管理する OSS である。

目指すのは新たなモデル配布サイトではなく、既存の配布元を横断して利用する **AIモデル版のパッケージマネージャー** である。モデル本体・関連ファイル・依存モデル・利用条件・互換性を宣言的に扱い、アプリケーションがダウンロードや検証処理を個別実装する負担を減らす。

ASTAROT を最初の統合先とするが、Decarabia 自体は ASTAROT、XFER、特定の推論サーバーに依存しない。CLI 単体で完結する機能を最初に構築する。

## 2. 背景と課題

ローカルAIアプリでは、次のような処理が重複して実装されやすい。

- Hugging Face、GitHub Releases、HTTP などからのモデル取得
- 数GB〜数十GBのダウンロード、途中再開、空き容量の確認
- 同一モデルのアプリ間重複保存と不要な再取得
- モデル、トークナイザー、設定ファイル、補助モデルの組み合わせ管理
- GGUF の量子化・分割ファイルや ONNX の外部データ管理
- GPU、RAM、ランタイム、OS に応じた候補選定
- ライセンス表示、利用条件への同意、更新時の条件確認
- バージョン固定、完全性検証、破損時の修復

ASTAROT の README では、ASR、TTS、RVC、翻訳などのモデル取得時にサイズ・利用条件を提示し、ファイル検証と適用を行う仕組みが説明されている。これらの汎用部分を Decarabia に移譲できれば、ASTAROT は UI と音声処理に集中できる。

## 3. 目的・非目的

### 3.1 目的

1. 配布元・用途・推論形式を横断する共通マニフェストを定義する。
2. 依存モデルを含むインストールを再現可能にする。
3. 同じユーザーの複数アプリで安全に共有できるコンテンツアドレス型ストレージ（CAS）を提供する。
4. モデルの出所、固定リビジョン、ハッシュ、ライセンスを追跡する。
5. CLI と Rust ライブラリで同一の機能を提供し、将来はローカル API と他言語 SDK を提供する。
6. ネットワーク切断やプロセス停止から復旧できる堅牢な取得処理を実現する。

### 3.2 非目的

- Hugging Face や Civitai の代替となる中央集権型ホスティングサイトの運営。
- llama.cpp、speech.cpp、ONNX Runtime などの推論エンジンの再実装。
- 推論の実行、GPU スケジューリング、モデル変換・量子化・学習。
- OS パッケージや Python 環境の依存解決。外部ランタイムは互換性要件として記述する。
- 無断で外部アプリのキャッシュや設定を変更すること。
- あらゆるモデルのライセンス適法性やハードウェア動作を保証すること。

## 4. 既存エコシステムとの関係

| 既存技術 | 活用・差別化方針 |
|---|---|
| Hugging Face Hub / `hf` | リビジョン管理、取得、キャッシュ、Xet による重複排除は既に存在する。対抗せず配布元として利用する。Decarabia は複数配布元を横断する依存関係、アプリ別インストール状態、同意管理を担当。 |
| OCI / ORAS | 汎用成果物の配布、digest による識別、CAS キャッシュが既に可能。OCI 対応時は既存仕様・クライアントを活用。 |
| ModelPack | OCI ベースの AI モデルパッケージ仕様。モデルの配布・メタデータ表現に重複があるため、将来は変換・互換性を検討し独自形式の拡大を避ける。 |
| Conda / Pixi | 依存解決、環境、lockfile の設計を参考にする。OS・言語ランタイムの管理は委譲する。 |
| Ollama 等のエンジン固有管理機能 | 固有のモデル管理を尊重。Decarabia は汎用の成果物管理を担い、必要なときのみアダプターで連携する。 |
| XFER（別プロジェクト構想） | オプションの転送バックエンド。モデルの意味・依存・ライセンスは Decarabia が担当し、XFER はバイト列の転送のみを担当。 |

差別化の核はダウンロード速度や重複排除だけではなく、**モデルを依存関係付きの再現可能なアプリケーション資産として管理すること**に置く。

> 競合の全実装・全製品を網羅した調査ではない。正式な開発開始前に類似 OSS の継続調査を行う。

## 5. ユースケース

### 5.1 CLI ユーザー

```bash
decarabia search --task asr --language ja
decarabia info community/example-asr
decarabia install community/example-asr --variant gguf-q4
decarabia list
decarabia path community/example-asr --role weights
decarabia verify community/example-asr
decarabia update community/example-asr --dry-run
decarabia gc --dry-run
```

パッケージ ID、バリアント、コマンドは仕様例であり、実在する公開カタログではない。

### 5.2 アプリ開発者

アプリが必要とするモデルをプロジェクトファイルに宣言し、利用条件と必要容量を提示した後にインストールする。実行時には解決済みのパスを SDK で取得する。

```toml
# decarabia.toml（提案仕様）
schema_version = 1
[project]
id = "io.github.example.voice-app"

[[requirements]]
id = "community/example-asr"
version = "^1.0"
variant = "gguf-q4"

[[requirements]]
id = "community/example-rvc"
version = "^1.0"
```

```bash
decarabia resolve --project decarabia.toml
decarabia sync --project decarabia.toml --locked
decarabia paths --project decarabia.toml --json
```

### 5.3 複数PC・ホームラボ（後続）

サーバーで一度取得したモデルを、ライセンス・配布許可・アクセス制御の範囲内でクライアントが再利用する。ゲーミングPCと推論サーバーで同一 lockfile を共有できるようにする。プラットフォーム固有バリアントは対象ホストごとに解決する。

## 6. アーキテクチャ

```mermaid
flowchart TD
  CLI[CLI] --> CORE[Decarabia Core]
  SDK[Rust SDK / ASTAROT] --> CORE
  CORE --> RES[Catalog and Resolver]
  CORE --> POL[License and Trust Policy]
  CORE --> JOB[Download Job Manager]
  CORE --> DB[(SQLite Metadata)]
  JOB --> CAS[(Immutable CAS)]
  JOB --> HF[Hugging Face adapter]
  JOB --> HTTP[HTTPS / GitHub adapter]
  JOB -. future .-> OCI[OCI adapter]
  JOB -. future .-> XFER[XFER / LAN adapter]
  CAS --> VIEW[Installed package views]
  VIEW --> APP[Inference applications]
  DAEMON[Optional local daemon] -. future .-> CORE
```

### 6.1 責務分離

| コンポーネント | 責務 |
|---|---|
| `decarabia-core` | インストール計画、状態遷移、公開 API、型定義 |
| `decarabia-manifest` | スキーマ、厳密な検証、正規化 |
| `decarabia-catalog` | カタログ取得、名前空間、検索、信頼設定 |
| `decarabia-resolver` | バージョン・バリアント選択、依存 DAG、lockfile |
| `decarabia-store` | CAS、パッケージビュー、参照管理、GC、修復 |
| `decarabia-fetch` | 転送・再開・検証、取得元アダプター |
| `decarabia-policy` | ライセンス、同意、取得・配布ポリシー |
| `decarabia-cli` | CLI、JSON 出力、進捗、非対話モード |
| `decarabiad` | 後続の常駐ジョブ・IPC・イベント配信 |

MVP はライブラリと CLI のみでも動作し、デーモンの導入を強制しない。同一ストアを複数プロセスから扱う場合は OS のロックと SQLite トランザクションを組み合わせ、ストア状態の不変条件を維持する。

## 7. パッケージマニフェスト schema v1

**schema v1 はこの章の項目で確定した。** カタログにはパッケージの版ごとに UTF-8 TOML ファイルを1つ置く。パッケージの版と配布元のリビジョンは別々に記録する。要求を記す `decarabia.toml` と解決結果を記す `decarabia.lock` は別の形式を使う。

[JSON Schema（Draft 2020-12）](../schemas/manifest-v1.schema.json) で TOML の解析後のデータを検査できる。原文の検査には [`ManifestPins::pin`](../src/catalog.rs) を使う。[開発手順](development.md#マニフェストの検査)に両方の試験方法を示す。

### 7.1 テーブルとキー

[読み込み時](../src/catalog/schema.rs)に、表にないキーをどの階層でも拒否する。文字列には空白以外の文字が必要になる。文字列の配列は空でもよい。

| 位置 | 必須のキー | 任意のキー |
| --- | --- | --- |
| ルート | `schema_version`（整数の `1`） `package` `license` `variants` | なし |
| `[package]` | `id` `version` `tasks` | `languages` `hub_tags` |
| `[license]` | `expression` `url` `text_sha256` `requires_acceptance` `redistribution` | なし |
| `[[variants]]` | `id` `format` `requirements` `artifacts` | `precision` `dependencies` |
| `[variants.requirements]` | `os` `arch` `runtime` `runtime_version` | `estimated_ram_mib` `estimated_vram_mib` |
| `[[variants.artifacts]]` | `role` `path` `size` `sha256` `source` | `sha256_origin` `license` |
| `[variants.artifacts.source]` | `kind` と取得元ごとのキー（7.2） | なし |
| `[variants.artifacts.license]` | `[license]` と同じ5項目 | なし |
| `[[variants.dependencies]]` | `role` `id` `version` `variant` | なし |

`variants`、`artifacts`、`dependencies` はテーブルの配列。バリアントは1つ以上必要で、各バリアントに `role = "weights"` のファイルを1つ以上指定する。

同じ役割に複数のファイルを指定できる。分割した重みや ONNX の外部データは、必要な相対配置を保つように1ファイルずつ `path` を書く。

#### 値の型と書式

- **識別子**　パッケージと依存先の `id` は `namespace/name` とする。各部分とバリアント名（`id`、依存先の `variant`）は `[a-z0-9][a-z0-9-]*` に一致する文字列を使う。
- **版**　`package.version` は `1.2.0` のように整数3つをピリオドで区切った文字列で指定する。先頭の余分なゼロ、プレリリース、ビルド情報は認めない。
- **用途と環境**　`tasks`、`languages`、`hub_tags` は文字列の配列で指定する。`os` と `arch` も同じ型を使う。メモリの見積もりは MiB 単位の0以上の整数で、動作を保証しない。
- **形式と役割**　`format`、`precision` と各 `role` は文字列を使う。`runtime`、`runtime_version` と依存先の `version` も文字列で指定する。
- **ファイル**　`size` はバイト単位の正の整数。`sha256` と `text_sha256` は小文字の16進数64桁の文字列。`sha256_origin` には `source-guaranteed`、`source-api`、`first-download` を指定できる。`source-api` の別名 `hub-api` も受け付ける。
- **利用条件**　`expression` は文字列、`url` は HTTPS の URL、`requires_acceptance` は真偽値。`redistribution` は `allowed`、`denied`、`unknown` のいずれかにする。ファイルに個別の `license` があれば、パッケージの条件に加えて確認する。

### 7.2 取得元とファイル名

各ファイルに取得元を1つ指定する。取得元のキーはすべて文字列で、異なる種類のキーは混ぜられない。

| `kind` | 必須の指定 |
| --- | --- |
| `https` | `url` にホストのある HTTPS URL を指定する。利用条件の URL と同様、ホストの前にユーザー名やパスワードを付けられない。 |
| `huggingface` | `repo` は `名前` または `名前空間/名前`。`revision` は16進数40桁のコミット ID。`file` はリポジトリ内の相対パス。 |
| `github-release` | `repo` は `所有者/名前`。`tag` にリリースのタグ、`asset` にディレクトリを含まないファイル名を指定する。 |

保存先の `path` と Hub の `file` には `/` 区切りの相対パスを使う。`asset` と同じ[ファイル名の規則](../src/manifest/relative_file.rs)を各要素に適用する。

空の要素や `.` と `..` は使えない。逆斜線、Windows の予約名、末尾の点や空白なども拒否する。

| 名前（英字の大小は問わない） | 形式名 | 拡張子 |
| --- | --- | --- |
| `pt` `pth` `ckpt` `pkl` `pickle` | 拒否 | どの形式を申告しても拒否 |
| `bin` | 拒否 | `onnx`、`gguf`、`safetensors` の申告時のみ許可 |

保存先と取得元の両方で[圧縮名も検査する](hub.md#マニフェストの形式申告とファイル名)。中身から形式を判別する機能はない。

### 7.3 本体で確かめること

JSON Schema はキーの過不足や値の書式を検査する。取り込みには元の TOML も必要になる。例えば JSON Schema で整数として扱える `1.0` を、TOML の整数欄に書くと本体は拒否する。

#### 読み込みと固定

- バリアントの `id` はパッケージ内で、依存先の `role` は親バリアント内で一意とする。保存先はバリアント内で大小文字や Unicode 正規化による衝突を認めない。ファイルと親ディレクトリの衝突も拒否する。
- HTTPS URL 内の IPv6 アドレスの構文を検査する。取得元の URL では末尾のファイル名をパーセント表記から復号して拡張子を調べる。
- 同じマニフェスト内で同じ `sha256` には同じ `size` を指定する。Hub の `repo`・`revision`・`file`、または GitHub Releases の `repo`・`tag`・`asset` が同じ組なら、`sha256` も一致させる。Hub のコミット ID と GitHub の `repo` は英字の大小を区別せず比較する。
- 同じ索引に記録したパッケージ ID と版では、コメントや改行を含めて原文の SHA-256 が一致する必要がある。内容を変えるときは版を上げる。

#### 依存解決と利用条件

[解決時](../src/offline/plan.rs)には選んだバリアントについて次の検査を行う。

- 依存先の版の条件を解釈し、依存の循環や欠落を調べる。`runtime_version` と依存先の `version` には `=1.0.0` や `^1.0` などの[比較式](../src/resolve.rs)を使う。
- OS とアーキテクチャのほか、ランタイムの名前と版、形式を照合する。`os` または `arch` が空なら適合する環境はない。
- `hub_tags` を指定した場合は、選んだファイルの Hub の `repo` と `revision` の組が1組に定まる必要がある。
- 利用条件の本文を `text_sha256` と照合する。`LicenseRef-Unknown` には `requires_acceptance = true` と `redistribution = "unknown"` を求める。

### 7.4 実際に取得したファイルの例

各例は固定コミットから取得して照合した1ファイルを記載する。パッケージ ID と版はこのカタログの例に付けたもの。モデル全体の構成や推論の動作は確認していない。

| マニフェスト | 対象ファイル | バイト数 |
| --- | --- | ---: |
| [google/embeddinggemma-300m](../examples/manifests/embeddinggemma-300m.toml) | `2_Dense/model.safetensors` | 9,437,272 |
| [black-forest-labs/FLUX.1-dev](../examples/manifests/flux-1-dev.toml) | `vae/diffusion_pytorch_model.safetensors` | 167,666,902 |
| [onnx-community/silero-vad](../examples/manifests/silero-vad.toml) | `onnx/model_int8.onnx` | 639,383 |

最初の2件の `gate-check` は転送試験で使ったランタイム名。条件本文を確認できなかったため、`text_sha256` には [Decarabia の注意文](../src/draft.rs)のハッシュを記録した。配布元の条件はモデルのページで別途確認する。

Silero VAD の例は固定コミットの `LICENSE` 本文を使う。依存先の書き方は[合成データの例](../tests/fixtures/demo/catalog/ja-asr.toml)を参照。

### 7.5 v1 の範囲外

- 旧草案の `package.description` と `variants.requirements.runtimes` は未知のキーとして拒否する。ランタイムは `runtime` と `runtime_version` で1つ指定する。依存先の `variant` は省略できない。
- 名前空間の所有者や信頼設定の宣言、署名とその検証、分割ファイル名や外部データ参照の自動検証は含めない。原文のハッシュだけで配布者の身元を確認することはできない。
- インストールフック、シェルコマンド、任意コードを実行するためのキーは設けない。

## 8. 依存解決と Lockfile

- ルート要求から依存 DAG を構築する。循環・未知の依存・矛盾するバージョンを明示的なエラーにする。
- 初期実装は固定バージョンと SemVer 範囲、明示バリアントを対象とする。複雑な SAT 解決は必要性が実証されてから検討する。
- 1プロジェクト内では同じパッケージ ID の異なるバリアント・バージョンの同時要求を MVP では拒否する。別プロジェクトでは共存できる。
- 同じ要求・カタログスナップショット・対象環境・ポリシーから同じ結果を返す。推奨バリアントを暗黙に変更しない。
- lockfile にはカタログ ID・固定リビジョン、マニフェスト digest、解決済みバージョン・バリアント、依存辺、各ファイルの SHA-256・サイズ・取得元、ライセンス本文 digest、対象プラットフォームを記録する。
- `sync --locked` は再解決せず、lockfile の条件を満たすものだけ取得する。ローカルの同意記録は lockfile に含めず、別ユーザーの同意を流用しない。
- `update` は差分（容量・互換性・ライセンス変更を含む）を提示し、新しいビューの検証完了後に切り替える。旧版は参照がある限り保持する。
- lockfile には認証トークン、ユーザー名、絶対ローカルパスを含めない。

## 9. ストレージとライフサイクル

### 9.1 ディレクトリ（例）

```text
$DECARABIA_HOME/
  db.sqlite3
  catalog/
  blobs/sha256/ab/<full-sha256>
  packages/<manifest-digest>/<variant>/<relative-path>
  staging/<job-id>/
  locks/
  trash/
```

Linux は XDG_DATA_HOME、Windows は LocalAppData を既定とし、ユーザーがストア位置を指定できるようにする。MVP はユーザー単位のローカルファイルシステムを対象とし、SMB/NFS などの共有ストアは対象外。

### 9.2 CAS と公開ビュー

- 完全性検証済みの同一 SHA-256 の成果物を 1 blob として扱う。部分ダウンロードや未検証データは公開しない。
- staging で書き込み、サイズと SHA-256 を検証した後、同一ファイルシステム内で原子的に公開する。DB と FS を単一トランザクションと仮定せず、起動時リカバリーで整合させる。
- パッケージビューは実行エンジンが期待する相対ファイル構造を再現する。可能なら CoW reflink を使用し、利用できない場合はコピーを安全な既定値とする。読み取り専用 CAS を信頼できるアプリに公開する場合に限りリンク方式を明示的に有効化できる。同一ユーザーの書き込みから hardlink を完全保護できるとは仮定しない。
- CAS の重複排除とビューの実使用容量を区別して表示する。コピーが必要な環境で物理的な重複ゼロを保証しない。
- Hugging Face の既存キャッシュは読み取り・明示インポートのみ。外部キャッシュを削除・改変せず、ETag や Xet hash を常に SHA-256 とみなさない。

### 9.3 参照・GC

インストール状態、プロジェクトの pin、アプリの実行 lease、進行中ジョブを GC のルートとする。SDK はパスを取得するだけでなく lease を取得・解放する。CLI の path は登録済みパッケージのみ対象。

GC は排他制御下で到達可能性を再確認し、参照のない対象を隔離後に削除する。クラッシュや不明な参照状態では削除より保持を選ぶ。`gc --dry-run` と回収可能容量の表示を必須とし、初期版で自動 GC はしない。

### 9.4 状態遷移

```text
planned -> awaiting_consent -> queued -> downloading -> verifying
        -> materializing -> installed
        -> failed / canceled / interrupted (各処理段階から)
```

既存インストールがある場合、失敗した新規取得・更新によって既存ビューを壊さない。孤立 staging の削除と再開、孤立 blob の検査を `doctor` / `repair` で扱う。

## 10. 取得元と転送

| 取得元 | 優先度 | 方針 |
|---|---|---|
| HTTPS | MVP | Range 対応時は再開、非対応時は再取得 |
| Hugging Face | MVP | 固定コミット、認証、既存の Hub API・取得手法を利用。Xet ネイティブ連携は別途検証 |
| ローカルファイル | MVP | 明示インポート、ストリーミング検証 |
| GitHub Releases | v0.2 | 固定リリース資産とマニフェストの hash 検証 |
| OCI / ModelPack | v0.3以降 | ORAS/OCI 互換性を検証 |
| XFER / LAN | v0.3以降 | 認証済みピアから既知 digest を取得、オリジンへフォールバック |

HTTP の部分取得では強い validator と Content-Range を確認し、取得対象が変化した場合は部分ファイルを破棄する。常に最終 SHA-256 とサイズを検証する。ダウンロード同時数・帯域・空き容量を制御し、同じ blob の並行取得は排他制御によって集約する。認証情報は許可した origin にのみ送信し、リダイレクト先へ無条件に転送しない。

XFER は任意依存とし、将来 `Fetcher` インターフェースを実装する。Decarabia 側の検証と認可は省略しない。

## 11. ハードウェア・ランタイム互換性

- OS、CPU アーキテクチャ、RAM、GPU 型番・VRAM、検出可能な GPU バックエンドを収集する。Linux/Windows の CPU 実行環境を最低限の対象とする。
- 形式、ランタイムのバージョン、必要な機能、量子化、推定 RAM/VRAM をマニフェストに記述できるようにする。
- `compatible / incompatible / unknown` の3値で判定し、理由を返す。推定メモリ不足は警告またはアプリ側のポリシーに従う。
- LLM のコンテキスト長、KV キャッシュ、他プロセスの使用状況などでメモリ消費が変わる。検出結果は参考情報であり、推論の実動作を保証しない。
- 複数GPUの VRAM を自動的に合算して動作可能と判断しない。ランタイムが分割実行に対応する場合のみ将来対応する。
- MVP では OS/arch/形式と容量見積もりを中心にし、NVML、ROCm、Vulkan、DirectML の詳細検出は後続。

## 12. ライセンス・セキュリティ

### 12.1 ライセンス

- ソフトウェア本体とモデルの利用条件を分離する。SPDX ID/式を利用できる場合は利用し、固有条件は LicenseRef、本文 URL、本文 digest で表す。
- 依存モデルを含む条件、取得元、配布条件、サイズを取得計画に表示する。条件が不明な場合は明示し、利用許可を推定しない。
- 同意は対象ライセンス本文 digest・対象パッケージ・ユーザー・時刻に紐づける。変更時は再確認する。
- gated model の提供元による承認・認証は Decarabia の同意で代替できない。
- 同意操作は使用・再配布の権利を自動付与しない。再配布は明示的に許可されたものだけを対象とし、unknown / denied は LAN 配布不可を既定とする。
- 非対話モードでは事前承認ポリシーがない限り同意待ちエラーを返す。包括的な無条件同意を既定にしない。

### 12.2 信頼モデル

| 脅威 | 対策 |
|---|---|
| 改ざんされたファイル | 固定 SHA-256、サイズ、取得後検証 |
| 悪意あるマニフェスト | 信頼済みカタログ・厳密なスキーマ・署名検証（段階導入） |
| dependency confusion | カタログと namespace を固定し、同名への暗黙フォールバックを禁止 |
| 古いカタログへの巻き戻し | バージョン・期限の検査。公開運用前に TUF 等の採用を検討 |
| path traversal / symlink race | 相対パス制約、絶対パス・`..`・予約名・大小文字衝突・シンボリックリンク脱出の拒否、OSに適した安全なファイル操作 |
| モデルに含まれるコード | 任意コードの実行禁止。pickle 系など危険な形式は既定拒否または明示ポリシーが必要。形式だけで安全性を保証しない |
| API トークン漏洩 | OS credential store、最小権限、ログ伏字、認証ヘッダーの送信先制限 |
| 悪意ある URL / SSRF | リモートマニフェストの URL とリダイレクトを検査し、内部・ローカル宛先は明示設定がない限り拒否 |
| ディスク枯渇 | 容量上限、事前見積もり、転送中上限、失敗時の整理 |

ハッシュ照合はファイル同一性を確認する仕組みであり、モデルが安全・正規であることの証明ではない。MVP のカタログは利用者が明示的に信頼したローカルファイルまたは固定 Git リビジョンを対象とする。一般公開カタログ・自動更新・サードパーティ投稿は署名・失効・信頼管理を整備してから開始する。

## 13. CLI・SDK・API

### 13.1 CLI（提案）

| コマンド | 機能 | 段階 |
|---|---|---|
| `catalog add/list/remove` | 明示したカタログの管理 | MVP |
| `search/info` | 検索、条件、サイズ、互換性表示 | MVP |
| `resolve` | 計画作成、lockfile 生成 | MVP |
| `install/sync` | モデル・依存の取得 | MVP |
| `list/path/paths` | インストール状態、役割別パス | MVP |
| `verify/repair` | 検査、破損修復 | MVP |
| `remove/gc` | 参照解除、安全な容量回収 | MVP |
| `doctor` | 環境診断とストア検査 | MVP |
| `update/pin/unpin` | 更新差分と明示的保持 | v0.2 |
| `import/export` | 既存資産の取込・持ち出し | MVP import / v0.2 export |
| `serve` | 認証付きキャッシュサービス | v0.3以降 |

機械可読出力には `--json` を提供し、stdout のデータと stderr のログ・進捗を分ける。`--offline` は外部ネットワークへの接続を行わず、`--dry-run` はインストール状態を変更しない（メタデータ取得の有無は明示する）。エラーは安定した機械可読コードを返す。

### 13.2 Rust SDK（概念例）

```rust
let hub = Decarabia::open(config).await?;
let plan = hub.plan(requirement, target).await?;
// アプリのUIで容量・利用条件を表示し、同意を取得
hub.record_acceptances(user_approved_terms).await?;
let installed = hub.install(plan).await?;
let lease = hub.acquire(&installed).await?;
let weights = lease.path_by_role("weights")?;
// 外部推論エンジンへ weights を渡す。lease は実行中保持。
```

公開型は安定したエラーコード、進捗イベント、キャンセル、同意が必要な項目の構造化表現を持つ。上記は API イメージで実装済みコードではない。

### 13.3 後続のローカルデーモン API

- Linux: Unix domain socket、Windows: named pipe。OS のアクセス制御で同一ユーザーに限定。
- API はバージョン管理し、計画作成、同意登録、ジョブ起動・状態・キャンセル、lease、パス解決を提供。
- Python・TypeScript SDK は IPC API のクライアントとして提供可能。遠隔アクセスはデフォルト無効。
- LAN キャッシュ配信 API はローカル管理 API と分離し、認証・TLS・digest 単位の認可を必須にする。
- テレメトリは既定無効。OpenTelemetry のローカル出力は opt-in とし、秘密情報・モデル名等の不要な送信を避ける。

## 14. ASTAROT との統合計画

現行機能を破壊せず、取得・検証・モデル配置の共通部分だけを段階的に委譲する。

| ASTAROT 側に残す | Decarabia に委譲する |
|---|---|
| 設定画面、モデル選択、利用条件の提示 | マニフェスト管理、必要な同意項目の生成 |
| ASR/TTS/RVC/OCR の処理とエンジン起動 | 依存モデル解決・転送・完全性検証 |
| 処理中・未保存設定時の適用制御 | 完了イベント、検証済みモデルパス |
| 推論固有のパラメータ・実行判定 | 互換性メタデータ、容量見積もり |
| アプリケーションの状態・設定 | パッケージ参照・キャッシュ・GC |

1. 現行ダウンロード定義を調査し、まず小規模な ASR または補助モデルのカタログを作る。
2. ASTAROT の既存ダウンロード機能を維持したまま Rust SDK アダプターを feature flag で試す。
3. 既存ファイルを検証し、明示操作で import できるようにする。元ファイルは移動・削除しない。
4. ASTAROT の既存 UI から進捗・同意・エラーを扱い、完了後の自動適用条件を維持する。
5. RVC の依存モデル、TTS、翻訳などへ段階的に拡大する。
6. オフライン・失敗・旧設定・更新の回帰テスト後に正式採用する。

ASTAROT で Decarabia のインストールを強制しない。初期は Rust ライブラリとして組み込み、デーモンは将来オプションにする。現行 README を根拠とした方針であり、実装コードの完全な監査・移行コスト算定は未実施。

## 15. 開発ロードマップ

| フェーズ | 成果物 | 完了条件 |
|---|---|---|
| Phase 0 | RFC、比較調査、ストア・取得方式 PoC | HF/HTTPS 固定ファイル取得、Windows/Linux の配置方式の検証 |
| v0.1 MVP | CLI/Core、ローカルカタログ、依存解決、lockfile、同意、CAS、検証、GC | ASR単体と複数依存のテストパッケージを再現可能に取得 |
| v0.2 | ASTAROT 試験統合、更新・署名検証、互換性拡張、GitHub 取得 | 既存ダウンロードから段階移行、失敗時も旧モデルを維持 |
| v0.3 | ローカルデーモン、SDK、LAN/XFER 試験、OCI 検証 | 複数クライアント・認証・配布制限・オリジン fallback の検証 |
| v1.0 | 安定スキーマ/API、公開カタログ方針、運用文書 | セキュリティレビュー、移行手順、再現性・互換性テスト |

MVP では GUI、公式クラウド、P2P、チャンク単位の重複排除、自動ランタイム導入を作らない。期間は実装調査後に決定する。

## 16. 技術スタック・リポジトリ構成

| 領域 | 候補 |
|---|---|
| 言語・非同期 | Rust / Tokio |
| CLI・データ | clap / serde / toml / JSON |
| DB | SQLite（rusqlite 等） |
| HTTP | reqwest + rustls（取得元互換性を検証） |
| hash・署名 | SHA-256 / 既存の監査された署名・更新検証ライブラリ |
| ロック・パス | OSファイルロック / directories / OS固有の安全なファイル操作 |
| 依存解決 | semver + 初期の決定的な DAG resolver |
| ログ | tracing、後続で OpenTelemetry |
| テスト | cargo-nextest、proptest、HTTP mock、OS別統合テスト |
| 開発・CI | mise、GitHub Actions、Conventional Commits、cargo-deny、cargo-audit |

```text
decarabia/
  Cargo.toml
  crates/
    core/
    manifest/
    catalog/
    resolver/
    store/
    fetch/
    policy/
    cli/
  schemas/
  examples/
  tests/fixtures/
  docs/rfcs/
  .github/workflows/
  README.md
  SECURITY.md
  LICENSE
```

依存ライブラリの採用は保守状況・ライセンス・OS対応の確認後に確定する。最初は過剰な crate 分割を避け、必要に応じて統合してもよい。

## 17. テスト・受け入れ基準

| 項目 | v0.1 の合格条件（目標） |
|---|---|
| 再現性 | 同じ lockfile から全アーティファクトの SHA-256 が一致 |
| 重複排除 | 同一内容を参照する2パッケージに対しCAS blobは1つ。ビュー容量は別計測 |
| 並行性 | 同一 blob を並行インストールしても破損せず、検証済み blob が1つ公開される |
| 再開 | Range 対応のテストサーバーで中断後に残りの範囲を取得。変化時は安全に再取得 |
| 障害復旧 | 任意の状態でプロセス停止しても未検証成果物を公開せず、既存版を維持 |
| 完全性 | 1バイト改変、サイズ違い、欠落ファイルを検出し成功扱いしない |
| 依存 | 循環・競合・欠落を検出。ダウンロード前に失敗理由が分かる |
| 同意 | 未同意・本文変更・条件不明をポリシーに沿って処理し、非対話で勝手に同意しない |
| オフライン | `--offline` で通信ゼロ、既存 blob のみで sync、欠落時は明示エラー |
| GC | lease / pin / インストール参照のある blob を削除しない |
| クロスプラットフォーム | Linux・Windows の CI で同一シナリオをテスト（リンク不可の環境を含む） |
| 安全性 | パストラバーサル、リンク脱出、悪意あるリダイレクト等の試験で拒否 |

性能評価は 1 MiB・1 GiB・10 GiB 相当の合成データ、同一ファイル再利用、並列取得、低速・中断ネットワークを対象とする。実測値として throughput、CPU/RAM、物理容量、再取得量を記録する。ネットワーク条件・ファイルシステム・OS・ディスクを併記する。実モデルを使う CI は利用条件を確認し、初期はライセンス上問題のない合成 fixture を使用する。

## 18. 最初の GitHub Issue 候補

- [ ] RFC-001: パッケージ ID・バリアント・マニフェストスキーマ
- [ ] RFC-002: Lockfile と決定的依存解決
- [ ] RFC-003: CAS・ビュー・lease・GC の整合性モデル
- [ ] RFC-004: ライセンス同意・カタログ信頼ポリシー
- [ ] PoC: Rust から HF 固定リビジョンを取得・検証する
- [ ] PoC: Linux/Windows のファイルロック・reflink/コピーの比較
- [ ] Impl: ローカルカタログと `search/info`
- [ ] Impl: HTTP fetcher の中断・再開・validator 検証
- [ ] Impl: SHA-256 CAS とクラッシュ復旧
- [ ] Impl: `resolve/install/sync/list/path`
- [ ] Impl: `verify/repair/remove/gc --dry-run`
- [ ] Test: 依存2個付きの架空モデル fixture と OS 別 E2E
- [ ] Integration: ASTAROT のモデル定義・状態遷移の調査とアダプター試作
- [ ] Security: 不正マニフェスト、リダイレクト、同意バイパスのテスト

## 19. OSS 運用と普及

- 最初は小さな審査済みカタログとサンプルを Git で管理し、独立したモデルホスティング費用を負わない。
- モデルの作成者・配布者を尊重し、配布元リンク、ライセンス、来歴を保持する。モデルを無断でミラーしない。
- マニフェスト仕様と SDK を公開し、他のローカルAIアプリ開発者が自ら統合できるようにする。
- カタログのコントリビューション、名前空間、署名鍵、失効、脆弱性報告の手続きを文書化する。
- Decarabia の名称、crate 名、CLI 名、商標の衝突確認は公開前に実施する。

## 20. 未決事項・主要リスク

| 論点 | 草案での判断 / 次の検証 |
|---|---|
| 既存 HF キャッシュとの二重保存 | 読み取り import を優先。reflink 等の実測、外部キャッシュとの共同所有は避ける |
| 安全なビューと物理重複排除の両立 | 安全なコピー既定、CoW 優先。OSごとの実装を PoC で確認 |
| 依存関係の表現力 | 初期は固定構成を優先。実際のモデル組合せから必要機能を抽出 |
| カタログ署名と更新 | MVP は明示的に信頼した固定カタログ。一般公開前に既存署名・TUF等を比較 |
| ライセンスの自動判定限界 | 機械判定を過信せず、unknown を明示し再配布を禁止側に倒す |
| モデル互換性 | エンジン固有の実行判定を代替しない。既知・未知を区別する |
| XFER/OCI との統合 | MVP の依存にしない。API と互換性を後続で検証 |
| 保守コスト | 対応元・モデル形式を限定し、利用実績から拡張 |

## 21. 参考資料（一次資料）

- ASTAROT README: https://github.com/kein5/astarot/blob/main/README.md
- ASTAROT モデル管理資料: https://github.com/kein5/astarot/blob/main/docs/internals/model-downloads.md
- Hugging Face Hub キャッシュ: https://huggingface.co/docs/huggingface_hub/en/guides/manage-cache
- Hugging Face Hub ローカルキャッシュ仕様: https://huggingface.co/docs/hub/en/local-cache
- ORAS 概要: https://oras.land/docs/
- ORAS Push/Pull とキャッシュ: https://oras.land/docs/how_to_guides/pushing_and_pulling/
- ModelPack モデル形式仕様: https://github.com/modelpack/model-spec/blob/main/docs/spec.md
- Conda の環境・lockfile 機能: https://docs.conda.io/projects/conda/en/stable/new-features.html

---

**結論:** Decarabia は「モデルを取得するツール」ではなく、「モデルを安全・再現可能に依存資産として管理するレイヤー」を目指す。最初の成功条件は ASTAROT のモデル管理を壊さず簡素化できることと、ASTAROT を使っていない利用者にも CLI 単体で価値があることの両立である。

初期提案後に名称、ソフトウェア本体の MIT ライセンス、実装言語 Rust を決定した。判断セット399でCLI名を決定した。スキーマは暫定。実機性能測定と網羅的な競合・法務レビューは未実施。0.1.0で使える操作は[実行例](../README.md#offline-demo)を参照。
