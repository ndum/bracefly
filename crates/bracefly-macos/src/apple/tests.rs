//! The tests of the part that sends messages and makes classes run on the runtime of macOS
//! and on what stands for it elsewhere. What macOS has to say of the lists, it says on a Mac.

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;

use super::*;

// What the methods of the tests answer beside that.
plain! { *mut AnyObject Option<Sel> }

impl NSObject {
    methods! {
        + new() -> Retained<Self>;
    }
}

/// Counts how often something ended.
#[derive(Clone, Default)]
struct Ends(Rc<Cell<usize>>);

struct End(Ends);

impl Ends {
    fn one(&self) -> End {
        End(self.clone())
    }

    fn count(&self) -> usize {
        self.0.get()
    }
}

impl Drop for End {
    fn drop(&mut self) {
        let own = &(self.0).0;
        own.set(own.get() + 1);
    }
}

/// What the objects of the tests hold.
pub(crate) struct Contents {
    _end: End,
    others: RefCell<Vec<Retained<Sum>>>,
    calls: Cell<usize>,
    /// Whom to ask for its level when this goes, and where the answer goes.
    asks: RefCell<Option<(*const Sum, Rc<Cell<isize>>)>>,
}

impl Contents {
    fn new(ends: &Ends) -> Self {
        Self {
            _end: ends.one(),
            others: RefCell::default(),
            calls: Cell::new(0),
            asks: RefCell::default(),
        }
    }
}

impl Drop for Contents {
    fn drop(&mut self) {
        if let Some((own, level)) = self.asks.take() {
            // SAFETY: the object is there until the classes above this one have ended it.
            let own: &Adds = unsafe { &*own }.as_ref();
            level.set(own.level());
        }
    }
}

own_class! {
    pub(crate) struct Sum(Contents): NSObject = "BraceflyTestSum" with Adds;

    new init();

    - addRect_times_toRange(rect: NSRect, times: f64, range: NSRange) -> NSRect = add_rect;
    - countOf_with(object: Option<&AnyObject>, is_double: bool) -> u16 = count_of;
    - lastOne() -> Option<Retained<Sum>> = last_one;
    - newOne() -> *mut AnyObject = new_one;
    - noArgument() = no_argument;
    - selectorAfter(selector: Sel) -> Option<Sel> = selector_after;
    - takeWithFlag_error(is_good: bool, error: *mut *mut NSError) -> *mut AnyObject = take;
    - doWithFlag_error(is_good: bool, error: *mut *mut NSError) -> bool = act;
    - level() -> isize = level;
}

#[expect(clippy::unused_self, reason = "each is a method of the object")]
impl Sum {
    fn add_rect(&self, rect: NSRect, times: f64, range: NSRange) -> NSRect {
        NSRect::new(
            NSPoint::new(rect.origin.x * times, rect.origin.y * times),
            #[expect(clippy::cast_precision_loss, reason = "small numbers")]
            NSSize::new(
                rect.size.width + range.location as f64,
                rect.size.height + range.length as f64,
            ),
        )
    }

    fn count_of(&self, object: Option<&AnyObject>, is_double: bool) -> u16 {
        let one = u16::from(object.is_some());
        if is_double { 2 * one } else { one }
    }

    fn last_one(&self) -> Option<Retained<Self>> {
        self.ivars().others.borrow().last().cloned()
    }

    /// A method of a name like this gives its object, which this has to do by itself.
    fn new_one(&self) -> *mut AnyObject {
        let other = self.last_one();
        other.map_or(std::ptr::null_mut(), |own| own.into_address().cast())
    }

    fn no_argument(&self) {
        self.ivars().calls.set(self.ivars().calls.get() + 1);
    }

    fn selector_after(&self, selector: Sel) -> Option<Sel> {
        (selector == sel!("lastOne")).then(|| sel!("newOne"))
    }

    /// Shows what it has, or a reason, which is any object here.
    fn take(&self, is_good: bool, error: *mut *mut NSError) -> *mut AnyObject {
        if is_good {
            return self
                .last_one()
                .map_or(std::ptr::null_mut(), |own| own.autorelease().cast());
        }
        self.act(false, error);
        std::ptr::null_mut()
    }

    fn act(&self, is_good: bool, error: *mut *mut NSError) -> bool {
        if !is_good {
            // SAFETY: whoever asks has a place for the reason.
            unsafe { *error = self.retain().autorelease().cast() };
        }
        is_good
    }

