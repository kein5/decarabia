# Hub の検索と取得、タグ管理

[初版設計](design.md)・[ロードマップ](roadmap.md)

## 判断セット401 の決定

2026-12-19。以下は0.2.0の実装・受け入れ基準。初版設計のうち、ハッシュがない場合と条件が不明な場合は問2・3を優先する。

| 問 | 決定 |
|---|---|
| 1 | 検索結果から修正可能なマニフェスト案を作る。承認後は既存の resolve、lock、世代登録を共用する |
| 2 | API の SHA-256 があれば照合する。なければ承認後の初回取得で固定し、画面と lock で由来を区別する。次回からは固定値を検証する |
| 3 | 条件不明なら既定で停止する。不明であることへの独立した明示承認を記録した場合だけ進める。既知本文の不一致は停止 |
| 4 | 全ファイルとサイズを表示する。重みが複数なら選択を必須とし、付随物は既定で含める。推定は修正でき、pickle 系は選択できない |
| 5 | ゲート付き取得は HF_TOKEN がある場合のみ試す。指定 origin に限定し、ログ・lock・DB に残さない。拒否時は Hub の承認を案内する。非公開の全面対応は除く |
| 6 | tasks と languages は専用欄、利用者タグは自由文字列の別名前空間。残りの Hub タグは出所付きで保存し、種類の推定には使わない |
| 7 | 初版設計第4節のジョブ永続化、予約、再開と停止位置別復旧を含める |
| 8 | remove、参照記録、doctor、手動 gc と dry-run を含める。repair は後続、実行中 lease は ASTAROT 組み込み時 |
| 9 | Hub とマニフェストの固定 HTTPS URL を扱う。GitHub Releases、OCI、ModelPack は後続 |
| 10 | 小さな同期クライアントを任意機能に隔離する。オフライン依存を維持し、ライブラリが進捗と取消を提供する。ASTAROT 本体は移行しない |
| 11 | CoW 複製を優先し、使えなければコピーする。デモを同梱せず README は小さい実モデルで説明する。ext4 は用意された場合のみ測定し公開条件にしない。crates.io は次版以降に判断する |
| 12 | 第7節の repair 以外に加え、Linux と Windows で実モデルの検索・取得・タグ絞り込みを確認する |

問9で後続とした配布元については、2026-12-20の判断セット423が後から決め直しました。GitHub Releasesは実装済みで、OCIとModelPackは様子見です。現在地は[ロードマップ](roadmap.md)にあります。

カタログ掲載分だけを取得する案は、未掲載のモデルを扱えないため見送った。下書きの確認時には未確定ハッシュと利用条件を明示する。初回固定は配布者の証明にはならない。取得したバイト列を固定後、通常のマニフェスト検査と lock の照合を通す。計画が変われば再確認する。

## 匿名で取得できる情報

