# Decarabia 初版設計案

2026-12-18 · 判断セット391 · [オフライン操作](../README.md#offline-use)

## 版ごとの範囲

**0.1.0 はオフラインで一周する CLI** とする。信頼済みのローカルカタログ、条件本文、要求、手元のファイルを使う。別 PC でも同じ対象環境と入力一式を用意し、同じ lock で取り込めることを確認する。

| 操作 | 0.1.0 の挙動 |
|---|---|
| `resolve PROJECT BUNDLE LOCK RUNTIME VERSION FORMAT` | OS・arch は実行環境、ランタイムと形式は引数で照合する。依存を含む確定版、空ストアでの必要量、条件本文と同意不足を表示し、指定先に lock を新規作成する |
| `import PROJECT BUNDLE LOCK SOURCE [--accept LOCK_SHA256]` | 同じ入力から計画を再構成し、lock 原文と一致しなければ停止する。要同意項目があれば毎回 lock 全体の明示承認を求める。検証済み blob から世代を作る |
| `list`、`path ID`、`verify ID` | パッケージごとの最新登録を列挙し、世代内のディレクトリを返す。指定 ID が属する世代で保存した lock 本文を登録時の SHA-256 と照合する。さらに lock とファイル一覧のパッケージ、パス、サイズ、ハッシュを照合し、パッケージとファイルごとの規約本文、登録済みのファイル、blob を再検証する |

0.1.0 ではカタログのスナップショットを識別子に使い、選択したバリアントに依存辺とファイルを含めて固定する。元のカタログは利用者が保管する。ビューは通常コピーで作り、ストア内で rename 後、SQLite で登録を一括確定する。既存世代は保持する。停止後に未登録のディレクトリや検証済み blob が残る場合がある。

**次版以降**に HTTPS・Hub 取得、条件本文のネットワーク取得、同意再利用、CoW 優先の複製、空き容量の予約、ジョブ再開、復旧、`repair`、`doctor`、`gc` を扱う。以下は将来の設計も含む。0.1.0 の対象は上表に限る。

[初期提案](proposal.md)のうち、単一ユーザーの Linux / Windows PC で、確認したファイル一式を再現し、利用が終わるまで保持する部分を具体化する。初版の設計上の決定事項は第8節にまとめた。

利用者が選ぶ単位は **パッケージ**、取得と重複排除の単位は **ファイル**、アプリに渡す単位は **世代** とする。世代にはルートと全必須依存の検証済みファイルがそろう。途中で一つでも失敗したら、その世代への切り替えは行わない。

## 1. マニフェストと解決

### 1.1 音声認識の例

日本語の音声認識モデルと設定を Hub から、必須の前処理モデルを HTTPS から取得する例。以下の二つは同じローカルカタログに置く別々の UTF-8 TOML ファイル。配布元・ハッシュ・条件・容量は架空で、ダウンロード用の実データはない。

**ルート** — `demo/ja-asr` の重みは同じディレクトリの設定を読む。

```toml
schema_version = 1

[package]
id = "demo/ja-asr"
version = "1.2.0"
tasks = ["asr"]
languages = ["ja"]

[license]
expression = "LicenseRef-Demo-ASR"
url = "https://example.org/asr/terms-v2.txt"
text_sha256 = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
requires_acceptance = true
redistribution = "denied"

[[variants]]
id = "onnx-cpu"
format = "onnx"
precision = "fp32"

[variants.requirements]
os = ["linux", "windows"]
arch = ["x86_64"]
runtime = "onnxruntime"
runtime_version = ">=1.18.0, <2.0.0"
estimated_ram_mib = 512

[[variants.artifacts]]
role = "weights"
path = "asr/model.onnx"
size = 104857600
sha256 = "1111111111111111111111111111111111111111111111111111111111111111"
[variants.artifacts.source]
kind = "huggingface"
repo = "demo/ja-asr"
revision = "0123456789abcdef0123456789abcdef01234567"
file = "cpu/model.onnx"

[[variants.artifacts]]
role = "config"
path = "asr/config.json"
size = 4096
sha256 = "2222222222222222222222222222222222222222222222222222222222222222"
[variants.artifacts.source]
kind = "huggingface"
repo = "demo/ja-asr"
revision = "0123456789abcdef0123456789abcdef01234567"
file = "cpu/config.json"

[[variants.dependencies]]
role = "frontend"
id = "demo/logmel"
version = "^1.0"
variant = "onnx-cpu"
```

**必須依存** — `demo/logmel` は別の条件を持ち、別のアプリから単独でも参照できる。

```toml
schema_version = 1

[package]
id = "demo/logmel"
version = "1.0.3"
tasks = ["feature-extraction"]

[license]
expression = "Apache-2.0"
url = "https://example.org/logmel/LICENSE"
text_sha256 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
requires_acceptance = false
redistribution = "unknown"

[[variants]]
id = "onnx-cpu"
format = "onnx"
precision = "fp32"

[variants.requirements]
os = ["linux", "windows"]
arch = ["x86_64"]
runtime = "onnxruntime"
runtime_version = ">=1.18.0, <2.0.0"
estimated_ram_mib = 32

[[variants.artifacts]]
role = "weights"
path = "frontend.onnx"
size = 2097152
sha256 = "3333333333333333333333333333333333333333333333333333333333333333"
[variants.artifacts.source]
kind = "https"
url = "https://example.org/logmel/1.0.3/frontend.onnx"
```

### 1.2 検証規則

必須項目と任意項目は[パッケージマニフェスト v1](proposal.md#7-パッケージマニフェスト-schema-v1) にまとめた。[実モデルの例](../examples/manifests/)と[JSON Schema](../schemas/manifest-v1.schema.json) も参照。

- `schema_version = 1` の既知フィールドだけを受理する。上例のうち languages、precision、メモリ見積もり、依存配列は任意。tasks と languages の各要素、および指定した precision には、空文字列や空白だけの文字列を使えない。ID は小文字英数字で始まり、以降は小文字英数字・ハイフンのみ。パッケージはこの二要素を / で区切る。版は安定版 SemVer（ビルド情報なし）。同じ ID・版の原文バイト列の変更を拒否する。
- バリアント ID はパッケージ内で一意。各バリアントに一つ以上の weights を要求する。分割重み、ONNX 外部データ、辞書も一ファイル一項目で元の相対配置を保つ。role は用途、path はパッケージ内の一意キー。ファイルと依存の role に空文字列や空白だけの文字列は使えない。複数の同じ role は path 順の配列で返す。依存 role は親内で一意。
- path と Hub の file は / 区切りの相対名に限定。絶対パス、空要素、ドット要素、逆斜線、コロン、Windows 予約名、末尾の空白・点、大小文字や Unicode 正規化での衝突、ファイルと親ディレクトリの衝突を拒否する。作成時もストア直下からリンクや再解析ポイントを辿らない。実行フックや任意コードの指定は受け付けない。pickle 系は[形式名とファイル名で拒否する](hub.md#マニフェストの形式申告とファイル名)。内容の判別はしない。
- size は正のバイト数、sha256 と text_sha256 は小文字16進64桁。同じマニフェスト内で sha256 が同じファイルは、バリアントが異なっても size が一致する必要がある。Hub は repo・完全なコミット ID・file を必須とし、ブランチやタグを拒否。同一マニフェスト内で repo・コミット ID・file の組が一致する場合、sha256 も一致する必要がある。repo は [Hub のリポジトリ ID](https://huggingface.co/docs/huggingface_hub/package_reference/utilities#huggingface_hub.utils.validate_repo_id) を `名前` または `名前空間/名前` の形で指定する。HTTPS は認証情報を含まない固定 URL とサイズ・ハッシュで内容を拘束する。URL が同じでも内容の差し替えを追認しない。
- os と arch は各リスト内で OR、項目間は AND。候補名が空文字列または空白だけなら登録を拒否する。空のリストは候補がないため、環境を検出できなくても不適合とする。形式とランタイム名・版も照合し、依存を含め一つでも不適合なら停止、未検出が残れば unknown として理由を提示し明示確認を求める。それ以外は compatible。estimated_ram_mib と estimated_vram_mib は警告用で、どちらも省略できる。指定する場合は MiB 単位で 0 以上の整数を使う。実行可否の最終判断はアプリに残す。

### 1.3 固定と再現

利用者が明示的に信頼したローカルカタログを取り込み、一覧全体の SHA-256 をスナップショット ID とする。名前空間ごとにカタログを一つ固定する。ハッシュは配布者の身元を証明しない。

一覧は相対パスの UTF-8 バイト順に並べる。各項目は、元の表記の相対パス（UTF-8）、原文の SHA-256（小文字16進の ASCII 64文字）の順に連結する。各フィールドの直前に、そのフィールドのバイト数をビッグエンディアンの符号なし64ビット整数で付ける。項目間に区切り文字は入れない。

`decarabia.toml` には `schema_version = 1`、project.id、requirements（id、version、variant）を指定する。未知のキーやテーブルがあれば、位置と名前を示して読み込みを止める。次版以降の単発 install は同じ要求を CLI 用に合成する。未解決 ID の辞書順に既知の全制約を満たす最高版を選び、明示されたバリアントの必須依存を追加する。選択済みと矛盾する後発制約、循環、欠落は要求経路付きで停止。初版は下位版へ戻る探索をしないため、解があっても明示固定が必要な場合がある。

`decarabia.lock`（UTF-8 TOML）にはスキーマ版、要求の原文ハッシュ、対象 OS・arch・ランタイム、カタログ ID とスナップショット、各ノードの ID・確定版・variant・原文ハッシュ、role 付き依存辺、全ファイルの path・role・size・sha256・source、条件一式を保存する。ノードは ID、辺は親と role、ファイルは path 順。時刻・同意・資格情報・絶対パスを含めない。

例では ja-asr 1.2.0 → frontend → logmel 1.0.3 に確定し、3ファイル計 106,958,848 バイトとなる。次版以降の `sync --locked` は信頼済みスナップショットから固定ノードと辺・ファイル・条件を照合し、要求や対象との不一致、資料不足なら停止する。再選択や最新版への代替は行わない。別 PC には固定カタログも必要になる。

## 2. 条件の表示と同意

計画画面にはルートと依存を分け、版・出所・ファイル一覧・転送量・必要容量・互換性の理由を示す。各パッケージの SPDX 式または LicenseRef、本文 URL、本文全文、再配布区分（allowed / denied / unknown）、要同意項目を並べる。ファイル固有の `[variants.artifacts.license]` があれば同じ構造で追加し、親の条件も保持する。

1. パッケージとファイルの本文 URL には、本文を同梱する場合もユーザー情報を含まない絶対 HTTPS URL を指定する。本文は固定カタログに同梱するか、次版以降は計画時に URL から取得する。表示前に原文バイト列の SHA-256 を照合し、プレーンテキストとして表示する。本文欠落・不一致・利用条件不明なら新規取得を止める。再配布可否だけが unknown の場合は区別して表示する。初版に再配布機能はない。
2. ユーザー専用 SQLite に、カタログ ID、パッケージ ID・版・variant、適用範囲（全体または path）、条件の全フィールド、ユーザー識別子、確認時刻 UTC、計画の lock ハッシュを記録する。本文は digest 別に保存する。要同意の全項目が明示的に承認されるまで、モデルの転送・既存データの新規登録を行わない。例では両方の条件を表示し、ja-asr だけに同意を求める。
3. 再利用時はユーザー、対象、条件の完全一致を要求する。更新候補は旧版との差分を表示し、版または本文・適用範囲・再配布区分等が変われば旧同意を流用しない。要同意から不要への変更も差分確認を求める。確認画面と実行時の計画が違えば計画を作り直す。拒否時は旧世代を維持する。
4. 非対話で確認不足なら `CONSENT_REQUIRED` と不足項目を返す。別ユーザーの記録や CAS の存在は承認の代わりにならない。配布元のアクセス承認と認証は別に必要。既存ファイルのローカル検査だけなら再同意も通信も不要。

## 3. 保存と共有

既定ルートは Linux の `$XDG_DATA_HOME/decarabia`（未設定時は `~/.local/share/decarabia`）、Windows の `%LOCALAPPDATA%\Decarabia`。`DECARABIA_HOME` で変更できる。ユーザー専用の単一ローカルファイルシステムに限定する。

```text
db.sqlite3                         世代・参照・ジョブ・同意
catalog/<snapshot>/                固定マニフェスト
terms/sha256/<digest>              検証済み本文
blobs/sha256/ab/<digest>           ファイル全体の SHA-256、ab は先頭2桁
staging/<job>/<digest>.part        未公開の転送データ
views/<generation>/<namespace>/<name>/<path>
locks/                             ストア・ジョブ・digest・利用中世代の OS ロック
trash/                             隔離領域
```

部分ファイルのジョブ ID とビューの世代 ID は、それぞれディレクトリ名一つとして扱う。第1.2節の相対名の規則に従い、区切り文字を含めない。各 ID の発行側で、保存先のファイルシステム上で名前が衝突しないようにする。ビューの保存先を組み立てる際は、パッケージの名前空間と名前にも Windows 予約名を使えない。

同じ内容は配布元を問わず一つの不変 blob に集約し、出所と条件は各マニフェスト側に保持する。アプリには世代別の通常ファイルを渡す。コピーオンライトの複製を優先し、非対応ならコピーする。書き換えが CAS に届くハードリンクは使わない。例の設定は `views/<generation>/demo/ja-asr/asr/config.json` に置く。

### 次版以降の参照と回収

SQLite で世代ごとのファイル一覧と、所有者・種別・対象を一意にした参照行を保持する。インストール（プロジェクトとルート）、設定に残る世代の固定、実行中の lease、未完了ジョブを起点とする。ジョブは計画時から必要な digest を保持する。各 digest の参照数は依存を辿って到達する異なる起点の数。同じ起点から二経路あっても一回と数え、可変カウンタだけには頼らない。

たとえば A が上例、B が logmel 単体を登録すると frontend.onnx の参照は2。A の登録を消しても B の1が残る。A が実行中なら lease も別に残り、終了後に A のビューを回収できる。SDK は世代の共有 OS ロックを保持するハンドルを返し、解放時に lease 行を外す。異常終了後は排他ロックを取得できたときだけ残存 lease を整理する。

参照の変更と GC は短時間のストア排他ロック下で直列化する。手動の `gc --dry-run` は未到達のビューと blob を分けて論理容量を示す。実行時は到達性を再計算し、削除予定を DB に記録、同一ボリュームの trash に移動後、記録を確定して削除する。不明な参照やロック競合は保留する。中断時は予定行と実ファイルを照合し、参照が戻っていれば検証して復元する。DB が読めなければ GC を止める。

## 4. 次版以降の取得と復旧

### 計画と容量

`planned → awaiting_consent → queued → downloading → verifying → materializing → installed` をジョブ ID とともに永続化する。対象ごとの旧世代 ID も記録する。実行前に同じ digest の取得を一つにまとめ、先行ジョブの完了後に再検査する。

必要空き容量は **不足する固有 blob の全サイズ ＋ 新規ビュー全ファイルのコピー量 ＋ 64 MiB の予備**。既存の旧版は切り替え前に解放しない。部分ファイルの破棄や複製方式の変更に備え、再開分や CoW の節約は事前に差し引かない。上例の初回は 281,026,560 バイト、logmel が検証済みならそこから 2,097,152 バイト減る。転送量は別に見積もる。並行ジョブの未消費予約を空きから引き、排他下で予約する。書き込み中も再確認し、容量不足なら `NO_SPACE` で中断し旧版を残す。

### 通信と公開

- digest ごとの OS ロックを取得し、CAS を再照合する。欠落時は固定元から取得する。HTTPS のみを許し、転送先変更ごとに許可ホスト・接続先を確認し内部宛てを拒否する。資格情報は指定 origin に限定し、署名付き一時 URL やトークンは永続化・ログ出力しない。
- HTTP は identity 表現を要求する。書き込み済みデータを同期してから、固定元、期待 digest・サイズ、強い ETag、確定長 N を記録する。切断時は初回の接続を除いて最大3回まで再試行する。再試行前の待ち時間は順に1秒、2秒、4秒とし、3回目の再試行でも切断されたら interrupted とする。再開時に未確定末尾を切り、実長不足や validator 欠落時は先頭から取り直す。
- 同一表現に `Range: bytes=N-` と `If-Range` を送り、206・同一の強い ETag・Content-Range の開始 N と総長・終端と受信長の整合を確認した場合だけ追記する。200 は切り詰めて全体として受ける。416、範囲不整合、表現変更なら部分を破棄し全体取得に一度戻る。既に期待長ならまず検証する。[HTTP の範囲要求](https://www.rfc-editor.org/rfc/rfc9110.html#name-range-requests)に従う。
- 期待長超過は即停止する。全体のバイト数と SHA-256 を読み直し、一致したファイルだけを同期し同一 FS 内の rename で CAS に公開する。不一致は隔離して `INTEGRITY_MISMATCH` とし、期待値を変更しない。ローカル import も同じ検証を通し、原本には書き込まない。
- 全ファイルから非公開ビューを作って再検証し、世代固有の場所へ rename する。ファイルと対応可能な環境で親ディレクトリを同期する。ストア排他下の SQLite トランザクションで、計画時の旧世代が現在も同じ場合だけ新世代の登録、参照切り替え、ジョブ完了を一括確定する。競合なら再計画。パス解決は DB に登録済みの正常な世代だけを対象にする。

### 停止位置別の扱い

起動時と doctor で、ジョブの OS ロックを取得できるものだけを照合する。中断ジョブは同じ固定計画・同意を再確認して sync または install で再開する。明示取消は再開せず、専用の部分ファイルと予約・ジョブ参照を解放する。

| 停止位置・検出内容 | 復旧動作 |
|---|---|
| 転送中 | 確定長まで戻し再開条件を検査。予約を実態に合わせて取り直す |
| CAS 公開後、DB 記録前 | 孤立 blob を全量検証し、一致すれば再利用 |
| ビュー公開後、参照切り替え前 | 旧参照を維持。計画と全内容を再照合し、合わなければ再構築 |
| DB 確定後、後片付け前 | 登録済み世代を確認し、残った一時物だけを清掃。欠落なら異常扱い |
| ビューだけ破損 | verify が対象世代を異常として報告。repair が正常な CAS から別世代を作る |
| CAS が破損 | 該当 digest の再利用を止め隔離。正常なビューのコピーを再検証するか固定元から再取得し、影響する各ビューを検査 |

修復でも使用中のファイルを上書きしない。正常な既存ビューは維持し、壊れた世代の新規貸し出しを止める。オフラインで復元材料がなければ不足 digest を返す。DB 消失時にファイル名から同意や所有者を推定しない。

## 5. 次版以降の CLI と Rust ライブラリ

CLI は `decarabia <command>` とし、引数、表示、確認入力、終了コードを担当する。Rust ライブラリが検証、解決、計画、同意照合、転送、保存、参照、診断を一元管理する。CLI と組み込みアプリは同じ計画 ID に対して同じ操作を呼ぶ。

| コマンド案 | ライブラリの処理と結果 |
|---|---|
| `catalog add/list/remove`、`search`、`info` | 固定資料の登録・検索と条件表示。利用中スナップショットは保持 |
| `resolve --project decarabia.toml` | 依存解決と計画生成。lock を出力し、既存 lock の置換前には差分を提示 |
| `install ID --variant NAME`、`sync --locked` | 単発要求またはプロジェクトの計画を確認し、取得・検証・世代登録 |
| `import ID --from DIR --variant NAME` | 明示したディレクトリを計画の相対名で検査し、不足は報告 |
| `list`、`path ID --role ROLE`、`paths --project FILE` | 登録一覧と世代別パス。単数要求で複数候補ならエラー |
| `verify ID`、`repair ID`、`doctor` | ローカル検査、固定内容の復旧、環境・残存ジョブの診断 |
| `remove ID`、`gc` | 指定所有者の登録解除と、未参照データの手動回収を分離 |

`--project` 省略時の単発操作は CLI 専用の登録領域を使う。`--json` は結果・エラーコードを stdout、進捗を stderr に分離する。成功は終了値0、ヘルプ・版情報の標準出力への書き込み失敗は1、入力・解決失敗は2、確認待ちは3、転送・容量不足は4、検証失敗は5。`--non-interactive` は入力を待たない。`--offline` は本文を含め通信ゼロ、`--dry-run` はローカル資料だけで差分を表示し、状態を変更しない。

```bash
decarabia catalog add ./demo-catalog
decarabia install demo/ja-asr --variant onnx-cpu --dry-run
decarabia install demo/ja-asr --variant onnx-cpu
decarabia path demo/ja-asr --role weights
decarabia verify demo/ja-asr --offline
decarabia remove demo/ja-asr
decarabia gc --dry-run
```

CLI が出すパスは照会時点の情報。長時間使うアプリは Rust 側で世代と lease を一緒に取得する。最初の統合先 ASTAROT では、UI が計画を表示し、受理したジョブの進捗・取消・完了を扱う。取得完了と設定適用は別操作とする。新世代を永続参照で固定してから、アプリが対象設定の変更と稼働状態を再確認して保存し、成功後に旧固定を外す。保留時は旧設定を維持する。途中停止で両方残れば次回に保存済み設定と照合する。アプリ固有の処理はライブラリに持ち込まない。

## 6. 次版以降の配布元との境界

Hub の検索結果と固定計画の照合、再開試験、タグの保存については[判断セット401](hub.md)を参照。0.2.0 では第1・2節のハッシュ欠落と条件不明の扱いを同決定の問2・3で更新する。

| 既存の仕組み | 委ねること | Decarabia が保持すること |
|---|---|---|
| [Hugging Face Hub](https://huggingface.co/docs/huggingface_hub/en/guides/download) | リポジトリ、リビジョン指定、認証、ファイル配信。既存[キャッシュ](https://huggingface.co/docs/huggingface_hub/en/guides/manage-cache)は明示 import で読み取るだけ | 固定コミットとファイル名、取得結果の SHA-256、異なる配布元を結ぶ依存辺。ETag や Xet の識別子をファイル SHA-256 に読み替えない |
| [GitHub Releases](https://docs.github.com/en/rest/releases/assets) | 公式 REST API によるタグ単位の Release とアセット一覧、署名付きリダイレクト配信 | `owner/repo` とタグとアセット名、3段階のハッシュ由来（`source-guaranteed` / `source-api` / `first-download`）、重み向けの条件本文（リポジトリ SPDX を重み条件として自動適用しない） |
| [Civitai](https://developer.civitai.com/site/reference/models) | 公式公開 API（利用者自身の資格情報とレート制限内。規約 11.4）による検索、バージョン・ファイル一覧、ハッシュと形式メタデータ | 許可フラグと基盤モデル名の「条件付きで既知」表示、未検証範囲の明示、NSFW 既定 `false`、利用者トークン非保存 |
| [OCI descriptor](https://github.com/opencontainers/image-spec/blob/main/descriptor.md) | 将来の配布では既存の mediaType・digest・size、レジストリとクライアントを使う（様子見） | 上流 descriptor への参照。圧縮層の digest と展開済みファイルの digest を区別する |
| [ModelPack](https://github.com/modelpack/model-spec/blob/main/docs/spec.md) | 将来は標準のモデル構成・層・メタデータをアダプターで読む（様子見） | 標準で足りないローカルの選択・依存・同意・アプリ別参照だけを補う |
| ComfyUI 配置（[ComfyUI-Manager](https://github.com/Comfy-Org/ComfyUI-Manager) 目録参照） | `save_path` の置き場所知識のみ。目録自体は GPL-3.0 のため MIT 本体に同梱しない | Hugging Face 等の一次配布元 API へ再解決したハッシュ・条件、参照記録・lease と整合した配置管理、既存ユーザー配置ファイル非上書き |

TOML はインストール計画の入力に限定する。独自の配布アーカイブ、レジストリ API、チャンク形式を追加しない。上流の情報を損失なく対応付けられない場合は未対応とし、推測で変換しない。

## 7. 初版の非目標と受け入れ条件

推論、学習、変換、ランタイム導入、GPU 自動選択、権利や動作の保証は対象外。GUI、常駐サービス、複数ユーザー共有、ネットワークストレージ、LAN/XFER、OCI/ModelPack 取得、公開カタログ運用、自動更新・自動 GC、専用 update コマンド、ASTAROT 本体の移行は後続とする。版変更は新しい要求を resolve し、差分確認後に sync する。

0.1.0 では [結合テスト](../tests/offline.rs) で、独立した2ストアへの再現、同意不足、固定入力の変更、依存の不適合、破損箇所の特定、登録失敗時の旧世代維持を確認する。実機での配置先・権限、長いパス、容量不足も配布前に確認する。

次版以降は Linux と Windows で第1節相当の合成データを使い、以下も合格条件とする。

- 同じ lock で3ファイルが一致し、依存循環や固定内容の差し替えは公開前に拒否される。
- 同時取得しても共通 blob は一つ。片方の登録解除と GC 後も、もう片方のモデルと実行中の旧世代を読める。
- 206、200、ETag 変更、容量不足、第4節の各停止位置を試し、不完全な世代が見えない。
- 本文変更時は非対話で停止し、拒否後も旧版が残る。オフライン検査の通信回数はゼロ。
- ビューと CAS を別々に1バイト変更し、前者は通信なし、後者は正常コピーまたは固定元で修復できる。

## 8. 初版の決定事項

2026-12-13 に全6件について、当初の暫定案を採用すると決定した。CLI 名は `modelhub` を維持する。

| 論点 | 採用案と得失 | 不採用案と得失 |
|---|---|---|
| CLI 名 | `modelhub` 維持。草案の操作例を引き継げるが製品名から探しにくい | `decarabia` へ改名。検索・案内を統一できるが既存例と呼び出しを直す必要がある |
| 依存解決 | 範囲指定＋決定的な選択。更新しやすいが解を見逃し得る | 完全固定のみ。実装と検証が容易だが版変更の手間が増す |
| 同意の再利用 | 版ごとに確認。対象が明確だが同文でも再確認が増える | 対象と条件が同一なら版をまたいで再利用。操作は減るが適用範囲の判定が難しい |
| ビュー | CoW 優先、コピーへ切り替え。書き込みを隔離できるが容量が増え得る | コピー限定。OS 差を減らせるが常に全量分の容量が要る |
| カタログ | 明示的に信頼したローカル版。再現しやすいが配布と更新が手動 | 署名付きリモート版。更新を届けやすいが鍵・失効・巻き戻し対策が必要 |
| 最初の連携試験 | ASTAROT の小さな補助モデル。障害時の影響は小さいが依存共有を試せない | 複数依存のモデル。共有効果を測れるが設定移行と障害の切り分けが難しい |

2026-12-15 決定変更：CLI 名を `modelhub` から `deca` に変更した。旧名は一般的で他と衝突しやすく、新名は短く Decarabia とのつながりが分かりやすいため。

2026-12-18 判断セット399で、既存のnpmコマンドとの衝突を避けるため、CLI名をクレート名と同じ `decarabia` に決めた。

同日、けいちゃんが日本の J-PlatPat、米国の USPTO、WIPO Global Brand Database の公式記録を読み方の揺れも含めて照会し、製品名 Decarabia に該当する記録は見つからなかった。日本では DECA（登録第5717673号、第42類）が存続中だったため、CLI 名は `deca` に戻さず `decarabia` を維持することにした。

### 配布元拡張の決定（2026-12-20 · 判断セット423）

2026-12-20 に配布元の拡張方針6問をすべて推奨案で決定した。

1. **専用対応の範囲（問1）**: 専用対応は GitHub Releases、Civitai、ModelScope（規約確認が通った場合のみ）の3つに限る。OCI は様子見、Kaggle と NVIDIA NGC は固定 HTTPS URL で扱う。
   - **規約関門の結果（2026-12-20）**: ModelScope は一次利用規約の確認で不通過とし、専用対応から落とした。国際版 `modelscope.ai` 利用規約（[terms_INTL_EN.md](https://www.modelscope.ai/protocol/terms-of-service)、2025-08-21 改定）第1.2条が、事前の書面許可なくスクリプト・ソフトウェア・ツール等で情報をやり取りまたはダウンロードすることを自動・手動を問わず禁止しており、公開 API の例外規定がないため。中国本土版 `modelscope.cn` 利用規約（2025-08-27 発効）第10.2条も中国本土向けサービスである旨を明記している。回避策は設けない。
2. **Civitai のライセンス扱い（問2）**: SPDX 必須にしない。投稿時の許可フラグと基盤モデル名を「条件付きで既知」として承認画面へ出し、未検証の範囲（基盤モデル自身のライセンスや説明文内の独自条件など）を文言で明示する。利用規約第11.4条（[Civitai Terms of Service](https://civitai.com/content/tos)）の公開 API 例外は利用者自身の資格情報とレート制限内での利用を条件とするため、共有トークンは同梱しない。
3. **pickle 形式の扱い（問3）**: 既定拒否を維持し、0.2.0 の全面拒否を「形式・出所・ハッシュを示した明示の別承認がある場合のみ通し、記録に残す」範囲で緩める。Hub 経路の既定は緩めない。
   - **判断セット526で取りやめ**: この別承認は作らない。pickle 系の拡張子はどの形式を申告しても拒否する。
4. **Ollama（問4）**: 利用規約（自動アクセス禁止）に対する許可取得は行わない。自動アクセスせず、利用者が取得済みのローカルストアを読む形のみ将来の候補に残す。
5. **AivisHub（問5）**: 仕様と利用条件の確認だけ先行し、採否は ASTAROT 側の音声モデル判断と合わせる。2026-12-20 の一次確認で、公開 OpenAPI 仕様（`https://api.aivis-project.com/v1/openapi.json` に無認証の検索・詳細・ダウンロード経路と `LicenseType` 列挙あり）と利用規約（[Aivis Project 利用規約](https://hub.aivis-project.com/terms-of-service/)、第9条・第10条でダウンロード後はモデル付属ライセンスに従う旨を明記）を確認した。エンジン（`Style-Bert-VITS2` は AGPL-3.0、`AivisSpeech-Engine` は LGPL-3.0）の採否とは分けて判断する。
6. **ComfyUI の配置（問6）**: 共有 `models` フォルダへの配置まで扱う。責務がアプリ配置へ広がるため、参照記録および lease と整合させ、利用者が手動配置した既存ファイルを上書きしない。

注記: Hugging Face 実装で `hf-hub` クレートを採用しなかった理由の記録はリポジトリに残っていない。

### Naming

Decarabia is a recursive acronym for **Decarabia's Engine for Content-Addressed Assets: Retrieval, Archiving, Bundling, Integrity, Attestation**.
