//! `banto agy install` and `check` leave the world ready, and `uninstall` takes it
//! away: after it `check` fails and says what is missing. The other agy scenarios
//! only install, so the way back is judged here and nowhere else. No agy runs.

use crate::agy;
use crate::env::{Agents, Sandbox};
use crate::stub::Stub;

#[test]
fn banto_agy_uninstall_undoes_what_install_made() {
    let Some(exe) = agy::find() else {
        return;
    };
    let stub = Stub::start().expect("start the stand-in model endpoint");
    let mut sandbox = Sandbox::new();
    let agy_exe = agy::prepare(&mut sandbox, &stub, &exe);
    sandbox.set_agents(&Agents {
        listed: "agy",
        binaries: vec![("agy", agy_exe)],
    });
    agy::install(&sandbox);
    agy::uninstall(&sandbox);
    // Once more: an install over a removed one is as good as the first.
    agy::install(&sandbox);
}
