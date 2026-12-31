//! The title bar that the editor draws on Windows: the window keeps the frame
//! of the system, whose part above the client area is gone, and tells the
//! system what lies where in the bar. So the window moves, snaps, fills the
//! screen by a double click and shows its places on the screen over the button
//! for that, as every other one does.
//!
//! The menus of the bar are popup menus of the system, one at a time. While one
//! is open, the system has the messages; a hook of this thread sees them first
//! and goes to another menu for the pointer over its name and for the arrow
//! keys.

use std::cell::RefCell;

use bracefly_core::frame::{Quad, Rect, Viewport};
use bracefly_core::ui::{BarMenu, TitlePart};

use crate::win32::{
    ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, ABM_GETAUTOHIDEBAREX, ABM_GETSTATE, ABS_AUTOHIDE,
    APPBARDATA, CallNextHookEx, ClientToScreen, DefWindowProcW, DestroyMenu, EnableMenuItem,
    EndMenu, GetClientRect, GetCurrentThreadId, GetCursorPos, GetDpiForWindow, GetMenuItemCount,
    GetMenuState, GetMonitorInfoW, GetSubMenu, GetSystemMenu, GetSystemMetricsForDpi, HHOOK, HMENU,
    HTCAPTION, HTCLIENT, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, HTTOP, HTTOPLEFT, HTTOPRIGHT, HWND,
    IsZoomed, LPARAM, LRESULT, MF_BYCOMMAND, MF_BYPOSITION, MF_ENABLED, MF_GRAYED, MF_HILITE,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MSG, MSGF_MENU, MonitorFromRect, POINT, PostMessageW,
    PtInRect, RECT, SC_CLOSE, SC_MAXIMIZE, SC_MINIMIZE, SC_MOVE, SC_RESTORE, SC_SIZE,
    SHAppBarMessage, SM_CXPADDEDBORDER, SM_CYSIZEFRAME, ScreenToClient, SetWindowsHookExW,
    TPM_NOANIMATION, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TPM_VERTICAL, TPMPARAMS,
    TRACK_POPUP_MENU_FLAGS, TrackPopupMenu, TrackPopupMenuEx, UnhookWindowsHookEx, VK_DOWN,
    VK_LEFT, VK_RIGHT, WH_MSGFILTER, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEMOVE,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_SYSCOMMAND, WPARAM,
};
use crate::{build_number, size};

/// The height of the bar, in pixels at 100 %.
pub(crate) const HEIGHT: f32 = 42.0;

/// The first build of Windows 11, which draws the thin edge of a window all around it.
const WHOLE_EDGE: u32 = 22_000;

/// The line at the upper edge of the window that `viewport` shows, one pixel high.
/// Windows 10 draws one at the other three sides only, once the part of the frame above
/// the client area is gone. `None` where the system has it or no edge shows.
pub(crate) fn upper_edge(viewport: &Viewport) -> Option<Quad> {
    lacks_edge(build_number(), viewport.is_maximized).then(|| Quad {
        rect: Rect {
            height: 1.0,
            ..viewport.area()
        },
        color: viewport.appearance.palette().border,
        ..Quad::default()
    })
}

/// Whether the build of Windows with this number draws no upper edge, and the window, which
/// may fill the screen, has one.
fn lacks_edge(build: u32, is_maximized: Option<bool>) -> bool {
    build < WHOLE_EDGE && is_maximized != Some(true)
}

/// How much of an edge of the screen stays free at which a taskbar hides
/// itself, in pixels.
const FREE_EDGE: i32 = 2;

