//! UI Automation, by which screen readers read a window, and the values, texts and arrays in
//! which it wants its answers.

use super::*;

constants! {
    i32 {
        UiaRootObjectId = -25,
    }
    u32 {
        UIA_E_ELEMENTNOTAVAILABLE = 2_147_746_305,
        UIA_E_INVALIDOPERATION = 2_148_734_217,
        UiaAppendRuntimeId = 3,
    }
}

numbers! {
    CLIPBOARD_FORMAT(u16) {
        CF_UNICODETEXT = 13,
    }
    ExpandCollapseState(i32) {
        ExpandCollapseState_Collapsed = 0,
        ExpandCollapseState_Expanded = 1,
        ExpandCollapseState_LeafNode = 3,
    }
    LiveSetting(i32) {
        Polite = 1,
    }
    NavigateDirection(i32) {
        NavigateDirection_FirstChild = 3,
        NavigateDirection_LastChild = 4,
        NavigateDirection_NextSibling = 1,
        NavigateDirection_Parent = 0,
        NavigateDirection_PreviousSibling = 2,
    }
    NotificationKind(i32) {
        NotificationKind_Other = 4,
    }
    NotificationProcessing(i32) {
        NotificationProcessing_MostRecent = 3,
    }
    ProviderOptions(i32) {
        ProviderOptions_ServerSideProvider = 2,
    }
    StructureChangeType(i32) {
        StructureChangeType_ChildrenInvalidated = 2,
    }
    SupportedTextSelection(i32) {
        SupportedTextSelection_Single = 1,
    }
    TextPatternRangeEndpoint(i32) {
        TextPatternRangeEndpoint_End = 1,
    }
    TextUnit(i32) {
        TextUnit_Character = 0,
        TextUnit_Format = 1,
        TextUnit_Line = 3,
        TextUnit_Paragraph = 4,
        TextUnit_Word = 2,
    }
    ToggleState(i32) {
        ToggleState_Off = 0,
        ToggleState_On = 1,
    }
    UIA_CONTROLTYPE_ID(i32) {
        UIA_ButtonControlTypeId = 50_000,
        UIA_CheckBoxControlTypeId = 50_002,
        UIA_ComboBoxControlTypeId = 50_003,
        UIA_EditControlTypeId = 50_004,
        UIA_GroupControlTypeId = 50_026,
        UIA_HyperlinkControlTypeId = 50_005,
        UIA_ImageControlTypeId = 50_006,
        UIA_ListControlTypeId = 50_008,
        UIA_ListItemControlTypeId = 50_007,
        UIA_MenuBarControlTypeId = 50_010,
        UIA_MenuItemControlTypeId = 50_011,
        UIA_RadioButtonControlTypeId = 50_013,
        UIA_SpinnerControlTypeId = 50_016,
        UIA_StatusBarControlTypeId = 50_017,
        UIA_TabControlTypeId = 50_018,
        UIA_TabItemControlTypeId = 50_019,
        UIA_TextControlTypeId = 50_020,
        UIA_ToolBarControlTypeId = 50_021,
        UIA_TreeControlTypeId = 50_023,
        UIA_TreeItemControlTypeId = 50_024,
        UIA_WindowControlTypeId = 50_032,
    }
    UIA_EVENT_ID(i32) {
        UIA_AutomationFocusChangedEventId = 20_005,
        UIA_SelectionItem_ElementSelectedEventId = 20_012,
        UIA_Text_TextChangedEventId = 20_015,
        UIA_Text_TextSelectionChangedEventId = 20_014,
    }
    UIA_HEADINGLEVEL_ID(i32) {
        HeadingLevel1 = 80_051,
        HeadingLevel_None = 80_050,
    }
    UIA_PATTERN_ID(i32) {
        UIA_ExpandCollapsePatternId = 10_005,
        UIA_InvokePatternId = 10_000,
        UIA_ScrollItemPatternId = 10_017,
        UIA_SelectionItemPatternId = 10_010,
        UIA_SelectionPatternId = 10_001,
        UIA_TextPattern2Id = 10_024,
        UIA_TextPatternId = 10_014,
        UIA_TogglePatternId = 10_015,
        UIA_ValuePatternId = 10_002,
    }
    UIA_PROPERTY_ID(i32) {
        UIA_AcceleratorKeyPropertyId = 30_006,
        UIA_ClassNamePropertyId = 30_012,
        UIA_ControlTypePropertyId = 30_003,
        UIA_ExpandCollapseExpandCollapseStatePropertyId = 30_070,
        UIA_FrameworkIdPropertyId = 30_024,
        UIA_HasKeyboardFocusPropertyId = 30_008,
        UIA_HeadingLevelPropertyId = 30_173,
        UIA_HelpTextPropertyId = 30_013,
        UIA_IsContentElementPropertyId = 30_017,
        UIA_IsControlElementPropertyId = 30_016,
        UIA_IsEnabledPropertyId = 30_010,
        UIA_IsKeyboardFocusablePropertyId = 30_009,
        UIA_IsOffscreenPropertyId = 30_022,
        UIA_IsPasswordPropertyId = 30_019,
        UIA_LevelPropertyId = 30_154,
        UIA_LiveSettingPropertyId = 30_135,
        UIA_NamePropertyId = 30_005,
        UIA_PositionInSetPropertyId = 30_152,
        UIA_SizeOfSetPropertyId = 30_153,
        UIA_ToggleToggleStatePropertyId = 30_086,
        UIA_ValueValuePropertyId = 30_045,
    }
    UIA_TEXTATTRIBUTE_ID(i32) {
        UIA_IsReadOnlyAttributeId = 40_015,
    }
    VARENUM(u16) {
        VT_BOOL = 11,
        VT_BSTR = 8,
        VT_EMPTY = 0,
        VT_I4 = 3,
        VT_R8 = 5,
        VT_UNKNOWN = 13,
    }
}

