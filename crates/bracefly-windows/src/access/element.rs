//! A window and its parts as UI Automation knows them. Every answer comes from the
//! description that the window left, so that no thread waits for another.
#![expect(
    non_upper_case_globals,
    reason = "the constants of UI Automation have names of their own"
)]

use std::sync::Arc;

use bracefly_core::access::{Act, Node, Part, Role, Span, Window};
use bracefly_core::frame::Rect;
use windows::Win32::Foundation::{E_INVALIDARG, E_POINTER};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    ExpandCollapseState, ExpandCollapseState_Collapsed, ExpandCollapseState_Expanded,
    ExpandCollapseState_LeafNode, HeadingLevel_None, HeadingLevel1, IExpandCollapseProvider,
    IExpandCollapseProvider_Impl, IInvokeProvider, IInvokeProvider_Impl,
    IRawElementProviderFragment, IRawElementProviderFragment_Impl, IRawElementProviderFragmentRoot,
    IRawElementProviderFragmentRoot_Impl, IRawElementProviderSimple,
    IRawElementProviderSimple_Impl, IScrollItemProvider, IScrollItemProvider_Impl,
    ISelectionItemProvider, ISelectionItemProvider_Impl, ISelectionProvider,
    ISelectionProvider_Impl, ITextProvider_Impl, ITextProvider2, ITextProvider2_Impl,
    ITextRangeProvider, IToggleProvider, IToggleProvider_Impl, IValueProvider, IValueProvider_Impl,
    NavigateDirection, NavigateDirection_FirstChild, NavigateDirection_LastChild,
    NavigateDirection_NextSibling, NavigateDirection_Parent, NavigateDirection_PreviousSibling,
    Polite, ProviderOptions, ProviderOptions_ServerSideProvider, SupportedTextSelection,
    SupportedTextSelection_Single, ToggleState, ToggleState_Off, ToggleState_On,
    UIA_AcceleratorKeyPropertyId, UIA_ButtonControlTypeId, UIA_CONTROLTYPE_ID,
    UIA_CheckBoxControlTypeId, UIA_ClassNamePropertyId, UIA_ComboBoxControlTypeId,
    UIA_ControlTypePropertyId, UIA_E_ELEMENTNOTAVAILABLE, UIA_E_INVALIDOPERATION,
    UIA_EditControlTypeId, UIA_ExpandCollapseExpandCollapseStatePropertyId,
    UIA_ExpandCollapsePatternId, UIA_FrameworkIdPropertyId, UIA_GroupControlTypeId,
    UIA_HasKeyboardFocusPropertyId, UIA_HeadingLevelPropertyId, UIA_HelpTextPropertyId,
    UIA_HyperlinkControlTypeId, UIA_ImageControlTypeId, UIA_InvokePatternId,
    UIA_IsContentElementPropertyId, UIA_IsControlElementPropertyId, UIA_IsEnabledPropertyId,
    UIA_IsKeyboardFocusablePropertyId, UIA_IsOffscreenPropertyId, UIA_IsPasswordPropertyId,
    UIA_LevelPropertyId, UIA_ListControlTypeId, UIA_ListItemControlTypeId,
    UIA_LiveSettingPropertyId, UIA_MenuBarControlTypeId, UIA_MenuItemControlTypeId,
    UIA_NamePropertyId, UIA_PATTERN_ID, UIA_PROPERTY_ID, UIA_PositionInSetPropertyId,
    UIA_RadioButtonControlTypeId, UIA_ScrollItemPatternId, UIA_SelectionItemPatternId,
    UIA_SelectionPatternId, UIA_SizeOfSetPropertyId, UIA_SpinnerControlTypeId,
    UIA_StatusBarControlTypeId, UIA_TabControlTypeId, UIA_TabItemControlTypeId,
    UIA_TextControlTypeId, UIA_TextPattern2Id, UIA_TextPatternId, UIA_TogglePatternId,
    UIA_ToggleToggleStatePropertyId, UIA_ToolBarControlTypeId, UIA_TreeControlTypeId,
    UIA_TreeItemControlTypeId, UIA_ValuePatternId, UIA_ValueValuePropertyId,
    UIA_WindowControlTypeId, UiaAppendRuntimeId, UiaHostProviderFromHwnd, UiaPoint, UiaRect,
};
use windows::core::{BOOL, BSTR, Error, HRESULT, IUnknown, PCWSTR, Ref, Result, implement_decl};