/// How thick the edge is by which `window` changes its size, in pixels.
fn edge(window: HWND) -> i32 {
    // SAFETY: plain queries for a window of this thread.
    unsafe {
        let dpi = GetDpiForWindow(window);
        GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

/// Takes a little off `area`, the client area of a window that fills the
/// screen, at every edge for which `hides` says that a taskbar hides itself
/// there. A window that covers the whole screen counts as one in full screen,
/// over which the taskbar would not come when the pointer goes to the edge.
fn leave_edges(area: &mut RECT, hides: impl Fn(u32) -> bool) {
    let free = |edge| if hides(edge) { FREE_EDGE } else { 0 };
    area.left += free(ABE_LEFT);
    area.top += free(ABE_TOP);
    area.right -= free(ABE_RIGHT);
    area.bottom -= free(ABE_BOTTOM);
}

/// Whether a taskbar hides itself at `edge` of the screen on which most of
/// `area` lies.
fn hides_taskbar(area: &RECT, edge: u32) -> bool {
    // SAFETY: plain queries, whose structures have their sizes and live for the
    // calls.
    unsafe {
        let mut screen = MONITORINFO {
            cbSize: size::<MONITORINFO>(),
            ..MONITORINFO::default()
        };
        let monitor = MonitorFromRect(&raw const *area, MONITOR_DEFAULTTONEAREST);
        let mut bar = APPBARDATA {
            cbSize: size::<APPBARDATA>(),
            uEdge: edge,
            ..APPBARDATA::default()
        };
        GetMonitorInfoW(monitor, &raw mut screen).as_bool() && {
            bar.rc = screen.rcMonitor;
            SHAppBarMessage(ABM_GETAUTOHIDEBAREX, &raw mut bar) != 0
        }
    }
}

/// Whether the taskbars of this system hide themselves at all.
fn have_taskbars_that_hide() -> bool {
    let mut bar = APPBARDATA {
        cbSize: size::<APPBARDATA>(),
        ..APPBARDATA::default()
    };
    // SAFETY: a plain query, whose structure has its size and lives for the
    // call.
    let state = unsafe { SHAppBarMessage(ABM_GETSTATE, &raw mut bar) };
    state & ABS_AUTOHIDE as usize != 0
}

/// Answers `WM_NCCALCSIZE`: the client area reaches up to the top of the
/// window, and in one that fills the screen to the top of that, beyond which
/// the frame lies.
///
/// # Safety
///
/// The parameters must be those of that message for `window`.
pub(crate) unsafe fn client_area(window: HWND, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: the rectangle of the window comes first in both of the forms that
    // the message has, and the system takes back what is left of it.
    unsafe {
        let area = lparam.0 as *mut RECT;
        let whole = *area;
        let answer = DefWindowProcW(window, WM_NCCALCSIZE, wparam, lparam);
        if answer.0 != 0 {
            return answer;
        }
        (*area).top = whole.top;
        if IsZoomed(window).as_bool() {
            (*area).top += edge(window);
            if have_taskbars_that_hide() {
                leave_edges(&mut *area, |edge| hides_taskbar(&whole, edge));
            }
        }
        answer
    }
}

/// The point of the screen that a message about the frame or for an open menu
/// has in `lparam`.
fn point(lparam: LPARAM) -> POINT {
    let half = |bits: isize| {
        #[expect(clippy::cast_possible_truncation, reason = "one half of the parameter")]
        let half = bits as i16;
        i32::from(half)
    };
    POINT {
        x: half(lparam.0),
        y: half(lparam.0 >> 16),
    }
}

/// The same point in the client area of `window`.
pub(crate) fn place(window: HWND, lparam: LPARAM) -> (i32, i32) {
    let mut at = point(lparam);
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ScreenToClient(window, &raw mut at);
    }
    (at.x, at.y)
}

/// Answers `WM_NCHITTEST`, with what `part` says of the title bar for a point
/// of the client area.
///
/// # Safety
///
/// The parameters must be those of that message for `window`.
pub(crate) unsafe fn hit(
    window: HWND,
    wparam: WPARAM,
    lparam: LPARAM,
    part: impl FnOnce((i32, i32)) -> Option<TitlePart>,
) -> LRESULT {
    let answer = |hit: u32| LRESULT(isize::try_from(hit).unwrap_or_default());
    // SAFETY: the caller answers for the parameters; the rectangle lives for
    // the call.
    let (known, area) = unsafe {
        let mut area = RECT::default();
        let _ = GetClientRect(window, &raw mut area);
        (DefWindowProcW(window, WM_NCHITTEST, wparam, lparam), area)
    };
    if known != answer(HTCLIENT) {
        return known;
    }
    let (x, y) = place(window, lparam);
    let part = part((x, y));
    // The upper edge of the window lies in the bar now. The buttons leave it
    // little, because one throws the pointer up there to close a window.
    // SAFETY: a plain query.
    let thick = if unsafe { IsZoomed(window) }.as_bool() {
        0
    } else {
        edge(window)
    };
    let reach = match part {
        Some(TitlePart::Minimize | TitlePart::Maximize | TitlePart::Close) => thick / 4,
        _ => thick,
    };
    answer(if y < reach {
        if x < thick {
            HTTOPLEFT
        } else if x >= area.right - thick {
            HTTOPRIGHT
        } else {
            HTTOP
        }
    } else {
        match part {
            None | Some(TitlePart::Menu) => HTCLIENT,
            Some(TitlePart::Empty) => HTCAPTION,
            Some(TitlePart::Minimize) => HTMINBUTTON,
            Some(TitlePart::Maximize) => HTMAXBUTTON,
            Some(TitlePart::Close) => HTCLOSE,
        }
    })
}

/// Whether `hit`, which a message about the frame has in `wparam`, is one of the
/// three buttons, which the system would draw in its own way when it handled
/// their presses.
pub(crate) fn is_button(hit: WPARAM) -> bool {
    [HTMINBUTTON, HTMAXBUTTON, HTCLOSE]
        .iter()
        .any(|button| hit.0 == *button as usize)
}

/// Does what the button `hit` of `window` is for, as the menu of the window
/// would.
pub(crate) fn press(window: HWND, hit: WPARAM) {
    // SAFETY: a plain query, and a message of the system to a window of this
    // thread.
    unsafe {
        let command = if hit.0 == HTMINBUTTON as usize {
            SC_MINIMIZE
        } else if hit.0 == HTCLOSE as usize {
            SC_CLOSE
        } else if IsZoomed(window).as_bool() {
            SC_RESTORE
        } else {
            SC_MAXIMIZE
        };
        let command = WPARAM(command as usize);
        let _ = PostMessageW(Some(window), WM_SYSCOMMAND, command, LPARAM(0));
    }
}

/// Shows the menu that the system has for `window` where a message about the
/// frame says in `lparam`, and does what is chosen there. The entries that make
/// no sense for the size of the window are dimmed, as the system does it for a
/// title bar of its own.
pub(crate) fn window_menu(window: HWND, lparam: LPARAM) {
    let at = point(lparam);
    // SAFETY: the menu of a window of this thread, which stays the system's.
    unsafe {
        let menu = GetSystemMenu(window, false);
        let is_large = IsZoomed(window).as_bool();
        for (command, can_run) in [
            (SC_RESTORE, is_large),
            (SC_MOVE, !is_large),
            (SC_SIZE, !is_large),
            (SC_MAXIMIZE, !is_large),
        ] {
            let state = if can_run { MF_ENABLED } else { MF_GRAYED };
            let _ = EnableMenuItem(menu, command, MF_BYCOMMAND | state);
        }
        let how = TPM_RETURNCMD | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, how, at.x, at.y, None, window, None).0;
        if let Ok(command @ 1..) = usize::try_from(chosen) {
            let _ = PostMessageW(Some(window), WM_SYSCOMMAND, WPARAM(command), LPARAM(0));
        }
    }
}

