//! Tests of the types and the calls that the lexers show, written as those of the
//! languages are: `«y Tide»` is a type and `«l load»` a function that is called.

use super::language_tests::{check, check_each};
use crate::lang::Language;

#[test]
fn a_type_of_c_shows_by_its_name_or_by_its_place() {
    check_each(
        Language::C,
        &[
            "«y unsigned» «y long» n = («y unsigned» «y long»)x;",
            "«k struct» «y tide» *next; «k enum» «y kind» kind; «k union» «y own» own;",
            "«y uint8_t» bytes; «y ssize_t» (*read)(«k struct» «y file» *, «y loff_t» *);",
            // Two names beside each other, with a sign at one of them or without.
            "«y list_head» head; «y tide» *next, *last; «y tide»* one; «y tide» &ref = x;",
            "a * b; a*b; x = a & b; a && b; x = a *b;",
            "«k return» a; «k goto» end; «k sizeof» tide;",
            "«k return» («y tide» *)«l malloc»(n * «k sizeof»(tide));",
            "«y HWND» window = «l CreateWindowW»(«n 0»); «p EXPORT» «y int» x; «l MAX»(a, b); y = «p MAX»;",
            "«p EXPORT» «y tide_t» *«f next»(«k const» «y tide» *from, «y tide» to);",
            "«k typedef» «y unsigned» «y char» «y byte»; «k typedef» «k struct» «y node» «y node»;",
            "«k typedef» «k struct» «y tide» { «y double» height; } tide;",
            "«y GtkWidget» *window = «l gtk_button_new»(); «y Tide» next; next.«p Height» = «n 3»;",
            "«m #if» defined «p DEBUG» && defined(«p OTHER»)",
            "«k for» («y int» i = «n 0»; i < n; i++) «l foo»(a < b, c > d);",
            "«m #if» defined tide && defined(tide)",
            "«k void» «f draw»(«y tide» *next, «y list_head» &to, a * b);",
        ],
    );
}

#[test]
fn a_template_of_cpp_is_given_types_and_a_field_is_no_call() {
    check_each(
        Language::Cpp,
        &[
            "«y vector»<«y int»> rows; «y map»<«y string», «y vector»<«y tide»>> all; list < x;",
            "std::«y map»<std::«y string», «y tide»> all; std::«y string»::npos; std::«l sort»(a);",
            "«k auto» p = std::«l make_unique»<«y harbor»>(«n 3»); x = «k static_cast»<«y tide» *>(y);",
            "«y Harbor»::«f Harbor»(«y int» days) : «y Base»(days), days_(days), rows_{«n 3»}, own_(«n 4») {",
            "  : «y Base»(days), days_(«l size»(days))",
            "  , days_(«n 3») {",
            "«y Widget» *Owner = «k nullptr»; «k const» «y Widget» &Other = x; «y Widget»::«y Kind» kind;",
            "«l connect»(button, &«y Button»::clicked, «k this», &«y Window»::onClicked);",
            "«y Tide» tide(«n 3.5»); x = «y Tide»{«n 3»}; «k return» «l foo»(«n 3»); «k auto» y = «k new» «y tide»(«n 3»);",
            "x = _Value; harbor::set; «y Harbor»::«f Harbor»() : days_(«l Size»(«n 3»)) {",
            "«k class» «p EXPORT» «y Harbor» «k final» : «k public» «y Place» {\n};\n«k struct» «y EXPORT»; «k class» «y HTTP» «k final» {",
            "«p EXPORT» «y Harbor»::«f Harbor»(«y int» days) {",
        ],
    );
}

#[test]
fn a_message_of_objective_c_is_a_call() {
    check_each(
        Language::ObjectiveC,
        &[
            "[harbor «l draw»]; [[«y Harbor» «l alloc»] «l init»]; x = rows[i];",
            "[«k self».«p view» «l addSubview»:view «l atIndex»:«n 3»];",
            "  forKey:«s @\"a\"»];\n[harbor «l load»:«s @\"a\"»\n  «l days»:«n 3»];",
            "- («k void»)«f draw»:(«y Tide» *)tide days:(«y int»)days {",
            "x = @[a, b]; «y id» own = «k nil»; «k for» (tide «k in» tides) {}",
        ],
    );
}

