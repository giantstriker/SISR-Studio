//! Console companion for the GUI-subsystem executable. Standard handles are
//! explicit pipes so the child can emit data without attaching a console.
use std::env;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{self, Command, Stdio};
use std::thread;

fn forward(input: impl Read, mut output: impl Write) -> io::Result<()> {
    // Forward complete UTF-8 lines to the Windows console. Redirection keeps
    // the original bytes, including CRLFs and an unterminated final line.
    let mut reader = BufReader::new(input);
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        output.write_all(&line)?;
        output.flush()?;
    }
}

fn run() -> io::Result<i32> {
    let gui = env::current_exe()?.with_file_name("SISR Studio.exe");
    let mut child = Command::new(&gui)
        .arg("--cli")
        .args(env::args_os().skip(1))
        .stdin(Stdio::inherit())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", gui.display())))?;

    // Drain both pipes concurrently, including while the child is exiting.
    let errors = child.stderr.take().expect("piped stderr");
    let stderr = thread::spawn(move || forward(errors, io::stderr().lock()));
    let out = forward(
        child.stdout.take().expect("piped stdout"),
        io::stdout().lock(),
    );
    let status = child.wait()?;
    let err = stderr
        .join()
        .map_err(|_| io::Error::other("stderr worker failed"))?;
    if status.success() {
        out?;
        err?;
    }
    Ok(status.code().unwrap_or(1))
}

fn main() {
    let code = run().unwrap_or_else(|error| {
        if error.kind() != io::ErrorKind::BrokenPipe {
            let _ = writeln!(io::stderr(), "sisr: {error}");
        }
        1
    });
    process::exit(code);
}
