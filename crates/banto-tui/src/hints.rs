//! The emporium's status-bar key hints, as text.
//!
//! Pure functions of what decides them, so they are tested without a frame; the
//! bar itself only draws what these return. What the idle bar offers follows the
//! focus, because that is where keys go: with the session list focused banto
//! takes the list keys, with a pane focused every key goes to the session inside
//! it and banto itself takes only the prefix chord and `F2`–`F5`.

use banto_core::engine::Focus;

/// The standing badge on the status bar's right while the quiet bell is
/// set to ring even with the pane that went quiet focused. Shown only while on: a
/// mode that is off says nothing. The word BELL names the thing and ALWAYS what
/// differs from the default (focus no longer silences it).
pub const BELL_BADGE: &str = "BELL ALWAYS";

/// Shown while the search box is open and the list has the keys.
pub const SEARCH_HINTS: &str = "type to search · ↑/↓ select · Enter open · Esc end search";

/// Shown while the prefix chord is armed: the keys the chord's follow-up takes.
pub const PREFIX_HINTS: &str = "prefix: Esc cancel · o/Tab cycle · arrows move · Shift+Up/Down reorder · m collapse · z solo · M restore · = reset sizes · 1-9 pane · b literal · s sidebar · x close";

const LIST_HINTS: &str = "j/k move · Enter open · F2 pane · B brigade/disband · x close · b +worker · \
                          F3 next pane · F4 bell · F5 read · / search · n new · d archive · g group · \
                          Tab grouped/flat · p pin · a reveal · q/Esc quit";

/// What the bench's keys do while it has the focus: the keys that act on its
/// selection, after the ways out (`idle_hints`), because the bar is clipped
/// from its right end and the way out is what must survive. The prefix chord is
/// the operator's own label and is named there: the stack-wide keys (`M`
/// restore, `=` reset sizes) are only the chord's, and `F3` is always a way out
/// of the bench, the Director being in the ring it steps through.
///
/// `Shift+Up/Down` (move the selected member within the bench) is not offered:
/// with it the whole line was 131 columns, and the bar's left segment is the
/// terminal's width less the match count, 111 or so at 120 columns. The line
/// is 108 with the default chord. The dragging that does the same is in the
/// requirements, and the prefix line names the keys that reorder tiles.
const BENCH_HINTS: &str = "j/k move · m open · Enter open+focus · x dismiss · z solo";

/// Appended only while an archived row is on screen. The bar was already tight
/// enough that the operator named it as the constraint on adding anything at
/// all, and `D` has nothing to act on at the two reveal levels that show
/// nothing archived. Discoverability lands at the moment of need instead of
/// costing width at every other moment.
const ARCHIVED_HINT: &str = " · D restore";

/// What the idle bar's text depends on.
pub struct IdleHintsInput<'a> {
    pub focus: Focus,
    /// The search box is open.
    pub searching: bool,
    /// An archived row is on screen (`App::any_archived_visible`).
    pub archived_visible: bool,
    /// The configured prefix chord as the operator would name it
    /// (`PrefixKey::label`).
    pub prefix_label: &'a str,
    /// How many places `F3` can step through: the staged brigade's tiles that
    /// are not collapsed, plus the bench when it is on screen, and 0 when what
    /// is staged is not a brigade — `F3` does nothing there, so it is not
    /// offered. A Director alone beside a bench is 2: `F3` goes between them.
    pub focusable_tiles: usize,
}