#[test]
fn a_type_of_c_sharp_shows_by_its_place() {
    check_each(
        Language::CSharp,
        &[
            "«k public» «y double» Height { «k get»; «k set»; } «k public» «y Tide»? Next { «k get»; }",
            "«y Harbor» harbor = «y Harbor».«l Load»(Name); Height = «n 3»; x = Height;",
            "«k var» rows = «k new» «y List»<«y Tide»>(); «y Func»<«y int», «y Tide», «y bool»> find; «y Tide»[] all;",
            "«k if» (x «k is» «y Tide» tide && y «k is» «y Harbor») z = x «k as» «y Harbor»; Name?.«p Length»",
            "«k class» «y Harbor»<«y T»> : «y Place», «y IHarbor»<«y T»> «k where» «y T» : «y Named», «k new»() {",
            "«k record» «y Tide»(«y double» Height, «y Harbor» Of) : «y Place»(Height);",
            "«k class» «y Tide»\n    : «y Place», «y INamed»\n{\n    «y int» High => Limit;",
            "x = («y Harbor»)found; y = (Height); z = «k typeof»(«y Tide»); «k nameof»(Height)",
            "«k try» { } «k catch» («y IOException») { } «k catch» («y Exception» error) { }",
            "tide.«p Height» = tide.«l Load»<«y Harbor»>(«n 3»).«p Next»; «y System».«p IO».«y Stream» stream;",
            "«k from» own «k in» rows «k where» own.«p Height» > «n 3» «k orderby» own.«p Hour» «k select» own;",
            "«k public» «k static» «y Tide» «k operator» +(«y Tide» a, «y Tide» b) => a.«l Add»(b);",
            "«k public» «y Tide» «k this»[«y int» index] => «p MAX_ROWS»; «l Run»(«p MAX_ROWS»); «p GC».«l Collect»();",
            "«k namespace» Tides.Harbors; «k using» System.Text; «k using» X = System.Uri;",
            "«k if» (Count > «n 3» && Height >= Low) «y dynamic» x = High ? Low : Other;",
            "«y T» «f Load»<«y T»>() «k where» «y T» : «y Named», «k new»() { «y URL» url = x; }",
            "x = «k new» { @class = y, Name = Other }; @event.«l Draw»(@int, @params.«p Length»); «y int» @int = «n 3»;",
        ],
    );
    // In PHP the sign keeps an error quiet.
    check(Language::Php, "«k <?php» @«k include» «s 'a'»;");
}

#[test]
fn a_type_of_go_stands_behind_a_name() {
    check_each(
        Language::Go,
        &[
            "«k type» «y Tide» «k struct» {\n\tHeight «y float64» «s `json:\"h\"`»\n\tNext   *«y Tide»\n\tOf     «y harbor»\n\t*«y Base»\n\tsync.«y Mutex»\n}",
            "«k type» «y rows» []«y tide»\n«k type» «y File» = fs.«y File»\n«k type» «y Kind» «y int»",
            "«k func» (h *«y harbor») «f Tides»(days «y int», w io.«y Writer») ([]«y Tide», *url.«y URL», «y error») {",
            "«k func» «f load»() «y tide» {\n«k func» («y tide») «f Name»() «y string» { «k return» Limit }",
            "x := «y Tide»{«p Height»: «n 3»}; y := &http.«y Client»{«p Timeout»: Limit}; z := []«y tide»{a}",
            "«k var» t «y Tide»; «k var» c http.«y Client»; «k const» Limit = «n 3»; x := Limit; x = a.«p Height»",
            "rows := «l make»(«k map»[«y string»]«y Tide»); cmap[Name] = «n 3»; «l new»(«y Tide»); «l make»(«k chan» «y Tide»)",
            "x.(«y Tide»); x.(*«y tide»); «k case» *«y Tide», tide.«p Kind»:; «k return» rows[«n 0»].«p Kind»",
            "«l Draw»(Limit); http.«l Get»(url); area := Width*Height; *t.«p Next» = *u.«p Next»",
            "\t«l Load»(«y Context», key «y string») («y Tide», «y error»)\n\t«l Close»() «y error»\n\tInstNop",
            "«k for» _, row := «k range» Rows { «k go» «l Run»(row); «k defer» row.«l Close»() }",
            "«p URL» := «p MAX_ROWS»; u *url.«y URL»; «l HTTP»(«n 3»)",
            "«k func» «f load»(*«y harbor», «y Limit») (*«y tide», «y error») { x = (*tide).«p Kind» }",
            "«l Load»(a)(Limit); «l x»()\n«l Load»(a)[Limit]",
        ],
    );
}

