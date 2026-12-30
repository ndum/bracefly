//! A made-up module.
#![allow(dead_code)]

use std::collections::HashMap;

/// The largest size.
pub const MAX_SIZE: usize = 1_024;

#[derive(Debug, Clone, PartialEq)]
pub struct Point<T: Copy> {
    pub x: T,
    pub(crate) y: T,
    label: &'static str,
}

impl<T: Copy + Default, U> Point<T> {
    pub fn new(x: T, y: T) -> Self {
        Self { x, y: y, label: "a \"point\"\n" }
    }

    fn scaled<F: Fn(T) -> T, G>(&self, f: F) -> Self
    where
        F: Copy,
        G: Default,
    {
        let c = 'x';
        let escaped = '\u{1F600}';
        let byte = b'\n';
        let raw = r#"no \n "escape" here"#;
        'outer: loop {
            break 'outer;
        }
        /* a /* nested */ comment */
        let total = 0xFF_u8 as f64 + 1.5e-3 + self.x.0;
        println!("{} {}", total, MAX_SIZE);
        Self { x: f(self.x), ..*self }
    }
}

macro_rules! square {
    ($x:expr) => { $x * $x };
}

async fn fetch() -> Result<(), String> {
    let text = "a string
over two lines";
    let map: HashMap<String, Vec<u8>> = HashMap::new();
    let value = map.len().await;
    Ok(())
}
