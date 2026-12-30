//! A measurement of opening and saving files in all encodings, run by hand in a
//! release build:
//!
//! ```text
//! cargo test --release -p bracefly-core --test file_measure -- --ignored --nocapture
//! ```
//!
//! An integration test links the library as the program does, with the sizes
//! of the rope that the program has. Two texts, one of code in ASCII and a
//! German one with umlauts in every line, are repeated to 5 and to 100 MB
//! of UTF-8 and written to a temporary file in each encoding. "Read" is what
//! opening the file costs up to the text, "save" the bytes for the file and
//! the look whether it can be written; the write itself is left out, because
//! it belongs to the system and its disk. Each time is the best of five.

use std::path::Path;
use std::time::Instant;

use bracefly_core::encoding::Encoding;
use bracefly_core::file::{ReplaceFile, TextFile, WriteOut};

/// Writes nothing, so that only the editor's part is measured.
struct Still;

impl ReplaceFile for Still {
    fn replace_file(&self, _path: &Path, contents: &dyn WriteOut) -> std::io::Result<()> {
        contents.write_out(&mut std::io::sink())
    }
}

/// The least of the milliseconds that `work` takes in five runs.
fn best(mut work: impl FnMut()) -> f64 {
    let run = |_| {
        let start = Instant::now();
        work();
        start.elapsed().as_secs_f64() * 1e3
    };
    (0..5).map(run).fold(f64::MAX, f64::min)
}

#[test]
#[ignore = "a measurement, run by hand in a release build"]
fn measure_opening_and_saving() {
    let code = "    let width = viewport.width as f32; // of the part right of the tree\r\n";
    let prose = "Für die Lektüre genügt ein Nachmittag, schließlich hört das Stück früh auf.\n";
    let path = std::env::temp_dir().join(format!("bracefly-files-{}.txt", std::process::id()));
    println!("| Text | Encoding | MB in the file | Read ms | Save ms |");
    println!("|---|---|---|---|---|");
    for (name, line) in [("code", code), ("German", prose)] {
        for size in [5_000_000, 100_000_000] {
            let mut file = TextFile::decode(line.repeat(size / line.len()).as_bytes())
                .expect("the text is text");
            for encoding in Encoding::ALL {
                file.encoding = encoding;
                let bytes = file.encode().expect("the encoding holds the text");
                std::fs::write(&path, &bytes).expect("the file is written");
                let read = best(|| {
                    let read = TextFile::read(&path).expect("the file is read");
                    assert_eq!(read.text.len_bytes(), file.text.len_bytes());
                });
                let save = best(|| file.write(&path, &Still).expect("the file can be written"));
                #[expect(clippy::cast_precision_loss, reason = "it is shown in whole MB")]
                let megabytes = bytes.len() as f64 / 1e6;
                println!("| {name} | {encoding:?} | {megabytes:.0} | {read:.1} | {save:.1} |");
            }
        }
    }
    std::fs::remove_file(&path).expect("the file is removed");
}