#[test]
fn a_type_of_visual_basic_follows_a_word() {
    check_each(
        Language::VisualBasic,
        &[
            "«k Dim» rows «k As» «k New» «y List»(«k Of» «y Tide»), name «k As» «y String», x = Height",
            "«k Public» «k Class» «y harbor»\n    «k Inherits» «y place»\n    «k Implements» «y named»",
            "Console.«l WriteLine»(x) : x = «l Count»(«n 3») : «k Throw» «k New» «y Exception»(«s \"no\"»)",
        ],
    );
}

#[test]
fn a_name_with_a_capital_is_a_type_where_the_language_writes_them_so() {
    for (language, line) in [
        (
            Language::Java,
            "«y Harbor» harbor = «k new» «y Harbor»(); harbor.«l load»();",
        ),
        (
            Language::Java,
            "«y URL» url = «k new» «y URL»(x); «p MAX_ROWS»; url.«p MAX»;",
        ),
        (
            Language::Kotlin,
            "«k val» id: «y UUID» = «y UUID»(«n 3»); «l TODO»(); x = «p MAX»",
        ),
        (Language::Swift, "«k let» url: «y URL» = «y URL»(string: x)"),
        (Language::Swift, "«k let» all = [«y URL»]()"),
        (Language::Swift, "«m #if» «p DEBUG»"),
        (
            Language::Dart,
            "«k class» «y _HomeState» «k extends» «y State»<«y Home»> {",
        ),
        (Language::Scala, "«k case» «y Some»(x) => «y Nil»"),
        (
            Language::Scala,
            "«k val» `type` = «n 1»; «k def» «f `match`»(x: «y Int») = `type`",
        ),
        (Language::Lua, "«k function» «y Harbor»:«f load»(x)"),
        (
            Language::Php,
            "«k <?php» «k use» App\\«y Tide»; «k new» \\«y Tide»; «y Tide»::«l load»();",
        ),
        (Language::Php, "«k <?php» «k namespace» App\\Tides;"),
        (
            Language::Protobuf,
            "google.protobuf.«y Timestamp» at = «n 4»;",
        ),
        (Language::R, "x <- Harbor; «l Reduce»(f, x)"),
        (
            Language::Zig,
            "std.«y ArrayList»(«y u8»).«l init»(x); «l @import»(«s \"a\"»)",
        ),
        (
            Language::Sql,
            "«k SELECT» Name, «l Count»(*) «k FROM» Tides",
        ),
    ] {
        check(language, line);
    }
    // One of a few letters, or with a `_` in it, is a value where numbers are counted with.
    check(
        Language::Python,
        "«y Harbor»(X, X_train, «y _State», «p MAX», _MAX, _MAX_ROWS, «y int»(N)); x.«y Tide»; x.«p X»",
    );
    check(Language::Julia, "A = X * «y Vector»{T}(undef, n)");
    check(
        Language::Python,
        "«k return» «k NotImplemented»; x = «k Ellipsis»",
    );
}