/// The menus of the bar while one of them is open.
struct Bar {
    /// The names on the screen.
    names: Vec<RECT>,
    open: usize,
    /// The menu that is open.
    menu: HMENU,
    /// Where the pointer was when it opened: the system repeats the place of a
    /// pointer at rest, which goes nowhere.
    pointer: POINT,
    /// The menu to open next, and whether a key asks for it.
    next: Option<(usize, bool)>,
}

/// Whether the chosen entry of `menu` opens a menu of its own, and whether an
/// entry of that one is chosen.
fn chosen_in(menu: HMENU) -> (bool, bool) {
    // SAFETY: plain questions about a menu of this thread; one that is gone has
    // no entries.
    let chosen = |menu: HMENU| unsafe {
        let entries = u32::try_from(GetMenuItemCount(Some(menu))).unwrap_or(0);
        let is_chosen = |entry: &u32| GetMenuState(menu, *entry, MF_BYPOSITION) & MF_HILITE.0 != 0;
        (0..entries).find(is_chosen)
    };
    let own = chosen(menu).and_then(|entry| i32::try_from(entry).ok());
    // SAFETY: as above.
    let own = own.map(|entry| unsafe { GetSubMenu(menu, entry) });
    match own.filter(|own| !own.is_invalid()) {
        Some(own) => (true, chosen(own).is_some()),
        None => (false, false),
    }
}