use super::Shared;
use super::arrays;
use super::text::Stretch;

/// The answer for a part or a window that is gone.
pub(super) fn gone() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE.cast_signed()))
}

/// The answer that there is nothing, which is no error.
pub(super) const fn nothing() -> Error {
    Error::empty()
}

/// The number of the part `id` within its window, as UI Automation wants it.
pub(super) fn number_of(id: u64) -> [i32; 3] {
    #[expect(clippy::cast_possible_truncation, reason = "both halves of the number")]
    let halves = [id as u32, (id >> 32) as u32].map(u32::cast_signed);
    [UiaAppendRuntimeId.cast_signed(), halves[0], halves[1]]
}

/// What a control of the system would be in the place of `role`.
const fn control_of(role: Role) -> UIA_CONTROLTYPE_ID {
    match role {
        Role::Window => UIA_WindowControlTypeId,
        Role::Group | Role::Choice => UIA_GroupControlTypeId,
        Role::Toolbar => UIA_ToolBarControlTypeId,
        Role::MenuBar => UIA_MenuBarControlTypeId,
        Role::Menu => UIA_MenuItemControlTypeId,
        Role::TabList => UIA_TabControlTypeId,
        Role::Tab => UIA_TabItemControlTypeId,
        Role::Tree => UIA_TreeControlTypeId,
        Role::TreeItem => UIA_TreeItemControlTypeId,
        Role::List => UIA_ListControlTypeId,
        Role::ListItem => UIA_ListItemControlTypeId,
        Role::Button | Role::Toggle => UIA_ButtonControlTypeId,
        Role::Switch | Role::CheckBox => UIA_CheckBoxControlTypeId,
        Role::Picker => UIA_ComboBoxControlTypeId,
        Role::Option => UIA_RadioButtonControlTypeId,
        Role::Number => UIA_SpinnerControlTypeId,
        Role::Field => UIA_EditControlTypeId,
        Role::Label | Role::Heading => UIA_TextControlTypeId,
        Role::Link => UIA_HyperlinkControlTypeId,
        Role::Picture => UIA_ImageControlTypeId,
        Role::StatusBar => UIA_StatusBarControlTypeId,
    }
}

/// Whether the keys can be at `part`.
const fn takes_keys(part: &Part) -> bool {
    !matches!(
        part.role,
        Role::Group
            | Role::Choice
            | Role::Toolbar
            | Role::MenuBar
            | Role::StatusBar
            | Role::Picture
            | Role::Label
    ) || part.state.has_keys
}

fn toggled(part: &Part) -> Option<ToggleState> {
    let state = part.state.is_on?;
    Some(if state {
        ToggleState_On
    } else {
        ToggleState_Off
    })
}

const fn expanded(part: &Part) -> ExpandCollapseState {
    match part.state.is_open {
        Some(true) => ExpandCollapseState_Expanded,
        Some(false) => ExpandCollapseState_Collapsed,
        None => ExpandCollapseState_LeafNode,
    }
}

/// The value of `part`, for the parts that have one apart from their name.
fn value_of(part: &Part) -> Option<String> {
    match part.role {
        Role::Number | Role::Picker => Some(part.value.clone()),
        Role::Field => {
            let text = part.text.as_ref().filter(|text| !text.has_lines)?;
            Some(text.content.to_string())
        }
        _ => None,
    }
}

