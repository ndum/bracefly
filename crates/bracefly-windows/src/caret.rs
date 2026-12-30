//! Where the cursor is, for Windows and other programs.
//!
//! The editor draws its cursor itself, so nobody else would know where one
//! types. There are three places to look for it: the caret of the thread, which
//! the editor never shows and other programs find; the answer to a question,
//! which Windows puts to the window with the keys, as for its emoji panel; and
//! the place of a composition, where an input method shows what is typed.

use std::cell::Cell;

use bracefly_core::composition::Composition;
use bracefly_core::frame::{Caret as Shown, Rect};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::Ime::{
    CANDIDATEFORM, CFS_CANDIDATEPOS, CFS_EXCLUDE, CFS_POINT, COMPOSITIONFORM, IMECHARPOSITION,
    IMR_QUERYCHARPOSITION, ImmGetContext, ImmReleaseContext, ImmSetCandidateWindow,
    ImmSetCompositionWindow,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateCaret, DestroyCaret, GetClientRect, InSendMessage, SetCaretPos,
};

/// A cursor in whole pixels, from the top left corner of the client area.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    corner: POINT,
    size: (i32, i32),
}

impl From<Rect> for Place {
    fn from(rect: Rect) -> Self {
        #[expect(clippy::cast_possible_truncation, reason = "pixels of a window")]
        let whole = |pixels: f32| pixels.round() as i32;
        Self {
            corner: POINT {
                x: whole(rect.x),
                y: whole(rect.y),
            },
            size: (whole(rect.width), whole(rect.height)),
        }
    }
}

/// A cursor, and where that stands which an input method composes at it; without such a
/// thing that is the cursor as well.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Places {
    cursor: Place,
    composed: Place,
    /// The part of the composition for which there are proposals.
    chosen: Place,
}

impl Places {
    fn new(shown: Shown, composed: Option<&Composition>) -> Self {
        let selected = composed.map_or(0..0, Composition::selected);
        // While one only types, the proposals are for all of it.
        let chosen = if selected.is_empty() {
            0
        } else {
            selected.start
        };
        Self {
            cursor: shown.rect.into(),
            composed: shown.composed.unwrap_or(shown.rect).into(),
            chosen: place_of(shown, composed, chosen).into(),
        }
    }
}

/// Where the letter `at` of a composition stands, in units of UTF-16, or the cursor without
/// a composition.
fn place_of(shown: Shown, composed: Option<&Composition>, at: usize) -> Rect {
    match (shown.composed, composed) {
        (Some(area), Some(composed)) => composed.place_of(at..at + 1, area),
        _ => shown.rect,
    }
}

/// What a window knows of its cursor. Windows can put its question while it is
/// told something, so nothing here is borrowed for a change.
#[derive(Debug, Default)]
pub(crate) struct Caret {
    /// The cursor of the last frame that typing goes to.
    cursor: Cell<Option<Shown>>,
    /// What Windows knows of it, while this window has the keys.
    told: Cell<Option<Places>>,
    has_keys: Cell<bool>,
}

impl Caret {
    /// A frame of `window` has the cursor that typing goes to at `cursor`, or
    /// shows none, with what is `composed` at it.
    pub(crate) fn follow(
        &self,
        window: HWND,
        cursor: Option<Shown>,
        composed: Option<&Composition>,
    ) {
        self.cursor.set(cursor);
        self.tell(window, composed);
    }

    /// `window` got the keys, or loses them. Nothing is composed then.
    pub(crate) fn have_keys(&self, window: HWND, has_keys: bool) {
        self.has_keys.set(has_keys);
        self.tell(window, None);
    }