impl Bar {
    /// Looks at `message`, which the open menu is about to get; returns whether
    /// that menu closes instead.
    fn sees(&mut self, message: &MSG) -> bool {
        let is_on = |at: POINT| {
            let mut names = self.names.iter();
            // SAFETY: the rectangle lives for the call.
            names.position(|name| unsafe { PtInRect(name, at) }.as_bool())
        };
        let count = self.names.len();
        match message.message {
            WM_MOUSEMOVE => {
                let at = point(message.lParam);
                if (at.x, at.y) == (self.pointer.x, self.pointer.y) {
                    return false;
                }
                let other = is_on(at).filter(|name| *name != self.open);
                self.next = other.map(|name| (name, false));
                self.next.is_some()
            }
            // A press on the name of the open menu closes it, and would open it
            // again when the window got it.
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                let name = is_on(point(message.lParam));
                let other = name.filter(|name| *name != self.open);
                self.next = other.map(|name| (name, false));
                name.is_some()
            }
            WM_KEYDOWN => {
                let is_right = message.wParam.0 == usize::from(VK_RIGHT.0);
                if !is_right && message.wParam.0 != usize::from(VK_LEFT.0) {
                    return false;
                }
                // The arrow into the menu of an entry and the one back out of it
                // are for the open menu.
                let (opens_one, is_inside) = chosen_in(self.menu);
                if (is_right && opens_one && !is_inside) || (!is_right && is_inside) {
                    return false;
                }
                let step = if is_right { 1 } else { count - 1 };
                self.next = Some(((self.open + step) % count, true));
                true
            }
            _ => false,
        }
    }
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}

/// The hook that sees the messages of an open menu.
unsafe extern "system" fn watch(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if u32::try_from(code) == Ok(MSGF_MENU) {
        // SAFETY: with this code the system passes a message.
        let message = unsafe { &*(lparam.0 as *const MSG) };
        let closes = BAR.with_borrow_mut(|bar| bar.as_mut().is_some_and(|bar| bar.sees(message)));
        if closes {
            // SAFETY: ends the menu of this thread.
            unsafe {
                let _ = EndMenu();
            }
            return LRESULT(1);
        }
    }
    // SAFETY: hands on what the system passed.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// The hook while it is set.
struct Watched(HHOOK);

impl Watched {
    fn begin() -> Option<Self> {
        // SAFETY: a hook of this thread alone, whose function lives for the
        // whole program.
        let hook =
            unsafe { SetWindowsHookExW(WH_MSGFILTER, Some(watch), None, GetCurrentThreadId()) };
        hook.ok().map(Self)
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        // SAFETY: the hook that was set.
        unsafe {
            let _ = UnhookWindowsHookEx(self.0);
        }
        BAR.set(None);
    }
}

/// Opens the menus of the bar of `window`, the one with the number `first`
/// first, until the user chooses an entry or closes them; returns the chosen
/// entry by the menu and its number there. `make` gives the menu of a number,
/// and `tell` learns which one is open. With `by_key` the first entry is
/// chosen.
pub(crate) fn run(
    window: HWND,
    menus: &[BarMenu],
    first: usize,
    mut by_key: bool,
    make: impl Fn(usize) -> Option<HMENU>,
    tell: impl Fn(Option<usize>),
) -> Option<(usize, i32)> {
    let _watched = Watched::begin()?;
    let names: Vec<RECT> = menus.iter().map(|menu| on_screen(window, menu)).collect();
    let mut open = first.min(names.len().checked_sub(1)?);
    let mut flags = TRACK_POPUP_MENU_FLAGS::default();
    loop {
        let menu = make(open)?;
        tell(Some(open));
        let mut pointer = POINT::default();
        // SAFETY: the menu belongs to this thread, and everything that is
        // passed lives for the calls.
        let chosen = unsafe {
            let _ = GetCursorPos(&raw mut pointer);
            BAR.set(Some(Bar {
                names: names.clone(),
                open,
                menu,
                pointer,
                next: None,
            }));
            if by_key {
                let down = WPARAM(usize::from(VK_DOWN.0));
                let _ = PostMessageW(Some(window), WM_KEYDOWN, down, LPARAM(1));
            }
            let around = TPMPARAMS {
                cbSize: size::<TPMPARAMS>(),
                rcExclude: names[open],
            };
            let how = (TPM_RETURNCMD | TPM_NONOTIFY | TPM_VERTICAL | flags).0;
            let (x, y) = (names[open].left, names[open].bottom);
            TrackPopupMenuEx(menu, how, x, y, window, Some(&raw const around)).0
        };
        let next = BAR.with_borrow_mut(|bar| bar.take().and_then(|bar| bar.next));
        // SAFETY: the menu that was made for this round.
        unsafe {
            let _ = DestroyMenu(menu);
        }
        let Some(next) = next.filter(|_| chosen == 0) else {
            tell(None);
            return (chosen != 0).then_some((open, chosen));
        };
        // They follow each other at once.
        flags = TPM_NOANIMATION;
        (open, by_key) = next;
    }
}

/// Where the name of `menu` stands on the screen.
fn on_screen(window: HWND, menu: &BarMenu) -> RECT {
    let area = menu.area;
    #[expect(
        clippy::cast_possible_truncation,
        reason = "pixel positions of a window"
    )]
    let [mut from, mut to] = [
        (area.x, area.y),
        (area.x + area.width, area.y + area.height),
    ]
    .map(|(x, y)| POINT {
        x: x.round() as i32,
        y: y.round() as i32,
    });
    // SAFETY: a window of this thread.
    unsafe {
        let _ = ClientToScreen(window, &raw mut from);
        let _ = ClientToScreen(window, &raw mut to);
    }
    RECT {
        left: from.x,
        top: from.y,
        right: to.x,
        bottom: to.y,
    }
}

