//! CMake.

use super::definition::{CommentMarks, Definition, Lexer, Usual};
use crate::icons::Drawing;
use crate::lex::code::{ANY_CASE, Grammar, Inside, NAMED_INSIDE, PLAIN, Quotes};
use crate::lex::words::{Words, words};

pub(super) const DEFINITION: Definition = Definition {
    id: "cmake",
    name: "CMake",
    files: &["cmakelists.txt"],
    extensions: &["cmake"],
    comments: CommentMarks {
        line: Some("#"),
        block: Some(("#[[", "]]")),
    },
    quotes: &['"'],
    level: Usual::Spaces(2),
    lexer: Lexer::Shared(&GRAMMAR),
    words: &[&COMMANDS],
    icon: Drawing::Badge("CM", [0x2E_66_A6, 0x86_BA_F0]),
    ..Definition::NEW
};

/// The commands that it has of its own, which are called as those of a project are.
static COMMANDS: Words = words!(
    "add_compile_definitions add_compile_options add_custom_command add_custom_target \
     add_definitions add_dependencies add_executable add_library add_link_options \
     add_subdirectory add_test cmake_minimum_required cmake_parse_arguments cmake_policy \
     configure_file enable_language enable_testing execute_process export fetchcontent_declare \
     fetchcontent_makeavailable file find_file find_library find_package find_path find_program \
     get_filename_component get_property get_target_property include include_directories \
     include_guard install link_directories link_libraries list mark_as_advanced math message \
     option project set set_property set_target_properties set_tests_properties source_group \
     string target_compile_definitions target_compile_features target_compile_options \
     target_include_directories target_link_directories target_link_libraries \
     target_link_options target_precompile_headers target_sources unset"
);

static GRAMMAR: Grammar = Grammar {
    keywords: words!(
        "and break continue defined else elseif endforeach endfunction endif endmacro endwhile \
         equal exists false foreach function greater if less macro matches not off on or return \
         strequal true version_greater version_greater_equal version_less while"
    ),
    comments: &["#"],
    block: Some(("#[[", "]]")),
    strings: &[Quotes::DOUBLE.holding(Inside::Dollar).over_lines()],
    signs: b"$",
    definers: words!("function macro"),
    has: ANY_CASE | NAMED_INSIDE,
    ..PLAIN
};