#[test]
fn a_word_before_a_type_says_so_whatever_its_letters() {
    check_each(
        Language::Java,
        &[
            "«k class» «y tide» «k extends» «y URL» «k implements» «y ID» {",
            "«k new» «y URL»(x); x «k instanceof» «y ID»; «k new» «y int»[«n 3»]",
        ],
    );
    check_each(
        Language::Php,
        &[
            "«k <?php» «k class» «y tide» «k extends» «y base» {} «k new» «y tide»(); «k fn»(«y array» «p $x») => «n 3»;",
        ],
    );
    check_each(
        Language::TypeScript,
        &[
            "«k class» «y tide» «k extends» «y base» «k implements» «y named» {",
            "«k interface» «y tide» {} «k type» «y rows» = tide[]; «k enum» «y kind» {} «k new» «y tide»(); «k new» «y URL»(x);",
            "x «k instanceof» «y URL»; «k new» three.«y Mesh»(); «k new» three.«l mesh»(); x = «p URL».«l create»();",
        ],
    );
}

#[test]
fn what_is_called_in_javascript_shows_as_a_call() {
    check_each(
        Language::TypeScript,
        &[
            "«l load»(x); tide.«l load»(x); tide.«l load»?.(x); «l load»?.(); tide.«p height»; x = load;",
            "«l css»«s `a`»; styled.«l div»«s `a`»; css «s `a`»; «l useState»<«y Tide»[]>([]); a < b; x.«l map»<«y K»>(f)",
            "«y React».«y Component»; «y Math».«p PI»; «y Math».«l max»(«n 3»); «p JSON».«l stringify»(x); «y Object».«l keys»(x)",
            "«k let» x: «y string» | «k void» | «k undefined» | «k null» = «k undefined»; «l any»(x); x.«p any»",
            "«k import» «k type» «y Harbor», { «k type» «y Tide» } «k from» «s \"a\"»; «k export» «k type» { «y Tide» };",
            "  «l load» (x, {",
        ],
    );
    check_each(
        Language::Tsx,
        &[
            "«k <»«y Tide» «p a»={«n 3»}«k ><b>»c«k </b></»«y Tide»«k >»;",
            "«k <»«y Tides.Row» «k />» ;",
            "«k <motion.div><»«y Tide»«k >»{«y Tide»}«k </»«y Tide»«k ></motion.div>»;",
        ],
    );
}

#[test]
fn what_is_called_in_rust_shows_as_a_call() {
    check_each(
        Language::Rust,
        &[
            "«l load»(x); tide.«l load»(); tide.«n 0»; tide.«l load»::<«y u8»>(); «l size_of»::<«y Tide»>(); tide.«p height»",
            "«y Some»(«n 3»); «y Tide»::«l new»(); «y Tide»::«y High»; «k crate»::«l load»(x); «y f64»::«l from»(x); x «k as» «y usize»",
            "«k let» load = «y Tide»::load; «k let» x: &«y str» = «p MAX»; «f vec!»[«y Tide» { «p height»: «n 3» }]",
        ],
    );
}

