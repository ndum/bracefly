//! How this module writes down what Windows offers. Each macro takes a list in a short form
//! of its own and makes the Rust of it.

/// Numbers, each with the name that Windows gives it: `u32 { WM_PAINT = 15, }`.
macro_rules! constants {
    ($($kind:ty { $($(#[$about:meta])* $name:ident = $value:expr,)* })*) => {$($(
        $(#[$about])*
        pub(crate) const $name: $kind = $value;
    )*)*};
}

/// Numbers of a kind of their own: `SHOW_WINDOW_CMD(i32) { SW_HIDE = 0, }`.
macro_rules! numbers {
    ($($(#[$about:meta])* $kind:ident($whole:ty) {
        $($(#[$note:meta])* $name:ident = $value:expr,)*
    })*) => {$(
        $(#[$about])*
        #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
        #[repr(transparent)]
        pub(crate) struct $kind(pub(crate) $whole);

        $(#[$about])*
        impl Nothing for $kind {
            const NOTHING: Self = Self(0);
        }

        $(#[$about])*
        impl Plain for $kind {}

        $($(#[$note])* pub(crate) const $name: $kind = $kind($value);)*
    )*};
}

/// Such numbers of which several can hold at once, joined by `|`.
macro_rules! flags {
    ($($(#[$about:meta])* $kind:ident($whole:ty) $names:tt)*) => {$(
        numbers! { $(#[$about])* $kind($whole) $names }

        impl std::ops::BitOr for $kind {
            type Output = Self;

            fn bitor(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }

        impl std::ops::BitOrAssign for $kind {
            fn bitor_assign(&mut self, other: Self) {
                self.0 |= other.0;
            }
        }

        impl std::ops::BitAnd for $kind {
            type Output = Self;

            fn bitand(self, other: Self) -> Self {
                Self(self.0 & other.0)
            }
        }
    )*};
}

/// Names of things that Windows keeps. Each of them is an address or a number that only
/// Windows reads, and all zeros name nothing.
macro_rules! handles {
    ($($(#[$about:meta])* $name:ident)*) => {$(
        $(#[$about])*
        #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
        #[repr(transparent)]
        pub(crate) struct $name(pub(crate) *mut c_void);

        $(#[$about])*
        impl Nothing for $name {
            const NOTHING: Self = Self(null_mut());
        }

        $(#[$about])*
        impl Plain for $name {}

        $(#[$about])*
        impl $name {
            /// Whether it names nothing. Files have a second sign for that, all ones, which
            /// nothing else uses.
            pub(crate) fn is_invalid(self) -> bool {
                self.0.is_null() || self.0.addr() == usize::MAX
            }
        }

        $(#[$about])*
        impl Answer<Result<Self>> for $name {
            fn answer(self) -> Result<Self> {
                if self.is_invalid() {
                    Err(std::io::Error::last_os_error())
                } else {
                    Ok(self)
                }
            }
        }
    )*};
}

/// Structures as Windows lays them out: `POINT { x: i32, y: i32, }`.
macro_rules! structures {
    ($($(#[$about:meta])* $name:ident { $($field:ident: $kind:ty,)* })*) => {$(
        $(#[$about])*
        #[derive(Clone, Copy, Debug)]
        #[repr(C)]
        pub(crate) struct $name {$(
            #[allow(dead_code, reason = "Windows reads or writes it")]
            pub(crate) $field: $kind,
        )*}

        impl Nothing for $name {
            const NOTHING: Self = Self { $($field: <$kind as Nothing>::NOTHING),* };
        }

        impl Plain for $name {}

        impl Default for $name {
            fn default() -> Self {
                Self::NOTHING
            }
        }
    )*};
}

/// Functions of the editor that Windows calls: `HOOKPROC(i32, WPARAM, LPARAM) -> LRESULT;`.
macro_rules! callbacks {
    ($($name:ident($($kind:ty),*) $(-> $answer:ty)?;)*) => {$(
        pub(crate) type $name = Option<unsafe extern "system" fn($($kind),*) $(-> $answer)?>;

        impl Nothing for $name {
            const NOTHING: Self = None;
        }

        impl Passed for $name {
            type Raw = Self;

            fn pass(self) -> Self {
                self
            }
        }
    )*};
}

/// The functions of the libraries of Windows. A line says what the editor hands over and
/// what it gets, and the function as Windows knows it follows from that:
///
/// - `-> HWND` is the answer as it comes, `-> BOOL as Result<()>` what it means;
/// - `=> ()` is an `HRESULT` that says whether it went well, and `=> PWSTR` one that comes
///   with such a thing in a place that the last argument names;
/// - `as (count(buffer) => u32, …)` gives the arguments of Windows where they are others,
///   each with its type.
macro_rules! functions {
    ($($library:literal {
        $($(#[$about:meta])* fn $name:ident $arguments:tt $(as $passed:tt)?
            $(-> $answer:ty $(as $meaning:ty)?)? $(=> $given:ty)?;)*
    })*) => {$($(
        $(#[$about])*
        function! {
            $library $name $arguments $(as $passed)?; $(-> $answer $(as $meaning)?)? $(=> $given)?
        }
    )*)*};
}

/// One of [`functions`]: first the arguments as Windows takes them, then the answer.
macro_rules! function {
    ($library:literal $name:ident ($($argument:ident: $kind:ty),* $(,)?); $($answer:tt)*) => {
        function! {
            $library $name [$($argument: $kind),*]
            [$(Passed::pass($argument) => <$kind as Passed>::Raw),*] $($answer)*
        }
    };
    ($library:literal $name:ident ($($argument:ident: $kind:ty),* $(,)?)
        as ($($value:expr => $raw:ty),* $(,)?); $($answer:tt)*) => {
        function! {
            $library $name [$($argument: $kind),*] [$($value => $raw),*] $($answer)*
        }
    };
    ($library:literal $name:ident [$($argument:ident: $kind:ty),*]
        [$($value:expr => $raw:ty),*]) => {
        #[inline]
        pub(crate) unsafe fn $name($($argument: $kind),*) {
            #[link(name = $library, kind = "raw-dylib", modifiers = "+verbatim")]
            unsafe extern "system" {
                fn $name($(_: $raw),*);
            }
            // SAFETY: as the caller guarantees.
            unsafe { $name($($value),*) }
        }
    };
    ($library:literal $name:ident [$($argument:ident: $kind:ty),*]
        [$($value:expr => $raw:ty),*] -> $answer:ty) => {
        #[inline]
        pub(crate) unsafe fn $name($($argument: $kind),*) -> $answer {
            #[link(name = $library, kind = "raw-dylib", modifiers = "+verbatim")]
            unsafe extern "system" {
                fn $name($(_: $raw),*) -> $answer;
            }
            // SAFETY: as the caller guarantees.
            unsafe { $name($($value),*) }
        }
    };
    ($library:literal $name:ident [$($argument:ident: $kind:ty),*]
        [$($value:expr => $raw:ty),*] -> $answer:ty as $meaning:ty) => {
        #[inline]
        pub(crate) unsafe fn $name($($argument: $kind),*) -> $meaning {
            #[link(name = $library, kind = "raw-dylib", modifiers = "+verbatim")]
            unsafe extern "system" {
                fn $name($(_: $raw),*) -> $answer;
            }
            // SAFETY: as the caller guarantees.
            unsafe { $name($($value),*) }.answer()
        }
    };
    ($library:literal $name:ident [$($argument:ident: $kind:ty),*]
        [$($value:expr => $raw:ty),*] => $given:ty) => {
        #[inline]
        pub(crate) unsafe fn $name($($argument: $kind),*) -> Result<$given> {
            #[link(name = $library, kind = "raw-dylib", modifiers = "+verbatim")]
            unsafe extern "system" {
                fn $name($(_: $raw,)* _: *mut <$given as Given>::Place) -> HRESULT;
            }
            // SAFETY: as the caller guarantees, with a place for the answer.
            given::<$given>(|place| unsafe { $name($($value,)* place) })
        }
    };
}

/// Interfaces of COM: each with the one that it extends, the number by which an object is
/// asked for it, and those of its methods that the editor calls, each with its place in the
/// table of the object. The rest reads as in [`functions`].
macro_rules! interfaces {
    ($($name:ident: $base:ident = $id:literal {
        $($(#[$about:meta])* $slot:literal fn $method:ident $arguments:tt $(as $passed:tt)?
            $(-> $answer:ty $(as $meaning:ty)?)? $(=> $given:ty)?;)*
    })*) => {$(
        #[derive(Clone, Debug, Eq, PartialEq)]
        #[repr(transparent)]
        pub(crate) struct $name($base);

        // SAFETY: the address of an object that has this interface, as all of them.
        unsafe impl Interface for $name {
            const ID: GUID = GUID::from_u128($id);
        }

        held! { $name }

        impl std::ops::Deref for $name {
            type Target = $base;

            fn deref(&self) -> &$base {
                &self.0
            }
        }

        impl $name {$(
            $(#[$about])*
            method! {
                $slot $method $arguments $(as $passed)?;
                $(-> $answer $(as $meaning)?)? $(=> $given)?
            }
        )*}
    )*};
}

/// How an object goes to Windows and comes from there: as its address, or null for none.
macro_rules! held {
    ($name:ident) => {
        impl Passed for &$name {
            type Raw = *mut c_void;

            fn pass(self) -> *mut c_void {
                self.as_raw()
            }
        }

        impl Passed for Option<&$name> {
            type Raw = *mut c_void;

            fn pass(self) -> *mut c_void {
                self.map_or(null_mut(), Interface::as_raw)
            }
        }

        impl<'a> Taken<'a> for Option<&'a $name> {
            unsafe fn take(raw: &'a *mut c_void) -> Self {
                // SAFETY: a zero is none, and whoever calls holds the object meanwhile.
                unsafe { &*std::ptr::from_ref(raw).cast::<Option<$name>>() }.as_ref()
            }
        }

        impl Given for $name {
            type Place = Option<Self>;
            const EMPTY: Option<Self> = None;

            fn given(place: Option<Self>) -> Result<Self> {
                place.ok_or_else(|| E_POINTER.into())
            }
        }
    };
}

/// One of [`interfaces`].
macro_rules! method {
    ($slot:literal $name:ident ($($argument:ident: $kind:ty),* $(,)?); $($answer:tt)*) => {
        method! {
            $slot $name [$($argument: $kind),*]
            [$(Passed::pass($argument) => <$kind as Passed>::Raw),*] $($answer)*
        }
    };
    ($slot:literal $name:ident ($($argument:ident: $kind:ty),* $(,)?)
        as ($($value:expr => $raw:ty),* $(,)?); $($answer:tt)*) => {
        method! { $slot $name [$($argument: $kind),*] [$($value => $raw),*] $($answer)* }
    };
    ($slot:literal $name:ident [$($argument:ident: $kind:ty),*]
        [$($value:expr => $raw:ty),*]) => {
        #[inline]
        pub(crate) unsafe fn $name(&self, $($argument: $kind),*) {
            type Method = unsafe extern "system" fn(*mut c_void, $($raw),*);
            // SAFETY: the table of the interface has this method there, and the rest is as
            // the caller guarantees.
            unsafe { method_at::<Method>(self, $slot)(self.as_raw(), $($value),*) }
        }
    };
    ($slot:literal $name:ident [$($argument:ident: $kind:ty),*]
        [$($value:expr => $raw:ty),*] -> $answer:ty) => {
        #[inline]
        pub(crate) unsafe fn $name(&self, $($argument: $kind),*) -> $answer {
            type Method = unsafe extern "system" fn(*mut c_void, $($raw),*) -> $answer;
            // SAFETY: the table of the interface has this method there, and the rest is as
            // the caller guarantees.
            unsafe { method_at::<Method>(self, $slot)(self.as_raw(), $($value),*) }
        }
    };
    ($slot:literal $name:ident [$($argument:ident: $kind:ty),*]
        [$($value:expr => $raw:ty),*] -> $answer:ty as $meaning:ty) => {
        #[inline]
        pub(crate) unsafe fn $name(&self, $($argument: $kind),*) -> $meaning {
            type Method = unsafe extern "system" fn(*mut c_void, $($raw),*) -> $answer;
            // SAFETY: the table of the interface has this method there, and the rest is as
            // the caller guarantees.
            unsafe { method_at::<Method>(self, $slot)(self.as_raw(), $($value),*) }.answer()
        }
    };
    ($slot:literal $name:ident [$($argument:ident: $kind:ty),*]
        [$($value:expr => $raw:ty),*] => $given:ty) => {
        #[inline]
        pub(crate) unsafe fn $name(&self, $($argument: $kind),*) -> Result<$given> {
            type Method = unsafe extern "system" fn(
                *mut c_void,
                $($raw,)*
                *mut <$given as Given>::Place,
            ) -> HRESULT;
            // SAFETY: the table of the interface has this method there, and the rest is as
            // the caller guarantees, with a place for the answer.
            given::<$given>(|place| unsafe {
                method_at::<Method>(self, $slot)(self.as_raw(), $($value,)* place)
            })
        }
    };
}

/// Interfaces that objects of the editor have, so that others can call them. The list is that
/// of [`interfaces`] with all methods of an interface in their order, also those of the ones
/// that it extends, whose numbers stand behind its own. It makes a trait with these methods,
/// for the objects to fill; one that gives a thing can also give nothing.
macro_rules! offered {
    ($($name:ident: $service:ident = $id:literal $(| $other:literal)* {
        $($slot:literal fn $method:ident($($argument:ident: $kind:ty),* $(,)?)
            $(-> $answer:ty $(as $meaning:ty)?)? $(=> $given:ty)?;)*
    })*) => {$(
        interfaces! { $name: IUnknown = $id {} }

        /// What an object of the editor does for whoever holds it as this interface.
        pub(crate) trait $service: Object {$(
            offered_method! {
                trait $method [$($argument: $kind),*] $(-> $answer $(as $meaning)?)? $(=> $given)?
            }
        )*}

        #[allow(dead_code, reason = "others ask the objects, and the tests do as they do")]
        impl $name {$(
            method! {
                $slot $method ($($argument: $kind),*);
                $(-> $answer $(as $meaning)?)? $(=> $given)?
            }
        )*}

        impl<T: $service, const PLACE: usize> Table<$name, T, PLACE> {
            pub(crate) const IDS: &'static [GUID] =
                &[GUID::from_u128($id), $(GUID::from_u128($other)),*];

            pub(crate) const METHODS: &'static [*const c_void] = {
                assert!(are_in_order(&[$($slot),*]), "the methods stand in their order");
                &[
                    Held::<T>::query::<PLACE> as *const c_void,
                    Held::<T>::hold::<PLACE> as *const c_void,
                    Held::<T>::release::<PLACE> as *const c_void,
                    $(Self::$method as *const c_void),*
                ]
            };

            $(offered_method! {
                $service $method [$($argument: $kind),*]
                $(-> $answer $(as $meaning)?)? $(=> $given)?
            })*
        }
    )*};
}

/// One of [`offered`]: in the trait for the objects, and as the function that others call.
macro_rules! offered_method {
    (trait $name:ident [$($argument:ident: $kind:ty),*] -> $answer:ty) => {
        fn $name(&self, $($argument: $kind),*) -> $answer;
    };
    (trait $name:ident [$($argument:ident: $kind:ty),*] -> $answer:ty as $meaning:ty) => {
        fn $name(&self, $($argument: $kind),*) -> $meaning;
    };
    (trait $name:ident [$($argument:ident: $kind:ty),*] => $given:ty) => {
        fn $name(&self, $($argument: $kind),*) -> Result<<$given as Given>::Place>;
    };
    ($service:ident $name:ident [$($argument:ident: $kind:ty),*] -> $answer:ty) => {
        unsafe extern "system" fn $name(
            this: *mut c_void,
            $($argument: <$kind as Passed>::Raw),*
        ) -> $answer {
            // SAFETY: whoever holds the object calls its method, with what belongs to that.
            unsafe { $service::$name(Held::<T>::own::<PLACE>(this), $(<$kind as Taken>::take(&$argument)),*) }
        }
    };
    ($service:ident $name:ident [$($argument:ident: $kind:ty),*]
        -> $answer:ty as $meaning:ty) => {
        unsafe extern "system" fn $name(
            this: *mut c_void,
            $($argument: <$kind as Passed>::Raw),*
        ) -> $answer {
            // SAFETY: whoever holds the object calls its method, with what belongs to that.
            unsafe { $service::$name(Held::<T>::own::<PLACE>(this), $(<$kind as Taken>::take(&$argument)),*) }
                .into()
        }
    };
    ($service:ident $name:ident [$($argument:ident: $kind:ty),*] => $given:ty) => {
        unsafe extern "system" fn $name(
            this: *mut c_void,
            $($argument: <$kind as Passed>::Raw,)*
            place: *mut <$given as Given>::Place,
        ) -> HRESULT {
            // SAFETY: whoever holds the object calls its method, with what belongs to that and
            // a place for the answer, which nobody has filled.
            unsafe {
                give::<$given>(place, || {
                    $service::$name(
                        Held::<T>::own::<PLACE>(this),
                        $(<$kind as Taken>::take(&$argument)),*
                    )
                })
            }
        }
    };
}

/// Makes values of the editor objects of COM that have these interfaces:
/// `objects! { Text: IDWriteTextAnalysisSource, IDWriteTextAnalysisSink; }`. A number behind
/// the name is the one by which [`own_of`](super::own_of) knows them.
macro_rules! objects {
    ($($own:ident $(= $id:literal)?: $($name:ident),* $(,)?;)*) => {$(
        $crate::win32::objects! { $own [$($id)?] [] [0] $($name)* }
    )*};
    ($own:ident [$($id:literal)?] [$($done:tt)*] [$place:expr] $name:ident $($more:ident)*) => {
        impl From<$own> for $name {
            fn from(own: $own) -> Self {
                // SAFETY: the table of this interface stands at this place, see below.
                unsafe { $crate::win32::Held::hand_out(own, $place) }
            }
        }

        $crate::win32::objects! {
            $own [$($id)?] [$($done)* [$name $place]] [$place + 1] $($more)*
        }
    };
    ($own:ident [$($id:literal)?] [$([$name:ident $place:expr])*] [$count:expr]) => {
        // SAFETY: each table is that of its interface, for this kind and this place.
        unsafe impl $crate::win32::Object for $own {
            type Tables = [*const *const std::ffi::c_void; $count];

            const TABLES: Self::Tables = [$(
                $crate::win32::Table::<$name, $own, { $place }>::METHODS.as_ptr()
            ),*];

            const IDS: &'static [&'static [$crate::win32::GUID]] = &[$(
                $crate::win32::Table::<$name, $own, { $place }>::IDS
            ),*];

            const OWN: Option<$crate::win32::GUID> =
                [$(Some($crate::win32::GUID::from_u128($id)),)? None][0];
        }
    };
}

/// A text in UTF-16 that a zero closes, made while the editor is built.
macro_rules! w {
    ($text:literal) => {{
        const UNITS: &[u16; $text.len() + 1] = &$crate::win32::units($text);
        $crate::win32::PCWSTR(UNITS.as_ptr())
    }};
}

pub(crate) use {objects, w};