/// What `node` in `tree` answers for the property `wanted`.
pub(super) fn property(tree: &Window, node: &Node, wanted: UIA_PROPERTY_ID) -> VARIANT {
    let part = &node.part;
    let number = |count: usize| i32::try_from(count).unwrap_or(i32::MAX).into();
    let words = |text: &str| -> VARIANT {
        if text.is_empty() {
            VARIANT::default()
        } else {
            text.into()
        }
    };
    let is_window = part.role == Role::Window;
    match wanted {
        // Windows itself knows what a window is and what it is called.
        UIA_ControlTypePropertyId if is_window => VARIANT::default(),
        UIA_ControlTypePropertyId => control_of(part.role).0.into(),
        UIA_NamePropertyId => words(&part.spoken()),
        UIA_HelpTextPropertyId => words(part.help()),
        UIA_AcceleratorKeyPropertyId => words(&part.keys),
        UIA_ClassNamePropertyId | UIA_FrameworkIdPropertyId => "Bracefly".into(),
        UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => true.into(),
        UIA_IsEnabledPropertyId => (!part.state.is_disabled).into(),
        // What is typed there is not repeated aloud.
        UIA_IsPasswordPropertyId => part.state.is_secret.into(),
        UIA_IsKeyboardFocusablePropertyId => takes_keys(part).into(),
        UIA_HasKeyboardFocusPropertyId => (tree.focus().id == node.id).into(),
        UIA_IsOffscreenPropertyId => (part.rect.width <= 0.0 || part.rect.height <= 0.0).into(),
        UIA_LiveSettingPropertyId if part.state.is_live => Polite.0.into(),
        UIA_HeadingLevelPropertyId => {
            let level = part.level.filter(|_| part.role == Role::Heading);
            level
                .map_or(HeadingLevel_None.0, |level| {
                    HeadingLevel1.0 + i32::try_from(level.clamp(1, 9) - 1).unwrap_or(0)
                })
                .into()
        }
        UIA_LevelPropertyId if part.role != Role::Heading => {
            part.level.map_or_else(VARIANT::default, number)
        }
        UIA_PositionInSetPropertyId => part
            .place
            .map_or_else(VARIANT::default, |(own, _)| number(own)),
        UIA_SizeOfSetPropertyId => part
            .place
            .map_or_else(VARIANT::default, |(_, all)| number(all)),
        UIA_ValueValuePropertyId => {
            value_of(part).map_or_else(VARIANT::default, |own| BSTR::from(own).into())
        }
        UIA_ToggleToggleStatePropertyId => {
            toggled(part).map_or_else(VARIANT::default, |state| state.0.into())
        }
        UIA_ExpandCollapseExpandCollapseStatePropertyId if part.state.is_open.is_some() => {
            expanded(part).0.into()
        }
        _ => VARIANT::default(),
    }
}

/// Whether `part` can be asked for `pattern`.
fn has_pattern(part: &Part, pattern: UIA_PATTERN_ID) -> bool {
    match pattern {
        UIA_InvokePatternId => matches!(
            part.role,
            Role::Button | Role::Menu | Role::Link | Role::ListItem | Role::TreeItem | Role::Picker
        ),
        UIA_TogglePatternId => part.state.is_on.is_some(),
        UIA_ExpandCollapsePatternId => part.state.is_open.is_some(),
        UIA_SelectionPatternId => matches!(
            part.role,
            Role::List | Role::Tree | Role::TabList | Role::Choice
        ),
        UIA_SelectionItemPatternId => part.state.is_selected.is_some(),
        UIA_ValuePatternId => {
            matches!(part.role, Role::Number | Role::Picker)
                || part.text.as_ref().is_some_and(|text| !text.has_lines)
        }
        UIA_ScrollItemPatternId => {
            matches!(part.role, Role::ListItem | Role::TreeItem | Role::Tab)
        }
        UIA_TextPatternId | UIA_TextPattern2Id => part.text.is_some(),
        _ => false,
    }
}

/// `rect` of a window whose corner lies at `(x, y)` of the screen.
fn on_screen(rect: Rect, (x, y): (f64, f64)) -> UiaRect {
    UiaRect {
        left: x + f64::from(rect.x),
        top: y + f64::from(rect.y),
        width: f64::from(rect.width),
        height: f64::from(rect.height),
    }
}

