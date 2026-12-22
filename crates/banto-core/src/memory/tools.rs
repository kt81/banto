//! The five `memory_*` tools: what a request may ask and what is answered.
//! An answer is the JSON text of one tool result, and it is kept within
//! [`TOOL_RESULT_BUDGET`] by choosing what goes in, never by cutting the JSON.
//! The caller reads the files and hands them over.

use serde::{Deserialize, Serialize};

use super::MemoryError;
use super::id::{MAX_ID_LEN, compute_revision, validate_id};
use super::note::{
    FrontMatter, MAX_DESCRIPTION_CHARS, MAX_TAG_CHARS, MAX_TAGS, MAX_TITLE_CHARS, Memory,
    format_memory, parse_memory, validate_content, validate_line, validate_tags,
};
use super::time::{format_utc_millis, parse_rfc3339_utc};

/// Bytes of UTF-8 in one tool result.
pub const TOOL_RESULT_BUDGET: usize = 32_000;
pub const LIST_DEFAULT_LIMIT: usize = 50;
pub const LIST_MAX_LIMIT: usize = 200;
pub const SEARCH_DEFAULT_LIMIT: usize = 20;
pub const SEARCH_MAX_LIMIT: usize = 50;
pub const READ_MAX_IDS: usize = 50;

/// Longer than any RFC 3339 timestamp; only a hand-written value reaches it.
const MAX_SHOWN_TIMESTAMP_CHARS: usize = 64;
const SNIPPET_CHARS: usize = 200;
const SNIPPET_LEAD_BYTES: usize = 60;

