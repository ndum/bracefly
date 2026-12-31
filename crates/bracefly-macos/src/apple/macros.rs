//! How this module writes down what macOS offers. Each macro takes a list in a short form of
//! its own and makes the Rust of it.

/// Numbers of a kind of their own: `NSAlertStyle(NSUInteger) { Warning = 0, }`.
macro_rules! numbers {
    ($($(#[$about:meta])* $kind:ident($whole:ty) { $($name:ident = $value:expr,)* })*) => {$(
        $(#[$about])*
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[repr(transparent)]
        pub(crate) struct $kind(pub(crate) $whole);

        $(#[$about])*
        impl $kind {
            $(pub(crate) const $name: Self = Self($value);)*
        }

        impl Encoded for $kind {
            fn encode(types: &mut String) {
                <$whole>::encode(types);
            }
        }

        plain! { $kind }
    )*};
}

/// Such numbers of which several can hold at once, joined by `|`.
macro_rules! flags {
    ($($(#[$about:meta])* $kind:ident($whole:ty) $names:tt)*) => {$(
        numbers! { $(#[$about])* $kind($whole) $names }

        impl $kind {
            #[allow(dead_code, reason = "not every kind of flags is asked for this")]
            pub(crate) const fn empty() -> Self {
                Self(0)
            }

            /// Whether all of `other` hold.
            #[allow(dead_code, reason = "not every kind of flags is asked for this")]
            pub(crate) const fn contains(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }

            /// Whether any of `other` holds.
            #[allow(dead_code, reason = "not every kind of flags is asked for this")]
            pub(crate) const fn intersects(self, other: Self) -> bool {
                self.0 & other.0 != 0
            }
        }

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
    )*};
}

/// Structures as macOS lays them out: `CGSize { width: f64, height: f64, }`. The text behind
/// a name is the one by which the runtime knows it, where that is another one.
macro_rules! structures {
    ($($(#[$about:meta])* $name:ident $(= $known:literal)? {
        $($field:ident: $kind:ty,)*
    })*) => {$(
        $(#[$about])*
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        #[repr(C)]
        pub(crate) struct $name {$(
            #[allow(dead_code, reason = "macOS reads or writes it")]
            pub(crate) $field: $kind,
        )*}

        impl Encoded for $name {
            fn encode(types: &mut String) {
                types.push('{');
                types.push_str([$($known,)? stringify!($name)][0]);
                types.push('=');
                $(<$kind>::encode(types);)*
                types.push('}');
            }
        }

        plain! { $name }
    )*};
}

/// What goes to macOS and comes from there as it is.
macro_rules! plain {
    ($($kind:ty)*) => {$(
        impl Answer for $kind {
            type Raw = Self;

            // SAFETY: numbers, for which zeros are fine.
            const NOTHING: Self = unsafe { std::mem::zeroed() };

            unsafe fn take(raw: Self, _: &Name) -> Self {
                raw
            }

            fn hand(self) -> Self {
                self
            }
        }
    )*};
}

/// The classes of objects, each with the one that it extends and those of its methods that the
/// editor calls. A class for the main thread alone has the word `main`; what is no class but
/// a protocol, which objects of many classes can have, has the word `protocol`.
///
/// `- method(…)` is one of an object and `+ method(…)` one of the class itself; `new
/// initWith(…)` makes an object that begins with this method. Behind `->` stands the answer,
/// and behind `=>` that of a method that can fail, which gives an `NSError` then. Whoever
/// calls a method with `unsafe` before its name has to keep to more than the types say. What
/// a class for the main thread does by itself takes a sign of that thread as its last
/// argument.
///
/// One list stands in a file, and for the tests the file says with `described` what is in it.
macro_rules! classes {
    ($($(#[$about:meta])* $name:ident: $above:ident $(, $kind:ident)? { $($methods:tt)* })*) => {
        $(
            $(#[$about])*
            #[repr(C)]
            pub(crate) struct $name {
                above: $above,
            }

            extends! { $name: $above }
            class! { $name $($kind)? }

            impl $name {
                messages! { [$($kind)?] [] $($methods)* }

                #[cfg(test)]
                #[allow(
                    unused_mut,
                    clippy::missing_const_for_fn,
                    reason = "a class can have no methods here"
                )]
                fn describe() -> Vec<Described> {
                    let mut all = Vec::new();
                    describe! { all $name [$($kind)?]; $($methods)* }
                    all
                }
            }
        )*

        #[cfg(test)]
        pub(super) fn described() -> Vec<Described> {
            let mut all = Vec::new();
            $(all.extend($name::describe());)*
            all
        }
    };
}

/// What a type is that stands for the address of an object: it has all of what it extends,
/// and the runtime counts who holds it.
macro_rules! extends {
    ($name:ident: $above:ident) => {
        impl std::ops::Deref for $name {
            type Target = $above;

            fn deref(&self) -> &$above {
                &self.above
            }
        }

        // SAFETY: it stands for nothing but an object of the runtime.
        unsafe impl Object for $name {}

        // SAFETY: the runtime counts who holds an object.
        unsafe impl Counted for $name {
            unsafe fn hold(this: *const Self) {
                // SAFETY: as the caller guarantees.
                unsafe { hold_object(this.cast()) }
            }

            unsafe fn let_go(this: *const Self) {
                // SAFETY: as the caller guarantees.
                unsafe { let_go_of_object(this.cast()) }
            }
        }

        impl Address for $name {
            fn encode_address(types: &mut String) {
                types.push('@');
            }
        }

        impl From<Retained<$name>> for Retained<AnyObject> {
            fn from(own: Retained<$name>) -> Self {
                // SAFETY: whatever extends an object is one.
                unsafe { own.cast() }
            }
        }
    };
}

/// What makes a kind of object a class.
macro_rules! class {
    ($name:ident protocol) => {};
    ($name:ident $(main)?) => {
        impl Class for $name {
            fn class() -> &'static AnyClass {
                static CLASS: KnownClass =
                    KnownClass::new(closed(concat!(stringify!($name), "\0").as_bytes()));
                CLASS.get()
            }
        }
    };
}

/// The methods of a kind of object that the macros above cannot write down, in the block with
/// its functions.
macro_rules! methods {
    ($($rows:tt)*) => {
        messages! { [] [] $($rows)* }
    };
}

/// The rows of [`classes`] for one class. The second list has what stands before a row.
macro_rules! messages {
    ($main:tt []) => {};
    ($main:tt [$($about:tt)*] #[$note:meta] $($more:tt)*) => {
        messages! { $main [$($about)* #[$note]] $($more)* }
    };
    (
        $main:tt $about:tt $sign:tt unsafe $name:ident $arguments:tt
        $(-> $answer:ty)? $(=> $given:ty)?; $($more:tt)*
    ) => {
        message! {
            $sign $main $about [unsafe] $name $arguments $(-> $answer)? $(=> $given)?
        }
        messages! { $main [] $($more)* }
    };
    (
        $main:tt $about:tt $sign:tt $name:ident $arguments:tt
        $(-> $answer:ty)? $(=> $given:ty)?; $($more:tt)*
    ) => {
        message! { $sign $main $about [] $name $arguments $(-> $answer)? $(=> $given)? }
        messages! { $main [] $($more)* }
    };
}

/// One of [`messages`].
macro_rules! message {
    ($sign:tt $main:tt $about:tt $unsafe:tt $name:ident $arguments:tt) => {
        message! { $sign $main $about $unsafe $name $arguments -> () }
    };
    (
        - $main:tt [$($about:tt)*] [$($unsafe:tt)?] $name:ident
        ($($argument:ident: $kind:ty),* $(,)?) -> $answer:ty
    ) => {
        $($about)*
        pub(crate) $($unsafe)? fn $name(&self, $($argument: $kind),*) -> $answer {
            // SAFETY: the method takes and answers this, and the rest is as the caller
            // guarantees.
            unsafe { send!(entry, address_of(self), $name [$($argument: $kind),*] -> $answer) }
        }
    };
    (
        - $main:tt [$($about:tt)*] [$($unsafe:tt)?] $name:ident
        ($($argument:ident: $kind:ty),* $(,)?) => $given:ty
    ) => {
        $($about)*
        pub(crate) $($unsafe)? fn $name(
            &self,
            $($argument: $kind),*
        ) -> Result<$given, Retained<NSError>> {
            // SAFETY: the method takes and answers this, and the rest is as the caller
            // guarantees.
            unsafe { send!(entry, address_of(self), $name [$($argument: $kind),*] => $given) }
        }
    };
    (
        + [$($main:ident)?] [$($about:tt)*] [$($unsafe:tt)?] $name:ident
        ($($argument:ident: $kind:ty),* $(,)?) -> $answer:ty
    ) => {
        $($about)*
        pub(crate) $($unsafe)? fn $name(
            $($argument: $kind,)*
            $(_: sign_of_thread!($main))?
        ) -> $answer {
            // SAFETY: the method takes and answers this, and the rest is as the caller
            // guarantees.
            unsafe {
                send!(
                    entry, address_of_class(Self::class()),
                    $name [$($argument: $kind),*] -> $answer
                )
            }
        }
    };
    (
        new [$($main:ident)?] [$($about:tt)*] [$($unsafe:tt)?] $name:ident
        ($($argument:ident: $kind:ty),* $(,)?) -> $answer:ty
    ) => {
        $($about)*
        pub(crate) $($unsafe)? fn $name(
            $($argument: $kind,)*
            $(_: sign_of_thread!($main))?
        ) -> $answer {
            // SAFETY: the method takes and answers this, the object is a new one, which the
            // method takes over, and the rest is as the caller guarantees.
            unsafe {
                send!(
                    entry, new_object(Self::class()),
                    $name [$($argument: $kind),*] -> $answer
                )
            }
        }
    };
}

/// What a class for the main thread wants to see.
macro_rules! sign_of_thread {
    (main) => {
        MainThreadMarker
    };
}

/// Sends the message `$name` to the object at the address `$receiver`, for which `$entry` says
/// what to call, and makes of the answer what it means.
macro_rules! send {
    (
        $entry:expr, $receiver:expr,
        $name:ident [$($argument:ident: $kind:ty),*] -> $answer:ty
    ) => {{
        let name = name!($name [$($argument)*]);
        let (receiver, selector) = ($receiver, name.selector());
        let send: unsafe extern "C-unwind" fn(
            *mut AnyObject,
            Sel,
            $($kind),*
        ) -> <$answer as Answer>::Raw = std::mem::transmute($entry(receiver, selector));
        <$answer as Answer>::take(send(receiver, selector, $($argument),*), name)
    }};
    (
        $entry:expr, $receiver:expr,
        $name:ident [$($argument:ident: $kind:ty),*] => $given:ty
    ) => {{
        let name = name!($name [$($argument)* error]);
        let (receiver, selector) = ($receiver, name.selector());
        let send: unsafe extern "C-unwind" fn(
            *mut AnyObject,
            Sel,
            $($kind,)*
            *mut *mut NSError,
        ) -> <$given as Given>::Raw = std::mem::transmute($entry(receiver, selector));
        let mut error = std::ptr::null_mut();
        let raw = send(receiver, selector, $($argument,)* &raw mut error);
        <$given as Given>::given(raw, name).ok_or_else(|| NSError::behind(error))
    }};
}

/// The name of a method with these arguments: `setFrame_display` is `setFrame:display:`.
macro_rules! name {
    ($name:ident [$($argument:ident)*]) => {{
        const TEXT: &str = stringify!($name);
        const COUNT: usize = <[&str]>::len(&[$(stringify!($argument)),*]);
        const BYTES: [u8; length_of_name(TEXT, COUNT)] = name_of_method(TEXT, COUNT);
        static NAME: Name = Name::new(closed(&BYTES));
        &NAME
    }};
}

/// The name of a method as the runtime has it: `sel!("setFrame:display:")`.
macro_rules! sel {
    ($name:literal) => {{
        static NAME: $crate::apple::Name =
            $crate::apple::Name::new($crate::apple::closed(concat!($name, "\0").as_bytes()));
        NAME.selector()
    }};
}

/// What a method takes and answers, in the short form that the runtime has for it.
macro_rules! types {
    ([$($kind:ty),*] -> $answer:ty) => {{
        let mut types = String::new();
        <$answer as Encoded>::encode(&mut types);
        types.push_str("@:");
        $(<$kind as Encoded>::encode(&mut types);)*
        types
    }};
}

/// Notes the rows of [`classes`] for the tests.
#[cfg(test)]
macro_rules! describe {
    ($all:ident $of:ident $main:tt;) => {};
    ($all:ident $of:ident $main:tt; #[$about:meta] $($more:tt)*) => {
        describe! { $all $of $main; $($more)* }
    };
    ($all:ident $of:ident $main:tt; $sign:tt unsafe $($more:tt)*) => {
        describe! { $all $of $main; $sign $($more)* }
    };
    (
        $all:ident $of:ident $main:tt; $sign:tt $name:ident
        ($($argument:ident: $kind:ty),* $(,)?) $(-> $answer:ty)?; $($more:tt)*
    ) => {
        $all.push(Described {
            of: stringify!($of),
            is_protocol: stringify!($main) == "[protocol]",
            is_of_class: stringify!($sign) == "+",
            name: name!($name [$($argument)*]),
            types: types!([$($kind),*] -> <answer!($($answer)?) as Answer>::Raw),
        });
        describe! { $all $of $main; $($more)* }
    };
    (
        $all:ident $of:ident $main:tt; $sign:tt $name:ident
        ($($argument:ident: $kind:ty),* $(,)?) => $given:ty; $($more:tt)*
    ) => {
        $all.push(Described {
            of: stringify!($of),
            is_protocol: stringify!($main) == "[protocol]",
            is_of_class: stringify!($sign) == "+",
            name: name!($name [$($argument)* error]),
            types: types!([$($kind,)* *mut *mut NSError] -> <$given as Given>::Raw),
        });
        describe! { $all $of $main; $($more)* }
    };
}

/// The answer of a method, which is nothing where the list names none.
macro_rules! answer {
    () => {
        ()
    };
    ($kind:ty) => {
        $kind
    };
}

/// A class of the editor, whose objects macOS calls:
///
/// ```text
/// struct View(State): NSView, main = "OwnView" with NSTextInputClient;
/// new initWithFrame(frame: NSRect);
/// super keyDown(event: &NSEvent) = key_for_view;
/// - keyDown(event: &NSEvent) = key_down;
/// ```
///
/// It says what an object holds, the class above its own and the name that the runtime gets,
/// and with `main` that it is for the main thread alone; then the protocols that it keeps to;
/// how one begins, which makes a function of the same name that takes the state behind the
/// arguments; what the class above does by itself, as a function of the editor; and last what
/// macOS calls, each with the function of the editor that does it. What is called this way
/// has the types that macOS wants, which the comparison with the documentation proves.
macro_rules! own_class {
    (
        $(#[$about:meta])*
        $seen:vis struct $own:ident($state:ty): $above:ident $(, $main:ident)? = $name:literal
            $(with $($protocol:ident),+)?;
        $($rows:tt)*
    ) => {
        $(#[$about])*
        #[repr(C)]
        $seen struct $own {
            above: $above,
        }

        const _: () = {
            use $crate::apple::*;

            extends! { $own: $above }

            impl Class for $own {
                fn class() -> &'static AnyClass {
                    known::<Self>().class()
                }
            }

            impl Own for $own {
                type State = $state;
                type Above = $above;

                const NAME: &'static std::ffi::CStr = closed(concat!($name, "\0").as_bytes());
                const PROTOCOLS: &'static [&'static std::ffi::CStr] =
                    &[$($(closed(concat!(stringify!($protocol), "\0").as_bytes())),+)?];

                fn place_of_known() -> &'static std::sync::OnceLock<Known> {
                    static KNOWN: std::sync::OnceLock<Known> = std::sync::OnceLock::new();
                    &KNOWN
                }

                fn methods() -> Vec<Method> {
                    let mut all = Vec::new();
                    own_methods! { $own all; $($rows)* }
                    all
                }
            }

            $($(
                impl AsRef<$protocol> for $own {
                    fn as_ref(&self) -> &$protocol {
                        // SAFETY: the class keeps to the protocol, and both are the address
                        // of the object.
                        unsafe { &*std::ptr::from_ref(self).cast() }
                    }
                }
            )+)?

            #[allow(non_snake_case, reason = "the names of macOS")]
            impl $own {
                own_functions! { $above $state [$($main)?]; $($rows)* }

                $(
                    /// A sign of the main thread, on which such an object lives.
                    #[allow(dead_code, reason = "not every class asks for it")]
                    pub(crate) const fn mtm(&self) -> sign_of_thread!($main) {
                        // SAFETY: the object was made on that thread, and does not leave it.
                        unsafe { MainThreadMarker::new_unchecked() }
                    }
                )?
            }
        };
    };
}

/// What macOS calls of an [`own_class`].
macro_rules! own_methods {
    ($own:ident $all:ident;) => {};
    (
        $own:ident $all:ident;
        - $name:ident ($($argument:ident: $kind:ty),* $(,)?) $(-> $answer:ty)? = $function:ident;
        $($more:tt)*
    ) => {
        $all.push(Method {
            name: name!($name [$($argument)*]),
            entry: {
                unsafe extern "C-unwind" fn call(
                    own: &$own,
                    _: Sel,
                    $($argument: $kind),*
                ) -> <answer!($($answer)?) as Answer>::Raw {
                    if is_at_its_end(own) {
                        return <answer!($($answer)?) as Answer>::NOTHING;
                    }
                    Answer::hand($own::$function(own, $($argument),*))
                }
                // SAFETY: the runtime calls it as the types beside it say.
                unsafe { std::mem::transmute::<*const (), Entry>(call as *const ()) }
            },
            types: types!([$($kind),*] -> <answer!($($answer)?) as Answer>::Raw),
        });
        own_methods! { $own $all; $($more)* }
    };
    ($own:ident $all:ident; new $name:ident $arguments:tt; $($more:tt)*) => {
        own_methods! { $own $all; $($more)* }
    };
    (
        $own:ident $all:ident;
        super $name:ident $arguments:tt $(-> $answer:ty)? = $function:ident; $($more:tt)*
    ) => {
        own_methods! { $own $all; $($more)* }
    };
}

/// The functions that an [`own_class`] gets for the editor.
macro_rules! own_functions {
    ($above:ident $state:ty [$($main:ident)?];) => {};
    (
        $above:ident $state:ty [$($main:ident)?];
        new $name:ident ($($argument:ident: $kind:ty),* $(,)?); $($more:tt)*
    ) => {
        /// An object that holds `state` and begins as one of the class above does.
        fn $name(
            $($argument: $kind,)*
            state: $state
            $(, _: sign_of_thread!($main))?
        ) -> Retained<Self> {
            // SAFETY: the method takes and answers this, and takes the new object over.
            unsafe {
                send!(
                    entry_of_class::<$above>, new_own::<Self>(state),
                    $name [$($argument: $kind),*] -> Retained<Self>
                )
            }
        }

        own_functions! { $above $state [$($main)?]; $($more)* }
    };
    (
        $above:ident $state:ty [$($main:ident)?];
        super $name:ident ($($argument:ident: $kind:ty),* $(,)?) $(-> $answer:ty)?
            = $function:ident;
        $($more:tt)*
    ) => {
        /// What the class above does by itself.
        fn $function(&self, $($argument: $kind),*) $(-> $answer)? {
            // SAFETY: the method takes and answers this.
            unsafe {
                send!(
                    entry_of_class::<$above>, address_of(self),
                    $name [$($argument: $kind),*] -> answer!($($answer)?)
                )
            }
        }

        own_functions! { $above $state [$($main)?]; $($more)* }
    };
    (
        $above:ident $state:ty [$($main:ident)?];
        - $name:ident $arguments:tt $(-> $answer:ty)? = $function:ident; $($more:tt)*
    ) => {
        own_functions! { $above $state [$($main)?]; $($more)* }
    };
}

pub(crate) use {
    answer, extends, name, own_class, own_functions, own_methods, sel, send, sign_of_thread, types,
};
