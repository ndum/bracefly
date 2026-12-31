//! Tests of the languages. Each test writes the code with its marks: `«k let»`
//! is `let` as a keyword; the letters are those of [`kinds`].

use super::tests::kinds;
use super::{State, lex_line};
use crate::lang::Language;

/// The code of `marked`, without its marks.
fn code_of(marked: &str) -> String {
    let mut code = String::new();
    let mut rest = marked;
    while let Some(start) = rest.find('«') {
        code.push_str(&rest[..start]);
        let inside = &rest[start + '«'.len_utf8()..];
        let end = inside.find('»').expect("a mark ends");
        code.push_str(&inside[2..end]);
        rest = &inside[end + '»'.len_utf8()..];
    }
    code + rest
}

/// `line` with the marks of its `kinds`.
fn marked(line: &str, kinds: &str) -> String {
    let mut out = String::new();
    let mut before = 't';
    for (character, kind) in line.chars().zip(kinds.chars()) {
        if kind != before {
            if before != 't' {
                out.push('»');
            }
            if kind != 't' {
                out.extend(['«', kind, ' ']);
            }
        }
        out.push(character);
        before = kind;
    }
    if before != 't' {
        out.push('»');
    }
    out
}

/// Asserts that the lines of `text`, written with their marks, have them when
/// they are lexed one after another.
pub(super) fn check(language: Language, text: &str) {
    let mut state = State::default();
    for expected in text.lines() {
        let line = code_of(expected);
        let mut tokens = Vec::new();
        lex_line(language, &line, &mut state, &mut tokens);
        assert_eq!(
            marked(&line, &kinds(&tokens, &line)),
            expected,
            "{language:?}"
        );
    }
}

/// As [`check`], for texts that do not depend on each other.
pub(super) fn check_each(language: Language, texts: &[&str]) {
    for text in texts {
        check(language, text);
    }
}

#[test]
fn a_function_of_c_is_defined_by_its_type_and_not_by_a_call() {
    check_each(
        Language::C,
        &[
            "«y int» «f main»(«k void»)",
            "«k static» «k struct» «y item» *«f item_new»(«k const» «y char» *name) {",
            "«y size_t» «f count»(«y list_t» *list);",
            "«l count»(list);",
            "x = «l count»(list);",
            "«k return» «l count»(list);",
            "«k if» («l count»(list)) «l count»(list);",
            "«k else» «l count»(list);",
            "«y int» x = «l count»(list), y;",
            // The type stands in the line before.
            "«k static» «y int»\n«f main»(«y int» argc)\n{",
            "«l MODULE_LICENSE»(«s \"GPL\"»);",
            "  «l main»(argc)",
            "«y int» (*handler)(«y int»);",
            "«k typedef» «y int» (*handler)(«y int»);",
            "«k sizeof»(x) * «l count»(list);",
        ],
    );
}

#[test]
fn the_lines_of_the_preprocessor_are_metadata() {
    check_each(
        Language::C,
        &[
            "«m #include» «s <stdio.h>» «c // x»",
            "«m #include» «s \"a.h\"»",
            "  «m #  define» «p max» «n 1»",
            "«m #define» «f ADD»(a, b) ((a) + (b)) \\\n  + «n 1»",
            "«m #if» defined(«p DEBUG») && x > «n 1»",
            "«m #error» it's \"wrong\nx",
            "x # y",
        ],
    );
    check(Language::CSharp, "  «m #region» it's\n  «m #endregion»");
}

#[test]
fn a_string_of_c_has_escapes_and_goes_on_after_a_backslash() {
    check_each(
        Language::C,
        &[
            "«s \"a»«k \\n»«s b»«k \\x41\\101»«s \"» «s '»«k \\'»«s '»",
            "«s \"a»«k \\»\n«s b\"» x",
            "«s \"open»\nx",
            "«s L\"wide\"» «s u8\"x\"» «s U'x'» «y Lx»",
            "«c /* a»\n«c b */» x «c // c»",
        ],
    );
}

