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

PR の `commit-conventions` はベース側にない全コミットの件名を検査する。ローカルではリポジトリ直下で `git fetch origin` の後、`bash scripts/check-commit-conventions.sh origin/main HEAD` を実行する。別のブランチを対象にする場合は `origin/main` をそのベースに置き換える。

## 5. 受け入れ条件を検証する

`create-verification-skill` の考え方に沿って、各条件を「前提・入力 → 操作 → 観測できる結果」で書く。例えば設計書 §1.2 の ID 規則は、[識別子テスト](../tests/identifiers.rs)を使って次のように確認できる。

- `demo/ja-asr` を `PackageId` に変換し、文字列に戻すと入力に一致する。
- `a/b/c` を `PackageId` に変換すると `InvalidId::Package`、`a/b` を `VariantId` に変換すると `InvalidId::Variant` が返る。

リポジトリ直下で `cargo test --locked --test identifiers` を実行し、全ケースの成功を確認する。全体の回帰確認には `cargo test --locked` を使う。§7 のシナリオは実装に合わせて合成データで試し、Linux と Windows の結果を未検証分も含めて区別する。

仕様や操作が変わったらテストと手順を一緒に更新する。プロジェクト用の検証スキルを作成した後は、`maintain-verification-skill` で対象機能の一覧と実際の挙動を突き合わせ、古い手順や検証漏れを直す。

## スキルの出典

[backnotprop/pstack の 94ebba6](https://github.com/backnotprop/pstack/tree/94ebba6275c36a116d99b2057deb94ae8123bcd4/skills) から上記12件を選び、[.agents/skills](../.agents/skills/) と [.claude/skills](../.claude/skills/) に同じ内容を配置した。更新時も両方を同期する。[MIT ライセンスと著作権表示](pstack-LICENSE)は両方に適用される。
