//! A Plan under review in crit, through the stand-in `crit` (`crit.rs`).

use banto_core::model::PtyExitReason;

use crate::crit::CritStandIn;
use crate::driver::{Key, Place, Ui};
use crate::env::Sandbox;
use crate::{panes, seed};

const DIRECTOR_ID: &str = "e2e00000-0000-4000-8000-000000000011";
const DIRECTOR_TITLE: &str = "e2e crit director 7340";
const PLAN_TITLE: &str = "e2e crit plan 2916";
const PLAN_BODY: &str = "e2e crit plan body 8052";

/// The world the scenario starts in: a brigade with a Plan in draft, and the
/// stand-in as `crit`.
pub fn world() -> (Sandbox, CritStandIn) {
    let mut sandbox = Sandbox::new();
    let crit = CritStandIn::install(&mut sandbox);
    let director = seed::claude_session(&sandbox, DIRECTOR_ID, DIRECTOR_TITLE);
    let mut store = seed::store(&sandbox);
    let brigade = seed::brigade(&mut store, "e2e crit brigade", &director);
    seed::plan_draft(&mut store, brigade, PLAN_TITLE, PLAN_BODY);
    (sandbox, crit)
}

/// `o` on the reading screen opens the Plan in crit. Opening it again, while crit
/// still waits on that same version, brings the review back in the browser and
/// does not start crit a second time: crit saves every `plan` it is started with
/// as a new version of the review, so each extra start would add the same text as
/// another round (`open_in_crit`, `is_waiting_on`). Judged by the `plan` calls the
/// stand-in records, and by `panes.log`, which says which of the two ran.
#[test]
fn o_again_reopens_the_review_and_starts_no_second_crit() {
    let (sandbox, crit) = world();

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the seeded Director in the list", |screen| {
        Place::List.shown(screen) && screen.contains(DIRECTOR_TITLE)
    });
    ui.press(
        Place::List,
        Key::F(5),
        "the Plan on the reading screen",
        |screen| Place::Reading.shown(screen) && screen.contains(PLAN_BODY),
    );

    // The first `o` starts crit on version 1, as `crit plan --name <slug> v1.md`
    // in the Plan's own folder.
    ui.press(
        Place::Reading,
        Key::Char('o'),
        "crit started on the draft",
        |_| crit.count("plan") == 1,
    );
    let first = crit
        .calls()
        .into_iter()
        .find(|call| call.sub == "plan")
        .expect("the plan call");
    assert_eq!(first.args[1], "--name", "{:?}", first.args);
    assert!(first.args[2].starts_with("banto-"), "{:?}", first.args);
    assert_eq!(first.args[3], "v1.md", "{:?}", first.args);
    assert_eq!(first.args.len(), 4, "{:?}", first.args);
    assert!(
        first.cwd.ends_with("plans/1-1") || first.cwd.ends_with(r"plans\1-1"),
        "crit ran in {}, not in the Plan's folder under the data directory",
        first.cwd.display()
    );
    assert!(
        crit.plan_file_of(first.pid).contains(PLAN_BODY),
        "crit was given a file without the draft's text"
    );

    // Each later `o` has crit waiting on version 1 already. banto then asks crit for
    // the review's address (`crit status`), which the stand-in says it has none of,
    // and the screen says the review could not be opened.
    ui.press(
        Place::Reading,
        Key::Char('o'),
        "crit asked for the review's address",
        |_| crit.count("status") == 1 || crit.count("plan") > 1,
    );
    assert_eq!(
        crit.count("plan"),
        1,
        "crit was started again for the same version: {:?}",
        crit.calls()
    );
    ui.wait_for("the refusal to open the review", |screen| {
        screen.contains("could not open the review")
    });
    ui.press(
        Place::Reading,
        Key::Char('o'),
        "crit asked for the review's address a second time",
        |_| crit.count("status") == 2 || crit.count("plan") > 1,
    );
    assert_eq!(
        crit.count("plan"),
        1,
        "crit was started again for the same version: {:?}",
        crit.calls()
    );
    // `panes.log` is a second witness: a `CritReopen` line is written by the loop's
    // thread and `crit status` runs on the "crit-open" thread, so the stand-in having
    // been asked twice does not mean the second line is written yet.
    ui.wait_for("the pane log's CritStart and two CritReopen lines", |_| {
        !panes::lines_of(&sandbox, "CritStart").is_empty()
            && panes::lines_of(&sandbox, "CritReopen").len() >= 2
    });
    assert_eq!(panes::lines_of(&sandbox, "CritStart").len(), 1);
    assert_eq!(panes::lines_of(&sandbox, "CritReopen").len(), 2);

    ui.press(Place::Reading, Key::Esc, "the list again", |screen| {
        Place::List.shown(screen)
    });
    let exit = ui.press_to_exit(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
    // Leaving banto stops the review it started, and no stand-in outlives it.
    crit.assert_none_left();
    assert!(
        crit.count("stop") >= 1,
        "banto did not tell crit to stop: {:?}",
        crit.calls()
    );
}