flags! {
    HIGHCONTRASTW_FLAGS(u32) {
        HCF_HIGHCONTRASTON = 1,
    }
}

structures! {
    HIGHCONTRASTW {
        cbSize: u32,
        dwFlags: HIGHCONTRASTW_FLAGS,
        lpszDefaultScheme: PWSTR,
    }
    UiaPoint {
        x: f64,
        y: f64,
    }
    UiaRect {
        left: f64,
        top: f64,
        width: f64,
        height: f64,
    }
}

/// An array of COM, of which only its address is used.
pub(crate) enum SAFEARRAY {}

/// A text of COM, which knows its length and which either side can end.
#[derive(Debug)]
#[repr(transparent)]
pub(crate) struct BSTR(*const u16);

impl From<&str> for BSTR {
    fn from(text: &str) -> Self {
        let units: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: as many units as there are. Without memory it gives null, an empty text.
        Self(unsafe { SysAllocStringLen(units.as_ptr(), count(&units)) })
    }
}

impl std::ops::Deref for BSTR {
    type Target = [u16];

    fn deref(&self) -> &[u16] {
        if self.0.is_null() {
            return &[];
        }
        // SAFETY: a text of COM, which has so many units.
        unsafe { std::slice::from_raw_parts(self.0, SysStringLen(self.0) as usize) }
    }
}

impl Drop for BSTR {
    fn drop(&mut self) {
        // SAFETY: a text of its own, or null.
        unsafe { SysFreeString(self.0) };
    }
}

impl Passed for &BSTR {
    type Raw = *const u16;

    fn pass(self) -> *const u16 {
        self.0
    }
}

impl<'a> Taken<'a> for &'a BSTR {
    unsafe fn take(raw: &'a *const u16) -> Self {
        // SAFETY: it is that address, and whoever calls keeps the text.
        unsafe { &*std::ptr::from_ref(raw).cast() }
    }
}

impl Given for BSTR {
    type Place = Self;
    const EMPTY: Self = Self(null());

    fn given(place: Self) -> Result<Self> {
        Ok(place)
    }
}