    fn level(&self) -> isize {
        1
    }
}

own_class! {
    struct Below(End): Sum = "BraceflyTestBelow";

    super level() -> isize = level_above;
    super countOf_with(object: Option<&AnyObject>, is_double: bool) -> u16 = count_above;
    - level() -> isize = own_level;
    - countOf_with(object: Option<&AnyObject>, is_double: bool) -> u16 = own_count;
}

impl Below {
    fn own_level(&self) -> isize {
        self.level_above() + 1
    }

    fn own_count(&self, object: Option<&AnyObject>, is_double: bool) -> u16 {
        10 + self.count_above(object, is_double)
    }
}

classes! {
    /// The methods of [`Sum`] as somebody else sees them.
    Adds: AnyObject, protocol {
        - addRect_times_toRange(rect: NSRect, times: f64, range: NSRange) -> NSRect;
        - countOf_with(object: Option<&AnyObject>, is_double: bool) -> u16;
        - lastOne() -> Option<Retained<Sum>>;
        - newOne() -> Retained<Sum>;
        - noArgument();
        - selectorAfter(selector: Sel) -> Option<Sel>;
        - takeWithFlag_error(is_good: bool) => Retained<Sum>;
        - doWithFlag_error(is_good: bool) => ();
        - level() -> isize;
    }
}

fn sum(ends: &Ends) -> Retained<Sum> {
    Sum::init(Contents::new(ends))
}

#[test]
fn a_name_of_a_method_is_that_of_the_runtime() {
    let texts = [
        name!(isOpaque []),
        name!(setTitle[title]),
        name!(setFrame_display [frame display]),
        name!(r#type []),
    ];
    let expected = [c"isOpaque", c"setTitle:", c"setFrame:display:", c"type"];
    assert_eq!(texts.map(Name::text), expected);
    assert_eq!(sel!("setTitle:").name(), c"setTitle:");
    assert_eq!(sel!("setTitle:"), name!(setTitle[title]).selector());
    assert_ne!(sel!("setTitle:"), sel!("setTitle"));
    let gives = |text| Name::new(text).gives();
    let given = [
        c"new",
        c"newOne",
        c"alloc",
        c"initWithTitle:",
        c"copy",
        c"mutableCopy",
    ];
    assert!(given.into_iter().all(gives));
    let shown = [
        c"newer",
        c"initial",
        c"copyright",
        c"title",
        c"",
        c"renew",
        c"allocate",
    ];
    assert!(!shown.into_iter().any(gives));
}

#[test]
fn an_object_lives_as_long_as_somebody_holds_it() {
    let ends = Ends::default();
    let one = sum(&ends);
    let other = one.clone();
    drop(one);
    assert_eq!(ends.count(), 0);
    let third = other.retain();
    drop(other);
    third.no_argument();
    assert_eq!(third.ivars().calls.get(), 1);
    drop(third);
    assert_eq!(ends.count(), 1);
    // One in a pool ends with that.
    autoreleasepool(|| {
        let shown = sum(&ends).autorelease();
        assert_eq!(ends.count(), 1);
        // SAFETY: the pool holds it.
        let held = unsafe { Retained::shown(shown) }.expect("an object");
        drop(held);
        assert_eq!(ends.count(), 1);
    });
    assert_eq!(ends.count(), 2);
    // SAFETY: there is none.
    assert!(unsafe { Retained::<Sum>::given(std::ptr::null_mut()) }.is_none());
    // SAFETY: the same.
    assert!(unsafe { Retained::<Sum>::shown(std::ptr::null_mut()) }.is_none());
}

#[test]
fn a_message_takes_and_answers_what_its_types_say() {
    let ends = Ends::default();
    let own = sum(&ends);
    let adds: &Adds = own.as_ref();
    let rect = NSRect::new(NSPoint::new(1.0, 2.0), NSSize::new(3.0, 4.0));
    let added = adds.addRect_times_toRange(rect, 1.5, NSRange::new(7, 9));
    let expected = NSRect::new(NSPoint::new(1.5, 3.0), NSSize::new(10.0, 13.0));
    assert_eq!(added, expected);
    assert_eq!(adds.countOf_with(None, true), 0);
    assert_eq!(adds.countOf_with(Some(&own), true), 2);
    assert_eq!(adds.countOf_with(Some(&own), false), 1);
    adds.noArgument();
    adds.noArgument();
    assert_eq!(own.ivars().calls.get(), 2);
    assert_eq!(adds.selectorAfter(sel!("lastOne")), Some(sel!("newOne")));
    assert_eq!(adds.selectorAfter(sel!("newOne")), None);
}

/// Nothing is held too long, and nothing goes too early.
#[test]
fn what_a_method_shows_is_held_and_what_it_gives_is_taken_over() {
    let ends = Ends::default();
    let own = sum(&ends);
    let adds: &Adds = own.as_ref();
    assert!(adds.lastOne().is_none());
    own.ivars().others.borrow_mut().push(sum(&ends));
    let (shown, given) = autoreleasepool(|| (adds.lastOne(), adds.newOne()));
    let shown = shown.expect("an object");
    own.ivars().others.borrow_mut().clear();
    assert_eq!(ends.count(), 0);
    drop(shown);
    assert_eq!(ends.count(), 0);
    given.no_argument();
    drop(given);
    assert_eq!(ends.count(), 1);
    drop(own);
    assert_eq!(ends.count(), 2);
}

/// One takes the place in memory that another one just left.
#[test]
fn objects_of_many_threads_end_at_the_same_time() {
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                let ends = Ends::default();
                for made in 1..=2000 {
                    drop(sum(&ends));
                    assert_eq!(ends.count(), made);
                }
            });
        }
    });
}

