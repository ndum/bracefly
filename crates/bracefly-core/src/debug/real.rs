//! A talk with the real debugger of Python, for whoever has it: a test that
//! runs only when somebody asks for it.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use super::client::{Client, FilePoints, Kind, News, Step};
use super::line::Line;
use crate::json::Json;

const PROGRAM: &str = "def zeit(minuten):\n    stunde, minute = divmod(minuten, 60)\n    return f\"{stunde}:{minute:02}\"\n\nfor zahl in [312, 95]:\n    print(zeit(zahl))\n";

#[test]
#[ignore = "needs Python with debugpy"]
fn python_stops_at_a_breakpoint_and_goes_on() {
    let folder = std::env::temp_dir().join(format!("bracefly-test-real-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let file = folder.join("zeit.py");
    std::fs::write(&file, PROGRAM).expect("the program");
    let python = if cfg!(windows) { "python" } else { "python3" };
    let mut child = Command::new(python)
        .args(["-m", "debugpy.adapter"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("Python");
    let (to, from) = (
        child.stdin.take().expect("a pipe"),
        child.stdout.take().expect("a pipe"),
    );
    let aside = child.stderr.take().expect("a pipe");
    let (told, tells) = mpsc::channel();
    let line = Line::over_pipes(
        (Box::new(from), Box::new(to)),
        Some(Box::new(aside)),
        move || {
            let _ = told.send(());
        },
    )
    .expect("a line");
    let start = Json::object([
        ("type", "python".into()),
        ("program", file.to_string_lossy().into_owned().into()),
        ("cwd", folder.to_string_lossy().into_owned().into()),
        ("console", "internalConsole".into()),
        ("args", Json::List(Vec::new())),
    ]);
    let points = vec![FilePoints {
        path: PathBuf::from(&file),
        lines: vec![2],
    }];
    let mut client = Client::new("debugpy", "en", (Kind::Launch, start), points);
    let begun = Instant::now();
    let mut stops = 0;
    let mut has_left = false;
    while !has_left {
        line.send(&client.take_out());
        tells.recv_timeout(Duration::from_secs(30)).expect("news");
        for message in line.take() {
            for news in client.receive(&message) {
                println!("{:5} ms  {news:?}", begun.elapsed().as_millis());
                match news {
                    News::Calls(calls) => client.ask_scopes(calls[0].id),
                    News::Scopes(_, scopes) => client.ask_variables(scopes[0].reference),
                    News::Variables(..) => {
                        stops += 1;
                        client.step(if stops == 1 { Step::Out } else { Step::Resume });
                    }
                    News::Ended => client.leave(),
                    News::Left => has_left = true,
                    _ => {}
                }
            }
        }
    }
    // It goes once nobody has its line any more.
    drop(line);
    let _ = child.wait();
    std::fs::remove_dir_all(&folder).expect("the folder goes");
    assert_eq!(stops, 3);
}