/// A value of one of several kinds. It ends the text or lets go of the object that it is.
#[repr(C)]
pub(crate) struct VARIANT {
    kind: VARENUM,
    reserved: [u16; 3],
    value: Value,
}

/// What stands in a [`VARIANT`], by its kind.
#[derive(Clone, Copy)]
#[repr(C)]
union Value {
    number: i32,
    truth: i16,
    address: *const c_void,
    whole: [usize; 2],
}

impl VARIANT {
    const fn new(kind: VARENUM, value: Value) -> Self {
        Self {
            kind,
            reserved: [0; 3],
            value,
        }
    }
}

#[cfg(test)]
impl VARIANT {
    pub(crate) fn is_empty(&self) -> bool {
        self.kind == VT_EMPTY
    }

    pub(crate) fn number(&self) -> i32 {
        assert_eq!(self.kind, VT_I4);
        // SAFETY: the kind says that it is a number.
        unsafe { self.value.number }
    }

    pub(crate) fn truth(&self) -> bool {
        assert_eq!(self.kind, VT_BOOL);
        // SAFETY: the kind says that it is a truth.
        unsafe { self.value.truth != 0 }
    }

    pub(crate) fn text(&self) -> String {
        assert_eq!(self.kind, VT_BSTR);
        // SAFETY: the kind says that it is a text, which stays with the value.
        let text = unsafe { std::mem::ManuallyDrop::new(BSTR(self.value.address.cast())) };
        String::from_utf16_lossy(&text)
    }
}

impl Default for VARIANT {
    fn default() -> Self {
        Self::EMPTY
    }
}

impl Drop for VARIANT {
    fn drop(&mut self) {
        // SAFETY: a value that is one of COM.
        let _ = unsafe { VariantClear(self) };
    }
}

impl From<i32> for VARIANT {
    fn from(number: i32) -> Self {
        Self::new(VT_I4, Value { number })
    }
}

impl From<bool> for VARIANT {
    /// COM has all bits set in a yes.
    fn from(yes: bool) -> Self {
        let truth = -i16::from(yes);
        Self::new(VT_BOOL, Value { truth })
    }
}

impl From<BSTR> for VARIANT {
    fn from(text: BSTR) -> Self {
        let address = std::mem::ManuallyDrop::new(text).0.cast();
        Self::new(VT_BSTR, Value { address })
    }
}

impl From<&str> for VARIANT {
    fn from(text: &str) -> Self {
        BSTR::from(text).into()
    }
}

impl From<IUnknown> for VARIANT {
    fn from(object: IUnknown) -> Self {
        let address = std::mem::ManuallyDrop::new(object).as_raw();
        Self::new(VT_UNKNOWN, Value { address })
    }
}

impl Passed for &VARIANT {
    type Raw = std::mem::ManuallyDrop<VARIANT>;

    fn pass(self) -> Self::Raw {
        // SAFETY: a second look at the same value, which nobody ends.
        unsafe { std::ptr::from_ref(self).cast::<Self::Raw>().read() }
    }
}

impl<'a> Taken<'a> for &'a VARIANT {
    unsafe fn take(raw: &'a Self::Raw) -> Self {
        raw
    }
}

impl Given for VARIANT {
    type Place = Self;
    const EMPTY: Self = Self::new(VT_EMPTY, Value { whole: [0; 2] });

    fn given(place: Self) -> Result<Self> {
        Ok(place)
    }
}