#[test]
fn a_method_that_fails_says_why() {
    let ends = Ends::default();
    let own = sum(&ends);
    let adds: &Adds = own.as_ref();
    own.ivars().others.borrow_mut().push(sum(&ends));
    autoreleasepool(|| {
        assert!(adds.takeWithFlag_error(true).is_ok());
        assert!(adds.doWithFlag_error(true).is_ok());
        let address = std::ptr::from_ref(&*own).addr();
        for error in [
            adds.takeWithFlag_error(false).err(),
            adds.doWithFlag_error(false).err(),
        ] {
            let error = error.expect("a reason");
            assert_eq!(std::ptr::from_ref(&*error).addr(), address);
        }
    });
    drop(own);
    assert_eq!(ends.count(), 2);
}

#[test]
fn a_class_does_in_its_own_way_what_the_one_above_it_does() {
    let ends = Ends::default();
    // Both of them hold something, each in a place of its own.
    let own = new_own::<Below>(ends.one());
    // SAFETY: the object is a new one, whose upper part nobody has filled.
    let below = unsafe {
        super::own::fill::<Sum>(own.cast(), Contents::new(&ends));
        Retained::given(own.cast::<Below>()).expect("an object")
    };
    let sum: &Sum = &below;
    let above: &Adds = sum.as_ref();
    assert_eq!(above.level(), 2);
    assert_eq!(above.countOf_with(Some(&below), true), 12);
    // It is one of its class and of all above, and none of another.
    assert!(below.downcast_ref::<Below>().is_some());
    assert!(below.downcast_ref::<Sum>().is_some());
    assert!(below.downcast_ref::<NSObject>().is_some());
    let other = super::tests::sum(&ends);
    assert!(other.downcast_ref::<Sum>().is_some());
    assert!(other.downcast_ref::<Below>().is_none());
    drop(below);
    assert_eq!(ends.count(), 2);
    drop(other);
    assert_eq!(ends.count(), 3);
}

/// The upper part of such an object is empty, as that of any object is at its end.
#[test]
fn an_empty_place_is_never_read() {
    let ends = Ends::default();
    let own = new_own::<Below>(ends.one());
    // SAFETY: the object is a new one.
    let below = unsafe { Retained::given(own.cast::<Below>()) }.expect("an object");
    let read = catch_unwind(AssertUnwindSafe(|| below.last_one().is_some()));
    assert!(read.is_err());
}

/// The classes above the own one can call an object while they end it.
#[test]
fn an_object_at_its_end_answers_nothing() {
    let (ends, level) = (Ends::default(), Rc::new(Cell::new(-1)));
    let own = sum(&ends);
    let adds: &Adds = own.as_ref();
    assert_eq!(adds.level(), 1);
    let asks = Some((std::ptr::from_ref(&*own), Rc::clone(&level)));
    own.ivars().asks.replace(asks);
    drop(own);
    assert_eq!((level.get(), ends.count()), (0, 1));
}

