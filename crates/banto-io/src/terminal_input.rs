//! What was typed at the terminal before a question was asked.

/// Throws away the input the terminal on standard input holds and nothing has
/// read, an unfinished line included, so that a `y` typed early approves
/// nothing. Nothing to do, and no harm, when standard input is no terminal.
pub fn discard_typed_ahead() {
    #[cfg(unix)]
    // SAFETY: takes a descriptor number and a constant, and touches no memory.
    unsafe {
        libc::tcflush(libc::STDIN_FILENO, libc::TCIFLUSH);
    }
    #[cfg(windows)]
    // SAFETY: the handle is this process's standard input, or a value the
    // second call refuses.
    unsafe {
        use windows_sys::Win32::System::Console::{
            FlushConsoleInputBuffer, GetStdHandle, STD_INPUT_HANDLE,
        };
        FlushConsoleInputBuffer(GetStdHandle(STD_INPUT_HANDLE));
    }
}