#[test]
fn the_definitions_and_the_variables_of_cpp_look_alike_but_differ() {
    check_each(
        Language::Cpp,
        &[
            "std::«y vector»<«y int»> «f numbers»(«y int» count);",
            "std::«y vector»<«y int»> numbers(count, «n 0»);",
            "std::«y lock_guard»<std::«y mutex»> lock(mutex_);",
            "std::«y string» name(«s \"x\"»);",
            "«k void» «f run»(«y Shop» &shop);",
            "«k void» «y Shop»::«f run»() «k const» {",
            "«y Shop»::«f Shop»(«y int» size) : size_(size) {}",
            "«y Shop»::~«f Shop»() {",
            "«k explicit» «f Shop»(«y int» size);",
            "std::«l sort»(a.«l begin»(), a.«l end»());",
            "std::«l move»(x);",
            "«k auto» «f size»() «k const» -> std::«y size_t» { «k return» «k this»->«p size_»; }",
            "a->«l b»(c)->«p d» = e.«p f»;",
        ],
    );
}

#[test]
fn cpp_has_raw_strings_grouped_digits_and_attributes() {
    check_each(
        Language::Cpp,
        &[
            "x = «s R\"(a\"b\\n)\"»;",
            "«s u8R\"x(»\n«s )\" )y\"»\n«s )x\"» y",
            "«n 1'000'000» + «n 0b1'0u»",
            "«m [[nodiscard]]» «y int» «f f»();",
            "a[b[«n 1»]]",
        ],
    );
}

#[test]
fn the_strings_of_c_sharp_hold_code() {
    check_each(
        Language::CSharp,
        &[
            "«s $\"a »«k {»x.«p Y»«k }»«s  »«k {{»«s x»«k }}\\n»«s \"»;",
            "«s $\"»«k {»(a ? «s \"b\"» : «s 'c'»)«k }»«s \"»",
            "«s @\"C:\\new\\\"\"a\"\"\"»;",
            "«s $@\"»«k {»p«k }»«s \\n\"»;",
            "«s @\"a»\n«s b\"»;",
            "«s @\"a\"\"\\n\"»;",
            "«s \"\"\"»\n«s  \"a\" \\n»\n«s  \"\"\"»;",
            "«s $$\"\"\"{ a: »«k {{»x«k }}»«s  }\"\"\"»;",
            "«s $\"open {x»\nx",
        ],
    );
}

#[test]
fn the_words_of_c_sharp_count_where_a_declaration_goes_on() {
    check_each(
        Language::CSharp,
        &[
            "«k public» «y int» Size { «k get»; «k private» «k set»; }",
            "«k public» «y int» Size { «k get» => size; «k init» { size = value; } }",
            "set.«l Add»(get);",
            "«k var» q = «k from» x «k in» xs «k where» x.«p Ok» «k select» x;",
            "from = where + select;",
            "«k public» «k record» «y Point»(«y int» X);",
            "«k record» «k struct» «y Point»(«y int» X);",
            "record = «n 1»;",
            "«k public» «k static» «y T» «f Id»<«y T»>(«y T» x) «k where» «y T» : «k class» => x;",
            "«k using» System.Linq;",
            "«k using» («k var» x = «l Open»()) {",
        ],
    );
}

#[test]
fn an_attribute_of_c_sharp_begins_a_line() {
    check_each(
        Language::CSharp,
        &[
            "«m [Test]» «k public» «k void» «f Run»()",
            "«m [Route(»«s \"a[]\"»«m )]»",
            "{\n  [«s \"a\"»] = «n 1»,\n  [«n 2»] = «n 3»,",
            "x = [a, b];",
            "«l f»(\n  [a]",
        ],
    );
}

#[test]
fn java_has_text_blocks_annotations_and_types_behind_a_dot() {
    check_each(
        Language::Java,
        &[
            "«y String» s = «s \"\"\"»\n«s   \"a\" »«k \\n»«s  \"\"\"»;",
            "«m @SuppressWarnings»(«s \"x\"») «y Map».«y Entry»<«y K», «y V»> e = x.«p next»;",
            "«m @java.lang.Override»",
            "«k import» «k static» java.util.«y List».*;",
            "«y Class»<?> c = «y String».«k class»;",
            "«k public» «f Shop»() { «k super»(); «l size»(); }",
            "«f Shop»(«y int» size) {",
            "«k record» «y Point»(«y int» x) {}",
            "record = «k new» «y Point»(«n 1»);",
            "«k case» «y Integer» i «k when» i > «n 1» -> «l f»(i);",
            "«k var» var2 = x.«p var»;",
            "«l assertEquals»(«n 1», «l size»());",
        ],
    );
}