#[cfg(test)]
mod tests {
    use super::{Bar, have_taskbars_that_hide, hides_taskbar, is_button, lacks_edge, leave_edges};
    use crate::size;
    use crate::win32::{
        ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABE_TOP, AppendMenuW, CreatePopupMenu, DeleteMenu,
        DestroyMenu, HMENU, HTCAPTION, HTCLOSE, HTMAXBUTTON, HTMINBUTTON, LPARAM, MENUITEMINFOW,
        MF_BYPOSITION, MF_POPUP, MF_STRING, MFS_HILITE, MIIM_STATE, MSG, POINT, RECT,
        SetMenuItemInfoW, VK_DOWN, VK_LEFT, VK_RIGHT, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE,
        WPARAM, w,
    };

    #[test]
    fn windows_10_gets_a_line_at_the_upper_edge() {
        assert!(lacks_edge(19_045, Some(false)));
        assert!(!lacks_edge(19_045, Some(true)));
        assert!(!lacks_edge(22_000, Some(false)));
    }

    /// Three names side by side on a screen left of the first one, the second
    /// of them open, with the pointer at rest over the third.
    fn bar() -> Bar {
        let name = |left: i32| RECT {
            left,
            top: 10,
            right: left + 50,
            bottom: 40,
        };
        Bar {
            names: vec![name(-500), name(-450), name(-400)],
            open: 1,
            menu: HMENU::default(),
            pointer: POINT { x: -380, y: 20 },
            next: None,
        }
    }

    fn message(message: u32, wparam: u16, (x, y): (i16, i16)) -> MSG {
        let [x, y] = [x, y].map(|half| isize::from(half.cast_unsigned().cast_signed()));
        MSG {
            message,
            wParam: WPARAM(usize::from(wparam)),
            lParam: LPARAM((y << 16) | (x & 0xFFFF)),
            ..MSG::default()
        }
    }

    /// Whether the open menu closes for a message, and which one opens next.
    fn seen(kind: u32, wparam: u16, at: (i16, i16)) -> (bool, Option<(usize, bool)>) {
        let mut bar = bar();
        let closes = bar.sees(&message(kind, wparam, at));
        (closes, bar.next)
    }

    #[test]
    fn a_large_window_leaves_the_edges_free_at_which_a_taskbar_hides() {
        let screen = RECT {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        };
        let left = |hidden: &[u32]| {
            let mut area = screen;
            leave_edges(&mut area, |edge| hidden.contains(&edge));
            [
                area.left - screen.left,
                area.top - screen.top,
                screen.right - area.right,
                screen.bottom - area.bottom,
            ]
        };
        assert_eq!(left(&[]), [0; 4]);
        assert_eq!(left(&[ABE_BOTTOM]), [0, 0, 0, 2]);
        assert_eq!(left(&[ABE_LEFT]), [2, 0, 0, 0]);
        assert_eq!(left(&[ABE_TOP, ABE_RIGHT]), [0, 2, 2, 0]);
        // Without a taskbar that hides itself no edge has one.
        let edges = [ABE_LEFT, ABE_TOP, ABE_RIGHT, ABE_BOTTOM];
        let main = RECT {
            left: 0,
            top: 0,
            right: 100,
            bottom: 100,
        };
        let any = edges.iter().any(|edge| hides_taskbar(&main, *edge));
        assert!(!any || have_taskbars_that_hide());
    }