/// Under WSL the review is opened again in the Windows browser: `o` on the version
/// crit waits on runs `rundll32.exe`, which a script on the world's `PATH` stands in
/// for, with the address of crit's daemon as one argument. The world has the variable
/// WSL sets and nothing else of it, so any Linux can run this.
#[cfg(target_os = "linux")]
#[test]
fn o_again_under_wsl_opens_the_review_on_the_windows_side() {
    use std::os::unix::fs::PermissionsExt;

    let mut sandbox = Sandbox::new();
    let crit = CritStandIn::install_with_daemon(&mut sandbox);
    let director = seed::claude_session(&sandbox, DIRECTOR_ID, DIRECTOR_TITLE);
    let mut store = seed::store(&sandbox);
    let brigade = seed::brigade(&mut store, "e2e crit brigade", &director);
    seed::plan_draft(&mut store, brigade, PLAN_TITLE, PLAN_BODY);

    let windows = sandbox.root().join("windows");
    std::fs::create_dir_all(&windows).expect("create the stand-in's folder");
    let opened = windows.join("opened");
    let opener = windows.join("rundll32.exe");
    std::fs::write(
        &opener,
        format!(
            "#!/bin/sh\nprintf '%s\\n' \"$#\" \"$@\" > '{0}.part' && mv '{0}.part' '{0}'\n",
            opened.display()
        ),
    )
    .expect("write the stand-in opener");
    std::fs::set_permissions(&opener, std::fs::Permissions::from_mode(0o755))
        .expect("make the stand-in opener a program");
    sandbox.put_on_path(windows);
    sandbox.set_var("WSL_DISTRO_NAME", "e2e");

    let mut ui = Ui::start(&sandbox);
    ui.wait_for("the seeded Director in the list", |screen| {
        Place::List.shown(screen) && screen.contains(DIRECTOR_TITLE)
    });
    ui.press(
        Place::List,
        Key::F(5),
        "the Plan on the reading screen",
        |screen| Place::Reading.shown(screen) && screen.contains(PLAN_BODY),
    );
    ui.press(
        Place::Reading,
        Key::Char('o'),
        "crit started on the draft",
        |_| crit.count("plan") == 1,
    );
    crit.wait_for_client();
    ui.press(
        Place::Reading,
        Key::Char('o'),
        "the review handed to the Windows opener",
        |_| opened.exists(),
    );
    let handed = std::fs::read_to_string(&opened).expect("read what the opener was given");
    let handed: Vec<&str> = handed.lines().collect();
    assert_eq!(handed[..2], ["2", "url.dll,FileProtocolHandler"]);
    assert!(handed[2].starts_with("http://localhost:"), "{handed:?}");
    assert_eq!(crit.count("plan"), 1, "{:?}", crit.calls());

    ui.press(Place::Reading, Key::Esc, "the list again", |screen| {
        Place::List.shown(screen)
    });
    let exit = ui.press_to_exit(Place::List, Key::Char('q'));
    assert_eq!(exit, PtyExitReason::Code(0));
    crit.assert_none_left();
}