#[test]
fn kotlin_has_templates_receivers_and_blocks_behind_names() {
    check_each(
        Language::Kotlin,
        &[
            "«s \"a »«p $b»«s  »«k ${»c.«p d» + «s \"e»«p $f»«s \"»«k }»«s  »«k \\n»«s \"»",
            "«s \"$ 1$\"»",
            "«s \"\"\"a\"b\\n»\n«p $c»«s \"\"\"»",
            // A fourth quote belongs to it.
            "«s \"\"\"a\"\"\"\"» b",
            "«s \"»«k ${»«l a»(«s \"}\"»)«k }»«s \"»",
            "«k fun» <«y T»> «y List»<«y T»>.«f second»(): «y T» = «k this»[«n 1»]",
            "«k fun» «y String»?.«f orDash»() = «k this»",
            "«k fun» «f `a b`»()",
            "«k val» f = «k fun»(x: «y Int»): «y Int» { «k return» x }",
            "«k fun» «k interface» «y Runner»",
            "items.«l filter» { it.«p price» }.«l map» { x }",
            "«k val» x «k by» «l lazy» { «n 1» }",
            "by = data.«p open»",
            "«k data» «k class» «y Item»(«k val» name: «y String»)",
            "«c /* a /* b */ c */» x",
            "«c /* a /* b»\n«c */ c»\n«c */» x",
            "«k return»«m @map» x",
            "«k import» a.b.«y C»",
        ],
    );
}

#[test]
fn swift_has_code_in_strings_and_raw_strings() {
    check_each(
        Language::Swift,
        &[
            "«s \"a »«k \\(»b.«p c», «l d»(«s \"e»«k \\(»f«k )»«s \"»)«k )\\n»«s \"»",
            "«s #\"a\\n\"b\"#» «s ##\"a\"# b\"##»",
            "«s \"\"\"»\n«s a \"b\" »«k \\(»c«k )»\n«s \"\"\"» x",
            "«k if» a.«p b» { «k return» }",
            "a.«l map» { «p $0».«p b» }",
            "«k if» «m #available»(macOS «n 27», *) {",
            "«m @State» «k private» «k var» x = «n 1»",
            "«k func» «f map»<«y U»>(_ f: «y U»)",
            "«y T».«k self»",
            "«k lazy» «k var» x: «y Int» { «k get» { «n 1» } }",
            "lazy.«l get»()",
        ],
    );
}

#[test]
fn go_has_receivers_keys_and_labels() {
    check_each(
        Language::Go,
        &[
            "«k func» «f New»(size «y int») *«y Shop» {",
            "«k func» (s *«y Shop») «f Run»() «y error» {",
            "«k func» «f Map»[«y T» «y any»](x []«y T») {",
            "f := «k func»(a «y int») «y error» { «k return» «k nil» }",
            "«k go» «k func»() {",
            "«k type» «y F» «k func»(w http.«y Writer») («y int», «y error»)",
            "x := «y Item»{«p Name»: «s \"a\"», «p Price»: «n 1»}",
            "x := «y Item»{\n  «p Name»: «s \"a\"»,\n  «p Next»: y}",
            "«k switch» x {\n«k case» a, b:\n«k default»:",
            "«l f»(a, b)[c:d]",
            "«s `a\\n»\n«s b`» «s '»«k \\n»«s '»",
        ],
    );
}

#[test]
fn dart_has_interpolation_and_raw_strings() {
    check_each(
        Language::Dart,
        &[
            "«s 'a»«p $b»«k ${»c[«s 'd'»]«k }\\n»«s '»",
            "«s r'C:\\new'» «s r\"$a\"»",
            "«s '''a»\n«p $b»«s '''»;",
            "«k import» «s 'a.dart'» «k as» b «k show» «y C»;",
            "«k library» my.app;",
            "«y int» «k get» size => x;",
            "«m @override»\n«y Widget» «f build»(«y Context» context) {",
            "«k const» «f Page»({«k super».«p key», «k required» «k this».«p x»});",
            "«y Text»(«s 'a'», style: b);",
            "«c /* /* */ */» x",
        ],
    );
}

#[test]
fn groovy_tells_a_division_from_a_regular_expression() {
    check_each(
        Language::Groovy,
        &[
            "x = a / b / c",
            "x = a.«l size»() / «n 2» / b[«n 1»] / c",
            "x =~ «s /a»«k \\/»«s b/»",
            "«l f»(«s /a/», «s /b/»)",
            "x =~ «s / a/»",
            "x = a «c // b»",
        ],
    );
}