    /// Tells Windows what it does not know yet, and nothing else: the caret can
    /// belong to another window by now.
    fn tell(&self, window: HWND, composed: Option<&Composition>) {
        let shown = self.cursor.get().filter(|_| self.has_keys.get());
        let wanted = shown.map(|shown| Places::new(shown, composed));
        let told = self.told.replace(wanted);
        if wanted == told {
            return;
        }
        // Without a cursor an input method has a place of its own.
        let mut composition = COMPOSITIONFORM::default();
        // SAFETY: a window of this thread, plain numbers, and a structure that
        // outlives the call.
        unsafe {
            let mut proposals = None;
            if let Some(Places {
                cursor,
                composed,
                chosen,
            }) = wanted
            {
                let (corner, size) = (cursor.corner, cursor.size);
                // A new caret takes the place of the one before.
                if told.is_none_or(|told| told.cursor.size != size) {
                    let _ = CreateCaret(window, None, size.0, size.1);
                }
                let _ = SetCaretPos(corner.x, corner.y);
                composition.dwStyle = CFS_POINT;
                composition.ptCurrentPos = composed.corner;
                // The proposals cover nothing of what they are for.
                let POINT { x, y } = composed.corner;
                proposals = Some(CANDIDATEFORM {
                    dwIndex: 0,
                    dwStyle: CFS_EXCLUDE,
                    ptCurrentPos: chosen.corner,
                    rcArea: RECT {
                        left: x,
                        top: y,
                        right: x + composed.size.0,
                        bottom: y + composed.size.1,
                    },
                });
            } else {
                let _ = DestroyCaret();
            }
            let context = ImmGetContext(window);
            if !context.is_invalid() {
                let _ = ImmSetCompositionWindow(context, &raw const composition);
                if let Some(proposals) = proposals {
                    // Those for Chinese take their place out of another form.
                    if is_chinese(GetKeyboardLayout(0).0.addr()) {
                        let place = CANDIDATEFORM {
                            dwStyle: CFS_CANDIDATEPOS,
                            ..proposals
                        };
                        let _ = ImmSetCandidateWindow(context, &raw const place);
                    }
                    let _ = ImmSetCandidateWindow(context, &raw const proposals);
                }
                let _ = ImmReleaseContext(window, context);
            }
        }
    }

    /// Answers the question of an input method or the emoji panel for the place
    /// of the cursor or of a letter of what is `composed`, on the screen;
    /// returns whether it was that question and there is one.
    ///
    /// # Safety
    ///
    /// `wparam` and `lparam` must come with a `WM_IME_REQUEST` for `window`.
    pub(crate) unsafe fn answer(
        &self,
        window: HWND,
        wparam: WPARAM,
        lparam: LPARAM,
        composed: Option<&Composition>,
    ) -> bool {
        let Some(shown) = self.cursor.get().filter(|_| self.has_keys.get()) else {
            return false;
        };
        let answer = lparam.0 as *mut IMECHARPOSITION;
        // SAFETY: a question about the message that is handled now. An input method asks on
        // the thread of the window itself. The address of another program would be one of
        // its memory, and here anything can lie there.
        let is_of_others = unsafe { InSendMessage() }.as_bool();
        if wparam.0 != IMR_QUERYCHARPOSITION as usize || answer.is_null() || is_of_others {
            return false;
        }
        // SAFETY: with this question comes a structure for the answer, which
        // says how large it is.
        unsafe {
            if ((*answer).dwSize as usize) < size_of::<IMECHARPOSITION>() {
                return false;
            }
            let letter = (*answer).dwCharPos as usize;
            let Place { mut corner, size } = place_of(shown, composed, letter).into();
            let mut area = RECT::default();
            let mut origin = POINT::default();
            let _ = GetClientRect(window, &raw mut area);
            let _ = ClientToScreen(window, &raw mut origin);
            let _ = ClientToScreen(window, &raw mut corner);
            (*answer).pt = corner;
            (*answer).cLineHeight = size.1.cast_unsigned();
            (*answer).rcDocument = RECT {
                left: origin.x,
                top: origin.y,
                right: origin.x + area.right,
                bottom: origin.y + area.bottom,
            };
        }
        true
    }
}

/// Whether the keyboard with the number `layout` is one for Chinese.
const fn is_chinese(layout: usize) -> bool {
    // The low ten bits of it are the language without its region, and 4 is LANG_CHINESE.
    layout & 0x3FF == 4
}

#[cfg(test)]
mod tests {
    use super::{Caret, is_chinese};
    use crate::hidden::HiddenWindow;
    use crate::size;
    use bracefly_core::composition::Composition;
    use bracefly_core::frame::{Caret as Shown, Rect};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::Ime::{
        CANDIDATEFORM, CFS_DEFAULT, CFS_EXCLUDE, CFS_POINT, COMPOSITIONFORM, IMECHARPOSITION,
        IMR_CANDIDATEWINDOW, IMR_QUERYCHARPOSITION, ImmGetCandidateWindow, ImmGetCompositionWindow,
        ImmGetContext, ImmReleaseContext,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GUITHREADINFO, GetClientRect, GetGUIThreadInfo};

    const CURSOR: Rect = Rect {
        x: 120.0,
        y: 47.6,
        width: 3.0,
        height: 24.0,
    };

