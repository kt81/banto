use super::*;

const AT: &str = "2026-12-22T10:00:00.000Z";

fn memory(id: &str, updated_at: &str, body: &str) -> Memory {
    Memory {
        front: FrontMatter {
            id: id.to_string(),
            title: format!("title of {id}"),
            description: "description".to_string(),
            created_at: AT.to_string(),
            updated_at: updated_at.to_string(),
            tags: Vec::new(),
            local_only: false,
        },
        body: body.to_string(),
        revision: compute_revision(id.as_bytes()),
    }
}

fn json_len(answer: &impl Serialize) -> usize {
    serde_json::to_string(answer).unwrap().len()
}

fn ids<'a>(items: impl IntoIterator<Item = &'a MemorySummary>) -> Vec<&'a str> {
    items.into_iter().map(|item| item.id.as_str()).collect()
}

fn list_ids(memories: &[Memory], cursor: Option<String>, limit: i64) -> ListResponse {
    let request = ListRequest {
        cursor,
        limit: Some(limit),
    };
    list(memories, 0, &request).unwrap()
}

#[test]
fn lists_newest_first_by_instant_across_pages() {
    let memories = [
        memory("whole", "2026-12-22T10:00:00Z", ""),
        memory("half", "2026-12-22T10:00:00.500Z", ""),
        memory("offset", "2026-12-22T18:00:00+09:00", ""),
        memory("garbled", "yesterday", ""),
        memory("zz-garbled", "", ""),
        memory("tie-a", AT, ""),
        memory("tie-b", AT, ""),
    ];
    let order = [
        "half",
        "whole",
        "tie-b",
        "tie-a",
        "offset",
        "zz-garbled",
        "garbled",
    ];
    let all = list_ids(&memories, None, 200);
    assert_eq!(ids(&all.items), order);
    assert_eq!(all.next_cursor, None);

    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = list_ids(&memories, cursor, 1);
        seen.extend(page.items.iter().map(|item| item.id.clone()));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen, order);
}

#[test]
fn a_cursor_outlives_the_memory_it_was_made_from() {
    let mut memories = vec![
        memory("a", "2026-12-22T10:00:03Z", ""),
        memory("b", "2026-12-22T10:00:02Z", ""),
        memory("c", "2026-12-22T10:00:01Z", ""),
    ];
    let cursor = list_ids(&memories, None, 1).next_cursor;
    memories.remove(0);
    assert_eq!(ids(&list_ids(&memories, cursor, 10).items), ["b", "c"]);
}

#[test]
fn limits_are_refused_below_one_and_clamped_above_the_most() {
    let memories: Vec<Memory> = (0..210)
        .map(|n| memory(&format!("m{n:03}"), AT, ""))
        .collect();
    assert_eq!(
        list(&memories, 0, &ListRequest::default())
            .unwrap()
            .items
            .len(),
        50
    );
    for bad in [0, -1] {
        let request = ListRequest {
            limit: Some(bad),
            ..ListRequest::default()
        };
        assert!(list(&memories, 0, &request).is_err());
        let request = SearchRequest {
            query: Some("x".to_string()),
            limit: Some(bad),
            ..SearchRequest::default()
        };
        assert!(search(&memories, 0, &request).is_err());
    }
    assert_eq!(limit_of(Some(i64::MAX), 50, 200).unwrap(), 200);
    let request = ListRequest {
        cursor: Some("12|../x".to_string()),
        limit: None,
    };
    assert!(list(&memories, 0, &request).is_err());
}

#[test]
fn a_list_stays_within_the_budget_and_pages_on() {
    let memories: Vec<Memory> = (0..200)
        .map(|n| {
            let mut memory = memory(&format!("m{n:03}"), AT, "");
            // Hand-written far past what a save allows, and costly to escape.
            memory.front.description = "\u{1}".repeat(100_000);
            memory.front.updated_at = "x".repeat(100_000);
            memory
        })
        .collect();
    let mut seen = 0;
    let mut cursor = None;
    loop {
        let page = list_ids(&memories, cursor, 200);
        assert!(json_len(&page) <= TOOL_RESULT_BUDGET);
        assert!(!page.items.is_empty());
        seen += page.items.len();
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen, 200);
}

