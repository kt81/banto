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

左の一覧は**帳場**（chōba、「店の勘定台」の意）です。全セッションを並べたもので、Claude Code が `~/.claude` の下に書くセッションファイルと、Codex が `~/.codex` の下に持つセッション索引から、読み取り専用で作ります。検索、ピン留め、アーカイブ、Group への振り分けができます。新しいセッションは、選ぶか入力したディレクトリで始められます。セッションを選べば、id を知らなくても再開できます。再開したセッションは右のペイン（大店、*emporium*）で開き、Vim のバッファのように切り替えながら、バックグラウンドで生かしておけます。すでに開いているセッションを選ぶとそのペインに切り替わり、banto の外のどこか（別の banto や素の `claude`）で動いているセッションは、メッセージを出して拒み、二重には起動しません。動いているセッションをもう一度再開すると、履歴がフォークするからです（agy には限界が一つあります。後述）。

agy（Antigravity CLI）も一覧に載ります。**ベータ**で、Windows、macOS、Linux で、agy が `~/.gemini` の下に持つ会話の索引から読みます。会話の一覧と再開は他の 2 つと同じで、新しい会話も新規セッションのダイアログから始められます（ダイアログに出るのは `agents` で有効にしたプロダクトだけです）。Brigade では、設定をすませたあとなら Director、Worker、Goinkyo、Planner のどれにもなれます（Windows、macOS、Linux。[Director としての agy](#director-としての-agyベータ)、[Worker としての agy](#worker-としての-agyベータ)、[Goinkyo と Planner としての agy](#goinkyo-と-planner-としての-agyベータ)）。測ったこと、測っていないことは [agy data sources](docs/requirements/agy-data-sources-observed-2026-12-08.md)（Windows）、[macOS の分](docs/requirements/agy-data-sources-observed-macos-2026-12-10.md)、[Linux の分](docs/requirements/agy-data-sources-observed-linux-2026-12-20.md)にあります。banto は、agy が会話に掛けるロックで、その会話が開いていると見分けます。同じ会話を開いた 2 つ目の agy はロックを取りません。そのため、先に開いた agy を先に閉じると、2 つ目はまだ開いているのに再開が断られません（macOS の agy 1.5.30 で 1 回、Linux の agy 1.6.1 で 6 回測りました。Windows は測っていません）。Linux には制限がもう 2 つあり、どちらも再開は断られません。1 つは、banto がロックを `/proc` から読むため、banto の `/proc` に見えない agy（別の pid 名前空間にいるもの。ホームを共有する兄弟コンテナなど。または `/proc` のないシステム）は、開いていないと読まれることです。もう 1 つは、banto が開いているファイルを読めない agy（`/proc/locks` と `stat` でデバイスが食い違うファイルシステム、つまり btrfs の上で、ほかのユーザー、たとえばコンテナ内の root が動かしている agy）は、判別できないことです。測ったのは ext4、tmpfs、overlayfs、btrfs、WSL2 の ext4 で、それ以外は測っていません。agy がペインの中で会話を替えても（`/new`、`/resume <id>`、`/clear`、`/fork`）、banto は追いません。ペインは最初に結び付けた id のままで、どの会話に移ったかは banto には読めません。開いている会話を持っていそうなペインは、その会話を開こうとしたときに ` · unidentified` の印付きで前に出て、閉じ方が状態行に出ます。

### Director/Worker の Brigade

`B` は、選択したセッションを **Director** に任命し、その隣に新しい **Worker** セッションを起こします。数、モデル、プロダクトは設定でき、Worker は Director とは別に Claude Code、Codex、agy のどれでも動かせます。Worker のモデルと reasoning effort（推論の強さ）を渡すのは、セッションを作るときだけです。再起動しても、モデルはセッションが最後に使っていたものが保たれます。effort も Codex ではそのまま保たれます。一方、Claude Code では手元の Claude 設定から決まるため、そこに保存したレベルだけが引き継がれます（`max` と、そのセッションだけに設定したレベルは再起動までです）。

banto は MCP 上でメンバー間のメッセージを中継します。各メンバーの起動時に `banto _mcp` へつなぎます。メンバーは `send_to_peer`、`check_messages`、`brigade_status` を使えます。Director にはさらに次のツールがあります。

- `consult_goinkyo` / `dismiss_goinkyo`
- `open_planner` / `close_planner`: 作業が複数の用事にまたがり、まだ固まっていないとき、Director があなたを Planner に引き合わせます（下記）
- `request_decision`: あなたにしか下せない判断を Director が待つときのものです。banto はその Director に `▸ decision` タグを付け、そのペインで Enter を押すまで残します。Director は止めません。質問は読み取り画面（通称**絵図**、ezu、見取り図の意。`F5`）で読めます
- `update_progress`: Director が作業の状態（ステージの 1 行、状態付きのタスク。開いている Plan の作業でないタスクには `outside_plan` を付けます）を記録します。前の記録は置き換わります。ステージは Director のタイルに、残りは読み取り画面（`F5`）に出ます
- `interrupt_worker`: Director が書いた理由をメッセージとして Worker に渡し、Claude の Worker には、リレーが `auto` のときだけ、それを読むまで次のツール呼び出しを banto が断ります（最大 3 回）。ターンを止めることも、実行中の呼び出しを切ることもできません。リレーが `manual` の場合と Codex の Worker には、通常のメッセージとして届くだけで、何も断られません
- `name_member`: Worker の常設の役割に表示名を付けます（宛先は引き続きトークンです）

Goinkyo は、Director が `consult_goinkyo` で相談する助言役のセッションです。既定では Director と同じプロダクトで動くため、Codex の Director の Goinkyo は Codex になります（`goinkyo_agent`）。`goinkyo_agent = "claude"` にすると Claude のままです。agy の Director の Goinkyo は agy になります（[後述](#goinkyo-と-planner-としての-agyベータ)）。Codex の Goinkyo は読み取り専用で、承認の確認なしに動くので、ビルドやテストはできません。Codex がまだ信頼していないディレクトリでの最初の相談は、Codex 自身の信頼の質問で止まり、Goinkyo のペインで答えるまで待ちます。

Planner は複数の用事にまたがり、かつ範囲や完了条件があなたの言葉で決まっていない作業を頼まれたときに、Director が `open_planner` で開くセッションです。Planner は専用のペインであなたと Plan を詰め、下書きを `write_plan` で書きます。Claude の Planner がコードを読むのは `Read`、`Grep`、`Glob` だけです。Planner は Director と同じプロダクトで動き（`planner_agent`）、プロダクトは Planner を開いたときに決まります。`planner_agent = "claude"` にすると Claude のままです。agy の Director の Planner は agy になります（[後述](#goinkyo-と-planner-としての-agyベータ)）。Codex の Planner は Codex の Goinkyo と同じく読み取り専用で、承認の確認なしに動き、Codex のシェル、Web 検索、アプリはそのまま使えるので、読み取り型のアプリのツール、ほかの Codex のスレッド、取得した Web ページの中身は読めます。下書きを承認するまで、何も確定しません。承認の経路は 3 つあります。読み取り画面（`F5`）で下書きを読み、`A`（Shift）を押して画面に出ている版を承認する経路、crit のレビューを承認して終える経路（後述）、Director にペインや Remote Control で言葉で伝え、Director が `approve_plan` で渡す経路です。3 つ目の経路の言葉は、banto が確かめずにそのまま記録し、`F5` に表示します。承認しようとした版より新しい版を Planner が書いていたときは、どの経路でも banto は承認を断り、先にその版を読むよう伝えます。`plan_reviewer = "crit"` のときは `o` でその版を crit で開けます。crit で承認してレビューを終えるとその版を承認し、承認せずに終えるとコメントを Planner に渡します。このマシン上のどのプロセスでも crit のレビューを終えて承認できます。banto のペイン内のエージェントも含みます。これは承知のうえで受け入れており、crit での承認は `A` を押すより弱い確認です。承認すると banto から Director にメッセージが届きます。メッセージには `goinkyo_consult` に従って Plan を Goinkyo のレビューに回すかどうかも書かれています。Director は承認された Plan を用事に分けます。下書きの段階で Worker を始めないのは、`read_plan` ツールの説明にある指示で、banto が確かめるわけではありません。Director は `close_planner` で Plan を終え、banto は Planner のセッションをアーカイブして、Plan の Markdown の書き出しを残します。

各メンバーには所属する Brigade、トークン、同僚を示す役割ブリーフィングも渡します。Claude Code ではシステムプロンプトへ追記し、Codex では banto 自身の `SessionStart` フックで届けます。中継されたメッセージには別の AI から来たものだと明示する枠を付けるので、操作者の入力と取り違えられることはありません。banto の自動リレーは、未読メッセージがあるアイドルのメンバーを起こします。Claude Code では起動用フックを使い、Codex では短い定型の Nudge（催促）を `codex queue` で積みます。そのため Director→Worker→Director の往復に人手の橋渡しは要りません。`relay = "auto"` のとき、この起こし方はメンバーの文脈全体に対するターンを始めるので、メッセージに依頼の中身がなくても、アイドルのメンバーは 1 ターン分の費用を使うことがあります。このリポジトリの大部分はこのループで作られました。

生きているメンバー全員が、実際の作業のあと 5 秒間アイドルだったとき、Brigade は静まったとみなされます。あなたの入力が求められる瞬間です。banto は Director に印を付け（一覧の行の待機ドット、マゼンタのペイン枠）、ターミナルのベルを鳴らします。ただし Director のペインを見ているあいだは鳴らしません。`F4` を押すと、そのときも鳴らします（ベルだけで、印は付きません）。

どの Brigade にも属さず、ペインに開いたままのセッションにも同じように知らせます。実際の作業のあと 5 秒間アイドルだったら、一覧の行に待機ドットが付いてベルが鳴ります。そのペインの中にいるあいだは鳴りません。読むためだけに開いたセッションは鳴りません。ターンは終わっていてバックグラウンドのコマンドだけが動いている Claude のセッションは、静まったものとして数えます。Codex にはこの区別ができないので、バックグラウンドのターミナルが動いている Codex のペインは作業中として数えます。

最初の Codex の Brigade ができる前に、banto は承認用のペインを 1 回だけ開きます。Codex は起動時に banto のフックを信頼してよいか確認しますが、確認は初回だけで、承認すれば以降の Brigade はすでに信頼済みだからです。

### Director としての agy（ベータ）

agy のセッションは Brigade の **Director**、**Worker**（[後述](#worker-としての-agyベータ)）、**Goinkyo**、**Planner**（[後述](#goinkyo-と-planner-としての-agyベータ)）のどれにもなれます。agy は MCP サーバーとフックを自分のホームから読むので、banto 側の仕掛けは、あなたが一度だけそこへ置きます。

```sh
banto agy install        # close agy first
banto agy check          # says what is in place; writes nothing, exits 1 if anything is missing
banto agy uninstall
```

`install` は `agy mcp add banto ...` を実行し、小さなプラグインを `~/.gemini/config/plugins/banto/` に書きます。Windows では `cmd` を通し、macOS と Linux では `/bin/sh` を通します（プラグインの `scripts/hook.sh` を実行します）。どちらも banto の実行ファイルを名指しせず、banto が起動した agy の環境に、それらが呼ぶ変数がなければ何もしません。これを実行するまでは、agy のセッションを Director にしようとしても、`banto agy install` を示す一文で断られます。この 2 つのコマンドが、banto が `~/.gemini` の下に行う唯一の書き込みです。そこに `banto` のエントリやプラグインのフォルダがあって、それが banto のものでないときは、何も変えずに止まります。

実行する前に知っておくこと:

- `~/.gemini/config/mcp_config.json` はグローバルで、Antigravity IDE も読みます。そのため banto のエントリは IDE にも並びます。banto の変数がなければ何もしません。手で起動した agy では `/mcp` に ✗ 付きで出ます。IDE でどう見えるかは確かめていません。
- `agy mcp add` はファイル全体を書き直すので、既存の `mcp_config.json` のキーの順序や空白が変わることがあります。
- `uninstall` のあと、ファイルには `{"mcpServers": {}}` が残ります。空にはならず、削除もされません。
- `install` と `uninstall` の前に、動いている agy を閉じてください。動いている agy が登録を読み直すかどうかは測っていません。
- このマシンのすべての agy は、banto のものかどうかを問わず、モデルを呼ぶ前と、ターンが終わる前に、プラグインのフックスクリプトを実行します。banto の変数がなければ `{}` を出して終わります。それがターンにどれだけ響くかは測っていません。
- agy の Director 自身のシェルから起動した agy は、banto の変数を引き継ぐと見込まれます（環境が agy の子プロセスに届くことからの推論で、試していません）。そのフックは、ペインが開いた会話にだけ答えるので何も答えませんが、MCP サーバーは Director として banto の道具を提供してしまいます。Director のシェルから agy を起動しないでください。
- banto の MCP サーバーを agy のグローバル設定に入れなければならないあいだは、agy への対応はベータのままで、それより先には進みません。

Director がチームを待つあいだ（relay が `auto` のとき）、banto は agy の `Stop` フックを開いたままにして、メールで起こせるようにします。時間には上限があります。

- agy のペインには「Generating…」が出たままで、タイルは `idle` と表示されます。
- メッセージが届くと待ちが終わり、agy はそれを読むターンを始めます。これはあなたが打つ 1 行につき最大 10 回起こり、1 回の待ちは最長 24 時間です。10 回を使い切ったとき、またはほかの形で待ちが終わったとき（時間の上限、Esc、Ctrl+C、relay が `auto` でないとき）、Director は自分では起きなくなり、未読のメールはタイルに `waiting` と出ます。
- チームのほかのメンバーが静まっても、待ちは続きます。banto は静まった Brigade と同じようにベルを鳴らし、そのあとに届いたメッセージ（あなたが承認した Plan、遅れて来た返事）でも Director は起きます。
- **待っている Director で Esc か Ctrl+C を押すと、待ちが取り消されます。** Director は、あなたが 1 行打つまで起きず、それまでタイルに `no turn` と出ます。Director を開いた直後や再開した直後に、最初の 1 行を打つまで出るのと同じです。agy の Ctrl+C は、通常の入力欄でも待ちの間でも、下書きを消しません。通常の入力欄では 2 回目、待ちの間は 3 回目で agy が終了し、Director が終了すると Brigade が閉じます（agy 1.6.1、banto のペインで、Windows と macOS で測りました）。
- 待っているあいだに打った 1 行は、agy がキューに入れます（`▸ <行> (alt+m to send immediately)`）。Enter を押すと待ちが終わり、その行が次のターンになります（ターンの最初の待ちと、3 回起こされた後の待ちで、agy 1.6.1 を使い Windows と macOS で測りました）。alt+m では送られず、待ちも終わりません。Enter を使ってください。
- `/` で始まる行は、その場で動きます。banto は普通の Enter のたびに待ちを終わらせるので、これでも待ちは終わります（コードから読んだことで、実行はしていません）。

### Worker としての agy（ベータ）

agy のセッションは Brigade の **Worker** にもなれます。`worker_agent = "agy"`、プロファイルの `agent = "agy"`、選択画面、Director の `add_workers` が受け付け、Director が agy のとき、既定の `worker_agent = "inherit"` は agy の Worker になります。設定ファイルを別のマシンへ移せるように、`agy` という語は OS を問わず受け付けますが、Worker を起動するのは Windows、macOS、Linux だけです。モデル、effort、モードは `[brigade.agy]` で指定します（[設定](#設定)）。3 つとも新しい会話にだけ、書いたとおりに渡し、空なら何も渡しません。

知っておくこと、やっておくこと:

- **banto を更新したら、agy を閉じて、もう一度 `banto agy install` を実行してください。** プラグインがバージョン 1.1.0 になり、`PostInvocation` フックが加わりました。1.0.0 は古いものと読まれるので、入れ直すまでは、agy の Worker を使わなくても、agy の *Director* も断られます。
- **agy の Worker を作る前に、banto は `~/.gemini/antigravity-cli/settings.json` を読みます（書くことはありません）。** Worker のフォルダーが `trustedWorkspaces` に無ければ、Worker は作られず、その旨が表示されます。先に agy でそのフォルダーを信頼してください。macOS では、そのフォルダー自身が、agy の綴りどおり（大文字小文字も含めて）載っている必要があります。agy 1.5.32 は、載っているフォルダーの配下のフォルダーで確認を出しました。Windows でも、そのフォルダー自身が載っている必要があります。agy 1.6.0 は、載っているフォルダーの配下のフォルダーで確認を出しました（2 件）。banto は Windows では大文字小文字と `\\?\` の接頭辞を無視して比べますが、agy が Windows で大文字小文字を無視するかは測っていません。Linux では macOS と同じく、banto はフォルダーを完全一致で比べます。Linux でも、agy 1.6.1 は載っているフォルダーの配下のフォルダーについて確認を出しました（2 か所で各 11 回の起動）。期待どおりに読めないファイルは、Worker の起動を止めません。
- **agy の Worker には、開いているターンが無い状態があります。** banto を再起動したあとの、再開した Worker がそうです。Esc でも同じ状態になります。Worker が待っているとき、ツールを実行しているとき、バックグラウンドのタスクを実行しているときのどれでもそうで、待っているペインでの空の Enter も同様です（macOS、agy 1.5.32 で測りました）。banto は Esc を検出しません。macOS では Esc でフックが終了させられ、ペインが `working` を報告しなくなった時点で banto が待ちを終わらせます。この状態の Worker を外から動かす手段はないので、届いたメールは待たされ、**次のメールでは起きません**。そのタイルには `no turn` と出て、Director の `brigade_status` と `send_to_peer` も同じことを伝えます。Worker のペインに 1 行打つか（空の Enter では戻りません）、Director に Worker を入れ替えさせてください。再起動のあとは、再開した Worker ごとに 1 回必要です。バックグラウンドのタスクの実行中に Esc で止まるのはターンで、タスクではありません。タスクは走り続け、その完了の報告は、次に 1 行打つまで Worker に届きません。
- 動かしているものが無いあいだ、Worker は agy の `PostInvocation` フックの中で待ち、メールで起こされます。`Stop` は後詰めです（agy は `Stop` による続行を 1 ターンに 10 回で打ち切ります。agy 1.5.27 で測りました）。agy には `interrupt_worker` で切るものがなく、その文面は普通のメールで、Worker に開いているターンが無いときはそう伝えます。

測ったこと、測っていないこと。測ったのは 2 台のマシンです（Linux は下に別の項目があります。Windows 11、agy 1.5.30、Google AI Pro：[詳細](docs/requirements/agy-data-sources-observed-2026-12-08.md)の「Further observations (2026-12-13)」。Apple silicon の Mac、agy 1.5.32、プラグイン 1.1.0：[詳細](docs/requirements/agy-data-sources-observed-macos-2026-12-10.md)の「An agy Worker's hooks on macOS」）。

- Windows で測ったこと: `PostInvocation` フックが `force_continue` を 200 回続けて返したこと。24 時間の `timeout` を指定して 31 分間待たせても、接続が切れなかったこと。
- macOS で測ったこと（banto のフックの代わりに仮のフックを使いました）: `PostInvocation` が同じキーで呼ばれること。`force_continue` を 18 回続けて返したこと。24 時間の `timeout` を指定して 600 秒待たせても、接続が切れなかったこと。待っている最中の Esc はフックを `SIGKILL` で終わらせ、ペインが `working` を報告しなくなると、banto が待ちを終わらせること。信頼の確認は大文字小文字を区別し、載っている上位のフォルダーは子フォルダーを覆わないこと（上記）。
- macOS で、banto 自身のフックで測ったこと（agy の Director と agy の Worker）: Worker は 26 通を受け取り、`PostInvocation` の中で待ちました（1 つのターンに `SYSTEM_MESSAGE` の行が 21 本あり、その一部はバックグラウンドのタスクの報告です。`Stop` の続行は 10 回までです。`PostInvocation` の印が進み、`Stop` の印は空のままでした）。バックグラウンドのコマンドの実行中に届いたメールは、コマンドが終わった後に読まれました。Esc（待ちの最中、ツールの実行中、バックグラウンドのタスクの実行中）のあと、Worker はターンを持たない状態になり、次のメールでは起きません。タイル、`brigade_status`、`send_to_peer` がそう伝え、ペインに 1 行打つと再び動きます。
- Linux で動かして確かめたこと（GitHub の `ubuntu-latest` のランナーと WSL2 の Ubuntu 1 台、agy 1.6.1、使い捨てのホーム、モデルの代わりのスタブを相手にした署名なしの API キーのモード。ログイン済みのものは使っていません）: agy の Director からのメッセージが `PostInvocation` で待つ agy の Worker に届き、Worker の答えで Director が自分の待ちから起き、Worker は最初のターンのあとに briefing を受けて待ちに入りました（ランナーで各 2 回、すべて合格。[詳細](docs/requirements/agy-data-sources-observed-linux-2026-12-20.md)）。Linux では同じ構成で別に測りました。Esc と `timeout` はフックのプロセスグループ全体を kill し、macOS と同じくハンドラは動きません。ペインを閉じても何も残りません。agy を `kill -9` すると、フックは自分の待ちが終わるまで孤児として生き続けます。`setsid` でフックのグループを出た子は、Esc のあとも生き残ります。正常に終わったフックが裏に残した子も、そのまま動き続けます。
- Linux の WSL2 で、ログイン済みの agy 1.6.1 と本物のモデルを相手に、このリリースと製品のコードが同じリリースビルドで、手で動かしたこと: `banto agy install` と `check`、一覧（1 行を送ると会話が開いている印になり、ペインを閉じると消える）、再開と最初の 1 行の前の `/rename`、新しい Worker のペインに既定のモデル Helium High が出ること、Worker の報告で Director が動くこと、agy の知らないモデルのスラッグで起動した Worker のあとも Director に入れること、待っているペインへの入力と Esc。すべて合格しました。
- 測っていないこと: 24 時間まるごとの待ち、および macOS での 600 秒を超える待ち。1 回の実行での数千回の続行。agy の圧縮のあとも briefing が残るか。待っているあいだにサブエージェントが終わった場合。Windows で、agy が載っているフォルダーの大文字小文字を無視するか。
- **実機で確かめていないこと:** Codex の Director に agy の Worker を付けた構成。Claude Code の Director に agy の Worker を付けた構成は Windows と macOS で使いましたが、測定の記録は書かれていません。

### Goinkyo と Planner としての agy（ベータ）

`goinkyo_agent = "agy"` と `planner_agent = "agy"` で、Goinkyo と Planner を agy にできます。agy の Director のもとで、Windows 11 の agy 1.6.0 と macOS の agy 1.6.1 で実際に動かして確かめ、Linux の agy 1.6.1 では、モデルの代わりのスタブを相手に、また WSL2 でログイン済みの agy を相手に 1 回、手で確かめました（後述）。

- **`inherit` は、そのロールが動くマシンでだけ Director に従います。** Windows、macOS、Linux で agy の Director のもとにある既定の `inherit` は、Goinkyo と Planner も agy にします。それ以外の OS では `inherit` は Claude のままです。動かないマシンで `"agy"` と明記すると、Goinkyo や Planner を起動するときに断られます。
- **この設定の config を共有できるのは、この変更を含むバージョン同士だけです。** 古いバージョン（0.8.x など）はこの語を知らないので、起動時にファイルを断ります。
- **モデル。** `[brigade.agy]` の `worker_model` の既定値は `gemini-helium-high` で、設定した値が優先されます。`goinkyo_model` と `planner_model` の既定値は `gemini-4-neon-high` で、effort のキーはありません。3 つとも新しい会話にだけ渡し、`""` ならモデルを渡しません。banto は値を検証しません。組み込みの値は依頼であって保証ではありません。agy が知らないスラッグは画面に何も出さず、agy は警告をログに書いて自分の既定のモデルで始めます（Windows で新規作成時に 2 回測りました）。再開した会話には `--model` が付かないので、banto を再起動すると agy の既定で動きます。
- **読み取り専用は抑止であって、3 つのプロダクトのうち最も弱いものです。** banto は会話を作るときと、再開のたびに、`permissions.deny = ["write_file(*)"]` を渡します。これで `write_file`、`edit_file`、agy 自身のアーティファクトやスクラッチパッドへの書き込みが断られます。コードを検索できるようにシェルは許可したままなので、**シェルのコマンドのリダイレクトによる書き込みは止められません**。agy が後から書き込みツールを足したり名前を変えたりすれば、素通りします。`self` タイプのサブエージェントは、1 回の実行で `write_file` と `edit_file` を断られました。サブエージェントのシェルによる書き込みと、ほかのタイプのサブエージェントは測っていません。
- **待っているペインには「Generating…」と出ます。** banto を再起動したあとや Esc のあとは、会話に開いているターンが無く、外から始める手段もないので、ペインに 1 行打ってください。Goinkyo の文面は `type a line in its pane, or dismiss and consult again`、Planner の文面は `type a line in its pane` だけで、入れ替えを勧めることはありません。タイル、`brigade_status`、Director の `send_to_peer` が返す注記のどれもが同じことを伝え、動いているメンバーが `not running` と読まれることはありません。Planner に開いているターンが無いときに crit のコメントを送ると、ステータス行が、コメントは Planner のペインへの入力を待っていると伝えます。

測ったこと、測っていないこと（Windows 11、agy 1.6.0 は[詳細](docs/requirements/agy-data-sources-observed-2026-12-08.md)、macOS、agy 1.6.1 は[詳細](docs/requirements/agy-data-sources-observed-macos-2026-12-10.md)の、どちらも「An agy Goinkyo and an agy Planner」。Linux の agy 1.6.1 はモデルの代わりのスタブと、WSL2 でログイン済みの agy を手で 1 回）:

- Windows で動かして確かめたこと: Goinkyo の最初のターン、deny、Esc、再起動、`dismiss_goinkyo` に続く `consult_goinkyo`（10 項目、すべて合格）。Planner の最初のターン、12,724 文字と 28,702 文字の `write_plan`、`read_plan`、`F5` での `A` による承認、`release_plan`、`close_planner`、再起動（12 項目、すべて合格）。これらの土台となる測定では、10,002 バイトの briefing が 1 バイトも違わず届き、39,978 バイトの briefing は 3 つの目印を含めて引用されました（1 回、`hydrogen-high`）。24,200 バイトの `send_to_peer` も 1 バイトも違わず届き、deny は `self` サブエージェントの書き込みも断りました（1 回）。
- macOS でログインした agy と本物のモデルで、agy の Director のもとで 1 回ずつ動かしたこと: Goinkyo の最初のターンとその後の hold、再起動、`dismiss_goinkyo` に続く `consult_goinkyo`。Planner との日本語の対話、29,251 文字までの `write_plan`、crit での承認、Plan を読む Goinkyo、`close_planner`。承認画面はどのステップでも出ませんでした。banto がそのロールに書く依頼をワークスペースの外から読むときも、シェルで検索するときも同じです。再起動のあと、再開した会話は、上の**モデル**のとおり agy の既定のモデルで動きました。
- macOS で、モデルの代わりのスタブを相手に、ダミーのキーを使う agy の API キーのモードで動かしたこと（GitHub の macOS のランナーと Mac で）: Goinkyo と Planner の同じ項目といくつかの追加（15 項目と 19 項目、すべて合格）。29,433 文字の `write_plan` も含みます。このモードの agy は、シェルのコマンドを実行する前と、その依頼を読む前に、ペインで承認を求め、そのたびに `1` で答えました。
- Linux で、モデルの代わりのスタブを相手に、agy の API キーのモードで動かしたこと（GitHub の `ubuntu-latest` のランナーと、Goinkyo は WSL2 の Ubuntu 1 台でも。どれも使い捨てのホームです）: agy の Director の `consult_goinkyo` が受理され、Goinkyo が最初の行とともに agy で起動し、その `write_file` は断られ（ファイルは作られず、結果に `denied` と出ました）、答えが `send_to_peer` で Director に届き、Director が起きて読みました（ランナー 1 回と WSL2 1 回、合格）。agy の Director の `open_planner`、Planner の `write_plan`、`F5` の下書き、Brigade が静かになったあとのキーでの承認、何も打たない Director がそれを読むところまで（ランナーで各 2 回、合格）。承認画面はどのステップでも出ませんでした。
- WSL2 で、ログイン済みの agy 1.6.1 と本物のモデルを相手に、agy の Director のもとで手で動かしたこと: Goinkyo への相談と、Plan の承認。どちらも合格しました。
- **動かしていないこと:** 開いているターンの無い Planner に対して crit のレビューを終えること（ステータス行の文面はエンジンのユニットテストだけが覆っています）。Claude Code や Codex の Director に agy の Goinkyo や Planner を付けた構成。30,000 文字の上限ちょうどの `write_plan`。agy の圧縮のあとや再開での briefing。

### コマンド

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
banto agy install        # Windows, macOS, Linux: set agy up for Brigades (Director, Worker, Goinkyo, Planner); also `uninstall` and `check`
```

スクリプトやエージェントがセッションをアーカイブするときは、`banto list --json` で一覧を読み、`jq` か `ConvertFrom-Json` で自分で絞り込み、ids を `banto archive -` に渡します。`archive` と `unarchive` はどちらも JSON を 1 行で出力します。その `changed` の ids を逆のコマンドに渡せば、呼び出しを取り消せます。`banto --help` には、そのバイナリをビルドした OS のシェルの例（Windows は PowerShell、それ以外は bash と `jq`）があり、JSON の形、終了コード、各コマンドが拒否する条件は `banto list --help`、`banto archive --help`、`banto unarchive --help` にそれぞれ載っています。実行中の UI は、次に一覧を再読み込みしたときに変更を表示します。

共有メモリ（[設定](#設定)の `[memory]`）は端末から読めます。`banto memory list` はカレントディレクトリのプロジェクトのメモリを新しい順に、それぞれのファイルのパスつきで出力し、`banto memory search WORD...` は語で探します。どちらも設定がオフでもディスク上のものを読み、何も作らず、プロジェクトの登録もしません。`banto memory import` はエージェントのセッション向けの手順を出力するだけで、自分では何も移しません。エージェント自身のメモリを共有メモリに移すには、そのプロジェクトで開いたセッションに「`banto memory import` を読んで、このリポジトリのメモリを移して」と頼みます。セッションは自分のツールで元のメモリを読み、仕分けの一覧を 1 回だけ見せて OK を求め、その一覧に沿って保存します。セッションがシェルから `banto` を実行できない場合は、自分で `banto memory import` を実行し、出力を貼ってください。

`banto memory sync` は、`[memory] sync_repository`（[設定](#設定)）で指定した Git リポジトリを介して、プロジェクトの共有メモリをマシン間で同期します。メモリは平文で送られ、後で削除しても履歴に残るので、プライベートリポジトリを使ってください。変更内容を表示し、確認してから実行します。端末がない場合はコードを出力するので、内容に同意したら `--yes` に渡します。`local_only` のメモリと、秘密情報が含まれていそうなメモリは送りません。同期済みのメモリに `local_only` を付けると、次の同期でリポジトリから削除され、ほかのマシンでもそれぞれの次の同期で削除されます。印を付けたマシンには残ります。新しいマシンでは、`[memory]` に `enabled` と `sync_repository` を設定して banto を再起動し、プロジェクトごとにそのディレクトリで `banto memory sync` を実行します。そのマシンで `banto memory import` を使うなら、同期の後にしてください。同期はメモリを ID で見分けるので、同じ内容を取り込み直すと二重になります。自動では同期しません。詳しくは `banto memory sync --help` を参照してください。

エージェントに使わせるには、自分の `CLAUDE.md` か `AGENTS.md` に次の 1 行を足します。

```text
banto's session list can be read and changed with the `banto` command; run `banto --help` first.
```

## なぜ tmux だけではだめなのか

tmux はターミナルのウィンドウマネージャです。banto は Claude Code と Codex のセッションのライフサイクルマネージャで、セッションの id、ディレクトリ、まだ動いているかどうか、あなたがどう仕分けたかを知っています。行を選ぶと、たまたま `claude` が動いているシェルではなく、特定のひとつの会話、またはその会話をすでに持っているプロセスに戻ります。banto がペインを自分でホストするのは、マルチプレクサにはペインの隣のセッション一覧も、自分の Brigade を知っているセッションも、セッション間で中継されるメッセージも載せられないからです。

## なぜ herdr だけではだめなのか

[herdr](https://github.com/herdrdev/herdr) はコーディングエージェント向けに作られたターミナルマルチプレクサです。バックグラウンドのサーバーがペインを所有するので、デタッチして後で戻ってこられます。20 を超えるエージェントのうち、どれが作業中か、ブロックされているか、アイドルかも表示します。種類を問わず多数のエージェントを、デタッチやマシン、SSH をまたいで生かし続けたいなら、それは herdr の仕事で、banto にはできません。banto の主題はセッションです。Claude Code と Codex 自身のファイルを読み取り専用で読むので、banto が存在する前や banto の外で始めたセッションも把握でき、同じ会話を二度再開することもありません。また、Director/Worker のセッション間のメッセージも banto 自身が中継します。herdr は、スクリプトやエージェントに CLI とソケット API を渡します。その代わり、banto が話せるエージェントは、Claude Code と Codex はどこでも、agy はベータとして Windows、macOS、Linux で話せますが、banto より長生きするサーバーは持ちません。

## 状況と注意点

- 個人用のツールで、1.0 前で、速いペースで変化しています。インターフェースとディスク上のスキーマは前方へ移行されますが、まだ何も約束していません。UI がデータベースを移行する前に、その隣へ `banto.db.before-v<N>` としてコピーを作ります。これはスキーマ `N - 1` の時点のデータベースで、ビルドのスキーマは `banto --version` で分かります。古いビルドは、新しいビルドが移行したデータベースを開けません。コピーを戻すか、新しいビルドを使ってください。
- banto にスーパーバイザーは置きません。意図的にそうしています。banto のペインにホストされたセッションは、banto が終わると終わります。それぞれにまず通常のコンソールクローズを送るので、`claude` はウィンドウを閉じたときと同じように履歴を確定します。banto はあなたが座って使う作業台であって、背後で仕事を動かし続けるデーモンではありません。
- Claude Code のセッションファイルの形式はドキュメント化されておらず、変更される可能性があります。banto は寛容にパースしますが、将来のリリースが banto を驚かせる可能性は残ります。

## 読み取り専用の保証

**banto は `~/.claude`、`~/.codex`、`~/.gemini` の下には何も書き込みません**。ただし、あなたが手で実行する 2 つのコマンド、`banto agy install` と `banto agy uninstall` は別です（[Director としての agy](#director-としての-agyベータ)）。セッションファイル、ライブ状態のファイル、履歴、Codex の `threads` と `logs` の sqlite データベース、agy の会話の索引と presence ファイル、そして agy の Worker のための `settings.json` の信頼リストと、その会話自身のメッセージ・transcript ファイルは、すべて厳密に読み取り専用です。banto 自身のファイルは次の場所にあります。

- 設定: 既定では `dirs::config_dir()/banto/config.toml`（Windows: `%APPDATA%\banto\`）。解決順序は[設定](#設定)を参照してください
- データ（sqlite と作業ファイル）: 既定では `dirs::data_local_dir()/banto/banto.db`（Windows: `%LOCALAPPDATA%\banto\`）。設定の `data_dir`、`$BANTO_DATA_DIR`、`--data-dir` で別の場所を指定できます。`~/.claude`、`~/.codex`、`~/.gemini` の内側にあるデータディレクトリや `db_path` は（どんな名前で到達しても、リンク経由でも）拒否されます。UI と `banto _mcp` は起動に失敗し、`banto list --json`、`banto archive`、`banto unarchive`、`banto memory list`、`banto memory search`、`banto memory sync` はエラーで止まり、エージェントのフックは黙ってストアを開きません

データベースごとに banto の UI はひとつです。実行中の banto がすでに使っているデータベースを開こうとする 2 つ目の `banto` は、起動を拒否します。そのときは、データベースと、分かる場合は保持しているプロセスの id を示します（ロックはデータベースの隣の `banto.db.lock` です）。2 つ目を動かすには、専用のデータディレクトリかデータベース（`--data-dir`、`BANTO_DATA_DIR`、`data_dir`、`db_path`）を与えてください。

`banto archive` と `banto unarchive` は、そのデータベースにアーカイブの印を書き込みます。ロックは取らないので、UI と並べて動かせます。データベースを作ることも移行することもなく、データベースがないとき、またはスキーマが違うときは、終了コード 3 で断ります。UI は明示的に指定されたデータと config の場所を、絶対パスの `BANTO_DATA_DIR` と `BANTO_CONFIG` としてペインに渡します。コマンドは自身のフラグと環境から場所を解決します。config 内の相対 `data_dir` や `db_path` はコマンドの作業ディレクトリを基準に解決されるため、別のデータベースを指すことがあります。出力の `db_path` を確認してください。

読み取りについての例外がひとつあり、ここに名指しで書きます。sqlite データベースは、持ち主のエージェントが書き込み中の可能性があるときに読むので、SQLite 自身の読み取り専用の仕組みを使います。対象は Codex のセッション索引 `state_5.sqlite`、生存確認の `logs_2.sqlite`、そして agy の `conversation_summaries.db` です。`-wal` ファイルがあれば `mode=ro`、なければ `immutable=1` です。`immutable=1` は何も書きません。`mode=ro` は `-wal` の隣の `-shm` に書き込みます。読み手はみな、どこまで読んだかをこのファイルに記録するので、エージェントが動いていてもいなくても、最初の読み取りで中身が変わります。クラッシュの残骸、つまり `-shm` なしに `-wal` だけが残っているときは、最初の読み取りが新しい `-shm`（約 32KB）を作ります。これは banto のデータではなく SQLite 自身の調整用インデックスで、エージェントの次の実行でもどのみち書き直されます。「banto は書き込まない」という言葉がどの箇所でも文字どおりに成り立つよう、ここに明記します。（macOS でファイルのハッシュを比べて測った結果です。以前の確認のように名前・大きさ・更新時刻だけを比べると見えません。Windows ではこの比べ方をしていません。）banto は agy の presence ファイルのロックを取りません。Windows では完全な共有で開いて 1 バイトを読み、macOS では `fcntl(F_GETLK)` で尋ね、Linux では `/proc/locks` と、持ち主の開いているファイルを `/proc` から読むので、どれも何も書き込みません。

UI、エージェントのフック、`banto agy check`、`banto memory` は、どのエージェントのホームの下にも何も書き込みません。`install` と `uninstall` が何を書き、何を消すかは、`docs/DISCIPLINE.md` の Appendix A にあります。

## インストールとアップグレード

`PATH` 上に `claude`（Claude Code）、`codex`、`agy`（Antigravity CLI）のうち使うものが必要です。banto は本物の CLI をホストするもので、同梱はしません。どちらかが別の場所にある場合は、`config.toml` で場所を指定してください。

```toml
[agent_binaries]
claude = "C:/tools/claude.exe"
codex = "C:/tools/codex.exe"
agy = "C:/tools/agy.exe"
```

banto は Windows x64、Linux x64（glibc 2.35 以降）、Apple silicon の macOS で動きます。リリースは Ubuntu 22.04 でビルドされ、バイナリがそれより新しい glibc を必要とするとビルドが失敗します。Alpine のような musl のシステムはソースからビルドします。Intel Mac と Windows on ARM 向けのビルド済みバイナリはありません。

macOS は日常的に使っています。2026-11-26 から、メンテナーは Apple silicon の Mac の Ghostty 1.4.0 で、main からビルドした banto を普段使いにしています。セッションの再開（banto の再起動をまたぐものも含む）、Claude と Codex の Worker と Goinkyo を含む Brigade、セッションファイルへの一覧の追従、ペインのキー（改行、単語の削除と移動、プレフィックス）、ペインからのテキストのコピー、ベルとデスクトップ通知が動いています。Ghostty でベルの音を鳴らすには `bell-features = system` が必要です。v0.1.0 と v0.3.0 は `install.sh` でインストールでき、Gatekeeper のプロンプトは出ませんでした。v0.4.0 を動かしたままでは `install.sh` が置き換えを拒否し、その banto を終了するとインストールできました。ペインをハングアップすると Claude も Codex も 1 秒以内に終了し、ハングアップを無視する子プロセスは 5 秒後に強制終了されます。ブラウザでダウンロードした v0.4.0 は、quarantine 属性を外すまで Gatekeeper に起動を拒否されました。Terminal.app と iTerm2 は、どちらも既定の設定で（2026-11-30）、描画は正しく、プレフィックスも動きます。デスクトップ通知はどちらにも出ません。OSC 777 は何も表示されずに捨てられます。Terminal.app のベルは Dock のアイコンを跳ねさせてバッジを付けますが、「オーディオベル」にチェックを入れるまで音は鳴りません（プロファイル → 詳細 → ベル）。iTerm2 のベルは既定のままで音が鳴りますが、Dock のアイコンは跳ねず、バッジも付きません。Terminal.app で日本語を変換中は、その行の残り（ペインの枠を含む）が、確定するまで右へ押し出されます。iTerm2 で設定が要るキーは、「キー」の節にあります。

### ワンライナーでインストール

Windows: 開いている PowerShell（Windows PowerShell 5.1 または PowerShell 7）に、次を入力します。`-ExecutionPolicy` のラッパーは不要です。

```powershell
irm https://github.com/kt81/banto/releases/latest/download/install.ps1 | iex
```

Linux と macOS では次を実行します。

```sh
curl -fsSL https://github.com/kt81/banto/releases/latest/download/install.sh | sh
```

インストーラはお使いのプラットフォーム用のアーカイブと `SHA256SUMS` をリリースからダウンロードし、一致しなければ何もインストールしません。`SHA256SUMS` はアーカイブと同じリリースから来るので、この確認で分かるのはダウンロードが破損なく届いたことで、誰がビルドしたかではありません。それは[手動インストール](#手動インストール)の attestation で確認します。置き換える前に新しいバイナリを一度実行するので、ここで起動できないビルドは、いま入っている banto に手をつけません。banto ではない `banto` は上書きを拒否し、`PATH` 上に banto が複数あれば警告します。置き換えるのは最初のひとつだけです。`PATH` やシェルのプロファイルは編集しません。ディレクトリが `PATH` にないときは、追加する一行を表示します。

banto は `PATH` 上にすでにある `banto` の場所に置かれます。なければ `BANTO_INSTALL_DIR` に置かれます。それもなければ、Windows では `%USERPROFILE%\.local\bin\banto.exe`、それ以外では `~/.local/bin/banto` です。次の 2 つの環境変数は PowerShell では同じウィンドウで先に設定し、Unix シェルではパイプの `sh` 側に付けます。

```powershell
$env:BANTO_VERSION = 'v0.1.0'            # a release tag instead of the latest
$env:BANTO_INSTALL_DIR = 'C:\tools\banto' # where, if no banto is on PATH yet
irm https://github.com/kt81/banto/releases/latest/download/install.ps1 | iex
```

```sh
curl -fsSL https://github.com/kt81/banto/releases/latest/download/install.sh | BANTO_VERSION=v0.1.0 BANTO_INSTALL_DIR="$HOME/bin" sh
```

### 手動インストール

お使いのプラットフォーム用のアーカイブと `SHA256SUMS` を、[Releases ページ](https://github.com/kt81/banto/releases)からダウンロードします。アーカイブ名は `banto-<tag>-x86_64-pc-windows-msvc.zip`、`banto-<tag>-x86_64-unknown-linux-gnu.tar.gz`、`banto-<tag>-aarch64-apple-darwin.tar.gz` です。アーカイブの sha256 を `SHA256SUMS` のその行と比べます（PowerShell では `(Get-FileHash <archive>).Hash`、Linux では `grep <archive> SHA256SUMS | sha256sum -c -`、macOS では `grep <archive> SHA256SUMS | shasum -a 256 -c -`）。そのあと、単一の `banto` / `banto.exe` を、banto の置き場にする唯一のディレクトリへ展開します。バイナリは署名されていません。ブラウザでダウンロードした `banto.exe` をエクスプローラーでダブルクリックすると、SmartScreen の "Windows protected your PC" が出ます。"More info" → "Run anyway" で起動できます。ターミナルから起動した場合や `install.ps1` でインストールした場合は、v0.1.0 ではメンテナーのマシンでプロンプトは出ませんでした。

macOS では、ブラウザでダウンロードしたバイナリに quarantine 属性がつき、Apple がマルウェアを含まないことを検証できなかったとして起動を拒否されます。`xattr -d com.apple.quarantine banto` で属性を外すと起動できます。`install.sh` ではこの問題は起きません。

各アーカイブには、どのコミットとワークフローがビルドしたかを示すビルド来歴の証明（attestation）も付いています。ファイルの出どころを示す、ここにある唯一の確認です。[GitHub CLI](https://cli.github.com/) で検証します。検証するのはアーカイブであって、そこから取り出した exe ではないので、展開する前に実行してください。

```sh
gh attestation verify banto-v0.1.0-x86_64-pc-windows-msvc.zip --repo kt81/banto
```

### ソースからインストール

```sh
cargo install --git https://github.com/kt81/banto banto --locked
```

最近の stable な Rust ツールチェーン（edition 2024）と C コンパイラが必要です（同梱の SQLite は C からコンパイルされます）。`~/.cargo/bin` にインストールされます。

開発用にはチェックアウトから次のようにします。

```sh
cargo build --release

# The UI: the session list on the left, banto-hosted panes on the right
cargo run --

# Plain-text session listing
cargo run -- list

# Choose the Claude home before starting banto
CLAUDE_CONFIG_DIR=/path/to/.claude cargo run --
```

### マシンに banto は一つだけ

banto のバイナリはスペースを含まないひとつのパスに、ちょうどひとつだけ置いてください。Codex は banto の `SessionStart` フックを、フックの完全なコマンドで信頼します。そのコマンドには banto 自身のパスが含まれるので、別のパスにあるコピーは Codex にとって別のフックです。その場合に最初のコピーの信頼がどうなるかは、信頼ハッシュの作りから推測したもので、観測したものではありません。スペースを含むパスはフックにまったく書き込めないので、Codex のメンバーは役割ブリーフィングなしで起動します。インストーラが常にその場で置き換えるのはそのためです。スペースを含むパスや `PATH` 上の 2 つ目の banto は警告しますが、拒否はしません。同じパスで置き換えて信頼が保たれたのは、観測した 1 件（2026-11-18）だけです。根拠は[この注](docs/notes/codex-briefing-spike.md#addendum-2026-11-18-replacing-banto-at-the-same-path-keeps-the-trust)にあります。

### アップグレード

banto を終了し、同じインストール行を実行して、banto をまた起動します。どちらのインストーラも、置き換え先のファイルから banto が動いているあいだは拒否します（macOS では `install.sh` で確かめました）。アップグレード後の最初の起動はデータベースの隣へ `banto.db.before-v<N>` としてコピーを作ってから、その場で移行します（[状況と注意点](#状況と注意点)を参照）。元に戻すには、古いビルドとそのコピーが必要です。

### Windows Defender

2026-11-06、Microsoft Defender がローカルでビルドしたリリース版 `banto.exe` を `Trojan:Win32/Bearfoos.A!ml`（機械学習による検出）として検知し、対処しました。banto とそれがホストしていたすべてのセッションが終了しました（[経緯](docs/notes/windows-defender.md)）。リリースからダウンロードした banto を Defender が検知した場合は、その sha256 を `SHA256SUMS` と比べてください。そのうえで、検出名と定義ファイルのバージョンを添えて[issue を開いてください](https://github.com/kt81/banto/issues)。除外の追加はやめてください。本当に改ざんされたファイルも見えなくなります。

### アンインストール

唯一の `banto` バイナリを削除します（`where.exe banto` / `command -v banto` で見つかります）。banto のデータも消すには、設定ディレクトリとデータディレクトリを削除します。データディレクトリには `banto.db` とそのロックファイル（`banto.db.lock`、`banto.db.lock.pid`）、`banto.db.before-v<N>` のコピー、作業ファイルがあります。`data_dir`、`BANTO_DATA_DIR`、`--data-dir`、`db_path` によって別の場所になっていることもあります。セッションは各エージェントが保管している場所に残ります。Codex が `<codex home>/config.toml` に持つ banto のフックの `trusted_hash` は、残しても害はありません。agy を Brigade 用にセットアップした場合は、バイナリを削除する前に、agy を閉じて `banto agy uninstall` を実行してください。

## キー

ホストしているものがないとき、あるいはすべてアイドルと分かっているときは、`q`/`Esc` は即座に終了します。そうでなければ先に確認を求め、数えた各セッションとその理由をステータスバーに出します。3 秒以内に 2 回目の `q`/`Esc` を押すと終了します。終了すると、ホストしているすべてのプロセスが終わるからです。そのあと各セッションを順に閉じ、終了するまで最大 5 秒待ちます。

| キー | 動作 |
|---|---|
| `j`/`k`、矢印、`PgUp`/`PgDn`、`Home`/`End` | 選択を移動 |
| `Enter` / ダブルクリック | セッションをペインで開く（すでに開いていればそれに切り替える）。Director では、その Brigade 全体を stage する（ステージに出す） |
| `n` / `/` | 新しいセッション（cwd を選ぶか入力する）/ 検索（曖昧検索、タイトル + cwd） |
| `p` / `d` / `g` / `D` | ピン留め / アーカイブ（ソフトハイド）/ Group に入れる / 選択したアーカイブ済みセッションを復元 |
| `Tab` / `a` | Group 表示（Pinned / Group / Ungrouped）の切り替え / 一覧が見せる範囲を順に切り替える: 通常のセッション → 隠れたもの（エージェントが起動したもの）も → アーカイブ済みも |
| `B` / `b` | Director を任命し、Worker を自動起動する（Director の上では: 解散（disband））/ stage 済みの Brigade に Worker をもうひとつ起こす |
| `x` | 選択した行が動かしているものを終了する（確認あり）。Director ではその Brigade を畳む（Close Brigade）。Brigade のすべてのプロセスが終わり、何も削除されないので、Director の行で Enter を押せばすべてが戻る。ペインが開いている単独のセッションでは、そのプロセスを終了する。Worker を Brigade から外すことは決してない。それには、その Worker のタイルで `Ctrl+B x` を使う |
| `F2` / `F3` / `F4` | フォーカスを一覧とペインの間で移動する（bench からは一覧へ）/ Director、開いたタイル、bench を巡回する（一覧からはフォーカスを保ち開いたペインだけを巡回） / 静まったペイン（Director か、単独のセッション）にフォーカスがあってもベルを鳴らす（切り替え） |
| `F5` | Brigade の未回答の判断、Progress、Plan を、読み取り専用の画面で読む（`A` で画面に出ている Plan の下書きを承認する。`plan_reviewer = "crit"` のときは `o` で crit で読む）。一覧からは選択行の Brigade（なければ stage 済みのもの）、ペインまたは bench からは stage 済みのものを読む。矢印、`j`/`k`、`PgUp`/`PgDn`、`Home`/`End` でスクロールし、`Esc` で閉じる。判断が開いているときは `Enter` で閉じて Director のペインへ移る。画面を開くだけでは何も起動も再開もしない |
| `Ctrl+B` … | tmux 風のプレフィックス（設定可能）。一覧、bench、ペインから使える。フォーカス、タイルの順序、折りたたみ、Solo、ペイン N への移動ができる。番号 1〜9 は開いたペインだけを数え、Director、開いたタイルの上から順になる。有効なあいだは、ステータスバーが全キーバインド表を表示する |
| … `x` | フォーカス中の Worker/Goinkyo（ご隠居）、または bench で選んだ人を Brigade から外す（dismiss。確認あり。二度と Brigade には戻らず、セッションはアーカイブされる。削除はされない）。Director や単独のセッションでは、一覧の `x` と同じ |

畳んだメンバーは、開いたタイルの下にあるスクロール可能な bench に 1 人 1 行で並びます。行をクリックすると選択して bench にフォーカスします。`Ctrl+B o` / Tab でも、一覧、Director、開いたタイル、bench の順に移動できます。bench では次のキーを使います。

| キー | 動作 |
|---|---|
| `j`/`k`、矢印、`PgUp`/`PgDn`、`Home`/`End` | 選択を移動 |
| `m` / `Enter` | 選んだ人を開いて bench に残る / 開いてそのペインにフォーカス |
| `z` / `x` | 選んだ人を Solo / Brigade から外す（確認あり） |
| Shift+Up / Shift+Down | 選んだ人を bench の中で移動 |

文字キーと Shift+Up / Shift+Down はプレフィックスの後でも使えます。Prefix+`M` で全員を開き、Prefix+`=` でサイズを既定に戻します。プレフィックスなしではどちらも何もしません。最後の人を開いて bench がなくなったら、ペインにフォーカスが移ります。bench はホイールでスクロールでき、枠には隠れた人数と注意が必要な人数が出ます。印をクリックすると、隠れた中で最も近い注意が必要な人へ進み、いなければ 1 ページ送ります。

ペインでは、どのターミナルでも改行になるのは `Ctrl+J` です。`Shift+Enter` は、ターミナルが Shift を報告する環境で使えます。Shift を付けても素の CR しか送らないターミナルでは使えません。macOS と Linux では、banto がどのターミナルにも Shift を報告するよう頼みます（xterm の modifyOtherKeys レベル 1）。iTerm2 で使えるのはこのためです。`Alt+Enter`（macOS では `Option+Enter`）も、ターミナルが Alt 付きで送る環境では改行になります。

Terminal.app では、ペインのキーに設定は要りません。Shift+Enter、Option+Backspace、Option+←/→ が既定のまま動きます。iTerm2 では、Shift+Enter も改行になります。Option+Enter が改行になるのは、Profiles → Keys → Left Option key を Esc+ にしたときだけで、Normal のままでは素の Enter を送って送信になります。Esc+ にするまで Option+Backspace は 1 文字しか消さず、Esc+ にすると単語を削除します。Option+←/→ は既定のまま単語単位で移動します。

マウスではペインやタイルの境界をドラッグしてサイズを変え、スタックのタイルはタイトルをドラッグして動かし、タイトル行や bench 行の `[S]`（Solo）や `[_]`/`[+]`（折りたたむ/開く）を使えます。どちらの行にもエージェント名と、busy、waiting、idle のいずれかが表示され、bench 行には一覧の最終書き込みからの経過時間も出ます。全員を畳むと bench は列の全高を使い、幅の設定の既定は 44 桁で、実際の幅は通常のスタック幅を超えません。ドラッグと Shift+矢印による並べ替えは、bench と開いたタイルのそれぞれの中で行います。

## 設定

`config.toml` は省略可能で、ファイルがなければ既定値になります。ファイルがある場合はパースできる必要があり（正しい TOML で、既知のキーに、正しい型で、そのキーで使える値が入っていること。`relay = "typo"` は `relay = 5` と同じく拒否されます）、できなければ banto は行と列つきのエラーを表示して起動しません。未知のキーは無視されます。最初に見つかったものが使われます。`--config <path>` と `$BANTO_CONFIG` は、さらに存在していなければなりません。次に、存在すれば `$XDG_CONFIG_HOME/banto/config.toml`、続いて `~/.config/banto/config.toml` が使われます。どちらもなければ、既定の `dirs::config_dir()/banto/config.toml`（Windows では `%APPDATA%\banto\`）です。

```toml
db_path = "..."                        # 上書き（任意）。空にすると起動エラー
# banto がデータベースと作業ファイルを置く場所。`--data-dir` と `$BANTO_DATA_DIR` が優先されます。
# 最初の [section] より上に書いてください。[brigade] の下に置くと brigade.data_dir
# として読まれ、黙って無視されます。変えても何も移動せず、banto は新しい場所で
# 空のデータベースを開きます。
data_dir = "D:/banto-data"

# "all"（既定）| "claude"、"codex"、"agy" のカンマ区切りの一覧: banto が索引するプロダクト。
# agy は Windows、macOS、Linux で一覧に載り、そこでは Brigade の Director、Worker、Goinkyo、Planner のどれにもなれます（agy という語はどこでも受け付ける）。
agents = "all"

[agent_binaries]      # プロダクトのバイナリが PATH にないときの場所
claude = "C:/tools/claude.exe"
codex = "C:/tools/codex.exe"
agy = "C:/tools/agy.exe"

[activity]
today_hours = 24   # アクティビティドットの区切り
week_days = 7

[brigade]           # Director/Worker の Brigade
workers = 1         # Brigade ごとに自動起動する Worker の数（1..=8）
max_workers = 16    # Brigade の Worker がこの数になると add_workers は追加を止める
worker_agent = "inherit"   # "inherit"（Director と同じプロダクト）| "claude" | "codex" | "agy" | "select"（選択画面: エージェント、モデル、effort）
# Worker の自動圧縮ウィンドウ。起動のたびに渡します: "auto"、
# 100000..=1000000 の整数、または ""（フラグなし）。Codex はトークン数だけを受け付けます。Director と Goinkyo には渡しません。
worker_autocompact = 250000
relay = "auto"      # "auto" | "manual" — 起こすための Nudge エンジン
# Plan の版を crit で読んで承認します。F5 の画面で o を押すとその版を crit で開き、
# crit でレビューを終えると、承認ならその版を承認し、承認しなければコメントを Planner に送ります。
# crit が PATH 上に必要です。キーを書かなければ使いません。値は "crit" だけです。
# plan_reviewer = "crit"
# Brigade のメッセージをすべて全文のまま <data dir>/logs/brigade-<id>.log に追記します。
# このファイルには実際の会話内容が入り、ローテーションも削除もされません。コミットしないでください。
message_log = false
# 各メンバーの役割ブリーフィング。{brigade}、{token}、{peers} は置き換えられます。
# "" ならブリーフィングなしで起動します。既定値は変更してかまわない方針です。
director_prompt = "..."
worker_prompt = "..."
# Director が頼まれなくても Goinkyo に相談する度合い: "off"（頼んだときだけ）
# | "disputes" | "design" | "decisions"。後ろのものは前のものすべてに上乗せします。これは
# Director のブリーフィング内の指示にすぎず、director_prompt が空なら何も起きません。
# Claude の Director は編集後に banto の再起動が必要です。Codex の Director はフックが
# 次のセッション開始時に読み直します。動いている Director は変更を知りません。ペインで伝えてください。
goinkyo_consult = "design"
# Goinkyo が動くプロダクト: "inherit"（Director と同じ。agy の Director のときは Windows、macOS、Linux だけ。それ以外は Claude）
# | "claude" | "codex" | "agy"（Windows、macOS、Linux のみ。この語より前のバージョンはファイルを断ります）。
# モデルと effort は各プロダクトのテーブルの goinkyo_model と goinkyo_effort です。
goinkyo_agent = "inherit"
# Director が Planner を開くとき: "auto"（作業が複数の用事にまたがり、かつ範囲や
# 完了条件があなたの言葉で決まっていないとき）| "off"（頼まれたときだけ）。goinkyo_consult と同じく
# director_prompt が空なら何も起きません。
planner = "auto"
# Planner が動くプロダクト: "inherit"（Director と同じ。agy の Director のときは Windows、macOS、Linux だけ。それ以外は Claude）
# | "claude" | "codex" | "agy"（Windows、macOS、Linux のみ）。
# Planner を開いたときに決まり、開いている Planner は編集しても動きません。
# モデルと effort は [brigade.claude] または [brigade.codex] の planner_model と planner_effort です。
planner_agent = "inherit"
# Planner の役割の文面。banto が必ず足す段落と共に Claude 自身のシステムプロンプトに
# 取って代わります（Codex の Planner には banto のフック経由で届きます）。{brigade} は置き換えられ、
# "" ならその段落だけが残ります。既定は英語で、あなたの言語で答えるよう Planner に伝えます。
planner_prompt = "..."
# Director の request_decision は、行に印を付けてベルも鳴らします。false なら印だけです。
request_attention = true

# 片方のプロダクトだけが読む設定は、そのプロダクトのテーブルに置きます。上にあるすべての
# [brigade] の通常のキーより下に書いてください。テーブルの下に書いた通常のキーはそのテーブルの
# キーとして読まれ、banto 自身のキーがそこにあると起動を拒否します。モデル、effort、パーミッション
# モードは新しい Worker や Goinkyo に、作成時にだけ渡します。"" ならフラグを渡しません。
# [brigade] 直下の古い書き方も引き続き読まれ、両方あるときはテーブルが優先されます。
# プロファイルの例（使うにはテーブル全体のコメントを外します）:
# [brigade.worker_profiles.senior-coder]
# agent = "claude"
# model = "opus"
# effort = "xhigh"

[brigade.claude]
worker_model = "sonnet"          # --model
worker_effort = "high"           # --effort (low | medium | high | xhigh | max)
worker_permission_mode = "auto"  # --permission-mode
# Fable と max は既定ではなく、選んで使うものです。Fable は一部のプランで使用クレジットに
# 課金され、max は Claude が保存できないため再起動で外れます。
goinkyo_model = "opus"
goinkyo_effort = "xhigh"
goinkyo_permission_mode = "auto"
planner_model = "opus"
planner_effort = "xhigh"
planner_permission_mode = "auto"
planner_tools = "Read,Grep,Glob"   # --tools: banto 自身のツールのほかに渡す組み込みツール

[brigade.codex]
worker_model = "terra"           # slug、または最新の slug に解決されるファミリー名
worker_effort = "high"           # -c model_reasoning_effort
goinkyo_model = "sol"            # Codex の Goinkyo のモデル。"" は Codex の既定
goinkyo_effort = "xhigh"         # Codex の Goinkyo の -c model_reasoning_effort。"" は渡さない
planner_model = "sol"            # Codex の Planner のモデル。"" は Codex の既定
planner_effort = "xhigh"         # Codex の Planner の -c model_reasoning_effort。"" は渡さない

[brigade.agy]                    # agy の Worker、Goinkyo、Planner（Windows、macOS、Linux）。書いたとおりに、新しい会話にだけ渡す
worker_model = "gemini-helium-high" # --model。"" は agy の既定
worker_effort = ""               # --effort。"" は渡さない
worker_mode = "auto"             # --mode。"" は渡さない
goinkyo_model = "gemini-4-neon-high"   # agy の Goinkyo の --model。"" は渡さない
planner_model = "gemini-4-neon-high"   # agy の Planner の --model。"" は渡さない

[keys]
prefix = "C-b"      # ペインのプレフィックスのキー。バックスラッシュは TOML では 'C-\' か "C-\\" と書く
                    # macOS/Linux で使えるキーは、i と m を除く a-z、スペース、\ ] ^ _ と、その数字の別名 4-7

[attention]
notify = "osc777"   # ベルのたびにデスクトップ通知（OSC 777）も出す。対応しない端末は無視する。"off": ベルだけ

[memory]
enabled = false   # true: 同じプロジェクトのセッションが banto の memory_* ツールでメモを共有する。読み込みは banto の起動時
# sync_repository = "git@github.com:you/banto-memory.git"  # `banto memory sync` が使うプライベートな Git リポジトリ
```

banto が通知を出すとき、バナーにはセッションか Brigade のタイトルが入ります。端末には、OS の通知の許可が必要です。

banto はエージェントと同じく `CLAUDE_CONFIG_DIR` と `CODEX_HOME` を使い、未設定なら `~/.claude` と `~/.codex` を使います。agy には環境変数がなく、ホームは常に `~/.gemini/antigravity-cli` です。変更する場合は banto の起動前に環境変数を設定してください。ペインごとに作業ディレクトリが異なるため、UI は相対パスを拒否します。`list` と `versions` では使えます。廃止された設定キー `claude_home` と `codex_home` は、移行方法を示して拒否します。

先頭の `~` は、`db_path`、`data_dir`、`[agent_binaries]` の各エントリ、`--config`、`--data-dir`、および `$BANTO_CONFIG` と `$BANTO_DATA_DIR` でホームディレクトリを表します。PowerShell は `~/x` を入力のまま渡すので、banto が展開します。`CLAUDE_CONFIG_DIR`、`CODEX_HOME`、`~user` は展開しません。ホームディレクトリが見つからないときは起動時のエラーになります。`~` という名前のディレクトリは `./~/x` と書いてください。

## 参考資料

[docs/REQUIREMENTS.md](docs/REQUIREMENTS.md) に設計と要件、[docs/DISCIPLINE.md](docs/DISCIPLINE.md) にアーキテクチャの規律（純粋なコアと、端に寄せた I/O）、[docs/notes/](docs/notes/) に実機での検証ノートがあります。[tools/measure/](tools/measure/README.md) には、エージェントのチームがどれだけ使い、その変更がレビューでどうなるかを測る Python スクリプトがあります（ビルドには含まれません）。

## ライセンス

ライセンスの条文は法的な文言として英語のまま掲載します。英語の条文が正です。

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally
submitted for inclusion in the work by you, as defined in the Apache-2.0
license, shall be dual licensed as above, without any additional terms or
conditions.