    /// The caret of this thread as other programs see it: whose it is, and its
    /// left, top, right and bottom edge.
    fn seen() -> Option<(HWND, [i32; 4])> {
        let mut info = GUITHREADINFO {
            cbSize: size::<GUITHREADINFO>(),
            ..GUITHREADINFO::default()
        };
        // SAFETY: a thread that runs, and a structure with its size.
        unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &raw mut info) }.expect("an answer");
        let edges = info.rcCaret;
        let edges = [edges.left, edges.top, edges.right, edges.bottom];
        (!info.hwndCaret.is_invalid()).then_some((info.hwndCaret, edges))
    }

    /// Where a composition in `window` begins, if the window says so.
    fn composition(window: HWND) -> Option<(i32, i32)> {
        let mut form = COMPOSITIONFORM::default();
        // SAFETY: a window of this thread, and a structure for the answer.
        unsafe {
            let context = ImmGetContext(window);
            assert!(!context.is_invalid(), "Windows has no input methods");
            assert!(ImmGetCompositionWindow(context, &raw mut form).as_bool());
            let _ = ImmReleaseContext(window, context);
        }
        assert!([CFS_DEFAULT, CFS_POINT].contains(&form.dwStyle));
        (form.dwStyle == CFS_POINT).then_some((form.ptCurrentPos.x, form.ptCurrentPos.y))
    }

    #[test]
    fn other_programs_see_the_cursor_of_the_window_with_the_keys() {
        let (window, other) = (HiddenWindow::new(), HiddenWindow::new());
        let is = |edges| Some((window.0, edges));
        let caret = Caret::default();
        // Without the keys it is only noted.
        caret.follow(window.0, Some(CURSOR.into()), None);
        assert_eq!(seen(), None);
        caret.have_keys(window.0, true);
        assert_eq!(seen(), is([120, 48, 123, 72]));
        assert_eq!(composition(window.0), Some((120, 48)));
        let further = Rect { x: 131.0, ..CURSOR };
        caret.follow(window.0, Some(further.into()), None);
        assert_eq!(seen(), is([131, 48, 134, 72]));
        assert_eq!(composition(window.0), Some((131, 48)));
        // A larger font.
        let larger = Rect {
            width: 4.0,
            height: 30.0,
            ..further
        };
        caret.follow(window.0, Some(larger.into()), None);
        assert_eq!(seen(), is([131, 48, 135, 78]));
        // Scrolled out of sight, and back.
        caret.follow(window.0, None, None);
        assert_eq!((seen(), composition(window.0)), (None, None));
        caret.follow(window.0, Some(CURSOR.into()), None);
        assert_eq!(seen(), is([120, 48, 123, 72]));
        // Another window takes the keys, and gives them back without a frame
        // in between.
        caret.have_keys(window.0, false);
        assert_eq!(seen(), None);
        let second = Caret::default();
        second.have_keys(other.0, true);
        second.follow(other.0, Some(further.into()), None);
        assert_eq!(seen(), Some((other.0, [131, 48, 134, 72])));
        // A frame of the window behind leaves it there.
        caret.follow(window.0, Some(larger.into()), None);
        assert_eq!(seen(), Some((other.0, [131, 48, 134, 72])));
        second.have_keys(other.0, false);
        caret.have_keys(window.0, true);
        assert_eq!(seen(), is([131, 48, 135, 78]));
        caret.have_keys(window.0, false);
        assert_eq!(seen(), None);
    }

    /// The proposals of an input method stand beside what they are for, and not at the cursor
    /// in it: the part that one chooses, or all of it while one types.
    #[test]
    fn a_composition_has_its_proposals_beside_it() {
        let window = HiddenWindow::new();
        let caret = Caret::default();
        caret.have_keys(window.0, true);
        let shown = |composed| Shown {
            rect: CURSOR,
            composed,
        };
        let area = Rect {
            x: 88.0,
            width: 64.0,
            ..CURSOR
        };
        // Four signs of two cells each, of which the last two are chosen.
        let text = "\u{65E5}\u{672C}\u{8A9E}\u{6587}";
        let typed = Composition::new(text, 0..0, 4);
        let converted = Composition::new(text, 2..4, 2);
        let proposals = || {
            let mut form = CANDIDATEFORM::default();
            // SAFETY: a window of this thread, and a structure for the answer.
            unsafe {
                let context = ImmGetContext(window.0);
                assert!(ImmGetCandidateWindow(context, 0, &raw mut form).as_bool());
                let _ = ImmReleaseContext(window.0, context);
            }
            assert_eq!(form.dwStyle, CFS_EXCLUDE);
            let RECT {
                left,
                top,
                right,
                bottom,
            } = form.rcArea;
            let at = form.ptCurrentPos;
            ([left, top, right, bottom], (at.x, at.y))
        };
        let own = [120, 48, 123, 72];
        caret.follow(window.0, Some(shown(None)), None);
        assert_eq!(proposals(), (own, (120, 48)));
        // The frame with it is not there yet.
        caret.follow(window.0, Some(shown(None)), typed.as_ref());
        assert_eq!(proposals(), (own, (120, 48)));
        caret.follow(window.0, Some(shown(Some(area))), typed.as_ref());
        assert_eq!(proposals(), ([88, 48, 152, 72], (88, 48)));
        assert_eq!(composition(window.0), Some((88, 48)));
        assert_eq!(seen(), Some((window.0, own)));
        // The same place with another part of it is news.
        caret.follow(window.0, Some(shown(Some(area))), converted.as_ref());
        assert_eq!(proposals(), ([88, 48, 152, 72], (120, 48)));
        // The newer input methods ask for the place of each letter instead.
        let place = |letter, composed: &Option<Composition>| {
            let mut answer = IMECHARPOSITION {
                dwSize: size::<IMECHARPOSITION>(),
                dwCharPos: letter,
                ..IMECHARPOSITION::default()
            };
            let (request, lparam) = (IMR_QUERYCHARPOSITION, LPARAM(&raw mut answer as isize));
            let request = WPARAM(request as usize);
            let mut origin = POINT::default();
            // SAFETY: a structure for the answer that says its size, and a window of this
            // thread.
            unsafe {
                assert!(caret.answer(window.0, request, lparam, composed.as_ref()));
                let _ = ClientToScreen(window.0, &raw mut origin);
            }
            assert_eq!(answer.cLineHeight, 24);
            (answer.pt.x - origin.x, answer.pt.y - origin.y)
        };
        assert_eq!(place(0, &converted), (88, 48));
        assert_eq!(place(1, &converted), (104, 48));
        assert_eq!(place(4, &converted), (152, 48));
        assert_eq!(place(9, &converted), (152, 48));
        assert_eq!(place(3, &None), (120, 48));
        caret.have_keys(window.0, false);
    }

    #[test]
    fn chinese_is_known_with_every_region() {
        // Mainland China and Taiwan, then Japan, Korea and Swiss German.
        assert!([0x0804_0804, 0x0404_0404].into_iter().all(is_chinese));
        let others = [0x0411_0411, 0x0412_0412, 0x0807_0807];
        assert!(!others.into_iter().any(is_chinese));
    }

    #[test]
    fn the_emoji_panel_and_input_methods_get_the_place_on_the_screen() {
        let window = HiddenWindow::new();
        let caret = Caret::default();
        let size = size::<IMECHARPOSITION>();
        let ask = |request: u32, size| {
            let mut answer = IMECHARPOSITION {
                dwSize: size,
                ..IMECHARPOSITION::default()
            };
            let place = LPARAM((&raw mut answer) as isize);
            // SAFETY: the structure of this question, or none that is read.
            let is_answered =
                unsafe { caret.answer(window.0, WPARAM(request as usize), place, None) };
            is_answered.then_some(answer)
        };
        let where_is_it = || ask(IMR_QUERYCHARPOSITION, size);
        caret.follow(window.0, Some(CURSOR.into()), None);
        assert_eq!(where_is_it(), None, "typing goes to another window");
        caret.have_keys(window.0, true);
        // The window has a frame, so its corner is not that of its text.
        let (mut corner, mut area) = (POINT::default(), RECT::default());
        // SAFETY: a window of this thread, and structures for the answers.
        unsafe {
            assert!(ClientToScreen(window.0, &raw mut corner).as_bool());
            GetClientRect(window.0, &raw mut area).expect("its size");
        }
        assert!(corner.x > 0 && corner.y > 0 && area.right > 0);
        let wanted = IMECHARPOSITION {
            dwSize: size,
            dwCharPos: 0,
            pt: POINT {
                x: corner.x + 120,
                y: corner.y + 48,
            },
            cLineHeight: 24,
            rcDocument: RECT {
                left: corner.x,
                top: corner.y,
                right: corner.x + area.right,
                bottom: corner.y + area.bottom,
            },
        };
        assert_eq!(where_is_it(), Some(wanted));
        assert_eq!(ask(IMR_CANDIDATEWINDOW, size), None, "another question");
        assert_eq!(ask(IMR_QUERYCHARPOSITION, size - 4), None, "no room for it");
        caret.follow(window.0, None, None);
        assert_eq!(where_is_it(), None, "out of sight");
        caret.have_keys(window.0, false);
    }
}