/// The provider for `node`, or for the window itself.
fn fragment(shared: &Arc<Shared>, node: &Node) -> IRawElementProviderFragment {
    if node.parent.is_none() {
        Root(Arc::clone(shared)).into()
    } else {
        Element::new(shared, node.id).into()
    }
}

/// The part beside, above or below `node` in `tree`.
fn beside(
    shared: &Arc<Shared>,
    tree: &Window,
    node: &Node,
    direction: NavigateDirection,
) -> Result<IRawElementProviderFragment> {
    let found = match direction {
        NavigateDirection_Parent => tree.parent_of(node),
        NavigateDirection_NextSibling => tree.beside(node, true),
        NavigateDirection_PreviousSibling => tree.beside(node, false),
        NavigateDirection_FirstChild => tree.parts_of(node).next(),
        NavigateDirection_LastChild => tree.parts_of(node).next_back(),
        _ => return Err(E_INVALIDARG.into()),
    };
    found.map(|node| fragment(shared, node)).ok_or_else(nothing)
}

/// The window.
#[derive(Debug)]
pub(super) struct Root(pub(super) Arc<Shared>);

implement_decl! {
    impl Root as pub(super) Root_Impl: [
        IRawElementProviderSimple,
        IRawElementProviderFragment,
        IRawElementProviderFragmentRoot,
    ]
}

impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, _pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        Err(nothing())
    }

    fn GetPropertyValue(&self, wanted: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let tree = self.0.tree().ok_or_else(gone)?;
        let window = tree.nodes().first().ok_or_else(gone)?;
        Ok(property(&tree, window, wanted))
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        // SAFETY: a plain query; the window can be gone.
        unsafe { UiaHostProviderFromHwnd(self.0.window()) }
    }
}

impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        // What lies beside and above the window is for Windows.
        if !matches!(
            direction,
            NavigateDirection_FirstChild | NavigateDirection_LastChild
        ) {
            return Err(nothing());
        }
        let tree = self.0.tree().ok_or_else(gone)?;
        let window = tree.nodes().first().ok_or_else(gone)?;
        beside(&self.0, &tree, window, direction)
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        let tree = self.0.tree().ok_or_else(gone)?;
        let window = tree.nodes().first().ok_or_else(gone)?;
        Ok(on_screen(window.part.rect, self.0.corner()))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        Ok(())
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Self::own(&self.0))
    }
}

impl Root_Impl {
    fn own(shared: &Arc<Shared>) -> IRawElementProviderFragmentRoot {
        Root(Arc::clone(shared)).into()
    }
}

impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let tree = self.0.tree().ok_or_else(gone)?;
        let (left, top) = self.0.corner();
        #[expect(clippy::cast_possible_truncation, reason = "a point of a window")]
        let node = tree.at((x - left) as f32, (y - top) as f32);
        Ok(fragment(&self.0, node))
    }

    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let tree = self.0.tree().ok_or_else(gone)?;
        let focus = tree.focus();
        if focus.parent.is_none() {
            return Err(nothing());
        }
        Ok(fragment(&self.0, focus))
    }
}

/// A part of the window.
#[derive(Debug)]
pub(super) struct Element {
    shared: Arc<Shared>,
    id: u64,
}

impl Element {
    pub(super) fn new(shared: &Arc<Shared>, id: u64) -> Self {
        Self {
            shared: Arc::clone(shared),
            id,
        }
    }

    /// What `look` finds at the part, as long as it is there.
    fn with<T>(&self, look: impl FnOnce(&Window, &Node) -> Result<T>) -> Result<T> {
        let tree = self.shared.tree().ok_or_else(gone)?;
        let node = tree.node(self.id).ok_or_else(gone)?;
        look(&tree, node)
    }

    /// Asks the window for `act`, as long as the part is there.
    fn ask(&self, act: Act) -> Result<()> {
        self.with(|_, _| Ok(()))?;
        self.shared.ask(act);
        Ok(())
    }

    fn stretch(&self, span: Span) -> ITextRangeProvider {
        Stretch::new(&self.shared, self.id, span).into()
    }
}