offered! {
    IExpandCollapseProvider: IExpandCollapseProvider_Impl
        = 0xd847d3a5_cab0_4a98_8c32_ecb45c59ad24
    {
        3 fn Expand() -> HRESULT as Result<()>;
        4 fn Collapse() -> HRESULT as Result<()>;
        5 fn ExpandCollapseState() => ExpandCollapseState;
    }
    IInvokeProvider: IInvokeProvider_Impl = 0x54fcb24b_e18e_47a2_b4d3_eccbe77599a2 {
        3 fn Invoke() -> HRESULT as Result<()>;
    }
    IRawElementProviderFragment: IRawElementProviderFragment_Impl
        = 0xf7063da8_8359_439c_9297_bbc5299a7d87
    {
        3 fn Navigate(direction: NavigateDirection) => IRawElementProviderFragment;
        4 fn GetRuntimeId() => *mut SAFEARRAY;
        5 fn BoundingRectangle() => UiaRect;
        6 fn GetEmbeddedFragmentRoots() => *mut SAFEARRAY;
        7 fn SetFocus() -> HRESULT as Result<()>;
        8 fn FragmentRoot() => IRawElementProviderFragmentRoot;
    }
    IRawElementProviderFragmentRoot: IRawElementProviderFragmentRoot_Impl
        = 0x620ce2a5_ab8f_40a9_86cb_de3c75599b58
    {
        3 fn ElementProviderFromPoint(x: f64, y: f64) => IRawElementProviderFragment;
        4 fn GetFocus() => IRawElementProviderFragment;
    }
    IRawElementProviderSimple: IRawElementProviderSimple_Impl
        = 0xd6dd68d1_86fd_4332_8666_9abedea2d24c
    {
        3 fn ProviderOptions() => ProviderOptions;
        4 fn GetPatternProvider(pattern: UIA_PATTERN_ID) => IUnknown;
        5 fn GetPropertyValue(property: UIA_PROPERTY_ID) => VARIANT;
        6 fn HostRawElementProvider() => IRawElementProviderSimple;
    }
    IScrollItemProvider: IScrollItemProvider_Impl = 0x2360c714_4bf1_4b26_ba65_9b21316127eb {
        3 fn ScrollIntoView() -> HRESULT as Result<()>;
    }
    ISelectionItemProvider: ISelectionItemProvider_Impl
        = 0x2acad808_b2d4_452d_a407_91ff1ad167b2
    {
        3 fn Select() -> HRESULT as Result<()>;
        4 fn AddToSelection() -> HRESULT as Result<()>;
        5 fn RemoveFromSelection() -> HRESULT as Result<()>;
        6 fn IsSelected() => BOOL;
        7 fn SelectionContainer() => IRawElementProviderSimple;
    }
    ISelectionProvider: ISelectionProvider_Impl = 0xfb8b03af_3bdf_48d4_bd36_1a65793be168 {
        3 fn GetSelection() => *mut SAFEARRAY;
        4 fn CanSelectMultiple() => BOOL;
        5 fn IsSelectionRequired() => BOOL;
    }
    ITextProvider2: ITextProvider2_Impl
        = 0x0dc5e6ed_3e16_4bf1_8f9a_a979878bc195
        | 0x3589c92c_63f3_4367_99bb_ada653b77cf2
    {
        3 fn GetSelection() => *mut SAFEARRAY;
        4 fn GetVisibleRanges() => *mut SAFEARRAY;
        5 fn RangeFromChild(child: Option<&IRawElementProviderSimple>) => ITextRangeProvider;
        6 fn RangeFromPoint(point: UiaPoint) => ITextRangeProvider;
        7 fn DocumentRange() => ITextRangeProvider;
        8 fn SupportedTextSelection() => SupportedTextSelection;
        9 fn RangeFromAnnotation(
            annotation: Option<&IRawElementProviderSimple>,
        ) => ITextRangeProvider;
        10 fn GetCaretRange(is_active: *mut BOOL) => ITextRangeProvider;
    }
    ITextRangeProvider: ITextRangeProvider_Impl = 0x5347ad7b_c355_46f8_aff5_909033582f63 {
        3 fn Clone() => ITextRangeProvider;
        4 fn Compare(other: Option<&ITextRangeProvider>) => BOOL;
        5 fn CompareEndpoints(
            end: TextPatternRangeEndpoint, other: Option<&ITextRangeProvider>,
            other_end: TextPatternRangeEndpoint,
        ) => i32;
        6 fn ExpandToEnclosingUnit(unit: TextUnit) -> HRESULT as Result<()>;
        7 fn FindAttribute(
            attribute: UIA_TEXTATTRIBUTE_ID, value: &VARIANT, backward: bool,
        ) => ITextRangeProvider;
        8 fn FindText(words: &BSTR, backward: bool, ignores_case: bool) => ITextRangeProvider;
        9 fn GetAttributeValue(attribute: UIA_TEXTATTRIBUTE_ID) => VARIANT;
        10 fn GetBoundingRectangles() => *mut SAFEARRAY;
        11 fn GetEnclosingElement() => IRawElementProviderSimple;
        12 fn GetText(most: i32) => BSTR;
        13 fn Move(unit: TextUnit, count: i32) => i32;
        14 fn MoveEndpointByUnit(
            end: TextPatternRangeEndpoint, unit: TextUnit, count: i32,
        ) => i32;
        15 fn MoveEndpointByRange(
            end: TextPatternRangeEndpoint, other: Option<&ITextRangeProvider>,
            other_end: TextPatternRangeEndpoint,
        ) -> HRESULT as Result<()>;
        16 fn Select() -> HRESULT as Result<()>;
        17 fn AddToSelection() -> HRESULT as Result<()>;
        18 fn RemoveFromSelection() -> HRESULT as Result<()>;
        19 fn ScrollIntoView(to_top: bool) -> HRESULT as Result<()>;
        20 fn GetChildren() => *mut SAFEARRAY;
    }
    IToggleProvider: IToggleProvider_Impl = 0x56d00bd0_c4f4_433c_a836_1a52a57e0892 {
        3 fn Toggle() -> HRESULT as Result<()>;
        4 fn ToggleState() => ToggleState;
    }
    IValueProvider: IValueProvider_Impl = 0xc7935180_6fb3_4201_b174_7df73adbf64a {
        3 fn SetValue(value: PCWSTR) -> HRESULT as Result<()>;
        4 fn Value() => BSTR;
        5 fn IsReadOnly() => BOOL;
    }
}

