//! The system as a test plays it: it writes down what the editor wants, and says what the test
//! has it say.

use crate::debug::line::{self, Connector};
use crate::debug::peer::Peer;
use crate::file::{ReplaceFile, WriteOut};
use crate::pictures::Decoder;
use crate::programs::Environment;
use crate::system_error::SystemError;
use crate::terminal::{Between, Launch, Program, Running, Shell, Size};
use crate::ui::{
    App, BarMenu, Command, Event, Facts, Language, MenuEntry, Placement, Platform, SaveChoice,
    SaveQuestion, Starter, Task,
};
use crate::updates::Verifier;
use crate::watch::Watch;
use crate::web::Asker;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use super::Disk;
/// Tasks in the background that end one by one when a test says so, and all of them when a
/// window waits for the end of a work, as it would come from a thread.
#[derive(Default)]
pub(crate) struct Later {
    /// Those of each event of the window. Among these one can wait for another that began
    /// before it, as whoever gives the results of a search for those who search.
    tasks: RefCell<Vec<VecDeque<Task>>>,
    /// What came of those that ended.
    events: RefCell<Vec<Event>>,
}

thread_local! {
    /// Those of the test that runs on this thread.
    static LATER: RefCell<Rc<Later>> = RefCell::default();
}

impl Later {
    /// New ones for the test on this thread.
    pub(crate) fn begin() -> Rc<Self> {
        LATER.with_borrow_mut(|later| {
            *later = Rc::default();
            Rc::clone(later)
        })
    }

    /// What begins from now on comes of another event.
    pub(crate) fn next_event(&self) {
        self.tasks.borrow_mut().push(VecDeque::new());
    }

    /// Lets the first task end of the event that `pick` names among so many, if one waits.
    pub(crate) fn let_end(&self, pick: impl FnOnce(usize) -> usize) {
        let task = {
            let mut tasks = self.tasks.borrow_mut();
            tasks.retain(|own| !own.is_empty());
            if tasks.is_empty() {
                return;
            }
            let own = pick(tasks.len());
            tasks[own].pop_front()
        };
        if let Some(task) = task {
            self.events.borrow_mut().extend(task());
        }
    }

    /// Takes what came of those that ended.
    pub(crate) fn events(&self) -> Vec<Event> {
        self.events.take()
    }

    /// Whether none waits and nothing came of one.
    pub(crate) fn is_empty(&self) -> bool {
        self.tasks.borrow().iter().all(VecDeque::is_empty) && self.events.borrow().is_empty()
    }
}

/// A window of this thread waits for the end of a work: what waits here ends.
pub(crate) fn let_all_end() {
    let later = LATER.with_borrow(Rc::clone);
    while later.tasks.borrow().iter().any(|own| !own.is_empty()) {
        later.let_end(|_| 0);
    }
}