implement_decl! {
    impl Element as pub(super) Element_Impl: [
        IRawElementProviderSimple,
        IRawElementProviderFragment,
        IInvokeProvider,
        IToggleProvider,
        IExpandCollapseProvider,
        ISelectionProvider,
        ISelectionItemProvider,
        IValueProvider,
        IScrollItemProvider,
        ITextProvider2,
    ]
}

impl IRawElementProviderSimple_Impl for Element_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider)
    }

    fn GetPatternProvider(&self, pattern: UIA_PATTERN_ID) -> Result<IUnknown> {
        self.with(|_, node| {
            if has_pattern(&node.part, pattern) {
                let own: IRawElementProviderSimple = Element::new(&self.shared, self.id).into();
                Ok(own.into())
            } else {
                Err(nothing())
            }
        })
    }

    fn GetPropertyValue(&self, wanted: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.with(|tree, node| Ok(property(tree, node, wanted)))
    }

    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        Err(nothing())
    }
}

impl IRawElementProviderFragment_Impl for Element_Impl {
    fn Navigate(&self, direction: NavigateDirection) -> Result<IRawElementProviderFragment> {
        self.with(|tree, node| beside(&self.shared, tree, node, direction))
    }

    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        arrays::of_numbers(&number_of(self.id))
    }

    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.with(|_, node| Ok(on_screen(node.part.rect, self.shared.corner())))
    }

    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }

    fn SetFocus(&self) -> Result<()> {
        // Anything but a text would do more than take the keys when it is pressed.
        self.ask(Act::Focus(self.id))
    }

    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root_Impl::own(&self.shared))
    }
}

impl IInvokeProvider_Impl for Element_Impl {
    fn Invoke(&self) -> Result<()> {
        self.ask(Act::Press(self.id))
    }
}

impl IToggleProvider_Impl for Element_Impl {
    fn Toggle(&self) -> Result<()> {
        self.ask(Act::Turn(self.id))
    }

    fn ToggleState(&self) -> Result<ToggleState> {
        self.with(|_, node| Ok(toggled(&node.part).unwrap_or(ToggleState_Off)))
    }
}

impl Element_Impl {
    /// Opens or closes the part, unless it is as `wanted` already.
    fn open(&self, wanted: bool) -> Result<()> {
        if self.with(|_, node| Ok(node.part.state.is_open == Some(!wanted)))? {
            self.shared.ask(Act::Turn(self.id));
        }
        Ok(())
    }

    /// The stretches of the text of the part that `look` finds.
    fn text(&self, look: impl FnOnce(&bracefly_core::access::Text) -> Span) -> Result<Span> {
        self.with(|_, node| node.part.text.as_deref().map(look).ok_or_else(nothing))
    }
}

impl IExpandCollapseProvider_Impl for Element_Impl {
    fn Expand(&self) -> Result<()> {
        self.open(true)
    }

    fn Collapse(&self) -> Result<()> {
        self.open(false)
    }

    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> {
        self.with(|_, node| Ok(expanded(&node.part)))
    }
}

impl ISelectionProvider_Impl for Element_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        self.with(|tree, node| {
            let rows = tree.parts_of(node);
            let chosen = rows.filter(|row| row.part.state.is_selected == Some(true));
            let chosen = chosen.map(|row| Element::new(&self.shared, row.id).into());
            let chosen: Vec<IRawElementProviderSimple> = chosen.collect();
            arrays::of_objects(&chosen)
        })
    }

    fn CanSelectMultiple(&self) -> Result<BOOL> {
        Ok(false.into())
    }

    fn IsSelectionRequired(&self) -> Result<BOOL> {
        Ok(false.into())
    }
}

impl ISelectionItemProvider_Impl for Element_Impl {
    fn Select(&self) -> Result<()> {
        self.ask(Act::Choose(self.id))
    }

    fn AddToSelection(&self) -> Result<()> {
        self.ask(Act::Choose(self.id))
    }

    fn RemoveFromSelection(&self) -> Result<()> {
        Ok(())
    }