#[test]
fn a_function_can_be_called_without_brackets() {
    check_each(
        Language::Ruby,
        &[
            "«l puts» tide; «l puts» «s \"a\"»; «l load» «s :a», «n 3»; x = tide; «k raise» «s \"a\"» «k unless» tide",
            "tide.«l height»; tide.«l empty?» ; tide.«l sort!»; x&.«l y»; x.«l y» != «n 3»; tide «k if» x; [a, b]",
            "rows.«l map» { |row| row.«l height» }; «l let»(«s :a») { «n 3» }; «l loop» { }; «l x» «p y»: «n 3»",
            "«l puts» «p @tide»; «l puts» «p $tide»; «l puts» «k nil»; «l load» «k self».«l tide»; «l puts» lambda { «n 3» }",
        ],
    );
    check_each(
        Language::Elixir,
        &[
            "«p IO».«l puts» «s \"a\"»; «l load» tide, «n 3»; tide.«p height»; «y Enum».«l any?»(x); «y File».«l read!»(x)",
            "x «k when» y; «l load» %{«p a»: «n 1»}; «l load» «s ~r/a/»; x = load; «l load» &one/«n 1»",
            "«l load» «k fn» x -> x «k end»; «l load» «k not» x; load «k do»",
        ],
    );
    check_each(
        Language::Perl,
        &[
            "«l print» «p $x»; «l push» «p @rows», «n 3»; «k my» «p $x» = «l shift»; «p $tide»->«l height»; «p $tide»->{height}",
            "«p %x» = (key => «n 3»); «l keys» «p %x»; «l split» «s /a/», «p $x»; «p $x» // «n 3»; «k use» strict; «k no» warnings;",
        ],
    );
    check_each(
        Language::Lua,
        &["«l print» «s \"a\"»; «l load»{ a }; «l f» «s [[a]]»; x = { a }; «l print»(x); print x"],
    );
    check_each(
        Language::Groovy,
        &[
            "«l println» tide; «l id» «s 'java'»; «k if» (x) «l println» tide; «l plugins» { «l id» «s 'a'» }; a / b; x = y",
            "«l println» «k this»; «l println» «k new» «y Tide»()",
            "«k if» (x) { } «l println» tide",
        ],
    );
    check_each(
        Language::Haskell,
        &[
            "«f draw» :: «y Map» k v -> m a\n  -> m a\n«l draw» tide = «l sum» («l map» height tides)",
            "main = «l print» x >> f . g $ «l show» x; x `«l elem»` xs; «y M».«l insert» k v m :: «y M».«y Map» k v",
            "  «l putStrLn» $ «l show» x; «y T».«l putStrLn» $! «l pack» x; «l forM_» rows $ next; f <$> xs; m $> x",
            "  «l run» $\n    go",
        ],
    );
}

#[test]
fn a_command_is_called() {
    check_each(
        Language::Shell,
        &[
            "«l echo» a | «l sort» -n && «l ./b.sh»; «k if» «l git» diff; «k then» «l cd» ..; «k fi»",
            "«p rows»=(one two)\n«p rows»=(\n  one\n  two\n)\n«l sort» x",
            "«p x»=$(«l date» +%F); «p A»=«n 1» «l make»; [ -f x ] && : y; «k !» «l grep» x",
            "«k case» «p $x» «k in»\n  start | stop) «l run»;;\n  *) «l run»;;\n«k esac»",
            "«k [[» a == b && c == d «k ]]» && «l run»; «k [[» $(«l run») == x «k ]]» && «l run»",
            "«k case» «p $x» «k in» a) «l run»;; b) «l run»;; «k esac»",
            "(«l run»; «l run»)",
        ],
    );
    check_each(
        Language::PowerShell,
        &[
            "«p $x» = «l Get-Item» a | «l Sort-Object» b; «k if» («l Test-Path» c) { «l git» status }",
            "«k foreach» («p $x» «k in» «l Get-Item» *.[ch]) { «k return» «l Get-Date» } > out.txt",
            "[«y int»[]]«p $x»; [«y Tide»]::«l new»(«n 3»); «p $x»[«n 0»]; «p $x» «k -is» [«y string»]; High = «n 3»",
            "«k class» «y Harbor» : «y Place», «y System».«y IO».«y Stream» {\n  [«y void»] «l Draw»() { «l load» a, b }\n}",
            "«k enum» «y Water» {\n  «p High»\n  «p Low» = «n 2»; «p None»\n}\n«l High»\n«k if» («p $a») {\n  «l High»\n}",
            "«k enum» «y Late»\n«l High»",
            "«k Class» «y Pier» : «y Place» {\n}",
            "«k function» «f f» {\n  «m [Flags()]» «k Enum» «y Kind»\n  {\n    «p One»\n  }\n  «l Run»\n}",
            "«l echo» «k enum» «y of», a, b\n«k if» («p $a») {\n  «l run»\n}",
        ],
    );
    check_each(
        Language::Batch,
        &[
            "@«l echo» copy this & «l del» a.txt",
            "«k if» «k not» «k exist» a («l md» a) «k else» «l rd» b",
            "«k if» «s \"»«p %1»«s \"»==«s \"a\"» «k goto» «l end»",
            "«k if» «p %1»==start «k goto» «l :start»",
            "«k for» «p %%f» «k in» (a b) «k do» «l copy» «p %%f» c",
            "«k call» «l :draw» «n 3» & «k call» «l b.cmd» x & «k goto» «l :eof»",
            "«l cd».. & «l echo». & «k set» /p x=start in: & «k exit» /b «n 3»",
            "«s \"a b.exe\"» copy & «l python» x.py",
            "(«l echo» a) & «l echo» (b) c",
            "  «l echo» a) «k else» («l echo» b)",
            "  «l echo» a) b",
        ],
    );
}