/// A platform for tests: files are replaced through the portable fallback,
/// the dialogs give fixed answers, and errors are collected.
#[derive(Default)]
pub(crate) struct TestPlatform {
    /// The disk that the files are on.
    pub(crate) disk: Disk,
    /// The path that the dialog of Save As gives.
    pub(crate) save_as: Option<PathBuf>,
    /// The paths that this dialog suggested.
    pub(crate) suggested: Vec<PathBuf>,
    pub(crate) choice: Option<SaveChoice>,
    /// The names of the files that were asked about before they closed.
    pub(crate) asked: Vec<String>,
    pub(crate) errors: Vec<String>,
    /// The file the open dialog chooses.
    pub(crate) open: Option<PathBuf>,
    pub(crate) clipboard: Option<String>,
    /// Whether another program keeps the clipboard for itself.
    pub(crate) clipboard_is_taken: bool,
    /// The language of the system, which is also that of its region.
    pub(crate) language: Language,
    /// Whether the core asked to close the window.
    pub(crate) closed_window: bool,
    /// The events of the tasks run in the background, for the test to hand
    /// on; the tasks run at once, unless `held` takes them.
    pub(crate) background: Vec<Event>,
    /// The tasks that a test runs itself, later.
    pub(crate) held: Option<Vec<Task>>,
    /// What takes them instead for a test in which windows wait for them.
    pub(crate) later: Option<Rc<Later>>,
    /// The delay last asked for with `wake_after`.
    pub(crate) wake: Option<Duration>,
    /// The context menus shown, each with its entries and point.
    pub(crate) menus: Vec<(Vec<MenuEntry>, (f32, f32))>,
    /// The menus of the title bar shown last, which one opened first, and
    /// whether by a key.
    pub(crate) bar_menus: Option<(Vec<BarMenu>, usize, bool)>,
    /// The paths moved to the trash; the tests delete them.
    pub(crate) trashed: Vec<PathBuf>,
    /// Whether the keys are those of macOS.
    pub(crate) mac_keys: bool,
    /// The folders the core asked to watch last.
    pub(crate) watches: Vec<Watch>,
    /// The windows the core asked to open.
    pub(crate) windows: Vec<Box<dyn App>>,
    /// The windows the core asked to bring to the front.
    pub(crate) raised: Vec<u64>,
    /// Whether the core asked to quit.
    pub(crate) quit: bool,
    /// The installed fonts of one width; none without it.
    pub(crate) fonts: Option<fn() -> Vec<String>>,
    /// Where the window stands, as the platform tells it.
    pub(crate) placement: Option<Placement>,
    /// The events the core sent to other windows, with their numbers.
    pub(crate) posted: Vec<(u64, Event)>,
    /// The waiting command line tools the core released.
    pub(crate) released: Vec<u64>,
    /// The calls to register (true) and unregister (false).
    pub(crate) registered: Vec<bool>,
    /// Whether they change Open With, as on Windows; on macOS the bundle does.
    pub(crate) open_with: bool,
    /// The messages of the boxes with an OK button.
    pub(crate) infos: Vec<String>,
    /// The questions asked, each with the name of its button.
    pub(crate) questions: Vec<(String, String)>,
    /// How many of them were asked with care.
    pub(crate) cares: usize,
    /// Whether the user cancels the questions.
    pub(crate) cancels: bool,
    /// What happens while the next question is open.
    pub(crate) meanwhile: Option<Box<dyn FnOnce()>>,
    /// The programs that were started in terminals.
    pub(crate) programs: Vec<TestProgram>,
    /// Whether no shell can be started.
    pub(crate) is_without_shell: bool,
    /// The first shell in the place of the one called One.
    pub(crate) shell: Option<&'static str>,
    /// What the programs find around them.
    pub(crate) environment: Environment,
    /// What the system says of the computer and of the program.
    pub(crate) facts: Facts,
    /// The folders that were shown in the file manager.
    pub(crate) folders: Vec<PathBuf>,
    /// The addresses that were opened, and what decodes pictures.
    pub(crate) addresses: Vec<String>,
    pub(crate) decoder: Option<Decoder>,
    /// What programs say that a thread starts, by their names, with the number that
    /// they end with; the others do not start. And the commands that began so.
    pub(crate) answers: Arc<Mutex<Vec<(String, String, i32)>>>,
    pub(crate) begun: Arc<Mutex<Vec<String>>>,
    /// The ends of the lines that wait at ports, the next one last.
    pub(crate) ports: Arc<Mutex<Vec<line::Ends>>>,
    /// What came from other threads.
    pub(crate) news: Arc<Mutex<Vec<Event>>>,
    /// What starts the programs of this computer instead, for a test that runs `git`.
    pub(crate) real: Option<Starter>,
    /// The servers as a test plays them; without it nobody answers.
    pub(crate) server: Option<Asker>,
    /// Whether the program lies where a newer one can take its place.
    pub(crate) can_be_updated: bool,
}

/// A program in a terminal as a test plays it: it says what the test has it
/// say, and tells what it gets.
pub(crate) struct TestProgram {
    /// The program with its arguments, the folder that it began in and what
    /// its environment got.
    pub(crate) command: Vec<String>,
    pub(crate) folder: Option<PathBuf>,
    pub(crate) variables: Vec<(String, Option<String>)>,
    input: PipeReader,
    state: Arc<ProgramState>,
}

/// What such a program shares with its terminal.
#[derive(Default)]
pub(crate) struct ProgramState {
    /// The writing end of its output, which its end closes.
    output: Mutex<Option<PipeWriter>>,
    pub(crate) sizes: Mutex<Vec<Size>>,
    /// The name of another program that runs in it.
    pub(crate) runs: Mutex<Option<String>>,
    /// The number that it ends with.
    pub(crate) code: Mutex<i32>,
}