#[test]
fn an_error_of_the_editor_ends_the_pools_around_it() {
    let ends = Ends::default();
    let own = sum(&ends);
    let adds: &Adds = own.as_ref();
    own.ivars().others.borrow_mut().push(sum(&ends));
    let done = catch_unwind(AssertUnwindSafe(|| {
        autoreleasepool(|| {
            let _ = adds.lastOne();
            own.ivars().others.borrow_mut().clear();
            assert_eq!(ends.count(), 0);
            panic!("on purpose");
        });
    }));
    assert!(done.is_err());
    assert_eq!(ends.count(), 1);
}

#[test]
fn an_object_begins_as_its_class_says() {
    let own = NSObject::new();
    assert!(own.downcast_ref::<NSObject>().is_some());
    let any: Retained<AnyObject> = own.clone().into();
    drop(own);
    assert!(any.downcast_ref::<NSObject>().is_some());
}

#[test]
fn a_block_runs_what_it_was_made_of_and_ends_it_once() {
    let (ends, runs) = (Ends::default(), Rc::new(Cell::new(0)));
    let (end, count) = (ends.one(), Rc::clone(&runs));
    let own = block(move || {
        let _ = &end;
        count.set(count.get() + 1);
    });
    let run = |own: &Block| {
        // SAFETY: the block takes nothing; one argument more, which it does not read, is what
        // a caller of C could hand over as well.
        unsafe { own.call(0_usize) }
    };
    run(&own);
    let other = own.clone();
    drop(own);
    run(&other);
    assert_eq!((runs.get(), ends.count()), (2, 0));
    drop(other);
    assert_eq!((runs.get(), ends.count()), (2, 1));
}

/// What a type says, without what it can say in more than one way: the names in it, whether a
/// number has a sign, and what is behind an address.
fn plain(types: &str) -> String {
    fn one(rest: &mut std::iter::Peekable<std::str::Chars<'_>>, plain: &mut String) {
        while rest.next_if(|sign| "rnNoORVAj+".contains(*sign)).is_some() {}
        match rest.next() {
            Some('^') => {
                one(rest, &mut String::new());
                plain.push('^');
            }
            Some('*') => plain.push('^'),
            Some('@') => {
                plain.push('@');
                if rest.next_if_eq(&'?').is_some() {
                    if rest.next_if_eq(&'<').is_some() {
                        let mut depth = 1;
                        while depth > 0 {
                            match rest.next() {
                                Some('<') => depth += 1,
                                Some('>') | None => depth -= 1,
                                _ => {}
                            }
                        }
                    }
                } else if rest.next_if_eq(&'"').is_some() {
                    while rest.next().is_some_and(|sign| sign != '"') {}
                }
            }
            Some(open @ ('{' | '(')) => {
                let close = if open == '{' { '}' } else { ')' };
                plain.push(open);
                while rest
                    .next_if(|sign| *sign != '=' && *sign != close)
                    .is_some()
                {}
                rest.next_if_eq(&'=');
                while rest.next_if_eq(&close).is_none() && rest.peek().is_some() {
                    if rest.next_if_eq(&'"').is_some() {
                        while rest.next().is_some_and(|sign| sign != '"') {}
                    }
                    one(rest, plain);
                }
                plain.push(close);
            }
            Some('[') => {
                plain.push('[');
                while let Some(digit) = rest.next_if(char::is_ascii_digit) {
                    plain.push(digit);
                }
                while rest.next_if_eq(&']').is_none() && rest.peek().is_some() {
                    one(rest, plain);
                }
                plain.push(']');
            }
            Some(sign) => plain.push(match sign {
                'L' => 'i',
                'l' => 'i',
                'C' | 'S' | 'I' | 'Q' => sign.to_ascii_lowercase(),
                _ => sign,
            }),
            None => {}
        }
    }

    let (mut rest, mut plain) = (types.chars().peekable(), String::new());
    while rest.peek().is_some() {
        one(&mut rest, &mut plain);
        // Where the argument lies, which nobody needs to know.
        while rest
            .next_if(|sign| sign.is_ascii_digit() || *sign == '-')
            .is_some()
        {}
    }
    plain
}