const CUT_WARNING: &str = "Parts of this memory were cut to fit the result. Read this id alone; \
    if it is still cut, do not pass what you see to memory_save, which would lose the rest.";

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListRequest {
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchRequest {
    pub query: Option<String>,
    pub tags: Option<Vec<String>>,
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadRequest {
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SaveRequest {
    pub id: Option<String>,
    pub expected_revision: Option<String>,
    pub title: String,
    pub description: String,
    pub content: String,
    pub tags: Option<Vec<String>>,
    pub local_only: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ForgetRequest {
    pub id: String,
    pub expected_revision: String,
}

/// One memory without its content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MemorySummary {
    pub id: String,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub updated_at: String,
    pub revision: String,
    pub local_only: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ListResponse {
    pub items: Vec<MemorySummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Files in the directory that are not memories.
    #[serde(skip_serializing_if = "is_zero")]
    pub skipped_corrupt: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    #[serde(flatten)]
    pub memory: MemorySummary,
    pub snippet: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchResponse {
    pub items: Vec<SearchHit>,
    /// Hits within the limit were left out for size.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    #[serde(skip_serializing_if = "is_zero")]
    pub skipped_corrupt: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReadItem {
    pub id: String,
    pub title: String,
    pub description: String,
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
    pub revision: String,
    pub local_only: bool,
    pub content: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub content_truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

/// The lists are always written, so that moving an id from `unread_ids` to
/// another never makes the answer longer.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ReadResponse {
    pub items: Vec<ReadItem>,
    pub missing: Vec<String>,
    pub corrupt: Vec<String>,
    /// Not looked at for lack of room; ask for them again.
    pub unread_ids: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SaveResponse {
    pub id: String,
    pub revision: String,
    pub updated_at: String,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn fits(answer: &impl Serialize) -> bool {
    serde_json::to_string(answer).is_ok_and(|json| json.len() <= TOOL_RESULT_BUDGET)
}

fn clip(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

/// A hand-written file has no limits, and one oversized entry would leave a
/// list unable to get past it, so what is shown is held to what may be saved.
fn summary(memory: &Memory) -> MemorySummary {
    let front = &memory.front;
    MemorySummary {
        id: front.id.clone(),
        title: clip(&front.title, MAX_TITLE_CHARS),
        description: clip(&front.description, MAX_DESCRIPTION_CHARS),
        tags: front
            .tags
            .iter()
            .take(MAX_TAGS)
            .map(|tag| clip(tag, MAX_TAG_CHARS))
            .collect(),
        updated_at: clip(&front.updated_at, MAX_SHOWN_TIMESTAMP_CHARS),
        revision: memory.revision.clone(),
        local_only: front.local_only,
    }
}

/// Newest first is descending by this: the instant [`parse_rfc3339_utc`] reads,
/// then the id. An unreadable timestamp (`None`) is then last.
type SortKey<'a> = (Option<(i128, &'a str)>, &'a str);

fn sort_key(memory: &Memory) -> SortKey<'_> {
    (
        parse_rfc3339_utc(&memory.front.updated_at),
        &memory.front.id,
    )
}

fn format_cursor((updated, id): SortKey<'_>) -> String {
    match updated {
        Some((nanos, "")) => format!("{nanos}|{id}"),
        Some((nanos, finer)) => format!("{nanos}.{finer}|{id}"),
        None => format!("-|{id}"),
    }
}

fn parse_cursor(cursor: &str) -> Result<SortKey<'_>, MemoryError> {
    let bad = || MemoryError::InvalidInput("cursor is not one memory_list returned".to_string());
    let (updated, id) = cursor.split_once('|').ok_or_else(bad)?;
    validate_id(id).map_err(|_| bad())?;
    let updated = match updated {
        "-" => None,
        instant => {
            let (nanos, finer) = instant.split_once('.').unwrap_or((instant, ""));
            Some((nanos.parse().map_err(|_| bad())?, finer))
        }
    };
    Ok((updated, id))
}

fn limit_of(asked: Option<i64>, default: usize, max: usize) -> Result<usize, MemoryError> {
    match asked {
        None => Ok(default),
        Some(n) if n < 1 => Err(MemoryError::InvalidInput(
            "limit must be at least 1".to_string(),
        )),
        Some(n) => Ok(usize::try_from(n).map_or(max, |n| n.min(max))),
    }
}

/// The memories after `after` (all of them with none), newest first: the order
/// of `memory_list`, which `banto memory list` prints whole.
fn newest_first<'a>(
    memories: &'a [Memory],
    after: Option<SortKey<'a>>,
) -> Vec<(SortKey<'a>, &'a Memory)> {
    let mut rest: Vec<(SortKey<'_>, &Memory)> = memories
        .iter()
        .map(|memory| (sort_key(memory), memory))
        .filter(|(key, _)| after.is_none_or(|after| *key < after))
        .collect();
    rest.sort_by(|a, b| b.0.cmp(&a.0));
    rest
}

/// `memory_list`. The cursor names a place in the order, not a count, so a
/// memory saved or forgotten between pages does not shift the rest.
pub fn list(
    memories: &[Memory],
    skipped_corrupt: usize,
    request: &ListRequest,
) -> Result<ListResponse, MemoryError> {
    let limit = limit_of(request.limit, LIST_DEFAULT_LIMIT, LIST_MAX_LIMIT)?;
    let after = request.cursor.as_deref().map(parse_cursor).transpose()?;
    let rest = newest_first(memories, after);

    let mut answer = ListResponse {
        items: Vec::new(),
        next_cursor: None,
        skipped_corrupt,
    };
    for (at, (key, memory)) in rest.iter().take(limit).enumerate() {
        let previous = answer.next_cursor.take();
        answer.items.push(summary(memory));
        answer.next_cursor = (at + 1 < rest.len()).then(|| format_cursor(*key));
        if !fits(&answer) {
            answer.items.pop();
            answer.next_cursor = previous;
            break;
        }
    }
    Ok(answer)
}

/// Every memory in `memory_list`'s order, with neither its limit nor its size
/// budget: for a person reading at a terminal, not for a tool result.
pub fn list_all(memories: &[Memory]) -> Vec<MemorySummary> {
    newest_first(memories, None)
        .into_iter()
        .map(|(_, memory)| summary(memory))
        .collect()
}

/// Where a term was found, the better field last.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Field {
    Body,
    Description,
    TitleOrTag,
}

fn best_field(memory: &Memory, term: &str) -> Option<Field> {
    let has = |text: &str| text.to_ascii_lowercase().contains(term);
    let front = &memory.front;
    if has(&front.title) || front.tags.iter().any(|tag| has(tag)) {
        Some(Field::TitleOrTag)
    } else if has(&front.description) {
        Some(Field::Description)
    } else if has(&memory.body) {
        Some(Field::Body)
    } else {
        None
    }
}

/// Compared field by field and not summed, so that no number of words found in
/// a lesser field outweighs one found in a better one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    title_or_tag: usize,
    description: usize,
    body: usize,
    /// The words side by side, as asked, found anywhere.
    phrase: Option<Field>,
}

/// `None` unless every one of `words` is somewhere in the memory.
fn rank(memory: &Memory, words: &[&str], query: &str) -> Option<Rank> {
    let mut rank = Rank {
        title_or_tag: 0,
        description: 0,
        body: 0,
        phrase: None,
    };
    for word in words {
        match best_field(memory, word)? {
            Field::TitleOrTag => rank.title_or_tag += 1,
            Field::Description => rank.description += 1,
            Field::Body => rank.body += 1,
        }
    }
    if !words.is_empty() {
        rank.phrase = best_field(memory, query);
    }
    Some(rank)
}

/// Some of the body around the first of `terms` found in it, on one line.
fn snippet(body: &str, terms: &[&str]) -> String {
    // ASCII lowercasing moves no byte, so a position here is one in `body`.
    let lowered = body.to_ascii_lowercase();
    let found = terms.iter().find_map(|term| lowered.find(term));
    let start = body.floor_char_boundary(found.unwrap_or(0).saturating_sub(SNIPPET_LEAD_BYTES));
    let mut chars = body[start..].chars();
    let mut text: String = chars
        .by_ref()
        .take(SNIPPET_CHARS)
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if start > 0 {
        text.insert(0, '…');
    }
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

/// What a search matched, best first.
struct Matched<'a> {
    /// Trimmed and ASCII-lowercased, as the words were compared.
    query: String,
    hits: Vec<&'a Memory>,
}

impl Matched<'_> {
    fn snippet_of(&self, memory: &Memory) -> String {
        let mut terms = vec![self.query.as_str()];
        terms.extend(self.query.split_whitespace());
        terms.retain(|term| !term.is_empty());
        snippet(&memory.body, &terms)
    }
}

/// Which memories a request matches and in what order: the part of
/// `memory_search` that `banto memory search` shares, before either cuts the
/// hits to what it shows.
fn find<'a>(memories: &'a [Memory], request: &SearchRequest) -> Result<Matched<'a>, MemoryError> {
    let query = request
        .query
        .as_deref()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    let tags: Vec<&str> = request
        .tags
        .iter()
        .flatten()
        .map(|tag| tag.trim())
        .filter(|tag| !tag.is_empty())
        .collect();
    if words.is_empty() && tags.is_empty() {
        return Err(MemoryError::InvalidInput(
            "give a query or tags to search for".to_string(),
        ));
    }

    let mut hits = Vec::new();
    for memory in memories {
        let tagged = tags.iter().all(|wanted| {
            memory
                .front
                .tags
                .iter()
                .any(|tag| tag.eq_ignore_ascii_case(wanted))
        });
        if !tagged {
            continue;
        }
        let Some(rank) = rank(memory, &words, &query) else {
            continue;
        };
        hits.push((rank, sort_key(memory), memory));
    }
    hits.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
    let hits = hits.into_iter().map(|(_, _, memory)| memory).collect();
    Ok(Matched { query, hits })
}

/// `memory_search`: every requested tag and every word of the query, ignoring
/// ASCII case only; other text, Japanese included, matches as written.
pub fn search(
    memories: &[Memory],
    skipped_corrupt: usize,
    request: &SearchRequest,
) -> Result<SearchResponse, MemoryError> {
    let limit = limit_of(request.limit, SEARCH_DEFAULT_LIMIT, SEARCH_MAX_LIMIT)?;
    let matched = find(memories, request)?;
    let mut answer = SearchResponse {
        items: Vec::new(),
        truncated: false,
        skipped_corrupt,
    };
    for &memory in matched.hits.iter().take(limit) {
        answer.items.push(SearchHit {
            memory: summary(memory),
            snippet: matched.snippet_of(memory),
        });
        // Measured with the marker set, which the answer needs room for.
        answer.truncated = true;
        let room = fits(&answer);
        answer.truncated = false;
        if !room {
            answer.items.pop();
            answer.truncated = true;
            break;
        }
    }
    Ok(answer)
}

/// Every hit of the words in `query`, as `memory_search` finds and orders them,
/// with neither its limit nor its size budget: for a person reading at a
/// terminal, not for a tool result. A query with no word is refused as there.
pub fn search_all(memories: &[Memory], query: &str) -> Result<Vec<SearchHit>, MemoryError> {
    let request = SearchRequest {
        query: Some(query.to_string()),
        ..SearchRequest::default()
    };
    let matched = find(memories, &request)?;
    Ok(matched
        .hits
        .iter()
        .map(|&memory| SearchHit {
            memory: summary(memory),
            snippet: matched.snippet_of(memory),
        })
        .collect())
}

impl ReadRequest {
    /// The ids to read, each once, in the order asked.
    pub fn ids(&self) -> Result<Vec<&str>, MemoryError> {
        if self.ids.is_empty() || self.ids.len() > READ_MAX_IDS {
            return Err(MemoryError::InvalidInput(format!(
                "ids must list 1 to {READ_MAX_IDS} memories"
            )));
        }
        let mut ids: Vec<&str> = Vec::new();
        for id in &self.ids {
            validate_id(id)?;
            if !ids.contains(&id.as_str()) {
                ids.push(id);
            }
        }
        Ok(ids)
    }
}

/// What the caller found for one id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Loaded {
    Missing,
    Corrupt,
    Found(Memory),
}