/// Such a program as the editor holds it. It ends when nobody holds it any more,
/// as one does on Windows.
struct HeldProgram(Arc<ProgramState>);

impl ProgramState {
    /// It happens also while a test panics, whose own words count then.
    pub(crate) fn end(&self) {
        let output = self.output.lock();
        output.unwrap_or_else(PoisonError::into_inner).take();
    }

    pub(crate) fn has_ended(&self) -> bool {
        self.output.lock().expect("no panic").is_none()
    }
}

impl Program for HeldProgram {
    fn resize(&self, size: Size) {
        self.0.sizes.lock().expect("no panic").push(size);
    }

    fn runs(&self) -> Option<String> {
        self.0.runs.lock().expect("no panic").clone()
    }

    fn code(&self) -> Option<i32> {
        let has_ended = self.0.has_ended();
        has_ended.then(|| *self.0.code.lock().expect("no panic"))
    }

    fn end(&self) {
        self.0.end();
    }
}

impl Drop for HeldProgram {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl TestProgram {
    fn start(launch: &Launch<'_>) -> (Running, Self) {
        let (input, to_program) = std::io::pipe().expect("a pipe");
        let (from_program, output) = std::io::pipe().expect("a pipe");
        let state = Arc::new(ProgramState {
            output: Mutex::new(Some(output)),
            sizes: Mutex::new(launch.size.into_iter().collect()),
            ..ProgramState::default()
        });
        let running = Running {
            input: Box::new(to_program),
            output: Box::new(from_program),
            errors: None,
            program: Arc::new(HeldProgram(Arc::clone(&state))),
            between: Between::Nothing,
        };
        let program = launch.program.as_os_str();
        let words = std::iter::once(program).chain(launch.arguments.iter().map(|word| &**word));
        let program = Self {
            command: words
                .map(|word| word.to_string_lossy().into_owned())
                .collect(),
            folder: launch.folder.map(Path::to_path_buf),
            variables: launch.variables.to_vec(),
            input,
            state,
        };
        (running, program)
    }

    /// The name of its program without its folder and its ending.
    pub(crate) fn name(&self) -> String {
        let name = Path::new(&self.command[0]).file_stem();
        name.unwrap_or_default().to_string_lossy().into_owned()
    }

    /// What it got up to the end of its input.
    pub(crate) fn got(&mut self) -> String {
        let mut got = String::new();
        self.input.read_to_string(&mut got).expect("a text");
        got
    }

    /// Writes `text` and ends with `code`.
    pub(crate) fn ends(&self, text: &str, code: i32) {
        self.says(text);
        *self.state.code.lock().expect("no panic") = code;
        self.state.end();
    }

    /// The program as a debugger, which a test plays. It goes on when the
    /// editor ends the program, until the test lets go of it.
    pub(crate) fn as_debugger(&self) -> Peer {
        let output = self.state.output.lock().expect("no panic");
        let output = output.as_ref().expect("a program that runs");
        let input = self.input.try_clone().expect("a pipe");
        Peer::over(input, output.try_clone().expect("a pipe"))
    }

    pub(crate) fn state(&self) -> &ProgramState {
        &self.state
    }

    /// Writes `text` on its terminal.
    pub(crate) fn says(&self, text: &str) {
        let mut output = self.state.output.lock().expect("no panic");
        let output = output.as_mut().expect("a program that runs");
        output.write_all(text.as_bytes()).expect("a terminal");
    }

    /// Says `text` and returns what it got since the last call. What it said is
    /// on the screen then: the answer to its question comes once that is read,
    /// and after all that was sent before.
    pub(crate) fn exchange(&mut self, text: &str) -> String {
        const ANSWER: &[u8] = b"\x1B[0n";
        self.says(text);
        self.says("\x1B[5n");
        let mut got = Vec::new();
        while !got.ends_with(ANSWER) {
            let mut byte = [0];
            self.input.read_exact(&mut byte).expect("an answer");
            got.push(byte[0]);
        }
        got.truncate(got.len() - ANSWER.len());
        String::from_utf8(got).expect("a text")
    }

