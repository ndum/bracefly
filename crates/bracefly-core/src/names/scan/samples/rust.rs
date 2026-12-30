pub const LIMIT: usize = 3;
static NAMES: &[&str] = &["a"];

#[derive(Debug, Clone)]
pub struct Harbor<'a, T: Copy> {
    pub name: &'a str,
    pub(crate) rows: Vec<HashMap<String, T>>,
}

pub struct Metres(pub f64);

pub enum Water {
    High { above: f64 },
    Low(u32),
    None,
}

pub trait Named: Debug {
    const SIGN: char;
    type Own;
    fn name(&self) -> &str;
    fn show(&self) {}
}

impl<'a, T: Copy> Harbor<'a, T> {
    pub const fn new(name: &'a str) -> Self {
        Self { name, rows: Vec::new() }
    }

    pub async fn tides<F>(
        &mut self,
        days: usize,
        find: F,
    ) -> Result<Vec<Tide>, Error>
    where
        F: Fn(&Tide) -> bool,
    {
        let local = 3;
    }
}

impl Named for Harbor<'_, u8> {
    fn name(&self) -> &str { self.name }
}

macro_rules! tide { () => {} }

type Rows = Vec<Harbor<'static, u8>>;
