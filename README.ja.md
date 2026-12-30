# banto (番頭)

[English](README.md)

*この日本語版は [README.md](README.md) の翻訳です。内容が食い違う場合は英語版が正です。*

![帳場で台帳に書き込む番頭。台帳の行は端末の一覧のように光り、店員たちが箱詰めのセッションを棚の間で運んでいる。箱のひとつは受け渡しの途中で光っている](docs/assets/banto-hero.png)

**Claude Code と Codex 向けの全画面ターミナル UI です。全セッションを 1 つの検索できる一覧にまとめ、複数を並べて動かし、Director から Worker へ仕事を渡します。**

仕様駆動のオーケストレーション: 承認された計画を軸に Director が Worker を動かし、計画は進捗の記録がそろうまで完了にできません。

*番頭（bantō）は昔ながらの日本の商家で、店に詰めて商いを切り盛りする筆頭の奉公人です。*

![WSL 上の banto。新しいセッションに名前を付けて Director にし、Worker を 3 つ（Claude Code が 2 つ、Codex が 1 つ）付ける。Director が各 Worker に役割名を付け、Worker は banto のリレーで報告を返す。Director が Goinkyo に相談し、最後に Director が並べた選択肢からあなたが選ぶ](docs/assets/brigade-demo.gif)

*WSL 上で録画し、3〜5 倍速にしています。Goinkyo（Director が相談する助言役のセッション）が考えている間は 40 倍速です。*

## できること