    pub(crate) fn has_ended(&self) -> bool {
        self.state.output.lock().expect("no panic").is_none()
    }
}

impl TestPlatform {
    /// Runs the tasks that were held back on a thread of their own, as the
    /// platform layers do, and holds back no more; the thread gives their
    /// events. It begins a moment later, so that a window that does not wait
    /// for them is ahead of them.
    pub(crate) fn go_on(&mut self) -> JoinHandle<Vec<Event>> {
        let tasks = self.held.take().expect("tasks held back");
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(30));
            tasks.into_iter().filter_map(|task| task()).collect()
        })
    }
}

impl ReplaceFile for TestPlatform {
    fn replace_file(&self, path: &Path, contents: &dyn WriteOut) -> std::io::Result<()> {
        self.disk.replace_file(path, contents)
    }
}

impl Platform for TestPlatform {
    fn file_writer(&self) -> Arc<dyn ReplaceFile + Send + Sync> {
        Arc::new(self.disk.clone())
    }

    fn choose_file_to_open(&mut self) -> Option<PathBuf> {
        self.open.take()
    }

    fn choose_file_to_save(&mut self, suggested: &Path, _every_file: &str) -> Option<PathBuf> {
        self.suggested.push(suggested.to_path_buf());
        self.save_as.clone()
    }

    fn system(&self) -> String {
        "Test 1.0".to_owned()
    }

    /// The tests run an hour ahead of Greenwich.
    fn ahead_of_greenwich(&self, _at: i64) -> i64 {
        3600
    }

    fn ask_to_save(&mut self, question: &SaveQuestion) -> SaveChoice {
        self.asked.push(question.text.clone());
        self.choice.unwrap_or(SaveChoice::Cancel)
    }

    fn confirm(&mut self, question: &str, action: &str, _cancel: &str) -> bool {
        self.questions
            .push((question.to_owned(), action.to_owned()));
        if let Some(happens) = self.meanwhile.take() {
            happens();
        }
        !self.cancels
    }

    fn confirm_with_care(&mut self, question: &str, action: &str, cancel: &str) -> bool {
        self.cares += 1;
        self.confirm(question, action, cancel)
    }

    fn show_error(&mut self, message: &str) {
        self.errors.push(message.to_owned());
    }

    fn show_context_menu(&mut self, entries: &[MenuEntry], at: (f32, f32)) {
        self.menus.push((entries.to_vec(), at));
    }

    fn show_menus(&mut self, menus: Vec<BarMenu>, first: usize, by_key: bool) {
        self.bar_menus = Some((menus, first, by_key));
    }