functions! {
    "uiautomationcore.dll" {
        fn UiaClientsAreListening() -> BOOL;
        fn UiaDisconnectProvider(provider: &IRawElementProviderSimple) -> HRESULT as Result<()>;
        fn UiaGetReservedNotSupportedValue() => IUnknown;
        fn UiaHostProviderFromHwnd(window: HWND) => IRawElementProviderSimple;
        fn UiaRaiseAutomationEvent(
            provider: &IRawElementProviderSimple, event: UIA_EVENT_ID,
        ) -> HRESULT as Result<()>;
        fn UiaRaiseAutomationPropertyChangedEvent(
            provider: &IRawElementProviderSimple, property: UIA_PROPERTY_ID, before: &VARIANT,
            now: &VARIANT,
        ) -> HRESULT as Result<()>;
        fn UiaRaiseNotificationEvent(
            provider: &IRawElementProviderSimple, kind: NotificationKind,
            order: NotificationProcessing, text: &BSTR, topic: &BSTR,
        ) -> HRESULT as Result<()>;
        fn UiaRaiseStructureChangedEvent(
            provider: &IRawElementProviderSimple, change: StructureChangeType, id: *mut i32,
            length: i32,
        ) -> HRESULT as Result<()>;
        fn UiaReturnRawElementProvider(
            window: HWND, wparam: WPARAM, lparam: LPARAM,
            provider: Option<&IRawElementProviderSimple>,
        ) -> LRESULT;
    }
    "oleaut32.dll" {
        fn SafeArrayCreateVector(kind: VARENUM, first: i32, count: u32) -> *mut SAFEARRAY;
        fn SafeArrayDestroy(array: *const SAFEARRAY) -> HRESULT as Result<()>;
        fn SafeArrayPutElement(
            array: *const SAFEARRAY, place: *const i32, element: *const c_void,
        ) -> HRESULT as Result<()>;
        fn SysAllocStringLen(units: *const u16, count: u32) -> *mut u16;
        fn SysFreeString(text: *const u16);
        fn SysStringLen(text: *const u16) -> u32;
        fn VariantClear(value: *mut VARIANT) -> HRESULT as Result<()>;
    }
}