#[test]
fn a_call_of_groovy_without_brackets_defines_nothing() {
    check_each(
        Language::Groovy,
        &[
            "«l implementation» «l project»(«s ':core'»)",
            "«k def» «f shout»(value) {",
            "«y String» «f greet»(«y Map»<«y String», «y Integer»> map) {",
            "«y List»<«y String»> «f all»() {",
            "«l stage»(«s 'a'») {",
            "«l task» «l copy»(«p type»: «y Copy») {",
            "«l f»(«p a»: «n 1», «p b»: «s \"»«k ${»c«k }»«s \"»)",
            "«k default»: x",
            "«k case» a: x",
            "«k case» a: «l f»(«p b»: «n 1»)",
        ],
    );
}

#[test]
fn python_has_prefixes_and_code_in_strings() {
    check_each(
        Language::Python,
        &[
            "«s f\"a»«k {»b!r:>«n 10»«k }»«s  »«k {{»«s c»«k }}»«s \"»",
            "«s f'»«k {»a[«s \"b\"»]«k }»«s '»",
            "«s f\"»«k {»a[«s \"b\"»]«k }»«s \"»",
            "«s rb'\\d\\''» x",
            "«s Rf\"\\d»«k {»a«k }»«s \"»",
            "bar«s \"x\"»",
            "«s \"\"\"a \"b\" »«k \\t»\n«s c\"\"\"» d",
            "«s f'''»\n«k {»a«k }»«s '''»",
            "«s 'open»\nx",
        ],
    );
}

#[test]
fn the_words_of_python_count_where_a_statement_goes_on() {
    check_each(
        Language::Python,
        &[
            "«k match» x:\n  «k case» «s 'a'» | «s 'b'»:\n  «k case» [a, *_]:\n  «k case» _:",
            "match = re.«l match»(a)",
            "«k type» X = «y int»",
            "«l type»(x)",
            "«k async» «k def» «f run»(«k self», x: «y int» = «n 1») -> «y str»:",
            "«m @app.route»(«s '/'»)",
            "x = a @ b @c",
            "«k from» .a.b «k import» c «k as» d",
            "«p MAX_SIZE» = x.«p size»",
            "«k class» «y Foo»(«y Base»):",
            "«k lambda» x: x.«p y»",
        ],
    );
}

#[test]
fn ruby_tells_symbols_keys_and_operators_apart() {
    check_each(
        Language::Ruby,
        &[
            "«l f»(«s :a», «p b»: «s :c», «p if»: «n 1», «s :d» => «n 2»)",
            "a ? b : c",
            "«y A»::«y B».«l new»",
            "x = a / b / c",
            "x = «s /a»«k \\/»«s b/i»",
            "«l puts» «s /a/»",
            "puts / a/ b",
            "x = «s / a/»",
            "x % «n 3»",
            "«s %w[a b]» + «s %(it's)»",
            "«s \"a »«k #{»b[«s \"c\"»]«k }\\n»«s \"» «s 'd»«k \\'»«s e\\n'»",
            "«k def» «k self».«f find?»(x)",
            "«k def» «f name=»(x)",
            "«k def» «f size» = «p @size»",
            "«p @@count» = «p $stdout»",
        ],
    );
}

#[test]
fn ruby_has_texts_over_lines() {
    check_each(
        Language::Ruby,
        &[
            "x = «k <<~SQL».«l strip»\n«s a »«k #{»b«k }»\n  «k SQL»\nx",
            "x = «k <<-'E'»\n«s a #{b}»\n«s   E x»\n  «k E»\nx",
            "list << item",
            "list <<item",
            "«k class» << «k self»",
            "«c =begin»\n«c x»\n«c =end»\nx",
            "«k __END__»\n«c x»\n«c y»",
            "«s %w[a»\n«s b]» x",
        ],
    );
}

