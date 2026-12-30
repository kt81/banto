# Director/Worker の Brigade

[README](../README.ja.md) · [English](brigades.md)

## メッセージとツール

banto は MCP 上でメンバー間のメッセージを中継します。各メンバーの起動時に `banto _mcp` へつなぎます。メンバーは `send_to_peer`、`check_messages`、`brigade_status` を使えます。

## Director

`B` は、選択したセッションを **Director** に任命し、その隣に新しい **Worker** セッションを起こします。

Director にはさらに次のツールがあります。

- `consult_goinkyo` / `dismiss_goinkyo`
- `open_planner` / `close_planner`: 作業が複数の用事にまたがり、まだ固まっていないとき、Director があなたを Planner に引き合わせます（下記）
- `request_decision`: あなたにしか下せない判断を Director が待つときのものです。banto はその Director に `▸ decision` タグを付け、そのペインで Enter を押すまで残します。Director は止めません。質問は読み取り画面（通称**絵図**、ezu、見取り図の意。`F5`）で読めます
- `update_progress`: Director が作業の状態（ステージの 1 行、状態付きのタスク。開いている Plan の作業でないタスクには `outside_plan` を付けます）を記録します。前の記録は置き換わります。ステージは Director のタイルに、残りは読み取り画面（`F5`）に出ます
- `interrupt_worker`: Director が書いた理由をメッセージとして Worker に渡し、Claude の Worker には、リレーが `auto` のときだけ、それを読むまで次のツール呼び出しを banto が断ります（最大 3 回）。ターンを止めることも、実行中の呼び出しを切ることもできません。リレーが `manual` の場合と Codex の Worker には、通常のメッセージとして届くだけで、何も断られません
- `name_member`: Worker の常設の役割に表示名を付けます（宛先は引き続きトークンです）

## Worker

Worker の数、モデル、プロダクトは設定でき、Worker は Director とは別に Claude Code、Codex、agy のどれでも動かせます。Worker のモデルと reasoning effort（推論の強さ）を渡すのは、セッションを作るときだけです。再起動しても、モデルはセッションが最後に使っていたものが保たれます。effort も Codex ではそのまま保たれます。一方、Claude Code では手元の Claude 設定から決まるため、そこに保存したレベルだけが引き継がれます（`max` と、そのセッションだけに設定したレベルは再起動までです）。

## Goinkyo