#[test]
fn a_function_of_a_style_sheet_is_called() {
    check_each(
        Language::Scss,
        &[
            "«m a» { «p b»: «l rgb»(«n 1» «n 2» «n 3») «l url»(«s c.png») «l url»(«s \"d\"») «l var»(«p --e»); }",
            "«k @include» «l f»; «k @include» g.«l h»(«p $a»); «k @if» «l h»(«p $b») { } «m b:not»(«m .c») { }",
            "«k @include» «l f»(red, «p $a»: blue); «m c» { «p d»: red; }",
        ],
    );
    check_each(
        Language::Less,
        &["«m .a» «k when» («l iscolor»(«p @b»)) { «p c»: «l fade»(«p @d», «n 3%»); «m .e»(); }"],
    );
}

#[test]
fn sql_calls_a_function_and_no_table() {
    check_each(
        Language::Sql,
        &[
            "«k insert» «k into» tides(height) «k values» («l max»(«n 3»)); «k create» «k table» tides (id «y int»);",
            "«k create» «k index» a «k on» tides(height); «k references» b(id); «k with» c(d) «k as» («k select» «l e»(f))",
            "«k select» «l coalesce»(t.height, «n 3»), «k cast»(a «k as» «y varchar»(«n 20»)) «k from» «k rows»(«n 3») «k where» b «k in» («n 4»)",
        ],
    );
}

#[test]
fn the_names_of_a_build_file_are_calls_of_it() {
    check_each(
        Language::CMake,
        &[
            "«l add_library»(tide a.cpp)",
            "«l my_function» (a b)",
            "«k if»(«k NOT» a «k AND» (b))",
        ],
    );
    check_each(
        Language::Makefile,
        &["«p a» := «l $(call» b,«p $(c)»«l )» «l $(shell» d«l )»"],
    );
    check_each(
        Language::Hcl,
        &[
            "«p a» = «l max»(b.«p c», «n 3»)",
            "«p type» = «y list»(«y object»({ «p a» = «y string» }))",
            "«p b» = var.«p list»",
        ],
    );
}

#[test]
fn a_component_is_a_type_in_vue_and_svelte_and_not_in_html() {
    let line = "<Tide a=\"b\"></Tide><p></p>";
    for (language, shown) in [
        (
            Language::Vue,
            "«k <»«y Tide» «p a»=«s \"b\"»«k ></»«y Tide»«k ><p></p>»",
        ),
        (
            Language::Svelte,
            "«k <»«y Tide» «p a»=«s \"b\"»«k ></»«y Tide»«k ><p></p>»",
        ),
        (
            Language::Html,
            "«k <Tide» «p a»=«s \"b\"»«k ></Tide><p></p>»",
        ),
    ] {
        assert!(line.contains("Tide") && shown.contains("Tide"));
        check(language, shown);
    }
}