    #[test]
    fn the_arrow_keys_go_round_the_menus() {
        assert_eq!(
            seen(WM_KEYDOWN, VK_RIGHT.0, (0, 0)),
            (true, Some((2, true)))
        );
        assert_eq!(seen(WM_KEYDOWN, VK_LEFT.0, (0, 0)), (true, Some((0, true))));
        assert_eq!(seen(WM_KEYDOWN, VK_DOWN.0, (0, 0)), (false, None));
        let mut last = bar();
        last.open = 2;
        last.sees(&message(WM_KEYDOWN, VK_RIGHT.0, (0, 0)));
        assert_eq!(last.next, Some((0, true)));
    }

    /// Marks the entry `entry` of `menu` as the chosen one.
    fn choose(menu: HMENU, entry: u32) {
        let state = MENUITEMINFOW {
            cbSize: size::<MENUITEMINFOW>(),
            fMask: MIIM_STATE,
            fState: MFS_HILITE,
            ..MENUITEMINFOW::default()
        };
        // SAFETY: a menu of the test, and a structure that says its size.
        unsafe { SetMenuItemInfoW(menu, entry, true, &raw const state) }.expect("an entry");
    }

    #[test]
    fn an_entry_with_a_menu_of_its_own_keeps_the_arrow_there_and_back() {
        // SAFETY: menus of the test, the inner one goes with the outer one.
        let (outer, inner) = unsafe {
            let (outer, inner) = (CreatePopupMenu(), CreatePopupMenu());
            let (outer, inner) = (outer.expect("a menu"), inner.expect("a menu"));
            AppendMenuW(outer, MF_STRING, 1, w!("one")).expect("an entry");
            AppendMenuW(outer, MF_POPUP, inner.0 as usize, w!("two")).expect("an entry");
            AppendMenuW(inner, MF_STRING, 2, w!("three")).expect("an entry");
            (outer, inner)
        };
        let next = |key: u16| {
            let mut bar = Bar {
                menu: outer,
                ..bar()
            };
            bar.sees(&message(WM_KEYDOWN, key, (0, 0)));
            bar.next.map(|(menu, _)| menu)
        };
        choose(outer, 0);
        assert_eq!((next(VK_RIGHT.0), next(VK_LEFT.0)), (Some(2), Some(0)));
        // Of several the first one counts, so the other goes first.
        // SAFETY: as above.
        unsafe { DeleteMenu(outer, 0, MF_BYPOSITION) }.expect("an entry");
        choose(outer, 0);
        assert_eq!((next(VK_RIGHT.0), next(VK_LEFT.0)), (None, Some(0)));
        // Inside of it Left goes back, and Right on to the next menu of the bar.
        choose(inner, 0);
        assert_eq!((next(VK_RIGHT.0), next(VK_LEFT.0)), (Some(2), None));
        // SAFETY: as above.
        unsafe { DestroyMenu(outer) }.expect("a menu");
    }

    #[test]
    fn the_pointer_over_another_name_opens_it_and_one_at_rest_does_not() {
        assert_eq!(seen(WM_MOUSEMOVE, 0, (-480, 20)), (true, Some((0, false))));
        assert_eq!(seen(WM_MOUSEMOVE, 0, (-379, 20)), (true, Some((2, false))));
        for (x, y) in [(-380, 20), (-430, 20), (-430, 60), (100, 20)] {
            assert_eq!(seen(WM_MOUSEMOVE, 0, (x, y)), (false, None), "{x} {y}");
        }
    }

    #[test]
    fn a_press_on_the_open_name_closes_it_and_one_on_another_goes_there() {
        assert_eq!(seen(WM_LBUTTONDOWN, 0, (-430, 20)), (true, None));
        assert_eq!(
            seen(WM_LBUTTONDOWN, 0, (-380, 20)),
            (true, Some((2, false)))
        );
        // One in the menu itself, or beside everything, is the system's.
        assert_eq!(seen(WM_LBUTTONDOWN, 0, (-430, 80)), (false, None));
    }

    #[test]
    fn only_the_three_buttons_are_drawn_by_the_editor() {
        for (hit, expected) in [
            (HTMINBUTTON, true),
            (HTMAXBUTTON, true),
            (HTCLOSE, true),
            (HTCAPTION, false),
        ] {
            assert_eq!(is_button(WPARAM(hit as usize)), expected);
        }
    }
}