    fn IsSelected(&self) -> Result<BOOL> {
        self.with(|_, node| Ok((node.part.state.is_selected == Some(true)).into()))
    }

    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        self.with(|tree, node| {
            let parent = tree.parent_of(node).ok_or_else(nothing)?;
            Ok(super::provider_of(&self.shared, parent.id))
        })
    }
}

impl IValueProvider_Impl for Element_Impl {
    fn SetValue(&self, value: &PCWSTR) -> Result<()> {
        if !self.with(|_, node| Ok(node.part.is_written()))? {
            return Err(Error::from_hresult(HRESULT(
                UIA_E_INVALIDOPERATION.cast_signed(),
            )));
        }
        // SAFETY: a text of UI Automation, which ends with a zero.
        let text = unsafe { value.to_string() }.map_err(|_| E_INVALIDARG)?;
        self.ask(Act::Write(self.id, text))
    }

    fn Value(&self) -> Result<BSTR> {
        self.with(|_, node| Ok(BSTR::from(value_of(&node.part).unwrap_or_default())))
    }

    fn IsReadOnly(&self) -> Result<BOOL> {
        self.with(|_, node| Ok((!node.part.is_written()).into()))
    }
}

impl IScrollItemProvider_Impl for Element_Impl {
    fn ScrollIntoView(&self) -> Result<()> {
        // Only what shows is told of.
        self.with(|_, _| Ok(()))
    }
}

impl ITextProvider_Impl for Element_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let span = self.text(|text| {
            let (from, to) = text.selected.last().copied().unwrap_or_default();
            Span {
                start: from.min(to),
                end: from.max(to),
            }
        })?;
        arrays::of_objects(&[self.stretch(span)])
    }

    fn GetVisibleRanges(&self) -> Result<*mut SAFEARRAY> {
        let span = self.text(|text| {
            let ends = text.rows.first().zip(text.rows.last());
            ends.map_or_else(Span::default, |(first, last)| Span {
                start: first.bytes.start,
                end: last.end,
            })
        })?;
        arrays::of_objects(&[self.stretch(span)])
    }

    fn RangeFromChild(&self, _child: Ref<IRawElementProviderSimple>) -> Result<ITextRangeProvider> {
        // Nothing lies within a text.
        Err(E_INVALIDARG.into())
    }

    fn RangeFromPoint(&self, point: &UiaPoint) -> Result<ITextRangeProvider> {
        let (left, top) = self.shared.corner();
        #[expect(clippy::cast_possible_truncation, reason = "a point of a window")]
        let (x, y) = ((point.x - left) as f32, (point.y - top) as f32);
        let span = self.text(|text| Span::at(text.nearest(x, y)))?;
        Ok(self.stretch(span))
    }

    fn DocumentRange(&self) -> Result<ITextRangeProvider> {
        let span = self.text(|text| Span {
            start: 0,
            end: text.content.len_bytes(),
        })?;
        Ok(self.stretch(span))
    }

    fn SupportedTextSelection(&self) -> Result<SupportedTextSelection> {
        Ok(SupportedTextSelection_Single)
    }
}

impl ITextProvider2_Impl for Element_Impl {
    fn RangeFromAnnotation(
        &self,
        _annotation: Ref<IRawElementProviderSimple>,
    ) -> Result<ITextRangeProvider> {
        Err(E_INVALIDARG.into())
    }

    fn GetCaretRange(&self, is_active: *mut BOOL) -> Result<ITextRangeProvider> {
        if is_active.is_null() {
            return Err(E_POINTER.into());
        }
        let (has_keys, cursor) = self.with(|tree, node| {
            let text = node.part.text.as_deref().ok_or_else(nothing)?;
            let has_keys = tree.focus().id == node.id;
            Ok((has_keys, text.cursor().ok_or_else(nothing)?))
        })?;
        // SAFETY: a place for the answer, which UI Automation gives.
        unsafe { is_active.write(has_keys.into()) };
        Ok(self.stretch(Span::at(cursor)))
    }
}
