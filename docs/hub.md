# Hub の検索結果を固定計画につなぐ案

2026-12-19 調査。判断セット401の問1〜3と問6は未決。以下は比較用の案で、0.2.0 の提供範囲や CLI の確定仕様ではない。[初版設計](design.md)の第1〜4節と第6節を前提にする。

## 検索できても取得できない理由

たとえば [日本語音声認識モデル](https://huggingface.co/kotoba-tech/kotoba-whisper-v2.0/tree/7eb575277d18909a4af8a24e3ae8cce2e99794ae)には 1,512,875,008 バイトの重みがある。詳細 API から重みの SHA-256 は得られた。設定の `config.json` には Git の blob ID しかなく、カードの `apache-2.0` に対応する独立した本文ファイルも見つからなかった。重みだけを取得しても、必要なファイルがそろい、利用条件を確認できたとは言えない。

### 判断セット401 問1〜3で比較する範囲

| 案 | 利用者ができること | 取得できる条件と負担 |
|---|---|---|
| 検索と詳細表示まで | 出所、種類、候補ファイル、足りない情報を確認 | 通信はメタデータに限定。導入は既存のオフライン手順 |
| 信頼済みカタログと照合 | 対応するパッケージと版・バリアントを選ぶ | カタログが固定した一式を取得。掲載のないものは検索のみ。カタログの保守が必要 |
| マニフェストの下書きも作成 | 利用者が候補を修正し、根拠と不足項目を確認 | 作成者が不足を補い、利用者が明示的に信頼したローカルカタログに収録してから再解決。作成・レビューの手間が増える |

取得を含める場合は二番目を推す。検索結果をそのままマニフェストにすると、必須項目を推測しただけで形式検査に通り得る。下書きは未解決項目を持てる別の型にし、ストアにもカタログにも自動登録しない。

ライブラリの検索処理は `search(Query) -> Page<Hit>`、詳細取得は `inspect(Repo, Revision) -> Inventory` と分ける。型は成功時の戻り値だけを示す。Inventory は完全なコミット、各ファイルの観測値、カード情報を持つ。通信しない `match_catalog(Inventory, Snapshot) -> Matches` が固定元ごとに候補と不一致理由を返す。複数一致なら選択を求める。同じ repo でもコミットが違えば別候補とし、必要ならカタログ指定のコミットを照会し直す。

実行側は検索結果を受け取らず、既存の [計画生成](../src/offline/plan.rs)と[同意照合](../src/offline.rs)を共有する。全依存とファイル固有の条件を含めて lock を再構成し、原文一致と要同意項目の明示承認を確認する。その後にのみ、固定計画のファイルを転送・登録する。検索やタグ更新は承認を兼ねない。CLI と ASTAROT は同じ計画を表示し、取得後の設定変更は別操作とする。

## 匿名で取得できる情報

[Hub API](https://huggingface.co/docs/hub/en/api) と [list_models・model_info](https://huggingface.co/docs/huggingface_hub/en/package_reference/hf_api#huggingface_hub.HfApi.list_models) を参照。以下の応答は調査日の観測例で、全リポジトリ共通の保証ではない。

- `GET /api/models` の `search` で名前を探す。主用途は `pipeline_tag`、タグの組み合わせは `filter` を繰り返す。音声認識、`ja`、`license:apache-2.0`、`transformers` の四条件で該当3件を確認した。`num_parameters=min:6B,max:128B` はパラメーター数で、転送量は選択したファイルの size から計算する。並び順はダウンロード数、いいね数、作成日、更新日、トレンド。HTTP では `sort=downloads` と `sort=likes` を確認した。
- 一覧の JSON 配列には id、private、downloads、likes、createdAt、tags などがある。pipeline_tag と library_name は欠け得る。詳細の sha や gated が一覧にあるとは限らない。`limit` と Link の `rel="next"` を使い、次の URL は同じ HTTPS API 宛てか確認する。カーソルを組み立てない。
- [レート制限](https://huggingface.co/docs/hub/en/rate-limits)は API と resolve で枠が異なる。RateLimit の残数とリセットまでの秒数、RateLimit-Policy を読む。429 はその枠を停止し、Retry-After も尊重して再開可能時刻を示す。切断用の短い再試行を使わない。
- `GET /api/models/{repo}?blobs=true` の sha を固定し、以後は `/api/models/{repo}/revision/{sha}?blobs=true` と `/{repo}/resolve/{sha}/{file}` を使う。要求と応答のコミットを照合する。パスは検証後、区切りごとに符号化する。欠落時に main へ戻らない。
- [ゲート付き](https://huggingface.co/docs/hub/en/models-gated)の FLUX.1-dev は private が false、gated が auto。詳細は読めたが、固定した重みの HEAD は 401 GatedRepo だった。auto と manual は配布元の承認方式。権限不足なら承認・認証が必要と表示して止める。[非公開](https://huggingface.co/docs/hub/en/repositories-settings)と不存在は匿名の 401 や 404 だけで区別しない。認証後の挙動は未確認。

種類を指定せずダウンロード数順で取った100件のうち12件、whisper 検索の先頭100件のうち9件で pipeline_tag が欠けていた。用途を絞って調べた別の17件では [Piper](https://huggingface.co/rhasspy/piper-voices) と [ControlNet](https://huggingface.co/lllyasviel/ControlNet-v1-1) が該当した。これらの標本から Hub 全体の割合は推定できない。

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
| size、sha256 | siblings[].size、LFS なら lfs.sha256 と lfs.size | 正の長さと整合を確認。通常の Git ファイルは信頼済みの別資料で SHA-256 を補う。取得後の初回計算で期待値を作らない |
| role、path | 上流の相対配置 | 重みを最低一つ指定。辞書、設定、分割片、外部データの配置と衝突を全件確認 |

推定は候補を減らすのに使えるが、誤りが依存漏れや過剰取得を招く。空欄は調査途中の保存に向く。利用者に尋ねる案は特殊な構成に対応できるが、根拠のない回答で検証を代替できない。本文欠落・不一致・利用条件不明なら新規取得を止める。再配布だけが unknown の場合とは区別する。

たとえば [Xenova の翻訳モデル](https://huggingface.co/Xenova/opus-mt-ja-en/tree/1a906cfaaf7c8f4193f67f5885c082aa6dbd9d16/onnx)は ONNX が32件ある。encoder、decoder、結合版、量子化別に候補を並べ、必要な組と辞書・設定を個別に確認する。索引が指定する全分割片も確認対象。下書きでは追加、除外、role と配置の修正、取消を可能にし、修正後に不足と容量を再計算する。固定済みの計画をその場で編集しない。

[現行の検査](../src/catalog/schema.rs)が明示的に拒むのは形式名・拡張子の pkl と pickle。`.bin` は PyTorch にも CTranslate2 にもある。拡張子だけで採用せず、形式を確認できない重みや実行コードを候補から外す。pickle 系しかない場合も検索には残し、取得不可の理由と対応形式が必要なことを示す。

## 署名付き URL が変わったときの再開

[ダウンロード](https://huggingface.co/docs/huggingface_hub/en/guides/download)の起点を固定し、identity 表現を要求した。公開の評価用 JPEG と設定で範囲要求を試した。重み本体は取得していない。

| 観測項目 | [Kokoro の評価画像](https://huggingface.co/hexgrad/Kokoro-82M/tree/f3ff3571791e39611d31c381e3a41a3af07b4987/eval) | [Whisper の config.json](https://huggingface.co/openai/whisper-small/tree/973afd24965f72e36ca33b3055d56a652f456b4d) |
|---|---|---|
| 固定元の応答 | 302、署名付き CDN、約1時間有効 | 307、Hub 内 |
| 最終 HEAD | 200、515255 バイト | 200、1967 バイト |
| 強い ETag 一致で末尾8バイトを要求 | 206、515247 から 515254 | 206、1959 から 1966 |
| 別の強い If-Range を送信 | **206**、応答 ETag は送った値と不一致 | **200**、全長の Content-Length |
| 総長を開始位置に指定 | CDN で 416 | 固定元で 416 |

画像の LFS SHA-256 は `b095b104…`、最終 ETag は `"dca006c9…"`。中継の X-Linked-ETag、Xet 識別子、ファイル SHA-256 を再開用 ETag として代用しない。If-Range 不一致の試験は実際の上流変更を模擬したもの。配信側が必ず 200 に切り替えるとは限らない。

1. [第4節](design.md)のチェックポイントには固定元、期待長、期待 SHA-256、最終応答の強い ETag、同期済み長だけを使う。署名付き URL、トークン、Location を含む生のエラーは DB、lock、ログに残さない。
2. 再開時は計画と同意を再確認し、[prepare_partial](../src/resume.rs) で未確定末尾を切る。確定長が期待長なら先に検証する。再開可なら固定元から改めて Range と If-Range を送り、転送ごとに HTTPS、許可ホスト、実接続先を検査する。内部宛てを拒み、別 origin に認証を渡さない。
3. 署名期限が過ぎた URL は捨てる。転送先で期限切れが疑われる場合、固定元へ一度だけ戻って新しい転送先を得る。固定元の拒否や再度の拒否は停止。署名の書き換えや承認の代行は行わない。
4. [response_action](../src/resume.rs) に最終応答の値と実受信長を渡す。206 は同じ強い ETag、開始・終端・総長・受信長が全て整合する場合だけ追記する。200 は全長一致時だけ置換する。416 や ETag 変更、範囲不整合なら全体取得へ一度戻る。超過は即停止。未検証の受信分を確定長に加えない。
5. 全体の長さと SHA-256 を読み直し、合格した内容だけを公開する。失敗時は旧世代を維持する。容量予約、切断時の待ち時間、停止位置ごとの復旧は第4節に従う。

## タグの所有者と寿命

種類と言語はマニフェスト、上流の観測値は固定した repo とコミット、利用者の整理用ラベルはローカルのパッケージ ID に帰属させる案。[現在の DB](../src/offline/registry.rs) の current は package ごとに一世代を指す。current の置換で利用者タグが消えないようにする。

| 追加する表の一意キー案 | 書き込みと削除 |
|---|---|
| manifest_tags(generation, package, kind, value) | tasks と languages を packages と同じトランザクションで索引化。世代回収時に削除 |
| hub_tags(generation, package, repo, revision, kind, value) | 採用した出所ごとに pipeline_tag、library_name、カードの言語、tags の原文を区別。世代回収時に削除 |
| user_tags(package, value) | 単一利用者ストア内で明示編集。版・世代の切替後も保持。最後の登録解除時は一覧から隠し、同じ ID の再登録で再表示。明示削除も用意する |

利用者タグの保持は同じ ID が同じ信頼先に属する前提。名前空間の再割当てを許すなら信頼先もキーに加える。所有者単位の remove は他の登録に影響させない。旧世代の貸し出し中は世代の索引も残す。検索しただけの情報は登録済み世代に書き戻さない。

一覧は current と世代・package で結び、利用者タグだけ package で結ぶ。例として種類が asr、言語が ja、利用者タグが「配信用」の全条件を満たすものを絞る。同じ軸の複数候補は OR、軸間は AND。Hub の生タグ `ja` があっても言語を自動補完しない。欠落は「未分類」として検索可能にし、空文字とは区別する。旧 lock には tasks と languages がないため、元のマニフェストのハッシュを照合して補える場合だけ索引化する。

**判断セット401 問6は未決。** 固定語彙は入力時の許可表と別名対応が必要で、表記揺れを減らせる。自由語彙は新しい用途を直ちに扱えるが、同義語が分かれる。どちらも同じ表で、原文を保ち、検索用の正規化方針を分けられる。編集時は空白だけの値を拒み、同じ値の再追加は一件に保つ。

## 通信を任意機能にする案

通信と JSON の依存をまとめて既定で無効にする。同期の処理を ASTAROT のワーカーから呼び、進捗と取消を渡す。アプリが使う非同期ランタイムを API の型に含めない。

匿名検索の試作では [curl 0.4.51](https://crates.io/crates/curl/0.4.51) と [serde_json 1.0.154](https://crates.io/crates/serde_json/1.0.154) が、現行依存と合わせても [許可ライセンスと重複版の検査](../deny.toml)を通った。比較した ureq と native-tls の組は unicode-ident の Unicode-3.0、ureq と rustls の組は ISC など、reqwest の blocking と native-tls の組は Unicode-3.0 と syn の重複版で止まった。いずれも2026年12月4日 00:00 UTC までに公開された版で試した。

curl を次の検証候補とする。Linux で共有 libcurl に依存し、Windows では C のビルド環境も必要になる。4構成とも Windows GNU 向けにリンクできた。Windows 上の実行、MSVC でのリンク、配布物の告知は未確認。採用前に実際の TLS バックエンド、プロキシ、転送先と接続先の制御、取消動作を両 OS で検証する。

## 実装を分ける場合

| 順序と規模の目安 | 前提と完了条件 |
|---|---|
| 1. ローカルの索引と絞り込み、中 | 通信から独立。既存 DB の移行、旧世代、未分類を試す。利用者タグ編集と語彙検査は問6に合わせて別の小 PR にする |
| 2. 任意機能の通信層、中 | 問1〜3でオンライン操作を含める場合。依存審査、Linux・Windows のビルド、転送先制限、オフライン時の通信ゼロ |
| 3. 検索と詳細、各小 | 2の後。欠落値、ページング、429、ゲート拒否を記録済みの合成応答で試す。Hub 索引は1と詳細の後 |
| 4. 固定カタログとの照合と計画、中 | 問1〜3で取得を含める場合。3の後。通常ファイルのハッシュ不足、依存、本文不一致、承認前の転送ゼロを試す |
| 5. 永続ジョブと転送・復旧、大 | 2と4の後。予約と排他、再開判定と署名更新、公開と停止位置別復旧を別 PR に分ける。両 OS で旧世代の維持を確認 |
| 6. 下書きと修正、大 | 問1〜3でカタログ外の導入支援も選ぶ場合のみ。3の後に着手可。4と同じ入力検査を通す |

小は一操作、中は複数モジュールの接続、大は複数 PR を要する見積もり。検索までなら通信層の審査、取得までなら第4節の停止試験と通常ファイルを含む信頼済み資料の整備が律速になる。