#[test]
fn types_are_written_as_the_runtime_has_them() {
    let of = |name: &str| {
        let own = described()
            .into_iter()
            .find(|own| own.name.text().to_str() == Ok(name));
        own.map_or_default(|own| own.types)
    };
    let rect = "{CGRect={CGPoint=dd}{CGSize=dd}}";
    assert_eq!(
        of("addRect:times:toRange:"),
        format!("{rect}@:{rect}d{{_NSRange=QQ}}")
    );
    assert_eq!(of("countOf:with:"), "S@:@B");
    assert_eq!(of("noArgument"), "v@:");
    assert_eq!(of("selectorAfter:"), ":@::");
    assert_eq!(of("takeWithFlag:error:"), "@@:B^@");
    assert_eq!(of("doWithFlag:error:"), "B@:B^@");
    // The class of the editor says the same of its methods.
    for Method { name, types, .. } in Sum::methods() {
        let text = name.text().to_str().unwrap_or_default();
        assert_eq!(plain(&types), plain(&of(text)), "{text}");
    }
    let same = [
        // As the runtime tells them, with places, and as a protocol does.
        ("v@:{CGSize=dd}", "v32@0:8{CGSize=\"width\"d\"height\"d}16"),
        ("@@:q", "@\"NSMenuItem\"24@0:8q16"),
        ("v@:@?", "v24@0:8@?<v@?@\"NSURLRequest\">16"),
        ("B@:^@", "B24@0:8o^@16"),
        ("^v@:", "^v16@0:8"),
        ("v@:^{}", "v24@0:8^{CGColorSpace=}16"),
        ("v@:@Q", "Vv32@0:8@\"<NSWindowDelegate>\"16q24"),
        ("v@:^v", "v24@0:8r*16"),
    ];
    for (own, theirs) in same {
        assert_eq!(plain(own), plain(theirs));
    }
    for (own, theirs) in [
        ("v@:d", "v20@0:8f16"),
        ("v@:@", "v16@0:8"),
        ("B@:", "q16@0:8"),
    ] {
        assert_ne!(plain(own), plain(theirs));
    }
}

/// What macOS has to say of the lists. It runs where macOS is.
#[cfg(target_os = "macos")]
pub(crate) mod on_a_mac {
    use std::ffi::{CStr, c_char, c_uint, c_void};

    use super::super::{
        accessibility, app_kit, foundation, metal,
        system::{objc_getClass, objc_getProtocol},
    };
    use super::*;

