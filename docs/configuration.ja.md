# 設定

[README](../README.ja.md) · [English](configuration.md)

`config.toml` は省略可能で、ファイルがなければ既定値になります。ファイルがある場合はパースできる必要があり（正しい TOML で、既知のキーに、正しい型で、そのキーで使える値が入っていること。`relay = "typo"` は `relay = 5` と同じく拒否されます）、できなければ banto は行と列つきのエラーを表示して起動しません。未知のキーは無視されます。最初に見つかったものが使われます。`--config <path>` と `$BANTO_CONFIG` は、さらに存在していなければなりません（ファイルを作る `banto setup` は別です）。次に、存在すれば `$XDG_CONFIG_HOME/banto/config.toml`、続いて `~/.config/banto/config.toml` が使われます。どちらもなければ、既定の `dirs::config_dir()/banto/config.toml`（Windows では `%APPDATA%\banto\`）です。

`banto setup` は、いくつかの質問に答えるとこのファイルを書きます。ファイルがすでにあれば編集します。コメントとほかの行はそのまま残り、答えで変わる部分だけを書き、キーは削除しません。書く前に内容を見せて確認します。詳しくは `banto setup --help` を参照してください。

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
# 新規セッションの画面（`n`）が最初に選んでいるプロダクト: "claude"（既定）、"codex"、"agy"。
# 画面に出ないもの（`agents` で外したもの、この OS では一覧に載らないもの）でもエラーにはならず、
# 出ているものの先頭から始まる。data_dir と同じく、最初の [section] より上に書くこと。
default_agent = "claude"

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
kitty_keyboard = "auto" # macOS/Linux: kitty keyboard protocol で Shift+Enter の区別を頼む。"auto": Windows Terminal のとき。"on": どの端末でも（ssh 向け）。"off"

[attention]
notify = "osc777"   # ベルのたびにデスクトップ通知（OSC 777）も出す。対応しない端末は無視する。"off": ベルだけ

[memory]
enabled = false   # true: 同じプロジェクトのセッションが banto の memory_* ツールでメモを共有する。読み込みは banto の起動時
# sync_repository = "git@github.com:you/banto-memory.git"  # `banto memory sync` が使うプライベートな Git リポジトリ
```

kitty keyboard protocol を頼んでいる場合（`kitty_keyboard`）、テンキーの `,` は `.` になり、ASCII 以外の文字のキーに Ctrl を付けると（ロシア語配列の Ctrl+C、AZERTY の Ctrl+é など）その文字が入力されます。`kitty_keyboard = "off"` にすれば避けられますが、Windows Terminal で Shift+Enter が使えなくなります。

banto が通知を出すとき、バナーにはセッションか Brigade のタイトルが入ります。端末には、OS の通知の許可が必要です。

banto はエージェントと同じく `CLAUDE_CONFIG_DIR` と `CODEX_HOME` を使い、未設定なら `~/.claude` と `~/.codex` を使います。agy には環境変数がなく、ホームは常に `~/.gemini/antigravity-cli` です。変更する場合は banto の起動前に環境変数を設定してください。ペインごとに作業ディレクトリが異なるため、UI は相対パスを拒否します。`list` と `versions` では使えます。廃止された設定キー `claude_home` と `codex_home` は、移行方法を示して拒否します。

先頭の `~` は、`db_path`、`data_dir`、`[agent_binaries]` の各エントリ、`--config`、`--data-dir`、および `$BANTO_CONFIG` と `$BANTO_DATA_DIR` でホームディレクトリを表します。PowerShell は `~/x` を入力のまま渡すので、banto が展開します。`CLAUDE_CONFIG_DIR`、`CODEX_HOME`、`~user` は展開しません。ホームディレクトリが見つからないときは起動時のエラーになります。`~` という名前のディレクトリは `./~/x` と書いてください。
