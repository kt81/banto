# agy（Antigravity CLI）、ベータ

[README](../README.ja.md) · [English](agy.md)

agy（Antigravity CLI）も、Claude Code や Codex と並んで一覧に載ります。**ベータ**で、Windows、macOS、Linux で、agy が `~/.gemini` の下に持つ会話の索引から読みます。会話の一覧と再開は他の 2 つと同じで、新しい会話も新規セッションのダイアログから始められます（ダイアログに出るのは `agents` で有効にしたプロダクトだけです）。Brigade では、設定をすませたあとなら Director、Worker、Goinkyo、Planner のどれにもなれます（Windows、macOS、Linux。[Director としての agy](#director-としての-agyベータ)、[Worker としての agy](#worker-としての-agyベータ)、[Goinkyo と Planner としての agy](#goinkyo-と-planner-としての-agyベータ)）。測ったこと、測っていないことは [agy data sources](requirements/agy-data-sources-observed-2026-12-08.md)（Windows）、[macOS の分](requirements/agy-data-sources-observed-macos-2026-12-10.md)、[Linux の分](requirements/agy-data-sources-observed-linux-2026-12-20.md)にあります。

## 開いている会話の判定と再開の制限

banto は、agy が会話に掛けるロックで、その会話が開いていると見分けます。同じ会話を開いた 2 つ目の agy はロックを取りません。そのため、先に開いた agy を先に閉じると、2 つ目はまだ開いているのに再開が断られません（macOS の agy 1.5.30 で 1 回、Linux の agy 1.6.1 で 6 回測りました。Windows は測っていません）。Linux には制限がもう 2 つあり、どちらも再開は断られません。1 つは、banto がロックを `/proc` から読むため、banto の `/proc` に見えない agy（別の pid 名前空間にいるもの。ホームを共有する兄弟コンテナなど。または `/proc` のないシステム）は、開いていないと読まれることです。もう 1 つは、banto が開いているファイルを読めない agy（`/proc/locks` と `stat` でデバイスが食い違うファイルシステム、つまり btrfs の上で、ほかのユーザー、たとえばコンテナ内の root が動かしている agy）は、判別できないことです。測ったのは ext4、tmpfs、overlayfs、btrfs、WSL2 の ext4 で、それ以外は測っていません。agy がペインの中で会話を替えても（`/new`、`/resume <id>`、`/clear`、`/fork`）、banto は追いません。ペインは最初に結び付けた id のままで、どの会話に移ったかは banto には読めません。開いている会話を持っていそうなペインは、その会話を開こうとしたときに ` · unidentified` の印付きで前に出て、閉じ方が状態行に出ます。

## Director としての agy（ベータ）

agy のセッションは Brigade の **Director**、**Worker**（[後述](#worker-としての-agyベータ)）、**Goinkyo**、**Planner**（[後述](#goinkyo-と-planner-としての-agyベータ)）のどれにもなれます。agy は MCP サーバーとフックを自分のホームから読むので、banto 側の仕掛けは、あなたが一度だけそこへ置きます。

```sh
banto agy install        # close agy first
banto agy check          # says what is in place; writes nothing, exits 1 if anything is missing
banto agy uninstall
```

`install` は `agy mcp add banto ...` を実行し、小さなプラグインを `~/.gemini/config/plugins/banto/` に書きます。Windows では `cmd` を通し、macOS と Linux では `/bin/sh` を通します（プラグインの `scripts/hook.sh` を実行します）。どちらも banto の実行ファイルを名指しせず、banto が起動した agy の環境に、それらが呼ぶ変数がなければ何もしません。これを実行するまでは、agy のセッションを Director にしようとしても、`banto agy install` を示す一文で断られます。agy の `conversation_summaries.db` の隣にある SQLite の `-shm`（[banto が読み書きするもの](read-only.ja.md)）を除けば、この 2 つのコマンドが、banto が `~/.gemini` の下に行う唯一の書き込みです。そこに `banto` のエントリやプラグインのフォルダがあって、それが banto のものでないときは、何も変えずに止まります。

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

## Worker としての agy（ベータ）

agy のセッションは Brigade の **Worker** にもなれます。`worker_agent = "agy"`、プロファイルの `agent = "agy"`、選択画面、Director の `add_workers` が受け付け、Director が agy のとき、既定の `worker_agent = "inherit"` は agy の Worker になります。設定ファイルを別のマシンへ移せるように、`agy` という語は OS を問わず受け付けますが、Worker を起動するのは Windows、macOS、Linux だけです。モデル、effort、モードは `[brigade.agy]` で指定します（[設定](configuration.ja.md)）。3 つとも新しい会話にだけ、書いたとおりに渡し、空なら何も渡しません。

知っておくこと、やっておくこと:

- **banto を更新したら、agy を閉じて、もう一度 `banto agy install` を実行してください。** プラグインがバージョン 1.1.0 になり、`PostInvocation` フックが加わりました。1.0.0 は古いものと読まれるので、入れ直すまでは、agy の Worker を使わなくても、agy の *Director* も断られます。
- **agy の Worker を作る前に、banto は `~/.gemini/antigravity-cli/settings.json` を読みます（書くことはありません）。** Worker のフォルダーが `trustedWorkspaces` に無ければ、Worker は作られず、その旨が表示されます。先に agy でそのフォルダーを信頼してください。macOS では、そのフォルダー自身が、agy の綴りどおり（大文字小文字も含めて）載っている必要があります。agy 1.5.32 は、載っているフォルダーの配下のフォルダーで確認を出しました。Windows でも、そのフォルダー自身が載っている必要があります。agy 1.6.0 は、載っているフォルダーの配下のフォルダーで確認を出しました（2 件）。banto は Windows では大文字小文字と `\\?\` の接頭辞を無視して比べますが、agy が Windows で大文字小文字を無視するかは測っていません。Linux では macOS と同じく、banto はフォルダーを完全一致で比べます。Linux でも、agy 1.6.1 は載っているフォルダーの配下のフォルダーについて確認を出しました（2 か所で各 11 回の起動）。期待どおりに読めないファイルは、Worker の起動を止めません。
- **agy の Worker には、開いているターンが無い状態があります。** banto を再起動したあとの、再開した Worker がそうです。Esc でも同じ状態になります。Worker が待っているとき、ツールを実行しているとき、バックグラウンドのタスクを実行しているときのどれでもそうで、待っているペインでの空の Enter も同様です（macOS、agy 1.5.32 で測りました）。banto は Esc を検出しません。macOS では Esc でフックが終了させられ、ペインが `working` を報告しなくなった時点で banto が待ちを終わらせます。この状態の Worker を外から動かす手段はないので、届いたメールは待たされ、**次のメールでは起きません**。そのタイルには `no turn` と出て、Director の `brigade_status` と `send_to_peer` も同じことを伝えます。Worker のペインに 1 行打つか（空の Enter では戻りません）、Director に Worker を入れ替えさせてください。再起動のあとは、再開した Worker ごとに 1 回必要です。バックグラウンドのタスクの実行中に Esc で止まるのはターンで、タスクではありません。タスクは走り続け、その完了の報告は、次に 1 行打つまで Worker に届きません。
- 動かしているものが無いあいだ、Worker は agy の `PostInvocation` フックの中で待ち、メールで起こされます。`Stop` は後詰めです（agy は `Stop` による続行を 1 ターンに 10 回で打ち切ります。agy 1.5.27 で測りました）。agy には `interrupt_worker` で切るものがなく、その文面は普通のメールで、Worker に開いているターンが無いときはそう伝えます。

測ったこと、測っていないこと。測ったのは 2 台のマシンです（Linux は下に別の項目があります。Windows 11、agy 1.5.30、Google AI Pro：[詳細](requirements/agy-data-sources-observed-2026-12-08.md)の「Further observations (2026-12-13)」。Apple silicon の Mac、agy 1.5.32、プラグイン 1.1.0：[詳細](requirements/agy-data-sources-observed-macos-2026-12-10.md)の「An agy Worker's hooks on macOS」）。

- Windows で測ったこと: `PostInvocation` フックが `force_continue` を 200 回続けて返したこと。24 時間の `timeout` を指定して 31 分間待たせても、接続が切れなかったこと。
- macOS で測ったこと（banto のフックの代わりに仮のフックを使いました）: `PostInvocation` が同じキーで呼ばれること。`force_continue` を 18 回続けて返したこと。24 時間の `timeout` を指定して 600 秒待たせても、接続が切れなかったこと。待っている最中の Esc はフックを `SIGKILL` で終わらせ、ペインが `working` を報告しなくなると、banto が待ちを終わらせること。信頼の確認は大文字小文字を区別し、載っている上位のフォルダーは子フォルダーを覆わないこと（上記）。
- macOS で、banto 自身のフックで測ったこと（agy の Director と agy の Worker）: Worker は 26 通を受け取り、`PostInvocation` の中で待ちました（1 つのターンに `SYSTEM_MESSAGE` の行が 21 本あり、その一部はバックグラウンドのタスクの報告です。`Stop` の続行は 10 回までです。`PostInvocation` の印が進み、`Stop` の印は空のままでした）。バックグラウンドのコマンドの実行中に届いたメールは、コマンドが終わった後に読まれました。Esc（待ちの最中、ツールの実行中、バックグラウンドのタスクの実行中）のあと、Worker はターンを持たない状態になり、次のメールでは起きません。タイル、`brigade_status`、`send_to_peer` がそう伝え、ペインに 1 行打つと再び動きます。
- Linux で動かして確かめたこと（GitHub の `ubuntu-latest` のランナーと WSL2 の Ubuntu 1 台、agy 1.6.1、使い捨てのホーム、モデルの代わりのスタブを相手にした署名なしの API キーのモード。ログイン済みのものは使っていません）: agy の Director からのメッセージが `PostInvocation` で待つ agy の Worker に届き、Worker の答えで Director が自分の待ちから起き、Worker は最初のターンのあとに briefing を受けて待ちに入りました（ランナーで各 2 回、すべて合格。[詳細](requirements/agy-data-sources-observed-linux-2026-12-20.md)）。Linux では同じ構成で別に測りました。Esc と `timeout` はフックのプロセスグループ全体を kill し、macOS と同じくハンドラは動きません。ペインを閉じても何も残りません。agy を `kill -9` すると、フックは自分の待ちが終わるまで孤児として生き続けます。`setsid` でフックのグループを出た子は、Esc のあとも生き残ります。正常に終わったフックが裏に残した子も、そのまま動き続けます。
- Linux の WSL2 で、ログイン済みの agy 1.6.1 と本物のモデルを相手に、このリリースと製品のコードが同じリリースビルドで、手で動かしたこと: `banto agy install` と `check`、一覧（1 行を送ると会話が開いている印になり、ペインを閉じると消える）、再開と最初の 1 行の前の `/rename`、新しい Worker のペインに既定のモデル Helium High が出ること、Worker の報告で Director が動くこと、agy の知らないモデルのスラッグで起動した Worker のあとも Director に入れること、待っているペインへの入力と Esc。すべて合格しました。
- 測っていないこと: 24 時間まるごとの待ち、および macOS での 600 秒を超える待ち。1 回の実行での数千回の続行。agy の圧縮のあとも briefing が残るか。待っているあいだにサブエージェントが終わった場合。Windows で、agy が載っているフォルダーの大文字小文字を無視するか。
- **実機で確かめていないこと:** Codex の Director に agy の Worker を付けた構成。Claude Code の Director に agy の Worker を付けた構成は Windows と macOS で使いましたが、測定の記録は書かれていません。

## Goinkyo と Planner としての agy（ベータ）

`goinkyo_agent = "agy"` と `planner_agent = "agy"` で、Goinkyo と Planner を agy にできます。agy の Director のもとで、Windows 11 の agy 1.6.0 と macOS の agy 1.6.1 で実際に動かして確かめ、Linux の agy 1.6.1 では、モデルの代わりのスタブを相手に、また WSL2 でログイン済みの agy を相手に 1 回、手で確かめました（後述）。

- **`inherit` は、そのロールが動くマシンでだけ Director に従います。** Windows、macOS、Linux で agy の Director のもとにある既定の `inherit` は、Goinkyo と Planner も agy にします。それ以外の OS では `inherit` は Claude のままです。動かないマシンで `"agy"` と明記すると、Goinkyo や Planner を起動するときに断られます。
- **この設定の config を共有できるのは、この変更を含むバージョン同士だけです。** 古いバージョン（0.8.x など）はこの語を知らないので、起動時にファイルを断ります。
- **モデル。** `[brigade.agy]` の `worker_model` の既定値は `gemini-helium-high` で、設定した値が優先されます。`goinkyo_model` と `planner_model` の既定値は `gemini-4-neon-high` で、effort のキーはありません。3 つとも新しい会話にだけ渡し、`""` ならモデルを渡しません。banto は値を検証しません。組み込みの値は依頼であって保証ではありません。agy が知らないスラッグは画面に何も出さず、agy は警告をログに書いて自分の既定のモデルで始めます（Windows で新規作成時に 2 回測りました）。再開した会話には `--model` が付かないので、banto を再起動すると agy の既定で動きます。
- **読み取り専用は抑止であって、3 つのプロダクトのうち最も弱いものです。** banto は会話を作るときと、再開のたびに、`permissions.deny = ["write_file(*)"]` を渡します。これで `write_file`、`edit_file`、agy 自身のアーティファクトやスクラッチパッドへの書き込みが断られます。コードを検索できるようにシェルは許可したままなので、**シェルのコマンドのリダイレクトによる書き込みは止められません**。agy が後から書き込みツールを足したり名前を変えたりすれば、素通りします。`self` タイプのサブエージェントは、1 回の実行で `write_file` と `edit_file` を断られました。サブエージェントのシェルによる書き込みと、ほかのタイプのサブエージェントは測っていません。
- **待っているペインには「Generating…」と出ます。** banto を再起動したあとや Esc のあとは、会話に開いているターンが無く、外から始める手段もないので、ペインに 1 行打ってください。Goinkyo の文面は `type a line in its pane, or dismiss and consult again`、Planner の文面は `type a line in its pane` だけで、入れ替えを勧めることはありません。タイル、`brigade_status`、Director の `send_to_peer` が返す注記のどれもが同じことを伝え、動いているメンバーが `not running` と読まれることはありません。Planner に開いているターンが無いときに crit のコメントを送ると、ステータス行が、コメントは Planner のペインへの入力を待っていると伝えます。

測ったこと、測っていないこと（Windows 11、agy 1.6.0 は[詳細](requirements/agy-data-sources-observed-2026-12-08.md)、macOS、agy 1.6.1 は[詳細](requirements/agy-data-sources-observed-macos-2026-12-10.md)の、どちらも「An agy Goinkyo and an agy Planner」。Linux の agy 1.6.1 はモデルの代わりのスタブと、WSL2 でログイン済みの agy を手で 1 回）:

- Windows で動かして確かめたこと: Goinkyo の最初のターン、deny、Esc、再起動、`dismiss_goinkyo` に続く `consult_goinkyo`（10 項目、すべて合格）。Planner の最初のターン、12,724 文字と 28,702 文字の `write_plan`、`read_plan`、`F5` での `A` による承認、`release_plan`、`close_planner`、再起動（12 項目、すべて合格）。これらの土台となる測定では、10,002 バイトの briefing が 1 バイトも違わず届き、39,978 バイトの briefing は 3 つの目印を含めて引用されました（1 回、`hydrogen-high`）。24,200 バイトの `send_to_peer` も 1 バイトも違わず届き、deny は `self` サブエージェントの書き込みも断りました（1 回）。
- macOS でログインした agy と本物のモデルで、agy の Director のもとで 1 回ずつ動かしたこと: Goinkyo の最初のターンとその後の hold、再起動、`dismiss_goinkyo` に続く `consult_goinkyo`。Planner との日本語の対話、29,251 文字までの `write_plan`、crit での承認、Plan を読む Goinkyo、`close_planner`。承認画面はどのステップでも出ませんでした。banto がそのロールに書く依頼をワークスペースの外から読むときも、シェルで検索するときも同じです。再起動のあと、再開した会話は、上の**モデル**のとおり agy の既定のモデルで動きました。
- macOS で、モデルの代わりのスタブを相手に、ダミーのキーを使う agy の API キーのモードで動かしたこと（GitHub の macOS のランナーと Mac で）: Goinkyo と Planner の同じ項目といくつかの追加（15 項目と 19 項目、すべて合格）。29,433 文字の `write_plan` も含みます。このモードの agy は、シェルのコマンドを実行する前と、その依頼を読む前に、ペインで承認を求め、そのたびに `1` で答えました。
- Linux で、モデルの代わりのスタブを相手に、agy の API キーのモードで動かしたこと（GitHub の `ubuntu-latest` のランナーと、Goinkyo は WSL2 の Ubuntu 1 台でも。どれも使い捨てのホームです）: agy の Director の `consult_goinkyo` が受理され、Goinkyo が最初の行とともに agy で起動し、その `write_file` は断られ（ファイルは作られず、結果に `denied` と出ました）、答えが `send_to_peer` で Director に届き、Director が起きて読みました（ランナー 1 回と WSL2 1 回、合格）。agy の Director の `open_planner`、Planner の `write_plan`、`F5` の下書き、Brigade が静かになったあとのキーでの承認、何も打たない Director がそれを読むところまで（ランナーで各 2 回、合格）。承認画面はどのステップでも出ませんでした。
- WSL2 で、ログイン済みの agy 1.6.1 と本物のモデルを相手に、agy の Director のもとで手で動かしたこと: Goinkyo への相談と、Plan の承認。どちらも合格しました。
- **動かしていないこと:** 開いているターンの無い Planner に対して crit のレビューを終えること（ステータス行の文面はエンジンのユニットテストだけが覆っています）。Claude Code や Codex の Director に agy の Goinkyo や Planner を付けた構成。30,000 文字の上限ちょうどの `write_plan`。agy の圧縮のあとや再開での briefing。