fn read_item(memory: &Memory) -> ReadItem {
    let shown = summary(memory);
    let front = &memory.front;
    let created_at = clip(&front.created_at, MAX_SHOWN_TIMESTAMP_CHARS);
    let cut = shown.title != front.title
        || shown.description != front.description
        || shown.tags != front.tags
        || created_at != front.created_at
        || shown.updated_at != front.updated_at;
    ReadItem {
        id: shown.id,
        title: shown.title,
        description: shown.description,
        tags: shown.tags,
        created_at,
        updated_at: shown.updated_at,
        revision: shown.revision,
        local_only: shown.local_only,
        content: memory.body.clone(),
        content_truncated: false,
        warning: cut.then(|| CUT_WARNING.to_string()),
    }
}

/// `memory_read`, over what was found for [`ReadRequest::ids`] in that order.
pub fn read(found: Vec<(String, Loaded)>) -> ReadResponse {
    let mut answer = ReadResponse {
        unread_ids: found.iter().map(|(id, _)| id.clone()).collect(),
        ..ReadResponse::default()
    };
    for (id, loaded) in found {
        let waiting = answer.unread_ids.clone();
        answer.unread_ids.remove(0);
        match loaded {
            Loaded::Missing => answer.missing.push(id),
            Loaded::Corrupt => answer.corrupt.push(id),
            Loaded::Found(memory) => {
                answer.items.push(read_item(&memory));
                if fits(&answer) {
                    continue;
                }
                if answer.items.len() > 1 {
                    answer.items.pop();
                    answer.unread_ids = waiting;
                    break;
                }
                cut_content(&mut answer);
            }
        }
    }
    answer
}