    fn move_to_trash(&mut self, path: &Path) -> Result<bool, SystemError> {
        if self.cancels {
            return Ok(false);
        }
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        };
        removed?;
        self.trashed.push(path.to_path_buf());
        Ok(true)
    }

    fn has_keys_of_macos(&self) -> bool {
        self.mac_keys
    }

    fn clipboard_text(&mut self) -> Option<String> {
        self.clipboard.clone()
    }

    fn set_clipboard_text(&mut self, text: &str) -> bool {
        if !self.clipboard_is_taken {
            self.clipboard = Some(text.to_owned());
        }
        !self.clipboard_is_taken
    }

    fn shortcut_label(&self, command: Command, language: Language) -> Option<String> {
        let label = match command {
            Command::Save if language == Language::German => "Strg+S",
            Command::Save => "Ctrl+S",
            Command::DuplicateLine => "Ctrl+D",
            Command::ToggleFileTree => "Alt+1",
            Command::ToggleMatchCase => "Alt+C",
            Command::Debug => "Shift+F9",
            _ => return None,
        };
        Some(label.to_owned())
    }

    fn language(&self, chosen: Option<&str>) -> Language {
        let is_swiss = self.language == Language::SwissGerman;
        let region = if is_swiss { "CH" } else { "DE" };
        chosen.map_or(self.language, |tag| Language::from_system(tag, region))
    }

    fn close_window(&mut self) {
        self.closed_window = true;
    }

    fn fonts_of_one_width(&self) -> fn() -> Vec<String> {
        self.fonts.unwrap_or(Vec::new)
    }

    fn run_in_background(&mut self, task: Task) {
        if let Some(later) = &self.later {
            let mut tasks = later.tasks.borrow_mut();
            match tasks.last_mut() {
                Some(own) => own.push_back(task),
                None => tasks.push(VecDeque::from([task])),
            }
            return;
        }
        match &mut self.held {
            Some(held) => held.push(task),
            None => self.background.extend(task()),
        }
    }

    fn wake_after(&mut self, delay: Duration) {
        self.wake = Some(delay);
    }

    fn watch(&mut self, watches: &[Watch]) {
        self.watches = watches.to_vec();
    }

    fn open_window(&mut self, app: Box<dyn App>, _placement: Option<Placement>) {
        self.windows.push(app);
    }

    fn raise_window(&mut self, id: u64) {
        self.raised.push(id);
    }

    fn placement(&self) -> Option<Placement> {
        self.placement
    }

    fn quit(&mut self) {
        self.quit = true;
    }

    fn post_to_window(&mut self, id: u64, event: Event) {
        self.posted.push((id, event));
    }

    fn release_wait(&mut self, wait: u64) {
        self.released.push(wait);
    }

    fn sender(&self) -> Arc<dyn Fn(Event) + Send + Sync> {
        let news = Arc::clone(&self.news);
        Arc::new(move |event| news.lock().expect("no panic").push(event))
    }

    fn shells(&self) -> Vec<Shell> {
        let shell = |name: &&str| Shell {
            name: (*name).to_owned(),
            program: PathBuf::from(name.to_lowercase()),
            arguments: Vec::new(),
        };
        [self.shell.unwrap_or("One"), "Two"]
            .iter()
            .map(shell)
            .collect()
    }

    fn start(&mut self, launch: &Launch<'_>) -> Result<Running, SystemError> {
        if self.is_without_shell {
            return Err(SystemError::Missing);
        }
        let (running, program) = TestProgram::start(launch);
        self.programs.push(program);
        Ok(running)
    }

    fn facts(&self) -> Facts {
        self.facts.clone()
    }

    fn show_folder(&mut self, folder: &Path) -> Result<(), SystemError> {
        self.folders.push(folder.to_path_buf());
        Ok(())
    }

    fn open_address(&mut self, address: &str) -> Result<(), SystemError> {
        self.addresses.push(address.to_owned());
        Ok(())
    }

    fn picture_decoder(&self) -> Option<Decoder> {
        self.decoder
    }

    fn asker(&self) -> Asker {
        let nobody: Asker = Arc::new(|_| Err(SystemError::Unreachable));
        let server = self.server.clone().unwrap_or(nobody);
        Arc::new(move |request| {
            // Where a server leads nobody takes a sign-in along.
            let mut names = request.headers.iter().map(|(name, _)| name.as_str());
            assert!(!request.follows || names.all(|name| name == "User-Agent"));
            server(request)
        })
    }

    fn verifier(&self) -> Verifier {
        crate::updates::tests::verify
    }

    fn can_be_updated(&self) -> bool {
        self.can_be_updated
    }

    fn starter(&self) -> Starter {
        if let Some(real) = &self.real {
            return Arc::clone(real);
        }
        let (answers, begun) = (Arc::clone(&self.answers), Arc::clone(&self.begun));
        Arc::new(move |launch: &Launch<'_>| {
            let (running, program) = TestProgram::start(launch);
            let name = program.name();
            let command = program.command.join(" ");
            begun.lock().expect("no panic").push(command);
            let answers = answers.lock().expect("no panic");
            let answer = answers.iter().find(|(known, ..)| *known == name);
            let (_, text, code) = answer.ok_or(SystemError::Missing)?;
            program.ends(text, *code);
            Ok(running)
        })
    }

    fn environment(&self) -> Arc<dyn Fn() -> Environment + Send + Sync> {
        let environment = self.environment.clone();
        Arc::new(move || environment.clone())
    }

    fn connector(&self) -> Connector {
        let ports = Arc::clone(&self.ports);
        Arc::new(move |_, _| {
            let ends = ports.lock().expect("no panic").pop();
            ends.ok_or_else(|| io::ErrorKind::ConnectionRefused.into())
        })
    }

    fn register(&mut self, on: bool) -> Result<Option<bool>, SystemError> {
        self.registered.push(on);
        Ok(Some(self.open_with))
    }

    fn show_info(&mut self, message: &str) {
        self.infos.push(message.to_owned());
    }
}