Goinkyo は、Director が `consult_goinkyo` で相談する助言役のセッションです。既定では Director と同じプロダクトで動くため、Codex の Director の Goinkyo は Codex になります（`goinkyo_agent`）。`goinkyo_agent = "claude"` にすると Claude のままです。agy の Director の Goinkyo は agy になります（[Goinkyo としての agy](agy.ja.md#goinkyo-と-planner-としての-agyベータ)）。Codex の Goinkyo は読み取り専用で、承認の確認なしに動くので、ビルドやテストはできません。Codex がまだ信頼していないディレクトリでの最初の相談は、Codex 自身の信頼の質問で止まり、Goinkyo のペインで答えるまで待ちます。

## Planner

Planner は複数の用事にまたがり、かつ範囲や完了条件があなたの言葉で決まっていない作業を頼まれたときに、Director が `open_planner` で開くセッションです。Planner は専用のペインであなたと Plan を詰め、下書きを `write_plan` で書きます。Claude の Planner がコードを読むのは `Read`、`Grep`、`Glob` だけです。Planner は Director と同じプロダクトで動き（`planner_agent`）、プロダクトは Planner を開いたときに決まります。`planner_agent = "claude"` にすると Claude のままです。agy の Director の Planner は agy になります（[Planner としての agy](agy.ja.md#goinkyo-と-planner-としての-agyベータ)）。Codex の Planner は Codex の Goinkyo と同じく読み取り専用で、承認の確認なしに動き、Codex のシェル、Web 検索、アプリはそのまま使えるので、読み取り型のアプリのツール、ほかの Codex のスレッド、取得した Web ページの中身は読めます。

### Plan の承認

下書きを承認するまで、何も確定しません。承認の経路は 3 つあります。読み取り画面（`F5`）で下書きを読み、`A`（Shift）を押して画面に出ている版を承認する経路、crit のレビューを承認して終える経路（後述）、Director にペインや Remote Control（Codex の Director では使えません）で言葉で伝え、Director が `approve_plan` で渡す経路です。3 つ目の経路の言葉は、banto が確かめずにそのまま記録し、`F5` に表示します。承認しようとした版より新しい版を Planner が書いていたときは、どの経路でも banto は承認を断り、先にその版を読むよう伝えます。`plan_reviewer = "crit"` のときは `o` でその版を crit で開けます。crit で承認してレビューを終えるとその版を承認し、承認せずに終えるとコメントを Planner に渡します。このマシン上のどのプロセスでも crit のレビューを終えて承認できます。banto のペイン内のエージェントも含みます。これは承知のうえで受け入れており、crit での承認は `A` を押すより弱い確認です。承認すると banto から Director にメッセージが届きます。メッセージには `goinkyo_consult` に従って Plan を Goinkyo のレビューに回すかどうかも書かれています。Director は承認された Plan を用事に分けます。下書きの段階で Worker を始めないのは、`read_plan` ツールの説明にある指示で、banto が確かめるわけではありません。Director は `close_planner` で Plan を終え、banto は Planner のセッションをアーカイブして、Plan の Markdown の書き出しを残します。

## 許可の設定

Claude の Worker、Goinkyo、Planner は、既定で `--permission-mode auto` を付けて起動するので、ほとんどの操作を確認なしで実行します。変更するキーは `[brigade.claude]` の `worker_permission_mode`、`goinkyo_permission_mode`、`planner_permission_mode` です。agy の Worker、Goinkyo、Planner は、既定で `--mode auto` を付けて作成されます（Worker の分は `[brigade.agy] worker_mode` で変更できます）。Codex の Worker にはこの種のフラグを付けず、あなた自身の Codex の設定に従います。ただし banto のツールは承認済みになります。Codex の Goinkyo と Planner は読み取り専用で動き、確認を求めません。

## ブリーフィングとリレー

各メンバーには所属する Brigade、トークン、同僚を示す役割ブリーフィングも渡します。Claude Code ではシステムプロンプトへ追記し、Codex では banto 自身の `SessionStart` フックで届けます。中継されたメッセージには別の AI から来たものだと明示する枠を付けるので、操作者の入力と取り違えられることはありません。banto の自動リレーは、未読メッセージがあるアイドルのメンバーを起こします。Claude Code では起動用フックを使い、Codex では短い定型の Nudge（催促）を `codex queue` で積みます。そのため Director→Worker→Director の往復に人手の橋渡しは要りません。`relay = "auto"` のとき、この起こし方はメンバーの文脈全体に対するターンを始めるので、メッセージに依頼の中身がなくても、アイドルのメンバーは 1 ターン分の費用を使うことがあります。このリポジトリの大部分はこのループで作られました。

未読メッセージがあるのに banto が起こせていないメンバーがいると、banto はそのタイルに `unread mail` と表示し、`brigade_status` と `send_to_peer` でほかのメンバーにも知らせます。そのメンバーのペインに、メッセージを確認するよう 1 行入力してください。メッセージが読まれると表示は消えます。

## Brigade が静まったとき

生きているメンバー全員が、実際の作業のあと 5 秒間アイドルだったとき、Brigade は静まったとみなされます。あなたの入力が求められる瞬間です。banto は Director に印を付け（一覧の行の待機ドット、マゼンタのペイン枠）、ターミナルのベルを鳴らします。ただし Director のペインを見ているあいだは鳴らしません。`F4` を押すと、そのときも鳴らします（ベルだけで、印は付きません）。

どの Brigade にも属さず、ペインに開いたままのセッションにも同じように知らせます。実際の作業のあと 5 秒間アイドルだったら、一覧の行に待機ドットが付いてベルが鳴ります。そのペインの中にいるあいだは鳴りません。読むためだけに開いたセッションは鳴りません。ターンは終わっていてバックグラウンドのコマンドだけが動いている Claude のセッションは、静まったものとして数えます。Codex にはこの区別ができないので、バックグラウンドのターミナルが動いている Codex のペインは作業中として数えます。

ベルの音を鳴らすには、Ghostty では `bell-features = system` が必要で、Terminal.app では「オーディオベル」にチェックを入れます（プロファイル → 詳細 → ベル）。

## Codex の信頼確認のペイン

最初の Codex の Brigade ができる前に、banto は承認用のペインを 1 回だけ開きます。Codex は起動時に banto のフックを信頼してよいか確認しますが、確認は初回だけで、承認すれば以降の Brigade はすでに信頼済みだからです。

Codex はこのフックを、banto 自身のパスを含む完全なコマンドで信頼します。そのため、別のパスにある banto のコピーは、Codex にとって別のフックです。スペースを含むパスはフックにまったく書き込めないので、Codex のメンバーは役割ブリーフィングなしで起動します。