/// The hints for an idle bar (no transient status, prefix not armed).
pub fn idle_hints(input: &IdleHintsInput<'_>) -> String {
    if input.searching && input.focus == Focus::Sidebar {
        return SEARCH_HINTS.to_string();
    }
    match input.focus {
        Focus::Sidebar => {
            let mut hints = LIST_HINTS.to_string();
            if input.archived_visible {
                hints.push_str(ARCHIVED_HINT);
            }
            hints
        }
        Focus::Bench => format!(
            "{} prefix · F2 list · F3 next pane · F5 read · {BENCH_HINTS}",
            input.prefix_label
        ),
        Focus::Pane => {
            let mut hints = format!("{} prefix · F2 list", input.prefix_label);
            if input.focusable_tiles > 1 {
                hints.push_str(" · F3 next pane");
            }
            hints.push_str(" · F4 bell");
            // Only with a brigade staged, which is also when there are tiles to
            // count: a lone session has no brigade for F5 to read.
            if input.focusable_tiles > 0 {
                hints.push_str(" · F5 read");
            }
            hints
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(focus: Focus, searching: bool) -> IdleHintsInput<'static> {
        IdleHintsInput {
            focus,
            searching,
            archived_visible: false,
            prefix_label: "Ctrl+B",
            focusable_tiles: 3,
        }
    }

    const LIST_ONLY_KEYS: [&str; 12] = [
        "j/k",
        "Enter open",
        "B brigade",
        "b +worker",
        "/ search",
        "n new",
        "d archive",
        "g group",
        "Tab",
        "p pin",
        "a reveal",
        "q quit",
    ];

    #[test]
    fn list_focus_names_what_each_key_does() {
        let hints = idle_hints(&input(Focus::Sidebar, false));
        assert_eq!(
            hints,
            "j/k move · Enter open · F2 pane · B brigade/disband · x close · b +worker · \
             F3 next pane · F4 bell · F5 read · / search · n new · d archive · g group · \
             Tab grouped/flat · p pin · a reveal · q/Esc quit"
        );
        assert!(!hints.contains("Tab view"));
    }

    #[test]
    fn the_archived_hint_appears_only_with_the_list_focused_and_an_archived_row_on_screen() {
        let mut archived = input(Focus::Sidebar, false);
        archived.archived_visible = true;
        assert!(idle_hints(&archived).ends_with(" · D restore"));
        assert!(!idle_hints(&input(Focus::Sidebar, false)).contains("D restore"));
        archived.focus = Focus::Pane;
        assert!(!idle_hints(&archived).contains("D restore"));
        archived.focus = Focus::Sidebar;
        archived.searching = true;
        assert!(!idle_hints(&archived).contains("D restore"));
    }

    #[test]
    fn pane_focus_offers_only_what_banto_takes_there() {
        let hints = idle_hints(&input(Focus::Pane, false));
        assert_eq!(
            hints,
            "Ctrl+B prefix · F2 list · F3 next pane · F4 bell · F5 read"
        );
        for key in LIST_ONLY_KEYS {
            assert!(!hints.contains(key), "{key:?} in {hints:?}");
        }
    }

    #[test]
    fn f3_is_offered_only_with_more_than_one_place_to_step_through() {
        for (tiles, offered) in [(0, false), (1, false), (2, true), (5, true)] {
            let mut pane = input(Focus::Pane, false);
            pane.focusable_tiles = tiles;
            assert_eq!(
                idle_hints(&pane).contains("F3"),
                offered,
                "{tiles} focusable tiles"
            );
        }
        // A non-brigade session: nothing for F3 to step through.
        let mut solo = input(Focus::Pane, false);
        solo.focusable_tiles = 0;
        assert_eq!(idle_hints(&solo), "Ctrl+B prefix · F2 list · F4 bell");
    }

    #[test]
    fn f5_is_offered_in_a_pane_only_when_a_brigade_is_staged() {
        for (tiles, offered) in [(0, false), (1, true), (3, true)] {
            let mut pane = input(Focus::Pane, false);
            pane.focusable_tiles = tiles;
            assert_eq!(
                idle_hints(&pane).contains("F5 read"),
                offered,
                "{tiles} focusable tiles"
            );
        }
        // From the list it is always offered: it reads the selected row's brigade.
        assert!(idle_hints(&input(Focus::Sidebar, false)).contains("F5 read"));
    }

    #[test]
    fn the_prefix_label_is_the_configured_one() {
        let mut pane = input(Focus::Pane, false);
        pane.prefix_label = "`";
        assert!(idle_hints(&pane).starts_with("` prefix"));
    }

    #[test]
    fn the_search_hints_show_only_with_the_list_focused_and_the_box_open() {
        assert_eq!(idle_hints(&input(Focus::Sidebar, true)), SEARCH_HINTS);
        for focus in [Focus::Pane, Focus::Bench] {
            assert_eq!(
                idle_hints(&input(focus, true)),
                idle_hints(&input(focus, false))
            );
        }
    }

    #[test]
    fn the_prefix_hints_describe_current_behaviour() {
        assert!(PREFIX_HINTS.ends_with("x close"));
        // First, not last: the bar is clipped from the right on a narrow terminal,
        // and Esc is the key someone reaches for when they want out.
        assert!(PREFIX_HINTS.starts_with("prefix: Esc cancel"));
        assert!(!PREFIX_HINTS.contains("kill"));
        assert!(PREFIX_HINTS.contains("Shift+Up/Down reorder"));
        assert!(!PREFIX_HINTS.contains("bell"), "F4 is not a prefix key");
    }

    #[test]
    fn bench_focus_names_the_way_out_first_then_the_keys_that_act_on_its_selection() {
        let hints = idle_hints(&input(Focus::Bench, false));
        assert_eq!(
            hints,
            "Ctrl+B prefix · F2 list · F3 next pane · F5 read · \
             j/k move · m open · Enter open+focus · x dismiss · z solo"
        );
        // The bar's left segment at 120 columns is 111 or so (the terminal less
        // the match count), and a clipped bench line must lose its keys, not the
        // way out: the exits come first, as on the pane's line.
        assert!(hints.chars().count() <= 110, "{}", hints.chars().count());
        assert!(hints.starts_with(&idle_hints(&input(Focus::Pane, false))[..40]));
        let exits_end = hints.find("j/k").unwrap();
        for exit in ["F2 list", "F3 next pane", "F5 read"] {
            assert!(hints.find(exit).unwrap() < exits_end, "{exit}");
        }
        // `M` and `=` act on the whole stack, so they are the chord's and not
        // offered as bare keys here.
        assert!(!hints.contains("M restore"));
        assert!(!hints.contains("= reset"));
        // One line, with no run of spaces left by a broken string continuation.
        assert!(!hints.contains('\n'));
        assert!(!hints.contains("  "));
    }
}