#[test]
fn php_lies_between_its_tags_in_html() {
    check_each(
        Language::Php,
        &[
            "«k <p» «p id»=«s \"»«k <?=» «p $a» «k ?>»«s \"»«k >»x«k </p>»",
            "«k <?php» «k if» («p $a»): «k ?>»x«k <?php» «k endif» «k ?>»",
            "«k <?php»\n«c // a »«k ?>»x\n«k <b>»",
            "«k <?php»\n«p $a» = «s '?>'»; «c /* ?> */» x",
            "«k <?xml version=\"1.0\"?>»",
            "«k <?php»\n«p $a» = «k <<<EOT»\n«s b »«k {»«p $c»->«p d»«k }»«s  »«p $e»\n  «k EOT»;\nx",
            "«k <?php»\n«p $a» = «k <<<'EOT'»\n«s $b»\n«k EOT»;\nx",
            "«k <?php» «p $a» = «s \"b»\n«s c\"»; «k ?>»\n«k <b>»",
        ],
    );
}

/// A code block of Markdown holds code from its first line on.
#[test]
fn php_needs_no_tag_in_a_code_block() {
    check_each(
        Language::Markdown,
        &[
            "«k ```php»\n«p $a» = «n 1»;\n«k ```»",
            "«k ```php»\n«k <?php»\n«p $a» = «n 1»; «k ?><b>»\n«k ```»",
        ],
    );
}

/// The page around the code goes on where it was.
#[test]
fn what_is_around_php_keeps_its_place() {
    check_each(
        Language::Php,
        &[
            "«k <script>»\n«k let» a = «n 1»; «k <?php»\n«p $x» = «n 2»;\n«k ?>» «k let» b;\n«k </script>»",
            "«c <!-- a »«k <?=» «p $b» «k ?>»«c  c»\n«c d -->» x",
        ],
    );
}

#[test]
fn php_has_variables_attributes_and_members() {
    check_each(
        Language::Php,
        &[
            "«k <?php» «p $a»->«p b»->«l c»() . «p $$d»?->«p e»;",
            "«k <?php» «k $this»->«p a»; «k self»::«p MAX»; «k static»::«l a»();",
            "«k <?php»\n«m #[Route(»«s '/a'»«m )]»\n«c # b»",
            "«k <?php» «k use» App\\Models\\«y User»;",
            "«k <?php» «k use» «k function» App\\helper;",
            "«k <?php» «k function» &«f ref»(«y int» «p $x»): «k static» {",
            "«k <?php» «k fn»(«p $x») => «p $x»;",
            "«k <?php» «k ECHO» «s \"a»«k \\n»«s \"» . «s 'b\\n»«k \\'»«s '»;",
        ],
    );
}

#[test]
fn r_has_names_with_dots_and_functions_as_values() {
    check_each(
        Language::R,
        &[
            "«f add.all» <- «k function»(x, na.rm = «k TRUE»)",
            "«f .f» = \\(x) x$«p y»@«p z»",
            "x$«l f»(«n 1L»)$«p g»",
            "«s r\"(C:\\new)\"» «s 'it»«k \\'»«s s'»",
            "`a b` <- «n 1e-5»",
        ],
    );
}

#[test]
fn lua_has_long_brackets() {
    check_each(
        Language::Lua,
        &[
            "x = «s [[a»\n«s b]]» .. «s [==[ ]] ]==]»",
            "«c --[[ a»\n«c b ]]» x",
            "«c --[=[ ]] ]=]» x",
            "«c --[ a»",
            "a[b[«n 1»]]",
            "«k function» a.b:«f c»(x)",
            "a.«f b» = «k function»(x)",
            "{ «p a» = «n 1», [«s 'b'»] = «n 2» }",
            "a = b == c",
            "«s \"a»«k \\z»\n«s  b\"» c",
        ],
    );
}

#[test]
fn sql_minds_no_case_and_doubles_its_quotes() {
    check_each(
        Language::Sql,
        &[
            "«k SELECT» «k Select» «k select» selects",
            "«s 'it''s \\'» x",
            "\"order\" `group`",
            "a::«y int» «p :b» «p @c» «p @@d» «p $1» [«n 1»:«n 2»]",
            "«k create» «k function» a.«f b»(c «y int») «k returns» «k trigger» «k as» $$",
            "«k INSERT» «k INTO» t «k VALUES» («n 1», «s 'a»\n«s b'»); «c -- c»",
            "«c /* a»\n«c b */» x",
        ],
    );
}

