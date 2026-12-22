//! `banto memory import`: a page of instructions, and nothing else. banto reads and
//! moves no memory here. The memory of an agent's own harness is read by that
//! harness's session with its own tools, and the session saves what it keeps through
//! the shared memory's `memory_save`; `docs/requirements/shared-memory.md`, "Importing
//! an agent's own memory", says why banto does not collect the files itself.
//!
//! The page is written for a session that has never heard of banto and has only
//! this page. It fixes, so that two sessions derive the same ones, the record's tag
//! and heading, the form of the origin word, and the limits of `memory_save`. The
//! tests (`tests/memory_import.rs`) hold the limits to the constants in
//! `banto_core::memory::note`, and the word and the record to the real search.
//! Like every help page it is ASCII and at most 100 columns, which
//! `tests/help.rs` checks through the binary.
//!
//! `main` prints it before any config is read: a session asked to read this page
//! may be in a project whose `config.toml` is the thing that is broken.

use std::io::Write;

pub(crate) const ABOUT: &str =
    "Print the steps for moving older memory into the shared memory; moves nothing";

pub(crate) const PAGE: &str = r#"banto memory import moves nothing. It is instructions for an AI agent session, which is you if
you were told to read this page. You read, sort and save with your own tools; banto only keeps
the shared memory.

Task: copy what is worth keeping from older memory into banto's shared memory for the project of
your working directory, so that every session there can find it. The older memory is your own
harness's memory of this project, or a folder of files the user named. Never change or delete
it. Do not read past session transcripts or history. Go in the order below.

Words used below
  SOURCE  claude-code, codex or agy for your own harness's memory (another harness's memory is
          moved by a session of that harness), or folder-NAME for a folder the user named, NAME
          being the last part of its path. Do one SOURCE at a time.
  name    an original's file name with its extension, or the name your harness gives it. For a
          folder, its path below the folder with "/", for example a/x.md.
  word    [SOURCE:name], brackets included and each space written as "-", for example
          [claude-code:banto-project.md]. Search matches parts of words, so without the brackets
          a.md would also find a.md.bak.
  record  one memory per SOURCE that says what became of each original (step 4).

1. Start
   You need memory_save, memory_search, memory_list and memory_read of the banto MCP server (your
   harness may put a prefix on the names). If memory_save is missing, stop and tell the user:
   - In a Brigade (a team of sessions banto runs) only the Director can save: ask the Director.
   - Otherwise set `enabled = true` under `[memory]` in banto's config.toml, restart banto and
     open a new session. For agy also run `banto agy install`.

2. Find the record
   memory_search with tags ["memory-import"] and query "[SOURCE:", for example "[claude-code:".
   A hit is the record of an earlier run: memory_read it. Sort only the originals it does not
   list (steps 3 and 4, adding their lines to the record), then go on at step 5. If a hit has
   the tag sync-conflict, the record has a second version: stop and ask the user. For a folder
   whose record exists, unless the user already said, ask whether it is the same folder as last
   time: if it is, go on with that record; if not, ask for another name to use.

3. Sort
   List the originals. Decide each from its name and one-line description (or first lines) alone;
   open a body only when that cannot decide it. Each one is:
   keep   a fact later sessions need, a decision with its reason, or a rule of the user's.
   drop   a log of finished work, what the code shows, a stale statement, a secret (key, token,
          password).
   have   the same content is already in the shared memory (look with memory_list, following
          next_cursor to the end), which stops a copy coming in from another SOURCE.
   merge  into another original marked keep (not split, drop or have) and marked local_only
          alike, when both are one subject.
   split  into N memories, when it has several subjects or would pass the limits in step 5.
   Mark as local_only each one that must not leave this machine, and no other: being about this
   machine or about the user is not a reason by itself.
   If there is nothing to sort, say so and stop.

4. One OK, then the record
   Show the user one line per original: keep, split into N (what each part is), merge into
   another, drop (why) or have, and which are local_only. Ask for an OK; they may change any line.
   Save nothing before the OK. Then, before the first memory, save the record with memory_save:
   tags ["memory-import"], title "Import record: SOURCE", a one-line description, and as content
   a first line "[SOURCE:" and under it one line per original. A session that resumes does not
   sort again, so a line holds the verdict, for a split a few words per part, and local_only if
   marked. For example:
     [claude-code:
     banto-project.md: split 3: layout; relay; releases, local_only
     banto-notes.md: keep
     my-setup.md: keep, local_only
     old-card.md: merge into banto-notes.md
     done-task.md: drop
     dup.md: have
   Write no word or bracket in the lines: a search for a word must not find the record. If step 2
   found the record, save it again with its id and revision and all its lines, old and new; never
   make a second one.

5. Move a few at a time
   Do each original that is keep or split, then each that is merge, one at a time. After about
   five say how far you are, and go on until every line of the record is done:
   a. memory_search its own whole word, never only the front "[SOURCE:": that returns at most 50
      hits and does not say that it left some out. If a memory has it, it is done: skip it
      without reading its body.
      A split is done when each part on its line has a memory with the word (tell them by
      title); make only the parts that are missing.
   b. Otherwise read its body. Leave out a secret or a stale statement; if nothing is left, drop
      it and change its line in the record to "drop, after reading" (memory_save with the
      record's id and revision). That departs from the list the user said OK to, so step 6
      reports it. Check what you can against the repository.
      A body that fits may be copied as it is. When you shorten one, keep each rule with its
      conditions and reason, whether a fact was measured or only reported, the numbers, and what
      is still open.
   c. For keep and split (a merge skips c): memory_save one memory per subject. Title up to 200
      characters and description up to 500 characters, one line each. Content up to 24,000
      bytes. Up to 20 tags of 50 characters. local_only true where the record's line says it.
      The last line of the content is the word; each part of a split ends with the same word. If
      a save is refused as too large (it can be below 24,000 bytes), split it into more
      memories and correct the record's line.
   d. For a merge (it skips c): memory_search the kept original's word. If no memory has it (the
      kept one was dropped after reading), treat this one as keep, as in c, and change its line
      in the record to keep. Otherwise memory_read that memory and save it again with its id and
      revision, adding the text and this original's word, so that the content ends with their
      words separated by spaces. If that is refused as too large, treat this one as in c too.
      Only a merge updates.

6. Report
   Tell the user how many were saved, merged, dropped and already there, matching the record;
   name each "drop, after reading" and why; and say that `banto memory list` shows the memories
   and `banto memory search WORD...` finds them.
"#;

/// Prints the page. A closed pipe (`| head`) is not an error worth a status.
pub(crate) fn run() {
    let _ = std::io::stdout().write_all(PAGE.as_bytes());
}