/// Shortens the only item's content, at a character boundary, until the answer
/// fits. Without this a single large file could never be read at all.
fn cut_content(answer: &mut ReadResponse) {
    let whole = std::mem::take(&mut answer.items[0].content);
    answer.items[0].content_truncated = true;
    answer.items[0].warning = Some(CUT_WARNING.to_string());
    let (mut low, mut high) = (0, whole.len());
    while low < high {
        let middle = (low + high).div_ceil(2);
        answer.items[0].content = whole[..whole.floor_char_boundary(middle)].to_string();
        if fits(answer) {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    answer.items[0].content = whole[..whole.floor_char_boundary(low)].to_string();
}

/// A `memory_save` whose fields passed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveInput {
    /// The memory to update and the revision it must still have; `None` for a
    /// new one.
    pub update: Option<(String, String)>,
    pub title: String,
    pub description: String,
    pub content: String,
    /// `None` keeps what an updated memory has.
    pub tags: Option<Vec<String>>,
    /// `None` keeps what an updated memory has, so that leaving it out cannot
    /// put a local memory into sync.
    pub local_only: Option<bool>,
}

/// The file to write for a save, and what to answer once it is written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlannedSave {
    pub file_text: String,
    pub answer: SaveResponse,
}

impl SaveRequest {
    pub fn validate(self) -> Result<SaveInput, MemoryError> {
        let update = match (self.id, self.expected_revision) {
            (None, None) => None,
            (Some(id), Some(revision)) => {
                validate_id(&id)?;
                Some((id, revision))
            }
            _ => {
                return Err(MemoryError::InvalidInput(
                    "to update a memory give both id and expected_revision; \
                     to create one give neither"
                        .to_string(),
                ));
            }
        };
        validate_content(&self.content)?;
        Ok(SaveInput {
            update,
            title: validate_line("title", &self.title, MAX_TITLE_CHARS)?,
            description: validate_line("description", &self.description, MAX_DESCRIPTION_CHARS)?,
            content: self.content,
            tags: self.tags.as_deref().map(validate_tags).transpose()?,
            local_only: self.local_only,
        })
    }
}