[Hub API](https://huggingface.co/docs/hub/en/api) と [list_models・model_info](https://huggingface.co/docs/huggingface_hub/en/package_reference/hf_api#huggingface_hub.HfApi.list_models) を参照。以下の応答は調査日の観測例で、全リポジトリ共通の保証ではない。

- `GET /api/models` の `search` で名前を探す。主用途は `pipeline_tag`、タグの組み合わせは `filter` を繰り返す。音声認識、`ja`、`license:apache-2.0`、`transformers` の四条件で該当3件を確認した。`num_parameters=min:6B,max:128B` はパラメーター数で、転送量は選択したファイルの size から計算する。並び順はダウンロード数、いいね数、作成日、更新日、トレンド。HTTP では `sort=downloads` と `sort=likes` を確認した。
- 一覧の JSON 配列には id、private、downloads、likes、createdAt、tags などがある。pipeline_tag と library_name は欠け得る。詳細の sha や gated が一覧にあるとは限らない。`limit` と Link の `rel="next"` を使い、次の URL は同じ HTTPS API 宛てか確認する。カーソルを組み立てない。
- [レート制限](https://huggingface.co/docs/hub/en/rate-limits)は API と resolve で枠が異なる。RateLimit の残数とリセットまでの秒数、RateLimit-Policy を読む。429 はその枠を停止し、Retry-After も尊重して再開可能時刻を示す。切断用の短い再試行を使わない。
- `GET /api/models/{repo}?blobs=true` の sha を固定し、以後は `/api/models/{repo}/revision/{sha}?blobs=true` と `/{repo}/resolve/{sha}/{file}` を使う。要求と応答のコミットを照合する。パスは検証後、区切りごとに符号化する。欠落時に main へ戻らない。
- [ゲート付き](https://huggingface.co/docs/hub/en/models-gated)の FLUX.1-dev は private が false、gated が auto。匿名で詳細は読めたが、固定した重みの HEAD は 401 GatedRepo だった。認証付きでの取得は[承認前後の試験結果](0.2.0-review.md#ゲート付きモデルの取得)を参照。
- auto と manual は配布元の承認方式。権限不足なら承認・認証が必要と表示して止める。
- [非公開のリポジトリ](https://huggingface.co/docs/hub/en/repositories-settings)と存在しないリポジトリは匿名の 401 や 404 だけで区別しない。

種類を指定せずダウンロード数順で取った100件のうち12件、whisper 検索の先頭100件のうち9件で pipeline_tag が欠けていた。用途を絞って調べた別の17件では [Piper](https://huggingface.co/rhasspy/piper-voices) と [ControlNet](https://huggingface.co/lllyasviel/ControlNet-v1-1) が該当した。これらの標本から Hub 全体の割合は推定できない。

## 非公開モデルを取得するには

`HF_TOKEN` に読み取り権限のあるトークンを設定し、`info` または `install` にリポジトリ ID を指定する。検索は匿名のまま行う。

最初の詳細取得は匿名で行う。トークンを使って同じ API に一度だけ再試行するのは 401、403、404 の場合に限る。

認証後は `private=true` を確認する。モデルの配信先が別のホストに移った場合、そこにトークンは送らない。

非公開モデルの取得案には `private=true` が付く。利用条件は不明として扱う。

内容を確認し、取得する場合は `--accept` と `--accept-unknown` の両方に提示された値を指定する。出力や保存先にはリポジトリ ID が残るので、共有範囲に注意する。

Linux で非公開の試験用リポジトリに合成データを置き、`install` と別の空ストアへの `sync` を確認した。どちらもファイルの SHA-256 が元の値と一致し、`verify` と `doctor` に成功した。

## schema_version = 1 への対応

| [現行の欄](../src/catalog/schema.rs) | Hub で分かること | 確定に必要なこと |
|---|---|---|
| package.id、version | repo と sha | カタログが名前空間と安定版 SemVer を割り当てる。大小文字を潰した ID やコミット由来の版を自動発行しない |
| tasks、languages | pipeline_tag、カードの language | 対応を確認した値だけ採用。tasks はキー必須で空配列は通る。languages は省略可 |
| license とファイル別条件 | [カード](https://huggingface.co/docs/hub/en/model-cards)の license、license_name、license_link、本文候補 | 適用範囲、式、固定 HTTPS URL、原文 SHA-256、要同意、再配布区分を確認。識別子から標準本文を補わない |
| variant.id、format、precision | ファイル名やライブラリは候補 | 作成者が組み合わせを決定。precision は省略可 |
| requirements | 実行例があっても対応範囲は不明 | os、arch、runtime、runtime_version が必須。空の OS・arch は不適合。RAM・VRAM 見積もりは省略可 |
| dependencies | base_model や学習元の記載 | 必須依存の ID、版制約、variant、role は別途確認。省略は辺なしを意味する |
| artifacts.source | repo、sha、siblings[].rfilename | kind は huggingface。現行の revision は16進40桁。file と配置 path を別々に検証 |
| size、sha256 | siblings[].size、LFS なら lfs.sha256 と lfs.size | 正の長さと整合を確認。通常の Git ファイルは問2に従って承認後の初回取得値を固定する |
| role、path | 上流の相対配置 | 重みを最低一つ指定。辞書、設定、分割片、外部データの配置と衝突を全件確認 |

推定は候補を減らすのに使えるが、誤りが依存漏れや過剰取得を招く。空欄は調査途中の保存に向く。利用者に尋ねる案は特殊な構成に対応できるが、根拠のない回答で検証を代替できない。本文不一致なら停止。条件不明は問3に従う。再配布だけが unknown の場合とは区別する。

たとえば [Xenova の翻訳モデル](https://huggingface.co/Xenova/opus-mt-ja-en/tree/1a906cfaaf7c8f4193f67f5885c082aa6dbd9d16/onnx)は ONNX が32件ある。encoder、decoder、結合版、量子化別に候補を並べ、必要な組と辞書・設定を個別に確認する。索引が指定する全分割片も確認対象。下書きでは上流の相対配置を維持し、対象の追加・除外と role の修正を行う。変更後は容量を再計算する。固定済みの計画をその場で編集しない。

### マニフェストの形式申告とファイル名

[カタログの検査](../src/catalog.rs)では、バリアントごとに `format` の前後の空白を除き、英字の大小を区別せずに判定する。`.bin` を許可する申告は `onnx`、`safetensors`、`gguf` のみ。形式の省略や `bin` 自体の申告は認めない。`pt`、`pth`、`ckpt`、`pkl`、`pickle` は形式名でも拡張子でも拒否する。

pickle の拡張子のあとに次の拡張子が続く名前も拒否する。例は `checkpoint.pth.tar` と `model.pkl.gz`。`model.pth.tar.gz` のように重なっていても検査する。

- アーカイブは `tar`、`tgz`、`tbz2`、`txz`、`tzst`、`zip`
- 圧縮は `gz`、`bz2`、`xz`、`zst`、`z`、`lzma`、`lz4`

`.bin` にも同じ規則を当てる。`model.bin.gz` は `model.bin` と同じ申告がなければ拒否する。`model.pth.json` のように別の拡張子が続く名前は拒否しない。

保存先の `path`、Hub の `file`、GitHub Releases の `asset`、固定 HTTPS の末尾のファイル名を調べる。HTTPS ではパーセント表記を復号する。クエリ、フラグメント、ライセンス URL は対象外。[Hub の候補選択](../src/draft.rs)では引き続き `.bin` を除外する。pickle 系しかない場合も検索には残し、取得不可の理由と対応形式が必要なことを示す。

この検査はマニフェスト作成者の申告を信頼する。ファイルの中身は調べない。pickle を `.bin` と名付けて `onnx` などを申告すると通る。`model.onnx` に改名した pickle や拡張子のないファイルも、名前だけでは検出できない。

## 署名付き URL が変わったときの再開

[ダウンロード](https://huggingface.co/docs/huggingface_hub/en/guides/download)の起点を固定し、identity 表現を要求した。公開の評価用 JPEG と設定で範囲要求を試した。重み本体は取得していない。

| 観測項目 | [Kokoro の評価画像](https://huggingface.co/hexgrad/Kokoro-82M/tree/f3ff3571791e39611d31c381e3a41a3af07b4987/eval) | [Whisper の config.json](https://huggingface.co/openai/whisper-small/tree/973afd24965f72e36ca33b3055d56a652f456b4d) |
|---|---|---|
| 固定元の応答 | 302、署名付き CDN、約1時間有効 | 307、Hub 内 |
| 最終 HEAD | 200、515255 バイト | 200、1967 バイト |
| 強い ETag 一致で末尾8バイトを要求 | 206、515247 から 515254 | 206、1959 から 1966 |
| 別の強い If-Range を送信 | **206**、応答 ETag は送った値と不一致 | **200**、全長の Content-Length |
| 総長を開始位置に指定 | CDN で 416 | 固定元で 416 |

実際に署名期限の15秒後に旧 URL が403を返した。同じ固定元から新しい302を得ると、同じ強い ETag で末尾8バイトを206で取得できた。

画像の LFS SHA-256 は `b095b104…`、最終 ETag は `"dca006c9…"`。中継の X-Linked-ETag、Xet 識別子、ファイル SHA-256 を再開用 ETag として代用しない。If-Range 不一致の試験は実際の上流変更を模擬したもの。配信側が必ず 200 に切り替えるとは限らない。

1. [第4節](design.md)のチェックポイントには固定元、期待長、期待 SHA-256、最終応答の強い ETag、同期済み長だけを使う。署名付き URL、トークン、Location を含む生のエラーは DB、lock、ログに残さない。
2. 再開時は計画と同意を再確認し、[prepare_partial](../src/resume.rs) で未確定末尾を切る。確定長が期待長なら先に検証する。再開可なら固定元から改めて Range と If-Range を送り、転送ごとに HTTPS、許可ホスト、実接続先を検査する。内部宛てを拒み、別 origin に認証を渡さない。
3. 署名期限が過ぎた URL は捨てる。転送先で期限切れが疑われる場合、固定元へ一度だけ戻って新しい転送先を得る。固定元の拒否や再度の拒否は停止。署名の書き換えや承認の代行は行わない。
4. [response_action](../src/resume.rs) に最終応答の値と実受信長を渡す。206 は同じ強い ETag、開始・終端・総長・受信長が全て整合する場合だけ追記する。200 は全長一致時だけ置換する。416 や ETag 変更、範囲不整合なら全体取得へ一度戻る。超過は即停止。未検証の受信分を確定長に加えない。
5. 全体の長さと SHA-256 を読み直し、合格した内容だけを公開する。失敗時は旧世代を維持する。容量予約、切断時の待ち時間、停止位置ごとの復旧は第4節に従う。

## タグの所有者と寿命

種類と言語はマニフェスト、上流の観測値は固定した repo とコミット、利用者の整理用ラベルはローカルのパッケージ ID に帰属させる。[現在の DB](../src/offline/registry.rs) の current は package ごとに一世代を指す。current の置換で利用者タグが消えないようにする。

| 保存先の一意キー | 書き込みと削除 |
|---|---|
| metadata(generation, package, kind, value, source) | task・language は source を空にして packages と同じトランザクションで索引化。世代回収時に削除 |
| 同じ metadata 表の kind=hub | source に repo@revision を記録し、Hub のタグ原文を保持。世代回収時に削除 |
| user_tags(package, value) | 単一利用者ストア内で明示編集。版・世代の切替後も保持。最後の登録解除時は一覧から隠し、同じ ID の再登録で再表示。明示削除も用意する |

利用者タグの保持は同じ ID が同じ信頼先に属する前提。名前空間の再割当てを許すなら信頼先もキーに加える。所有者単位の remove は他の登録に影響させない。lease 導入までは、使用中の古いパスを回収しないようにアプリを止めてから手動 GC を行う。検索しただけの情報は登録済み世代に書き戻さない。

一覧は current と世代・package で結び、利用者タグだけ package で結ぶ。例として種類が asr、言語が ja、利用者タグが「配信用」の全条件を満たすものを絞る。同じ軸の複数候補は OR、軸間は AND。Hub の生タグ `ja` があっても言語を自動補完しない。旧 lock には tasks と languages がないため、再登録するまでは分類の索引を作らない。

問6に従い利用者タグは自由入力とする。編集時は空白だけの値を拒み、同じ値の再追加は一件に保つ。

## 通信の任意機能

通信と JSON の依存をまとめて既定で無効にする。同期の処理を ASTAROT のワーカーから呼び、進捗と取消を渡す。アプリが使う非同期ランタイムを API の型に含めない。

匿名検索の試作では [curl 0.4.51](https://crates.io/crates/curl/0.4.51) と [serde_json 1.0.154](https://crates.io/crates/serde_json/1.0.154) が、現行依存と合わせても [許可ライセンスと重複版の検査](../deny.toml)を通った。比較した ureq と native-tls の組は unicode-ident の Unicode-3.0、ureq と rustls の組は ISC など、reqwest の blocking と native-tls の組は Unicode-3.0 と syn の重複版で止まった。いずれも2026年12月4日 00:00 UTC までに公開された版で試した。

全項目を検査すると serde_json 1.0.154 は RustSec の勧告3件に該当した。調査日の時点で修正版の公開から14日経っていなかった。json 0.12.4 も保守停止の勧告に該当した。このため実装では curl と [jzon 0.12.5](https://crates.io/crates/jzon/0.12.5) を組み合わせた。既定構成に依存を増やさず、hub 機能を含む cargo deny の全項目が通る。Linux では共有 libcurl、Windows では C のビルド環境が必要になる。実配布物の告知は公開前に別途検証する。

## 受け入れの境界

Linux x86_64 で [Silero VAD](https://huggingface.co/onnx-community/silero-vad/tree/e71cae966052b992a7eca6b17738916ce0eca4ec) の検索、MIT 本文の確認、8候補から int8 の選択、取得、登録、種類と利用者タグと出所付きタグの絞り込み、verify を確認した。[受け入れ試験 #128](https://github.com/kein5/decarabia/pull/128) では Windows 実機の NTFS でも実モデルの取得と照合に成功した。ReFS、実アカウントのゲート承認、専用 ext4 の扱いは [0.2.0 の公開判断に向けた資料](0.2.0-review.md)にまとめた。