#[test]
fn says_how_many_files_were_skipped_only_when_some_were() {
    let none = list(&[], 0, &ListRequest::default()).unwrap();
    assert_eq!(serde_json::to_string(&none).unwrap(), r#"{"items":[]}"#);
    let some = list(&[], 2, &ListRequest::default()).unwrap();
    assert_eq!(
        serde_json::to_string(&some).unwrap(),
        r#"{"items":[],"skipped_corrupt":2}"#
    );
}

fn find(memories: &[Memory], query: &str, tags: &[&str]) -> SearchResponse {
    let request = SearchRequest {
        query: Some(query.to_string()),
        tags: Some(tags.iter().map(|tag| tag.to_string()).collect()),
        limit: None,
    };
    search(memories, 0, &request).unwrap()
}

fn hit_ids(answer: &SearchResponse) -> Vec<&str> {
    ids(answer.items.iter().map(|hit| &hit.memory))
}

#[test]
fn search_wants_something_to_search_for() {
    for request in [
        SearchRequest::default(),
        SearchRequest {
            query: Some(" \u{3000} ".to_string()),
            tags: Some(vec![" ".to_string()]),
            limit: None,
        },
    ] {
        assert!(search(&[], 0, &request).is_err());
    }
}

#[test]
fn every_word_and_every_tag_must_match() {
    let mut tagged = memory("tagged", AT, "Retry the BUILD. ビルドは release で");
    tagged.front.tags = vec!["CI".to_string(), "cargo".to_string()];
    let memories = [tagged, memory("other", AT, "build only")];
    assert_eq!(hit_ids(&find(&memories, "build retry", &[])), ["tagged"]);
    assert_eq!(
        hit_ids(&find(&memories, "ビルド\u{3000}release", &[])),
        ["tagged"]
    );
    assert_eq!(hit_ids(&find(&memories, "", &["ci", "CARGO"])), ["tagged"]);
    assert_eq!(hit_ids(&find(&memories, "build", &["ci"])), ["tagged"]);
    // A tag is the whole tag, not part of one.
    assert!(find(&memories, "", &["carg"]).items.is_empty());
    assert!(find(&memories, "build", &["ci", "none"]).items.is_empty());
    assert!(find(&memories, "build absent", &[]).items.is_empty());
}

#[test]
fn search_ranks_title_over_description_over_content() {
    let mut in_title = memory("in-title", "2026-01-01T00:00:00Z", "");
    in_title.front.title = "relay".to_string();
    let mut in_tags = memory("in-tags", "2026-01-02T00:00:00Z", "");
    in_tags.front.tags = vec!["Relay".to_string()];
    let mut in_description = memory("in-description", "2026-01-03T00:00:00Z", "");
    in_description.front.description = "the relay".to_string();
    let in_content = memory("in-content", "2026-01-04T00:00:00Z", "a relay");
    let memories = [in_content, in_description, in_title, in_tags];
    assert_eq!(
        hit_ids(&find(&memories, "relay", &[])),
        ["in-tags", "in-title", "in-description", "in-content"]
    );
}

#[test]
fn the_whole_phrase_outranks_the_words_apart() {
    let memories = [
        memory("apart", "2026-02-01T00:00:00Z", "lock the file"),
        memory("together", "2026-01-01T00:00:00Z", "a file lock"),
    ];
    assert_eq!(
        hit_ids(&find(&memories, "File Lock", &[])),
        ["together", "apart"]
    );
}

#[test]
fn words_that_are_never_side_by_side_still_match() {
    let memories = [
        memory("apart-new", "2026-02-01T00:00:00Z", "lock the file"),
        memory("apart-old", "2026-01-01T00:00:00Z", "file, then lock"),
    ];
    assert_eq!(
        hit_ids(&find(&memories, "file lock", &[])),
        ["apart-new", "apart-old"]
    );
}

#[test]
fn no_number_of_words_in_a_lesser_field_outweighs_a_better_one() {
    let words: Vec<String> = (0..120).map(|n| format!("w{n:03}x")).collect();
    let all = words.join(" ");
    let rest = words[1..].join(" ");

    let mut one_in_title = memory("one-in-title", "2026-01-01T00:00:00Z", &rest);
    one_in_title.front.title = words[0].clone();
    let mut one_in_tags = memory("one-in-tags", "2026-01-02T00:00:00Z", &rest);
    one_in_tags.front.tags = vec![words[0].clone()];
    let mut all_in_description = memory("all-in-description", "2026-01-03T00:00:00Z", "");
    all_in_description.front.description = all.clone();
    let mut one_in_description = memory("one-in-description", "2026-01-04T00:00:00Z", &rest);
    one_in_description.front.description = words[0].clone();
    let all_in_body = memory("all-in-body", "2026-01-05T00:00:00Z", &all);

    let memories = [
        all_in_body,
        one_in_description,
        all_in_description,
        one_in_title,
        one_in_tags,
    ];
    // The whole phrase, which two of the lesser ones hold, counts for less than
    // any word found better.
    assert_eq!(
        hit_ids(&find(&memories, &all, &[])),
        [
            "one-in-tags",
            "one-in-title",
            "all-in-description",
            "one-in-description",
            "all-in-body"
        ]
    );
}

#[test]
fn a_snippet_surrounds_the_match_on_one_line() {
    let body = format!("{}\nneedle\n{}", "あ".repeat(100), "い".repeat(400));
    let found = find(&[memory("m", AT, &body)], "needle", &[]);
    let snippet = &found.items[0].snippet;
    assert!(
        snippet.starts_with('…') && snippet.ends_with('…'),
        "{snippet}"
    );
    assert!(snippet.contains(" needle "), "{snippet}");
    assert_eq!(snippet.chars().count(), SNIPPET_CHARS + 2);
    let short = find(&[memory("m", AT, "short")], "short", &[]);
    assert_eq!(short.items[0].snippet, "short");
}

#[test]
fn a_search_too_large_for_one_result_says_so() {
    let memories: Vec<Memory> = (0..50)
        .map(|n| {
            let mut memory = memory(&format!("m{n:02}"), AT, &"\"".repeat(1_000));
            memory.front.description = "説".repeat(500);
            memory
        })
        .collect();
    let request = SearchRequest {
        query: Some("title".to_string()),
        limit: Some(50),
        ..SearchRequest::default()
    };
    let found = search(&memories, 3, &request).unwrap();
    assert!(found.truncated);
    assert!(!found.items.is_empty() && found.items.len() < 50);
    assert!(json_len(&found) <= TOOL_RESULT_BUDGET);
}

fn read_of(entries: Vec<(&str, Loaded)>) -> ReadResponse {
    read(
        entries
            .into_iter()
            .map(|(id, loaded)| (id.to_string(), loaded))
            .collect(),
    )
}

fn found(id: &str, body: &str) -> Loaded {
    Loaded::Found(memory(id, AT, body))
}

#[test]
fn read_asks_for_1_to_50_ids_each_once() {
    let request = |ids: &[&str]| ReadRequest {
        ids: ids.iter().map(|id| id.to_string()).collect(),
    };
    assert!(request(&[]).ids().is_err());
    assert!(request(&["a"; 51]).ids().is_err());
    assert!(request(&["a", "../b"]).ids().is_err());
    assert_eq!(request(&["b", "a", "b"]).ids().unwrap(), ["b", "a"]);
}

#[test]
fn read_sorts_the_ids_into_found_missing_and_corrupt() {
    let answer = read_of(vec![
        ("gone", Loaded::Missing),
        ("a", found("a", "body")),
        ("bad", Loaded::Corrupt),
    ]);
    assert_eq!(answer.items[0].content, "body");
    assert_eq!(answer.items[0].warning, None);
    assert_eq!(answer.missing, ["gone"]);
    assert_eq!(answer.corrupt, ["bad"]);
    assert!(answer.unread_ids.is_empty());
}

#[test]
fn read_stops_at_the_budget_and_names_what_is_left() {
    let body = "a".repeat(20_000);
    let answer = read_of(vec![
        ("a", found("a", &body)),
        ("b", found("b", &body)),
        ("c", found("c", "small")),
        ("d", Loaded::Missing),
    ]);
    assert_eq!(answer.items.len(), 1);
    assert_eq!(answer.items[0].content, body);
    assert_eq!(answer.unread_ids, ["b", "c", "d"]);
    assert!(answer.missing.is_empty());
    assert!(json_len(&answer) <= TOOL_RESULT_BUDGET);
}

#[test]
fn a_file_too_large_on_its_own_is_cut_at_a_character() {
    for body in ["あ".repeat(20_000), "\u{1}\"\\\n".repeat(10_000)] {
        let answer = read_of(vec![
            ("big", found("big", &body)),
            ("next", found("next", "n")),
        ]);
        let item = &answer.items[0];
        assert!(item.content_truncated);
        assert!(item.warning.as_deref().unwrap().contains("memory_save"));
        assert!(body.starts_with(&item.content) && !item.content.is_empty());
        let size = json_len(&answer);
        assert!(
            size <= TOOL_RESULT_BUDGET && size > TOOL_RESULT_BUDGET - 100,
            "{size}"
        );
    }
}

#[test]
fn oversized_hand_written_fields_are_cut_and_said_to_be() {
    let mut huge = memory("h", AT, "body");
    huge.front.title = "t".repeat(100_000);
    let answer = read_of(vec![("h", Loaded::Found(huge))]);
    assert_eq!(answer.items[0].title.len(), MAX_TITLE_CHARS);
    assert_eq!(answer.items[0].content, "body");
    assert!(answer.items[0].warning.is_some());
}

#[test]
fn a_creation_time_too_long_to_show_is_said_to_be_cut() {
    let mut old = memory("h", AT, "body");
    old.front.created_at = "c".repeat(MAX_SHOWN_TIMESTAMP_CHARS + 1);
    let answer = read_of(vec![("h", Loaded::Found(old))]);
    assert_eq!(answer.items[0].created_at.len(), MAX_SHOWN_TIMESTAMP_CHARS);
    assert_eq!(answer.items[0].warning.as_deref(), Some(CUT_WARNING));
    assert!(!answer.items[0].content_truncated);
}

fn save_request(update: Option<(&str, &str)>) -> SaveRequest {
    SaveRequest {
        id: update.map(|(id, _)| id.to_string()),
        expected_revision: update.map(|(_, revision)| revision.to_string()),
        title: " Title ".to_string(),
        description: "Description".to_string(),
        content: "Content".to_string(),
        tags: None,
        local_only: None,
    }
}

#[test]
fn a_save_is_new_or_names_both_id_and_revision() {
    assert!(save_request(None).validate().unwrap().update.is_none());
    for half in [
        SaveRequest {
            id: Some("a".to_string()),
            ..save_request(None)
        },
        SaveRequest {
            expected_revision: Some("r".to_string()),
            ..save_request(None)
        },
        save_request(Some(("../a", "r"))),
    ] {
        assert!(half.validate().is_err());
    }
}

#[test]
fn creates_then_updates_keeping_what_was_not_given() {
    let mut first = save_request(None);
    first.tags = Some(vec!["a".to_string()]);
    first.local_only = Some(true);
    let created = first.validate().unwrap().plan(None, "new1", 0).unwrap();
    let stored = parse_memory("new1", created.file_text.as_bytes()).unwrap();
    assert_eq!(stored.front.title, "Title");
    assert_eq!(stored.body, "Content");
    assert_eq!(stored.revision, created.answer.revision);
    assert_eq!(created.answer.updated_at, "1970-01-01T00:00:00.000Z");

    let update = save_request(Some(("new1", &created.answer.revision)));
    let updated = update
        .validate()
        .unwrap()
        .plan(Some(created.file_text.as_bytes()), "unused", 1_000)
        .unwrap();
    let after = parse_memory("new1", updated.file_text.as_bytes()).unwrap();
    assert_eq!(updated.answer.id, "new1");
    assert_eq!(after.front.created_at, "1970-01-01T00:00:00.000Z");
    assert_eq!(after.front.updated_at, "1970-01-01T00:00:01.000Z");
    assert_eq!(after.front.tags, ["a"]);
    assert!(after.front.local_only);

    let mut clear = save_request(Some(("new1", &updated.answer.revision)));
    clear.tags = Some(Vec::new());
    clear.local_only = Some(false);
    let cleared = clear
        .validate()
        .unwrap()
        .plan(Some(updated.file_text.as_bytes()), "unused", 2_000)
        .unwrap();
    let after = parse_memory("new1", cleared.file_text.as_bytes()).unwrap();
    assert!(after.front.tags.is_empty() && !after.front.local_only);
}

#[test]
fn a_change_is_refused_unless_the_file_is_what_was_read() {
    let text = save_request(None)
        .validate()
        .unwrap()
        .plan(None, "m", 0)
        .unwrap()
        .file_text;
    let current = compute_revision(text.as_bytes());
    let save = |existing: Option<&[u8]>, revision: &str| {
        save_request(Some(("m", revision)))
            .validate()
            .unwrap()
            .plan(existing, "unused", 1)
            .map(|_| ())
    };
    let forget = |existing: Option<&[u8]>, revision: &str| {
        ForgetRequest {
            id: "m".to_string(),
            expected_revision: revision.to_string(),
        }
        .check(existing)
    };
    let stale = Err(MemoryError::RevisionMismatch {
        current_revision: Some(current.clone()),
    });
    assert_eq!(save(Some(text.as_bytes()), "old"), stale);
    assert_eq!(forget(Some(text.as_bytes()), "old"), stale);
    assert_eq!(forget(Some(text.as_bytes()), &current), Ok(()));
    assert_eq!(
        save(None, &current),
        Err(MemoryError::RevisionMismatch {
            current_revision: None
        })
    );
    assert_eq!(
        forget(None, &current),
        Err(MemoryError::NotFound {
            id: "m".to_string()
        })
    );
    let corrupt = Err(MemoryError::CorruptExisting {
        id: "m".to_string(),
    });
    assert_eq!(save(Some(b"notes"), &current), corrupt);
    assert_eq!(forget(Some(b"notes"), &current), corrupt);
}

#[test]
fn refuses_to_save_what_could_not_be_read_back_whole() {
    let mut request = save_request(None);
    request.content = "\"".repeat(17_000);
    let refused = request.validate().unwrap().plan(None, "m", 0);
    assert!(
        matches!(refused, Err(MemoryError::InvalidInput(_))),
        "{refused:?}"
    );

    let mut request = save_request(None);
    request.content = "あ".repeat(8_000);
    let saved = request.validate().unwrap().plan(None, "m", 0).unwrap();
    let stored = parse_memory("m", saved.file_text.as_bytes()).unwrap();
    let answer = read_of(vec![("m", Loaded::Found(stored))]);
    assert!(!answer.items[0].content_truncated);
}

#[test]
fn what_was_saved_reads_whole_beside_as_many_other_ids_as_may_be_asked() {
    // The largest content, in steps of one quote, that a save accepts.
    let saved = (1..=16_000)
        .rev()
        .find_map(|quotes| {
            let mut request = save_request(None);
            request.content = "\"".repeat(quotes);
            request.validate().unwrap().plan(None, "m", 0).ok()
        })
        .unwrap();
    let stored = parse_memory("m", saved.file_text.as_bytes()).unwrap();
    let body = stored.body.clone();
    let mut entries = vec![("m".to_string(), Loaded::Found(stored))];
    entries.extend((1..READ_MAX_IDS).map(|n| (format!("{n:0>64}"), Loaded::Missing)));
    let answer = read(entries);
    assert!(!answer.items[0].content_truncated);
    assert_eq!(answer.items[0].content, body);
    assert_eq!(
        answer.unread_ids.len() + answer.missing.len(),
        READ_MAX_IDS - 1
    );
    assert!(json_len(&answer) <= TOOL_RESULT_BUDGET);
}

#[test]
fn tags_a_hand_edit_made_unsaveable_are_not_written_back() {
    let edited = "+++\nid = \"m\"\ntitle = \"T\"\ndescription = \"D\"\n\
                  created_at = \"c\"\nupdated_at = \"u\"\ntags = [\" \"]\n+++\nbody";
    let revision = compute_revision(edited.as_bytes());
    let request = save_request(Some(("m", &revision)));
    let plan = |request: SaveRequest| {
        request
            .validate()
            .unwrap()
            .plan(Some(edited.as_bytes()), "unused", 0)
    };
    match plan(request.clone()) {
        Err(MemoryError::InvalidInput(message)) => {
            assert!(message.contains("give tags"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    let replaced = SaveRequest {
        tags: Some(vec!["new".to_string()]),
        ..request
    };
    let saved = plan(replaced).unwrap();
    let after = parse_memory("m", saved.file_text.as_bytes()).unwrap();
    assert_eq!(after.front.tags, ["new"]);
}

#[test]
fn a_cursor_keeps_its_place_among_instants_finer_than_nanoseconds() {
    let memories = [
        memory("a-latest", "2026-01-01T00:00:00.1234567892Z", ""),
        memory("z-middle", "2026-01-01T00:00:00.1234567891Z", ""),
        memory("m-earliest", "2026-01-01T00:00:00.123456789Z", ""),
    ];
    let order = ["a-latest", "z-middle", "m-earliest"];
    let mut seen = Vec::new();
    let mut cursor = None;
    loop {
        let page = list_ids(&memories, cursor, 1);
        seen.extend(page.items.iter().map(|item| item.id.clone()));
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(seen, order);
}

/// The schemas say `additionalProperties: false`; a misspelled argument is told
/// to the caller instead of being dropped, which for `memory_save` would save
/// something other than what was asked.
#[test]
fn an_argument_no_tool_takes_is_refused() {
    fn refused<T: serde::de::DeserializeOwned>(arguments: serde_json::Value) -> bool {
        serde_json::from_value::<T>(arguments)
            .err()
            .is_some_and(|error| error.to_string().contains("unknown field `extra`"))
    }
    assert!(refused::<ListRequest>(serde_json::json!({"extra": 1})));
    assert!(refused::<SearchRequest>(
        serde_json::json!({"query": "a", "extra": 1})
    ));
    assert!(refused::<ReadRequest>(
        serde_json::json!({"ids": [], "extra": 1})
    ));
    assert!(refused::<SaveRequest>(serde_json::json!({
        "title": "t", "description": "d", "content": "c", "extra": 1
    })));
    assert!(refused::<ForgetRequest>(
        serde_json::json!({"id": "a", "extra": 1})
    ));
}

#[test]
fn list_all_is_the_order_of_memory_list_with_none_of_its_limits() {
    let instant = |n: usize| format!("2026-01-{:02}T{:02}:00:00Z", n % 28 + 1, n / 28);
    let memories: Vec<Memory> = (0..LIST_MAX_LIMIT + 60)
        .map(|n| {
            let mut memory = memory(&format!("m{n:03}"), &instant(n), "");
            memory.front.description = "説".repeat(MAX_DESCRIPTION_CHARS);
            memory
        })
        .collect();
    let all = list_all(&memories);
    assert_eq!(all.len(), memories.len());
    // More than one `memory_list` result may hold, and more than it may ask for.
    assert!(json_len(&all) > TOOL_RESULT_BUDGET);

    let mut paged = Vec::new();
    let mut cursor = None;
    loop {
        let page = list_ids(&memories, cursor, LIST_MAX_LIMIT as i64);
        paged.extend(page.items);
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(ids(&all), ids(&paged));
}

#[test]
fn search_all_finds_and_orders_as_memory_search_with_none_of_its_limits() {
    let mut memories: Vec<Memory> = (0..SEARCH_MAX_LIMIT + 30)
        .map(|n| {
            let mut memory = memory(
                &format!("body{n:03}"),
                &format!("2026-02-{:02}T10:00:00Z", n % 28 + 1),
                &format!("{} relay", "x".repeat(300)),
            );
            memory.front.description = "説".repeat(MAX_DESCRIPTION_CHARS);
            memory
        })
        .collect();
    let mut in_title = memory("in-title", "2026-01-01T00:00:00Z", "");
    in_title.front.title = "relay".to_string();
    memories.push(in_title);

    let all = search_all(&memories, "  RELAY ").unwrap();
    assert_eq!(all.len(), memories.len());
    assert_eq!(all[0].memory.id, "in-title");
    assert!(json_len(&all) > TOOL_RESULT_BUDGET);

    // What `memory_search` answers is the front of the same order.
    let asked = find(&memories, "relay", &[]);
    assert!(!asked.items.is_empty() && asked.truncated);
    let front: Vec<&SearchHit> = all.iter().take(asked.items.len()).collect();
    assert_eq!(front, asked.items.iter().collect::<Vec<_>>());
}

#[test]
fn search_all_wants_a_word_to_search_for() {
    for query in ["", "   ", "\u{3000}"] {
        assert!(search_all(&[], query).is_err(), "{query:?}");
    }
    let memories = [memory("a", AT, "relay")];
    assert!(search_all(&memories, "absent").unwrap().is_empty());
}
