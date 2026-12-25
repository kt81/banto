# banto が読み書きするもの

[README](../README.ja.md) · [English](read-only.md)

## エージェントのホーム

**banto は `~/.claude`、`~/.codex`、`~/.gemini` の下には何も書き込みません**。ただし、あなたが手で実行する 2 つのコマンド、`banto agy install` と `banto agy uninstall` は別です（[Director としての agy](agy.ja.md#director-としての-agyベータ)）。セッションファイル、ライブ状態のファイル、履歴、Codex の `threads` と `logs` の sqlite データベース、agy の会話の索引と presence ファイル、そして agy の Worker のための `settings.json` の信頼リストと、その会話自身のメッセージ・transcript ファイルは、すべて厳密に読み取り専用です。

読み取りについての例外がひとつあり、ここに名指しで書きます。sqlite データベースは、持ち主のエージェントが書き込み中の可能性があるときに読むので、SQLite 自身の読み取り専用の仕組みを使います。対象は Codex のセッション索引 `state_5.sqlite`、生存確認の `logs_2.sqlite`、そして agy の `conversation_summaries.db` です。`-wal` ファイルがあれば `mode=ro`、なければ `immutable=1` です。`immutable=1` は何も書きません。`mode=ro` は `-wal` の隣の `-shm` に書き込みます。読み手はみな、どこまで読んだかをこのファイルに記録するので、エージェントが動いていてもいなくても、最初の読み取りで中身が変わります。クラッシュの残骸、つまり `-shm` なしに `-wal` だけが残っているときは、最初の読み取りが新しい `-shm`（約 32KB）を作ります。これは banto のデータではなく SQLite 自身の調整用インデックスで、エージェントの次の実行でもどのみち書き直されます。「banto は書き込まない」という言葉がどの箇所でも文字どおりに成り立つよう、ここに明記します。（macOS でファイルのハッシュを比べて測った結果です。以前の確認のように名前・大きさ・更新時刻だけを比べると見えません。Windows ではこの比べ方をしていません。）banto は agy の presence ファイルのロックを取りません。Windows では完全な共有で開いて 1 バイトを読み、macOS では `fcntl(F_GETLK)` で尋ね、Linux では `/proc/locks` と、持ち主の開いているファイルを `/proc` から読むので、どれも何も書き込みません。

UI、エージェントのフック、`banto agy check`、`banto memory` は、どのエージェントのホームの下にも何も書き込みません。`install` と `uninstall` が何を書き、何を消すかは、`docs/DISCIPLINE.md` の Appendix A にあります。

banto が起動するエージェントは、これまでどおりそこに書き込みます。

## banto 自身のファイル

banto 自身のファイルは次の場所にあります。

- 設定: 既定では `dirs::config_dir()/banto/config.toml`（Windows: `%APPDATA%\banto\`）。解決順序は[設定](configuration.ja.md)を参照してください。このファイルに書き込むのは、あなたが手で実行する `banto setup` だけで、表示した内容に yes と答えた（Enter も含む）場合に限ります。エージェントのホームの内側にあるファイルには書き込みません
- データ（sqlite と作業ファイル）: 既定では `dirs::data_local_dir()/banto/banto.db`（Windows: `%LOCALAPPDATA%\banto\`）。設定の `data_dir`、`$BANTO_DATA_DIR`、`--data-dir` で別の場所を指定できます。`~/.claude`、`~/.codex`、`~/.gemini` の内側にあるデータディレクトリや `db_path` は（どんな名前で到達しても、リンク経由でも）拒否されます。UI と `banto _mcp` は起動に失敗し、`banto list --json`、`banto archive`、`banto unarchive`、`banto memory list`、`banto memory search`、`banto memory sync` はエラーで止まり、エージェントのフックは黙ってストアを開きません

データベースごとに banto の UI はひとつです。実行中の banto がすでに使っているデータベースを開こうとする 2 つ目の `banto` は、起動を拒否します。そのときは、データベースと、分かる場合は保持しているプロセスの id を示します（ロックはデータベースの隣の `banto.db.lock` です）。2 つ目を動かすには、専用のデータディレクトリかデータベース（`--data-dir`、`BANTO_DATA_DIR`、`data_dir`、`db_path`）を与えてください。

`banto archive` と `banto unarchive` は、そのデータベースにアーカイブの印を書き込みます。ロックは取らないので、UI と並べて動かせます。データベースを作ることも移行することもなく、データベースがないとき、またはスキーマが違うときは、終了コード 3 で断ります。UI は明示的に指定されたデータと config の場所を、絶対パスの `BANTO_DATA_DIR` と `BANTO_CONFIG` としてペインに渡します。コマンドは自身のフラグと環境から場所を解決します。config 内の相対 `data_dir` や `db_path` はコマンドの作業ディレクトリを基準に解決されるため、別のデータベースを指すことがあります。出力の `db_path` を確認してください。