#[test]
fn visual_basic_has_paths_and_numbers_of_any_base() {
    check_each(
        Language::VisualBasic,
        &[
            "«k Imports» System.Linq\n«k Imports» IO = System.IO",
            "«k Namespace» Tides.Harbor",
            "a = «n &H1F», «n &HFF&», «n &B1010US», «n &o17», («n &HAB_CD»)",
            "a = b &H1 & «s \"a\"»&b1&«s \"c\"» & c",
            "«k Return» «n &Hff» : a = &Hello, &H, &B12, & «n 3»",
        ],
    );
    // Swift hands a variable over with this sign.
    check(Language::Swift, "«l load»(&b1, &h2)");
}

#[test]
fn powershell_tells_operators_options_and_members_apart() {
    check_each(
        Language::PowerShell,
        &[
            "«l Get-Item» -Path a.txt -Filter *.ps1",
            "«k if» («p $a» «k -eq» «p $b».«p Name» «k -and» «k -not» «p $c») {",
            "«k If» («p $a» «k -cMatch» «s 'b'») {",
            "«k function» «f Get-Item2» {",
            "«k function» global:«f Get-Item2»(«p $b»)",
            "@{ «p Path» = «n 1»; «s 'Key'» = «k $null» }",
            "[«y string»]«p $a» = «p $env:PATH»",
            "«m [Parameter(Mandatory = $true)]»[«y int»]«p $b»",
            "[«y System.IO.Path»]::«l GetFileName»(«p $a»)",
            "«l f» «p @args»",
            "«c <# a»\n«c b #>» x",
        ],
    );
}

#[test]
fn powershell_has_escapes_and_strings_between_lines() {
    check_each(
        Language::PowerShell,
        &[
            "«s \"a»«k `n»«s b»«k `\"»«s c\"\"d»«p $e»«s  »«k $(»«p $f».«p g»«k )»«s \"» h",
            "«s 'a`n''b'» c",
            "x = «s @\"»\n«s a \"b\" »«p $c»\n«s  \"@»\n«s \"@» «l d»",
            "x = «s @'»\n«s a $b»\n«s '@» «l d»",
            "«s \"»«p ${a b}»«s \"»",
        ],
    );
}

#[test]
fn hcl_has_blocks_attributes_and_templates() {
    check_each(
        Language::Hcl,
        &[
            "«k resource» «s \"a\"» «s \"b\"» {",
            "  «p count» = a == b ? «n 1» : «n 0»",
            "  «k tags» {",
            "«p x» = [\n  var.«p a»,\n  b,\n]",
            "«p x» = «s \"a»«k ${»«l f»(«s \"b\"»)«k }»«s  »«k $${»«s c}\"»",
            "«p x» = «k <<-EOT»\n«s   a »«k ${»b.«p c»«k }»\n  «k EOT»\n}",
            "«p x» = [«k for» k, v «k in» m : v «k if» v]",
            "«p a-b» = «n 1»",
        ],
    );
}

#[test]
fn scss_has_variables_and_code_in_names() {
    check_each(
        Language::Scss,
        &[
            "«p $a»: «n 1px» «k !default»; «c // b»",
            "«k @mixin» «f a»(«p $b», «p $c»: «n 1») {",
            "«k @include» «l a»(«p $b»: «n 1»);",
            "«m .a» { «p margin-»«k #{»«p $b»«k }»: «n 1px»; }",
            "«m .a» { «m .b-»«k #{»«p $c»«k }»«m :hover» { «p top»: «n 0» } }",
            "«m .a» { «p width»: «l calc»(«n 1px» + «k #{»«p $b» * «n 2»«k }»); «p top»: «n 0» }",
            "«s \"a»«k #{»«p $b»«k }\\e»«s c\"»",
            "«k @if» «p $a» «k and» «k not» «p $b» { } «k @else» «k if» «p $c» {",
            "«p $map»: (\n  «p a»: «n 1»,\n  «s \"b\"»: «k true»\n);",
            "«m a» { «m &-b» { «p c»: d } }",
            // A colon behind an argument starts no declaration.
            "«k @include» «l a»(«p $b»: «n 1»)\n«m .c» {",
        ],
    );
}

#[test]
fn less_tells_variables_from_rules() {
    check_each(
        Language::Less,
        &[
            "«p @a»: «n 1px»;",
            "«k @media» «p @phone» { «m .a» { «p top»: «p @b» } }",
            "«k @page» :first {",
            "«m .a»(«p @b»: «n 1»; «p @c») «k when» («p @b» > «n 0») {",
            "«m a» { «m .b»(«n 1px», «n #fff») «k !important»; «p top»: «n 1» }",
            "«m .»«k @{»«p a»«k }»«m -b» { «p c»+: «s \"»«k @{»«p d»«k }»«s \"»; }",
            "«m a» { «p @b»(); «p c»: «p @@d»; }",
        ],
    );
}