    /// A method as a protocol describes it.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Description {
        name: Option<Sel>,
        types: *const c_char,
    }

    #[link(name = "objc")]
    unsafe extern "C" {
        safe fn class_getClassMethod(class: &AnyClass, name: Sel) -> *const c_void;
        safe fn class_getInstanceMethod(class: &AnyClass, name: Sel) -> *const c_void;
        safe fn object_getClass(object: &AnyObject) -> &'static AnyClass;
        fn method_getTypeEncoding(method: *const c_void) -> *const c_char;
        fn protocol_copyMethodDescriptionList(
            protocol: &AnyProtocol,
            is_required: bool,
            is_of_objects: bool,
            count: *mut c_uint,
        ) -> *mut Description;
        fn protocol_getMethodDescription(
            protocol: &AnyProtocol,
            name: Sel,
            is_required: bool,
            is_of_objects: bool,
        ) -> Description;
        fn free(memory: *mut c_void);
    }

    fn text(types: *const c_char) -> Option<String> {
        // SAFETY: the runtime closes its texts with a zero.
        let types = (!types.is_null()).then(|| unsafe { CStr::from_ptr(types) });
        types.map(|types| types.to_string_lossy().into_owned())
    }

    /// What `class` says of its method `name`.
    fn in_class(class: &AnyClass, name: Sel, is_of_class: bool) -> Option<String> {
        let method = if is_of_class {
            class_getClassMethod(class, name)
        } else {
            class_getInstanceMethod(class, name)
        };
        // SAFETY: the method of a class that is there.
        (!method.is_null()).then(|| text(unsafe { method_getTypeEncoding(method) }))?
    }

    /// What the protocol `protocol` says of its method `name`.
    fn in_protocol(protocol: &CStr, name: Sel) -> Option<String> {
        // SAFETY: the name ends in a zero, and the protocol is there.
        unsafe {
            let protocol = objc_getProtocol(protocol.as_ptr())?;
            [true, false].into_iter().find_map(|is_required| {
                let own = protocol_getMethodDescription(protocol, name, is_required, true);
                text(own.types)
            })
        }
    }

    /// An object of a class or a protocol of which macOS keeps the real one to itself.
    fn sample(of: &str) -> Option<Retained<AnyObject>> {
        let session = NSURLSessionConfiguration::ephemeralSessionConfiguration;
        let device = MTLCreateSystemDefaultDevice();
        let pass = MTLRenderPassDescriptor::renderPassDescriptor;
        let pipeline = MTLRenderPipelineDescriptor::new;
        let texture = || {
            MTLTextureDescriptor::texture2DDescriptorWithPixelFormat_width_height_mipmapped(
                MTLPixelFormat::R8Unorm,
                4,
                4,
                false,
            )
        };
        Some(match of {
            "MTLBuffer" => {
                let options = MTLResourceOptions::StorageModeShared;
                device?.newBufferWithLength_options(16, options)?.into()
            }
            "MTLCommandBuffer" => device?.newCommandQueue()?.commandBuffer()?.into(),
            "MTLCommandQueue" => device?.newCommandQueue()?.into(),
            "MTLCompileOptions" => MTLCompileOptions::new().into(),
            "MTLDevice" => device?.into(),
            "MTLRenderPassColorAttachmentDescriptorArray" => pass().colorAttachments().into(),
            "MTLRenderPassColorAttachmentDescriptor" => {
                // SAFETY: the first of eight.
                unsafe { pass().colorAttachments().objectAtIndexedSubscript(0).into() }
            }
            "MTLRenderPassDescriptor" => pass().into(),
            "MTLRenderPipelineColorAttachmentDescriptorArray" => {
                pipeline().colorAttachments().into()
            }
            "MTLRenderPipelineColorAttachmentDescriptor" => {
                // SAFETY: the first of eight.
                unsafe {
                    pipeline()
                        .colorAttachments()
                        .objectAtIndexedSubscript(0)
                        .into()
                }
            }
            "MTLRenderPipelineDescriptor" => pipeline().into(),
            "MTLTexture" => device?.newTextureWithDescriptor(&texture())?.into(),
            "MTLTextureDescriptor" => texture().into(),
            "NSURLSessionConfiguration" => session().into(),
            _ => return None,
        })
    }

    /// Each method in the lists is there and takes and answers what they say.
    #[test]
    fn macos_has_every_method_of_the_lists() {
        autoreleasepool(|| {
            let mut all = foundation::described();
            all.extend(app_kit::described());
            all.extend(accessibility::described());
            all.extend(metal::described());
            assert!(all.len() > 250, "{}", all.len());
            let (mut wrong, mut unknown) = (Vec::new(), Vec::new());
            for own in &all {
                let selector = own.name.selector();
                let of = std::ffi::CString::new(own.of).unwrap_or_default();
                let of_macos = if own.is_protocol {
                    in_protocol(&of, selector)
                } else {
                    // SAFETY: the name ends in a zero.
                    let class = unsafe { objc_getClass(of.as_ptr()) };
                    let class = class.unwrap_or_else(|| panic!("macOS has no {}", own.of));
                    in_class(class, selector, own.is_of_class)
                };
                let of_macos = of_macos.or_else(|| {
                    let sample = sample(own.of)?;
                    in_class(object_getClass(&sample), selector, false)
                });
                let name = format!("{} {:?}", own.of, own.name.text());
                match of_macos {
                    Some(theirs) if plain(&theirs) == plain(&own.types) => {}
                    Some(theirs) => wrong.push(format!("{name}: {} | {theirs}", own.types)),
                    None => unknown.push(name),
                }
            }
            assert!(wrong.is_empty(), "{wrong:#?}");
            // macOS keeps the class of some objects to itself, makes some methods only when
            // somebody calls them, and knows a protocol only when one of its classes has it.
            assert!(unknown.len() < 30, "{unknown:#?}");
        });
    }

    /// What macOS calls of the class `T` of the editor takes and answers what macOS wants, and
    /// what a protocol asks for in any case is there. Returns for how many methods macOS could
    /// say it: it knows a protocol only when one of its own classes has it.
    pub(crate) fn compared_with_macos<T: Own>() -> usize {
        let mut compared = 0;
        for Method { name, types, .. } in T::methods() {
            let selector = name.selector();
            let above = in_class(T::Above::class(), selector, false);
            let protocols = || {
                T::PROTOCOLS
                    .iter()
                    .find_map(|own| in_protocol(own, selector))
            };
            if let Some(theirs) = above.or_else(protocols) {
                assert_eq!(plain(&types), plain(&theirs), "{:?}: {theirs}", name.text());
                compared += 1;
            }
        }
        for protocol in T::PROTOCOLS {
            // SAFETY: the name ends in a zero, the list has as many entries as the call says,
            // and belongs to the caller.
            unsafe {
                let Some(protocol) = objc_getProtocol(protocol.as_ptr()) else {
                    continue;
                };
                let mut count = 0;
                let list = protocol_copyMethodDescriptionList(protocol, true, true, &raw mut count);
                for at in 0..count as usize {
                    let Some(name) = (*list.add(at)).name else {
                        continue;
                    };
                    let own = class_getInstanceMethod(T::class(), name);
                    assert!(!own.is_null(), "{:?} is missing", name.name());
                }
                free(list.cast());
            }
        }
        println!("{:?}: {compared} of {}", T::NAME, T::methods().len());
        compared
    }

    #[test]
    fn texts_and_lists_come_back_as_they_went() {
        autoreleasepool(|| {
            let long = "ä€😀".repeat(1000);
            for text in ["", "a", "Zürich", "a\0b", "e\u{301}", "😀", &long] {
                assert_eq!(NSString::from_str(text).to_string(), text);
                assert_eq!(CFString::from_str(text).to_string(), text);
            }
            let [one, other] = ["one", "other"].map(NSString::from_str);
            assert!(one.isEqualToString(&NSString::from_str("one")));
            assert!(!one.isEqualToString(&other));
            let words = |list: &NSArray<NSString>| {
                let words = list.iter().map(|word| word.to_string());
                words.collect::<Vec<_>>()
            };
            assert_eq!(
                words(&NSArray::from_slice(&[&*one, &*other])),
                ["one", "other"]
            );
            let list = [one.clone(), other.clone()];
            assert_eq!(
                words(&NSArray::from_retained_slice(&list)),
                ["one", "other"]
            );
            assert!(NSArray::<NSString>::new().firstObject().is_none());
            let number = NSNumber::numberWithUnsignedInteger(7);
            let values: [&AnyObject; 2] = [&number, &other];
            let own = NSDictionary::from_slices([&*one, &*other], values);
            let found = own.objectForKey(&one).expect("the number");
            let found = found.downcast_ref::<NSNumber>().expect("a number");
            assert_eq!(found.unsignedLongLongValue(), 7);
            assert!(own.objectForKey(&NSString::from_str("no")).is_none());
            for bytes in [&b""[..], &b"a\0b"[..], long.as_bytes()] {
                assert_eq!(NSData::from_slice(bytes).to_vec(), bytes);
            }
            let list = CFArray::from_slice(&[&*CFString::from_str("a"), &*CFString::from_str("b")]);
            let words: Vec<_> = list.iter().map(ToString::to_string).collect();
            assert_eq!(words, ["a", "b"]);
            let (key, value) = (CFString::from_str("a"), CFNumber::from_i32(3));
            let own = CFDictionary::from_slices([&*key], [&*value]);
            assert!(
                own.get(&CFString::from_str("a"))
                    .is_some_and(|own| *own == *value)
            );
            assert!(own.get(&CFString::from_str("b")).is_none());
        });
    }

    /// Half of a sign that takes two units has no UTF-8.
    #[test]
    fn a_text_with_half_a_sign_can_be_read() {
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            fn CFStringCreateWithCharacters(
                memory: Option<&CFAllocator>,
                units: *const u16,
                count: CFIndex,
            ) -> Option<Retained<CFString>>;
        }
        let units = [0x61, 0xD83D, 0x62];
        // SAFETY: three units.
        let own = unsafe { CFStringCreateWithCharacters(None, units.as_ptr(), 3) };
        assert_eq!(own.expect("a text").to_string(), "a\u{FFFD}b");
    }

    #[test]
    fn a_queue_does_its_work_in_its_order() {
        let (tell, told) = std::sync::mpsc::channel();
        let queue = DispatchQueue::new(c"bracefly.test");
        for number in 0..3 {
            let tell = tell.clone();
            queue.exec_async(move || tell.send(number).expect("somebody waits"));
        }
        let moment = std::time::Duration::from_millis(20);
        queue.exec_after(moment, move || tell.send(3).expect("somebody waits"));
        drop(queue);
        assert_eq!(told.iter().collect::<Vec<_>>(), [0, 1, 2, 3]);
    }
}