左の一覧は**帳場**（chōba、「店の勘定台」の意）です。全セッションを並べたもので、Claude Code が `~/.claude` の下に書くセッションファイルと、Codex が `~/.codex` の下に持つセッション索引から、読み取り専用で作ります。検索、ピン留め、アーカイブ、Group への振り分けができます。新しいセッションは、選ぶか入力したディレクトリで始められます。セッションを選べば、id を知らなくても再開できます。再開したセッションは右のペイン（大店、*emporium*）で開き、Vim のバッファのように切り替えながら、バックグラウンドで生かしておけます。すでに開いているセッションを選ぶとそのペインに切り替わり、banto の外のどこか（別の banto や素の `claude`）で動いているセッションは、メッセージを出して拒み、二重には起動しません。動いているセッションをもう一度再開すると、履歴がフォークするからです（agy には[制限](docs/agy.ja.md#開いている会話の判定と再開の制限)があります）。

agy（Antigravity CLI）には、**ベータ**として一部対応しています。できること、セットアップ、制限は [banto での agy](docs/agy.ja.md) にあります。

### Director/Worker の Brigade

Brigade は、Director のセッションと、その下で働くセッションの集まりです。banto がメッセージを中継するので、往復に人手は要りません。

- **Director**: `B` を押したセッションです。作業を用事に分けて Worker に渡します。Worker を追加することもできます（`max_workers` まで。既定は 16）。
- **Worker**: banto が Director の隣に起動する新しいセッションで、Claude Code、Codex、agy（ベータ）で動きます。用事を受けて報告を返します。
- **Goinkyo**: Director が `consult_goinkyo` で開く助言役です。既定では、意見の対立や設計の問いについて、頼まれなくても相談します（`goinkyo_consult`）。
- **Planner**: 作業が複数の用事にまたがり、まだ固まっていないときに、Director が `open_planner` で開くセッションです。専用のペインであなたと Plan を詰めます。

Plan は、あなたが承認するまで何も確定しません。読み取り画面（`F5`）で `A` を押すか、Director に言葉で伝えます（[Plan の承認](docs/brigades.ja.md#plan-の承認)）。

banto が起動する Claude と agy のメンバーは、既定では、ほとんどの操作を確認なしで実行します（[許可の設定](docs/brigades.ja.md#許可の設定)）。Codex の Worker は、あなた自身の Codex の設定に従います。

`relay = "auto"`（既定）では、中継されたメッセージがアイドルのメンバーを起こし、文脈全体に対するターンが始まります。依頼のないメッセージでも 1 ターン分の費用がかかることがあります。最初の Codex の Brigade の前には、banto のフックを Codex で承認するためのペインが 1 回だけ開きます。

各メンバーのツール、承認、静まったときのベルなどは [Brigade の詳細](docs/brigades.ja.md) にあります。

## 状況と注意点

- 個人用のツールで、1.0 前で、速いペースで変化しています。インターフェースとディスク上のスキーマは前方へ移行されますが、まだ何も約束していません。古いビルドは、新しいビルドが移行したデータベースを開けません（[アップグレード](#アップグレード)）。
- banto にスーパーバイザーは置きません。意図的にそうしています。banto のペインにホストされたセッションは、banto が終わると終わります。それぞれにまず通常のコンソールクローズを送るので、`claude` はウィンドウを閉じたときと同じように履歴を確定します。banto はあなたが座って使う作業台であって、背後で仕事を動かし続けるデーモンではありません。
- Claude Code のセッションファイルの形式はドキュメント化されておらず、変更される可能性があります。banto は寛容にパースしますが、将来のリリースが banto を驚かせる可能性は残ります。
- banto が開く Codex のペインでは、Codex のリモート操作（`/rc`）は使えません。単独のペインでも Brigade のメンバーでも同じです。リモート操作の対象は、Codex のバックグラウンドサーバーが動かす会話だけです。banto はコマンドラインで設定を渡すので、Codex はサーバーを使わず、会話をペイン自身のプロセスで動かします。Claude Code と agy は影響を受けません。[調べた内容](docs/notes/codex-remote-control-2026-12-30.md)。

## 読み取り専用の保証

**banto は `~/.claude`、`~/.codex`、`~/.gemini` の下には何も書き込みません**。例外は 2 つです。

- あなたが手で実行する `banto agy install` と `banto agy uninstall`（[Director としての agy](docs/agy.ja.md#director-としての-agyベータ)）。
- SQLite の `-shm` ファイル。Codex の `state_5.sqlite` と `logs_2.sqlite`、agy の `conversation_summaries.db` を、隣に `-wal` ファイルがある状態で読むときは、SQLite 自身の `mode=ro` を使います。これはそこの `-shm` を書き換え、なければ作ります（約 32KB）。これは SQLite の読み手用のインデックスで、banto のデータではありません。

banto 自身のファイルは、設定（`dirs::config_dir()/banto/config.toml`。Windows: `%APPDATA%\banto\`）とデータディレクトリ（`dirs::data_local_dir()/banto/`。Windows: `%LOCALAPPDATA%\banto\`）です。これらのホームの内側にあるデータディレクトリやデータベースは使いません。詳しくは [banto が読み書きするもの](docs/read-only.ja.md) にあります。

## インストールとアップグレード

`claude`（Claude Code）、`codex`、`agy`（Antigravity CLI）のうち使うものが、`PATH` 上にあるか、[`config.toml` で指定されている](docs/configuration.ja.md)必要があります。banto は本物の CLI をホストするもので、同梱はしません。

banto は Windows x64、Linux x64（glibc 2.35 以降。Alpine のような musl のシステムはソースからビルドします）、Apple silicon の macOS で動きます。Intel Mac と Windows on ARM 向けのビルド済みバイナリはありません。

### ワンライナーでインストール

Windows: 開いている PowerShell（Windows PowerShell 5.1 または PowerShell 7）に、次を入力します。`-ExecutionPolicy` のラッパーは不要です。

```powershell
irm https://github.com/kt81/banto/releases/latest/download/install.ps1 | iex
```

Linux と macOS では次を実行します。

```sh
curl -fsSL https://github.com/kt81/banto/releases/latest/download/install.sh | sh
```

インストーラは、置き換える前に新しいバイナリを一度実行するので、ここで起動できないビルドは、いま入っている banto に手をつけません。banto ではない `banto` は上書きを拒否し、`PATH` 上に banto が複数あれば警告します。置き換えるのは最初のひとつだけです。`PATH` やシェルのプロファイルは編集しません。ディレクトリが `PATH` にないときは、追加する一行を表示します。

そのあと `banto` を実行します。

[`config.toml`](docs/configuration.ja.md) はなくても banto は動きますが、`banto setup` を実行すると、いくつかの質問に答えるだけで作れます。

banto は `PATH` 上にすでにある `banto` の場所に置かれます。なければ `BANTO_INSTALL_DIR` に置かれます。それもなければ、Windows では `%USERPROFILE%\.local\bin\banto.exe`、それ以外では `~/.local/bin/banto` です。`BANTO_VERSION` には、最新版の代わりに入れるリリースタグを指定します。この 2 つの環境変数は PowerShell では同じウィンドウで先に設定し、Unix シェルではパイプの `sh` 側に付けます。

### 手動インストール

お使いのプラットフォーム用のアーカイブを [Releases ページ](https://github.com/kt81/banto/releases)からダウンロードし、中の `banto` / `banto.exe` を、banto の置き場にする唯一のディレクトリへ展開します。

バイナリは署名されていないので、ブラウザでダウンロードしたものは止められる可能性があります。

- Windows: SmartScreen が出る可能性があります。「詳細情報」→「実行」で起動できます。
- macOS: Gatekeeper に止められる可能性があります。`xattr -d com.apple.quarantine banto` を実行すると起動できます。

### ソースからインストール

```sh
cargo install --git https://github.com/kt81/banto banto --locked
```

最近の stable な Rust ツールチェーン（edition 2024）と C コンパイラが必要です（同梱の SQLite は C からコンパイルされます）。`~/.cargo/bin` にインストールされます。

### マシンに banto は一つだけ

banto のバイナリはスペースを含まないひとつのパスに、ちょうどひとつだけ置いてください。Codex は banto のフックを、banto のパスを含む完全なコマンドで信頼します（[同じ場所で置き換える場合](docs/notes/codex-briefing-spike.md#addendum-2026-11-18-replacing-banto-at-the-same-path-keeps-the-trust)）。インストーラはその場で置き換え、スペースを含むパスや `PATH` 上の 2 つ目の banto には警告します。

### アップグレード

banto を終了し、同じインストール行を実行して、banto をまた起動します。どちらのインストーラも、置き換え先のファイルから banto が動いているあいだは拒否します。アップグレード後の最初の起動はデータベースの隣へ `banto.db.before-v<N>` としてコピーを作ってから、その場で移行します。コピーはスキーマ `N - 1` の時点のデータベースで、ビルドのスキーマは `banto --version` で分かります。元に戻すには、古いビルドとそのコピーが必要です。

### Windows Defender

Microsoft Defender が `banto.exe` をマルウェアとして検知し、ホスト中のセッションごと終了させる可能性があります（[過去の例](docs/notes/windows-defender.md)）。リリースからダウンロードした banto が検知された場合は、検出名と定義ファイルのバージョンを添えて [issue を開いてください](https://github.com/kt81/banto/issues)。除外の追加はやめてください。本当に改ざんされたファイルも見えなくなります。

### アンインストール

agy を Brigade 用にセットアップした場合は、先に agy を閉じて `banto agy uninstall` を実行してください。そのあと唯一の `banto` バイナリを削除し（`where.exe banto` / `command -v banto` で見つかります）、データも消すには[設定ディレクトリとデータディレクトリ](docs/read-only.ja.md#banto-自身のファイル)を削除します。セッションは各エージェントが保管している場所に残ります。Codex が `<codex home>/config.toml` に持つ banto のフックの `trusted_hash` は、残しても害はありません。

## キー

ステータスバーには、いまのフォーカスで使えるキーが表示されます。

| キー | 動作 |
|---|---|
| `j`/`k`、矢印 | 選択を移動 |
| `Enter` | セッションをペインで開く。Director では、その Brigade 全体 |
| `n` / `/` | 新しいセッション / 検索 |
| `p` / `d` / `g` | ピン留め / アーカイブ / Group に入れる |
| `Tab` / `a` | Group 表示 / 隠れたセッションとアーカイブ済みも表示 |
| `B` | Director にして Worker を起動する（Director の上では解散） |
| `x` | 選択した行が動かしているものを終了する。プロセスは終わるが、何も削除しない |
| `F2` | 一覧とペインの間を移動 |
| `F5` | Brigade の判断、Progress、Plan を読み、Plan を承認する |
| `Ctrl+B` … | ペインとタイルの操作 |
| `q` / `Esc` | 終了する。ホストしているセッションはすべて終わる。すべてアイドルでなければ確認する |

ペインでは、どのターミナルでも改行になるのは `Ctrl+J` です。すべてのキー、bench、マウス、ターミナルごとの注意は[キーの詳細](docs/keys.ja.md)にあります。

## コマンド

```sh
banto                    # the UI
banto list               # sessions as plain text, newest first; reads the session files only
banto list --json        # the UI's list as one line of JSON: archive marks, pins, groups, roles
banto archive ID...      # archive sessions; `-` reads the ids from standard input
banto unarchive ID...    # put archived sessions back
banto versions           # the agent versions Claude Code and Codex keep on record
banto memory list        # the shared memory of this directory's project as text, newest first
banto memory search WORD...  # the memories that have all the words, best first
banto memory import      # print the steps for an agent session to move older memory in; moves nothing
banto memory sync        # sync this project's shared memory with a Git repository; asks before anything changes
banto setup              # write config.toml from a few questions
banto agy install        # set agy up for Brigades (beta); also `uninstall` and `check`
```

`list --json`、`archive`、`unarchive` はスクリプトとエージェント向けです。JSON の形、終了コード、拒否する条件は、それぞれの `--help` にあります。エージェントに使わせるには、自分の `CLAUDE.md` か `AGENTS.md` に次の 1 行を足します。

```text
banto's session list can be read and changed with the `banto` command; run `banto --help` first.
```

`[memory] enabled = true` にすると、同じプロジェクトのセッションが banto を通してメモを共有します。エージェント自身のメモリを取り込むには、そのプロジェクトのセッションに「`banto memory import` を読んで、このリポジトリのメモリを移して」と頼みます。`banto memory sync` は、指定した Git リポジトリを介してメモをマシン間で同期します。メモは平文で送られ、後で削除しても履歴に残るので、プライベートリポジトリを使ってください。変更の前には確認を求め、自動では同期しません。

## 設定

`config.toml` は省略可能で、既定の場所は `dirs::config_dir()/banto/`（Windows では `%APPDATA%\banto\`）です。パースできないファイルがあると、banto はエラーの行と列を示して起動しません。

```toml
agents = "all"              # 一覧に載せるプロダクト: "all"、または "claude"、"codex"、"agy" の一部

[brigade]
workers = 1                 # 新しい Brigade で起動する Worker の数（1..=8）
relay = "auto"              # "auto" はアイドルのメンバーを起こす（起こすたびに 1 ターン）。"manual" は起こさない

[brigade.claude]
worker_model = "sonnet"

[brigade.codex]
worker_model = "terra"

[memory]
enabled = false             # true: 同じプロジェクトのセッションがメモを共有する
```

より詳しい設定例、エージェントのホームを移す環境変数、`~` の扱いは[設定の詳細](docs/configuration.ja.md)にあります。各ロールにかかる費用はモデルと effort のキーで決まります（Fable は一部のプランで使用クレジットに課金されます）。`message_log = true` は Brigade のメッセージを全文のままファイルに書きます。

## 参考資料

使う人向け: [banto での agy](docs/agy.ja.md)、[Brigade の詳細](docs/brigades.ja.md)、[設定の詳細](docs/configuration.ja.md)、[キーの詳細](docs/keys.ja.md)、[banto が読み書きするもの](docs/read-only.ja.md)。

開発する人向け: [docs/REQUIREMENTS.md](docs/REQUIREMENTS.md) に設計と要件、[docs/DISCIPLINE.md](docs/DISCIPLINE.md) にアーキテクチャの規律（純粋なコアと、端に寄せた I/O）、[docs/notes/](docs/notes/) に実機での検証ノートがあります。[tools/measure/](tools/measure/README.md) には、エージェントのチームがどれだけ使い、その変更がレビューでどうなるかを測る Python スクリプトがあります（ビルドには含まれません）。

## ライセンス

ライセンスの条文は法的な文言として英語のまま掲載します。英語の条文が正です。

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