/// The memory a change was aimed at, if it is still what the caller read.
fn expect_current(id: &str, expected: &str, existing: &[u8]) -> Result<Memory, MemoryError> {
    let memory = parse_memory(id, existing)
        .map_err(|_| MemoryError::CorruptExisting { id: id.to_string() })?;
    if memory.revision != expected {
        return Err(MemoryError::RevisionMismatch {
            current_revision: Some(memory.revision),
        });
    }
    Ok(memory)
}

impl SaveInput {
    /// `memory_save`. `existing` is the file of the memory being updated, read
    /// under the lock it is written under; `new_id` names a new memory.
    pub fn plan(
        &self,
        existing: Option<&[u8]>,
        new_id: &str,
        now_ms: u64,
    ) -> Result<PlannedSave, MemoryError> {
        let now = format_utc_millis(now_ms);
        let previous = match &self.update {
            Some((id, expected)) => {
                let bytes = existing.ok_or(MemoryError::RevisionMismatch {
                    current_revision: None,
                })?;
                Some(expect_current(id, expected, bytes)?.front)
            }
            None => None,
        };
        let id = match &self.update {
            Some((id, _)) => id,
            None => new_id,
        };
        validate_id(id)?;
        let tags = match (&self.tags, &previous) {
            (Some(tags), _) => tags.clone(),
            // A file edited by hand may hold what a save refuses.
            (None, Some(front)) => validate_tags(&front.tags).map_err(|why| {
                MemoryError::InvalidInput(format!(
                    "the tags this memory has cannot be saved again ({why}); \
                     give tags to replace them"
                ))
            })?,
            (None, None) => Vec::new(),
        };
        let front = FrontMatter {
            id: id.to_string(),
            title: self.title.clone(),
            description: self.description.clone(),
            created_at: previous
                .as_ref()
                .map_or_else(|| now.clone(), |front| front.created_at.clone()),
            updated_at: now.clone(),
            tags,
            local_only: self
                .local_only
                .unwrap_or_else(|| previous.as_ref().is_some_and(|front| front.local_only)),
        };
        let file_text = format_memory(&front, &self.content)?;
        let revision = compute_revision(file_text.as_bytes());
        // Escaping can double the content, and a memory banto accepted must be
        // one `memory_read` can return whole, also when the same call asks for
        // as many other ids as it may and each has to be named back.
        let read_back = ReadResponse {
            items: vec![read_item(&Memory {
                front,
                body: self.content.clone(),
                revision: revision.clone(),
            })],
            unread_ids: vec!["x".repeat(MAX_ID_LEN); READ_MAX_IDS - 1],
            ..ReadResponse::default()
        };
        if !fits(&read_back) {
            return Err(MemoryError::InvalidInput(
                "this memory is too large to be read back in one result; split it".to_string(),
            ));
        }
        Ok(PlannedSave {
            file_text,
            answer: SaveResponse {
                id: id.to_string(),
                revision,
                updated_at: now,
            },
        })
    }
}

impl ForgetRequest {
    /// `memory_forget`: whether the file, as read under the lock, may be removed.
    pub fn check(&self, existing: Option<&[u8]>) -> Result<(), MemoryError> {
        validate_id(&self.id)?;
        let bytes = existing.ok_or_else(|| MemoryError::NotFound {
            id: self.id.clone(),
        })?;
        expect_current(&self.id, &self.expected_revision, bytes).map(|_| ())
    }
}

#[cfg(test)]
mod tests;