#[test]
fn css_has_none_of_what_its_relatives_have() {
    check_each(
        Language::Css,
        &[
            "«m a» { «p b»: «l url»(«s //c»); «p d»: «n 1» }",
            "«m a» { «p b»: c «c /* d */»; }",
            "«m a» { «p b»: c // d; }",
            "«k @media» screen and («p width»: «n 1px») {",
            "«m a» { «p b»: «s \"#{c}\"»; }",
        ],
    );
}

#[test]
fn xml_has_instructions_and_text_that_stands_for_itself() {
    check_each(
        Language::Xml,
        &[
            "«k <?xml» «p version»=«s \"1.0\"»«k ?>»",
            "«k <?a»\n  «p b»=«s 'c'»«k ?><d/>»",
            "«k <![CDATA[»<b> &amp; ]]«k ]]>»x«k <b>»",
            "«k <![CDATA[»a\n<b>\n«k ]]>»x",
            "«k <straße» «p größe»=«s \"1\"»«k ></straße>»",
            "«k <script>»a «k &lt;» b«k </script><b>»",
            "«k <a» «p style»=«s \"b: 1\"» «p onclick»=«s \"var\"»«k />»",
        ],
    );
}

#[test]
fn ini_has_sections_keys_and_values() {
    check_each(
        Language::Ini,
        &[
            "«k [a \"b\"]» «c ; c»",
            "«k [*.{js,ts}]»",
            "[Bb]in/",
            "  «c # a»",
            "«c ; a»",
            "«p a b» = c d",
            "«p a»=«n 1.5» ",
            "«p a» = 1.2.3",
            "«p a» = «k Yes»",
            "«p a»: https://b.c/?d=e",
            "https://b.c/d",
            "«p a» = «s \"b\\»«p ${C}»«s \"» «p ${D}»/e ${f",
            "«k export» «p a»=«s 'b'»",
            "«p a» =",
            "*.log",
        ],
    );
}

#[test]
fn a_dockerfile_hands_its_commands_to_the_shell() {
    check_each(
        Language::Dockerfile,
        &[
            "«k FROM» a:«p ${B}»-c «k AS» d",
            "«k RUN» «p --mount»=type=cache \\\n  «k if» «l x»; «k then» «l y»; «k fi» && \\\n  «c # z»\n  a «p $b»",
            "«k ENV» «p A»=«s \"b »«p $C»«s \"» \\\n  «p D»=e\n«k ENV» «p F» g",
            "«k LABEL» «p a.b-c»=«s 'd'»",
            "«k CMD» [«s \"a\"», «s \"b\"»]",
            "«k run» «k <<EOT»\n«s FROM a»\n«k EOT»\n«k FROM» b",
            "«k EXPOSE» «n 80» «n 443»/tcp",
            "«k HEALTHCHECK» «p --retries»=3 «k CMD» «l a»",
            "«k ONBUILD» «k COPY» a b",
            "a b",
        ],
    );
}

#[test]
fn a_makefile_has_targets_variables_and_recipes() {
    check_each(
        Language::Makefile,
        &[
            "«f all»: a «p $(B)» «c # c»\n\t«k @»«l cc» «p $(D)» «s \"»«p $@»«s \"»",
            "«p A» := «l $(wildcard» *.c«l )» «p $(B:.c=.o)»",
            "«p A» = b \\\n\tif «p $(D)»\n\t«k if» «l x»; «k then»",
            // Each line of a recipe has a shell of its own.
            "\t«l echo» «s 'a»\n\t«l echo» b",
            "«k .PHONY»: a",
            "«f a» «f b»: «p C» = d",
            "«k ifeq» («p $(A)»,b)\n  «p C» += d\n«k else» «k ifdef» «p E»\n«k endif»",
            "«k export» «p A» ?= b",
            "«k define» «p A»\nb: c\n\t«k if» «l d»; «k then»\n«k endef»\n«f b»: c",
            "«f a»:\n\t«k for» i «k in» «p $(B)»; «k do» \\\n\t  echo $«p $i»; «k done»\n\t«l a»",
            "«f %.o»: %.c\n\t«k -»«l a» «p $<» «k \\#»",
        ],
    );
}
