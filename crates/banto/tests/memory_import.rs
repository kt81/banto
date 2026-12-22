//! What `banto memory import` tells a session to do, held to what the real binary does:
//! the limits it prints are the ones `memory_save` enforces, the tools it names are
//! the ones the server lists, and the origin word and the record it describes are
//! found, or not found, by the real `memory_search`. Synthetic data only.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use banto_core::memory::note::{
    MAX_CONTENT_BYTES, MAX_DESCRIPTION_CHARS, MAX_TAG_CHARS, MAX_TAGS, MAX_TITLE_CHARS,
};
use banto_core::memory::tools::{LIST_DEFAULT_LIMIT, SEARCH_DEFAULT_LIMIT, SEARCH_MAX_LIMIT};
use serde_json::{Value, json};

mod common;
use common::isolated_command;

const PROJECT: &str = "01ARZ3NDEKTSV4RRFFQ69G5FAV";

fn page() -> String {
    let output = isolated_command()
        .args(["memory", "import"])
        .output()
        .unwrap();
    assert!(output.status.success());
    String::from_utf8(output.stdout)
        .unwrap()
        .replace("\r\n", "\n")
}

/// 24000 as the page writes it.
fn with_comma(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[test]
fn the_limits_the_page_prints_are_the_ones_memory_save_holds() {
    let text = Rules::new().flat();
    for phrase in [
        format!("Title up to {MAX_TITLE_CHARS} characters"),
        format!("description up to {MAX_DESCRIPTION_CHARS}"),
        format!("Content up to {} bytes", with_comma(MAX_CONTENT_BYTES)),
        format!("Up to {MAX_TAGS} tags of {MAX_TAG_CHARS} characters"),
    ] {
        assert!(text.contains(&phrase), "the page lacks {phrase:?}:\n{text}");
    }
}

/// The record in the page's example, as a session would save it: the lines under
/// "For example:", indented by five spaces.
fn example_record(page: &str) -> String {
    let after = page.split("For example:\n").nth(1).unwrap();
    after
        .lines()
        .take_while(|line| line.starts_with("     "))
        .map(|line| &line[5..])
        .collect::<Vec<_>>()
        .join("\n")
}

struct World {
    dir: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        let dir = tempfile::tempdir().unwrap();
        for name in ["data", "claude", "codex", "gemini"] {
            std::fs::create_dir_all(dir.path().join(name)).unwrap();
        }
        World { dir }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The server of a session outside any Brigade, as `memory_mcp.rs` starts it.
    fn mcp(&self) -> Command {
        let mut cmd = isolated_command();
        cmd.arg("--parent-no-config")
            .arg("--data-dir")
            .arg(self.path("data"))
            .arg("--claude-home")
            .arg(self.path("claude"))
            .arg("--codex-home")
            .arg(self.path("codex"))
            .arg("--gemini-home")
            .arg(self.path("gemini"))
            .arg("_mcp")
            .arg("--project-id")
            .arg(PROJECT);
        cmd
    }
}

/// The answers to the tool list and then to each call, in that order.
fn ask(mut cmd: Command, calls: &[(&str, Value)]) -> Vec<Value> {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut requests = vec![
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
    ];
    for (name, arguments) in calls {
        requests.push(json!({"jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":name,"arguments":arguments}}));
    }
    let mut stdin = child.stdin.take().unwrap();
    for request in &requests {
        writeln!(stdin, "{request}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let answers: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["result"].clone())
        .collect();
    assert_eq!(answers.len(), requests.len());
    answers[1..].to_vec()
}

fn save(title: &str, content: &str, tags: &[&str]) -> (&'static str, Value) {
    (
        "memory_save",
        json!({"title": title, "description": title, "content": content, "tags": tags}),
    )
}

fn search(query: Option<&str>, tags: &[&str]) -> (&'static str, Value) {
    let mut arguments = json!({"limit": 50});
    if let Some(query) = query {
        arguments["query"] = json!(query);
    }
    if !tags.is_empty() {
        arguments["tags"] = json!(tags);
    }
    ("memory_search", arguments)
}

/// The titles a search answered with, in its order.
fn titles(result: &Value) -> Vec<String> {
    assert!(
        !result["isError"].as_bool().unwrap_or(false),
        "refused: {result}"
    );
    let text = result["content"][0]["text"].as_str().unwrap();
    let answer: Value = serde_json::from_str(text).unwrap();
    answer["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["title"].as_str().unwrap().to_string())
        .collect()
}

fn tool_names(listed: &Value) -> Vec<String> {
    listed["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn the_page_names_the_tools_the_server_lists() {
    let world = World::new();
    let listed = &ask(world.mcp(), &[])[0];
    let names = tool_names(listed);
    let text = page();
    for tool in ["memory_save", "memory_search", "memory_list", "memory_read"] {
        assert!(names.iter().any(|name| name == tool), "no tool {tool}");
        assert!(text.contains(tool), "the page does not name {tool}");
    }
}

/// What the page fixes, read out of the page itself: the tag, the title and the heading
/// of the record, and the form of the word. A test that kept its own copies stayed green
/// when the page changed one of them, so everything below is built from these.
struct Rules {
    text: String,
}

impl Rules {
    fn new() -> Rules {
        Rules { text: page() }
    }

    /// The page with every run of white space as one space, so that a sentence the
    /// page wraps over two lines is one string.
    fn flat(&self) -> String {
        self.text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// Every `"..."` that follows `before`, in the order they stand.
    fn quoted(&self, before: &str) -> Vec<String> {
        self.text
            .split(before)
            .skip(1)
            .map(|rest| rest.split('"').next().unwrap().to_string())
            .collect()
    }

    /// The record's tag: written in step 2 and in step 4, the same.
    fn tag(&self) -> String {
        let tags = self.quoted("tags [\"");
        assert_eq!(tags.len(), 2, "{tags:?}");
        assert_eq!(tags[0], tags[1]);
        tags[0].clone()
    }

    fn title(&self, source: &str) -> String {
        let forms = self.quoted("title \"");
        assert_eq!(forms.len(), 1, "{forms:?}");
        forms[0].replace("SOURCE", source)
    }

    /// The front of the word that step 2 searches for, and the first line of the record.
    fn heading(&self, source: &str) -> String {
        let forms = self.quoted("query \"");
        assert_eq!(forms.len(), 1, "{forms:?}");
        forms[0].replace("SOURCE", source)
    }

    /// The word of an original, built the way "Words used below" says.
    fn word(&self, source: &str, name: &str) -> String {
        let flat = self.flat();
        let at = flat.find("word [").expect("the page defines the word") + "word ".len();
        let form = flat[at..].split(',').next().unwrap();
        assert!(
            form.starts_with("[SOURCE:") && form.ends_with(']'),
            "{form:?}"
        );
        assert!(flat.contains("each space written as \"-\""));
        form.replace("SOURCE", source)
            .replace("name", name)
            .replace(' ', "-")
    }
}

#[test]
fn the_tag_the_title_the_heading_and_the_word_are_written_the_same_wherever_the_page_says_them() {
    let rules = Rules::new();
    assert_eq!(rules.tag(), "memory-import");
    assert_eq!(rules.title("claude-code"), "Import record: claude-code");
    // The record's heading is the front of the word, and both are what the page's
    // own example shows.
    let record = example_record(&rules.text);
    assert!(
        record.starts_with(&format!("{}\n", rules.heading("claude-code"))),
        "{record:?}"
    );
    assert!(
        rules
            .word("claude-code", "banto-project.md")
            .starts_with(&rules.heading("claude-code"))
    );
    assert!(
        rules
            .flat()
            .contains("for example [claude-code:banto-project.md]")
    );
    assert_eq!(
        rules.word("claude-code", "banto-project.md"),
        "[claude-code:banto-project.md]"
    );
    assert_eq!(
        rules.word("folder-my notes", "a b.md"),
        "[folder-my-notes:a-b.md]"
    );
    assert_eq!(rules.word("folder-x", "a/x.md"), "[folder-x:a/x.md]");
}

/// The sentences that carry what a session does, each pinned by its words: a rewording
/// that changes what the session is told fails here, and a harmless one is a one-line
/// edit of this list.
#[test]
fn the_behaviours_a_session_must_have_are_carried_by_these_sentences() {
    let flat = Rules::new().flat();
    let order = |first: &str, then: &str| {
        let at = |text: &str| flat.find(text).unwrap_or_else(|| panic!("lacks {text:?}"));
        assert!(at(first) < at(then), "{first:?} must come before {then:?}");
    };
    // The record is saved after the OK and before the first memory.
    order(
        "Save nothing before the OK. Then, before the first memory, save the record with memory_save",
        "5. Move a few at a time",
    );
    order("4. One OK, then the record", "c. For keep and split");
    // A memory that has the word is skipped without being read.
    order(
        "memory_search its own whole word, never only the front \"[SOURCE:\"",
        "If a memory has it, it is done: skip it without reading its body",
    );
    order(
        "If a memory has it, it is done: skip it without reading its body",
        "b. Otherwise read its body",
    );
    // A merge does not go through c, and c is for keep and split only.
    for sentence in [
        "c. For keep and split (a merge skips c): memory_save one memory per subject",
        "d. For a merge (it skips c): memory_search the kept original's word",
    ] {
        assert!(flat.contains(sentence), "lacks {sentence:?}");
    }
    // The rest of what a session that starts again, or meets a limit, needs.
    for sentence in [
        // A merge joins only what is marked alike, and only into a memory that exists.
        "into another original marked keep (not split, drop or have) and marked local_only alike",
        "treat this one as keep, as in c, and change its line in the record to keep",
        // A second run adds to the record and does not make another.
        "save it again with its id and revision and all its lines, old and new; never make a second one",
        // A folder's names are paths, so two files of one name do not meet.
        "its path below the folder with \"/\", for example a/x.md",
        // All of the record is done, and all of the list is read.
        "go on until every line of the record is done",
        "following next_cursor to the end",
        // Shortening must not turn a rule or a fact into another one.
        "A body that fits may be copied as it is. When you shorten one, keep each rule with its conditions and reason, whether a fact was measured or only reported, the numbers, and what is still open",
        // local_only is what must not leave the machine, not what is about it.
        "Mark as local_only each one that must not leave this machine, and no other: being about this machine or about the user is not a reason by itself",
        // Two versions of the record are not guessed between.
        "If a hit has the tag sync-conflict, the record has a second version: stop and ask the user",
        // A save too large is split.
        "If a save is refused as too large (it can be below 24,000 bytes), split it into more memories",
        // A search for the front alone is cut at 50 hits without saying so, so each
        // original is looked up by its own word.
        "that returns at most 50 hits and does not say that it left some out",
        // A folder whose record exists is asked about, in these words.
        "ask whether it is the same folder as last time: if it is, go on with that record; if not, ask for another name to use",
        // What the user is told that they did not see coming.
        "name each \"drop, after reading\" and why",
    ] {
        assert!(flat.contains(sentence), "lacks {sentence:?}");
    }
}

fn answer(result: &Value) -> Value {
    assert!(
        !result["isError"].as_bool().unwrap_or(false),
        "refused: {result}"
    );
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

/// Facts about the server that the page's sentences rest on.
#[test]
fn what_the_page_rests_on_holds_for_the_real_server() {
    let world = World::new();
    // memory_list is paged, so a session that reads one page misses memories.
    let saves: Vec<_> = (0..=LIST_DEFAULT_LIMIT)
        .map(|n| save(&format!("Memory {n}"), "text", &[]))
        .collect();
    ask(world.mcp(), &saves);
    let listed = &ask(world.mcp(), &[("memory_list", json!({}))])[1];
    let listed = answer(listed);
    assert_eq!(
        listed["items"].as_array().unwrap().len(),
        LIST_DEFAULT_LIMIT
    );
    assert!(listed["next_cursor"].is_string(), "{listed}");

    // memory_search returns SEARCH_DEFAULT_LIMIT hits unless asked for more, at most
    // SEARCH_MAX_LIMIT, and says nothing when more matched: a search for the front of the
    // words alone cannot be compared with the record.
    let (_, call) = search(Some("text"), &[]);
    let mut by_default = call.clone();
    by_default.as_object_mut().unwrap().remove("limit");
    let found = ask(
        world.mcp(),
        &[
            ("memory_search", by_default),
            ("memory_search", call.clone()),
        ],
    );
    let (default, most) = (answer(&found[1]), answer(&found[2]));
    assert_eq!(
        default["items"].as_array().unwrap().len(),
        SEARCH_DEFAULT_LIMIT
    );
    assert_eq!(most["items"].as_array().unwrap().len(), SEARCH_MAX_LIMIT);
    for reply in [&default, &most] {
        assert!(reply["next_cursor"].is_null(), "{reply}");
        assert!(reply["truncated"].as_bool() != Some(true), "{reply}");
    }

    // An update that leaves local_only out keeps what the memory had, which is why a
    // merge is allowed only between originals marked alike.
    let world = World::new();
    let marked = ask(
        world.mcp(),
        &[(
            "memory_save",
            json!({"title": "T", "description": "d", "content": "one", "tags": [],
                   "local_only": true}),
        )],
    );
    let saved = answer(&marked[1]);
    let updated = ask(
        world.mcp(),
        &[(
            "memory_save",
            json!({"title": "T", "description": "d", "content": "one two", "tags": [],
                   "id": saved["id"], "expected_revision": saved["revision"]}),
        )],
    );
    let again = answer(&updated[1]);
    let read = ask(
        world.mcp(),
        &[("memory_read", json!({"ids": [again["id"]]}))],
    );
    assert_eq!(answer(&read[1])["items"][0]["local_only"], json!(true));

    // A save can be refused as too large, though it is under the limit of content: what
    // is read back is escaped, and has to fit one result.
    let quotes = "\"".repeat(MAX_CONTENT_BYTES - 1000);
    let refused = ask(world.mcp(), &[save("Quotes", &quotes, &[])]);
    assert_eq!(refused[1]["isError"], json!(true), "{}", refused[1]);
    assert!(
        refused[1]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("too large"),
        "{}",
        refused[1]
    );
}

/// Two originals whose names share a prefix (one with an extension, one without),
/// a memory that only mentions an original, a merged memory and records. The word
/// finds the one memory it names, and the record is found by its tag.
#[test]
fn an_origin_word_finds_its_one_memory_and_a_record_is_found_by_its_tag() {
    let rules = Rules::new();
    let word = |name: &str| rules.word("claude-code", name);
    let tag = rules.tag();
    let tag = tag.as_str();
    let title = rules.title("claude-code");

    let world = World::new();
    let record = example_record(&rules.text);
    let results = ask(
        world.mcp(),
        &[
            save(
                "With extension",
                &format!("Facts.\n\n{}", word("banto-project.md")),
                &[],
            ),
            save(
                "Without extension",
                &format!("Other facts.\n\n{}", word("banto-project")),
                &[],
            ),
            save(
                "Mentions",
                "Replaces what banto-project.md said in claude-code, and banto-project too.",
                &[],
            ),
            save(
                "Merged",
                &format!("Both.\n\n{} {}", word("a.md"), word("b.md")),
                &[],
            ),
            save(&title, &record, &[tag]),
            search(Some(&word("banto-project.md")), &[]),
            search(Some(&word("banto-project")), &[]),
            search(Some(&word("a.md")), &[]),
            search(Some(&word("b.md")), &[]),
            search(Some("banto-project"), &[]),
            search(None, &[tag]),
        ],
    );
    let [
        _,
        _,
        _,
        _,
        _,
        with,
        without,
        merged_a,
        merged_b,
        bare,
        recorded,
    ] = &results[1..]
    else {
        panic!("{results:?}");
    };
    assert_eq!(titles(with), ["With extension"]);
    assert_eq!(titles(without), ["Without extension"]);
    assert_eq!(titles(merged_a), ["Merged"]);
    assert_eq!(titles(merged_b), ["Merged"]);
    // Without the brackets the same name finds the mention, the other original and the
    // record, which is why the word has them.
    assert!(titles(bare).len() >= 4, "{bare}");
    assert_eq!(titles(recorded), [title.as_str()]);

    // The record holds what a session that resumes needs, and still no word: a split's
    // parts, local_only and the verdict of a drop. A search for the word of each original
    // on its lines finds no record.
    assert!(
        record.contains("split 3: ") && record.contains(", local_only"),
        "{record:?}"
    );
    assert!(rules.text.contains("drop, after reading"));
    let names: Vec<&str> = record
        .lines()
        .skip(1)
        .map(|line| line.split(": ").next().unwrap())
        .collect();
    assert!(names.len() >= 5, "{names:?}");
    let word_searches: Vec<(&str, Value)> = names
        .iter()
        .map(|name| search(Some(&word(name)), &[]))
        .collect();
    for hit in &ask(world.mcp(), &word_searches)[1..] {
        assert!(
            !titles(hit).iter().any(|t| t.starts_with("Import record")),
            "{hit}"
        );
    }

    // Two files of one name in different folders have two words, and a folder whose name
    // is the front of another's has its own record.
    let folder = |name: &str| rules.word("folder-x", name);
    let record_of = |source: &str| format!("{}\na.md: keep", rules.heading(source));
    let results = ask(
        world.mcp(),
        &[
            save("First x", &format!("x\n\n{}", folder("a/x.md")), &[]),
            save("Second x", &format!("x\n\n{}", folder("b/x.md")), &[]),
            save(
                &rules.title("folder-notes"),
                &record_of("folder-notes"),
                &[tag],
            ),
            save(
                &rules.title("folder-notes-2"),
                &record_of("folder-notes-2"),
                &[tag],
            ),
            search(Some(&folder("a/x.md")), &[]),
            search(Some(&folder("b/x.md")), &[]),
            search(None, &[tag]),
            search(Some(&rules.heading("folder-notes")), &[tag]),
            search(Some(&rules.heading("claude-code")), &[tag]),
            search(Some(&rules.heading("folder-notes")), &[]),
        ],
    );
    let [
        _,
        _,
        _,
        _,
        first,
        second,
        all,
        folder_notes,
        claude,
        untagged,
    ] = &results[1..]
    else {
        panic!("{results:?}");
    };
    assert_eq!(titles(first), ["First x"]);
    assert_eq!(titles(second), ["Second x"]);
    assert_eq!(titles(all).len(), 3);
    assert_eq!(titles(folder_notes), [rules.title("folder-notes")]);
    assert_eq!(titles(claude), [title]);
    assert_eq!(titles(untagged), [rules.title("folder-notes")]);
}
