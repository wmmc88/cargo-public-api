use std::{fs, io::Write, path::PathBuf};

use public_api::Error;

use pretty_assertions::assert_eq;

use tempfile::{NamedTempFile, TempDir, tempdir};

mod common;
use common::{
    builder_for_crate, rustdoc_json_path_for_crate, rustdoc_json_path_for_temp_crate,
    simplified_builder_for_crate,
};

#[test]
fn public_api() -> Result<(), Box<dyn std::error::Error>> {
    public_api_for_manifest("public-api", "Cargo.toml")
}

// To avoid circular workspace dependencies we test the API surface of this
// crate as well.
#[test]
fn public_api_for_rustup_toolchain() -> Result<(), Box<dyn std::error::Error>> {
    public_api_for_manifest("rustup-toolchain", "../rustup-toolchain/Cargo.toml")
}

// To avoid circular workspace dependencies we test the API surface of this
// crate as well.
#[test]
fn public_api_for_rustdoc_json() -> Result<(), Box<dyn std::error::Error>> {
    public_api_for_manifest("rustdoc-json", "../rustdoc-json/Cargo.toml")
}

fn public_api_for_manifest(
    snapshot_name: &str,
    manifest_path: impl AsRef<std::path::Path>,
) -> Result<(), Box<dyn std::error::Error>> {
    let rustdoc_json = rustdoc_json::Builder::default()
        .toolchain("nightly")
        .manifest_path(&manifest_path)
        .build()?;

    let public_api = public_api::Builder::from_rustdoc_json(rustdoc_json).build()?;

    public_api.assert_eq_or_update(format!("tests/snapshots/{snapshot_name}_public-api.txt"));

    Ok(())
}

#[test]
fn not_simplified() {
    // Create independent build dir so all tests can run in parallel
    let build_dir = tempdir().unwrap();

    assert_public_api(
        builder_for_crate("../test-apis/example_api-v0.2.0", &build_dir),
        "example_api-v0.2.0-not-simplified",
    );
}

#[test]
fn simplified_without_auto_derived_impls() {
    // Create independent build dir so all tests can run in parallel
    let build_dir = tempdir().unwrap();

    assert_public_api(
        builder_for_crate("../test-apis/example_api-v0.2.0", &build_dir)
            .omit_auto_derived_impls(true)
            .omit_blanket_impls(true)
            .omit_auto_trait_impls(true),
        "example_api-v0.2.0-simplified_without_auto_derived_impls",
    );
}

#[test]
fn omit_blanket_impls() {
    // Create independent build dir so all tests can run in parallel
    let build_dir = tempdir().unwrap();

    assert_public_api(
        builder_for_crate("../test-apis/example_api-v0.2.0", &build_dir).omit_blanket_impls(true),
        "example_api-v0.2.0-omit_blanket_impls",
    );
}

#[test]
fn omit_auto_trait_impls() {
    // Create independent build dir so all tests can run in parallel
    let build_dir = tempdir().unwrap();

    assert_public_api(
        builder_for_crate("../test-apis/example_api-v0.2.0", &build_dir)
            .omit_auto_trait_impls(true),
        "example_api-v0.2.0-omit_auto_trait_impls",
    );
}

#[test]
fn diff_with_added_items() {
    // Create independent build dirs so all tests can run in parallel
    let build_dir = tempdir().unwrap();
    let build_dir2 = tempdir().unwrap();

    assert_public_api_diff(
        rustdoc_json_path_for_crate("../test-apis/example_api-v0.1.0", &build_dir),
        rustdoc_json_path_for_crate("../test-apis/example_api-v0.2.0", &build_dir2),
        "diff_with_added_items",
    );
}

#[test]
fn empty_diff() {
    // Create independent build dirs so all tests can run in parallel
    let build_dir = tempdir().unwrap();
    let build_dir2 = tempdir().unwrap();

    // No change to the public API
    assert_public_api_diff(
        rustdoc_json_path_for_crate("../test-apis/comprehensive_api", &build_dir),
        rustdoc_json_path_for_crate("../test-apis/comprehensive_api", &build_dir2),
        "empty_diff",
    );
}

#[test]
fn diff_empty_when_item_moved_between_inherent_impls() {
    let v1 = rustdoc_json_for_lib(
        r#"
pub struct Foo;
impl Foo {
    pub fn f1() {}
    pub fn moved() {}
}
impl Foo {
    pub fn f2() {}
}
    "#,
    );

    let v2 = rustdoc_json_for_lib(
        r#"
pub struct Foo;
impl Foo {
    pub fn f1() {}
}
impl Foo {
    pub fn f2() {}
    pub fn moved() {}
}
    "#,
    );

    assert_public_api_diff(
        v1.json_path,
        v2.json_path,
        "diff_move_item_between_inherent_impls",
    );
}

#[test]
fn diff_empty_when_changing_inherent_impl_to_auto_derived_impl() {
    let v1 = rustdoc_json_for_lib(
        r#"
#[derive(Clone)]
pub enum Foo {
    A,
    B,
}

impl Default for Foo {
    fn default() -> Foo {
        Foo::A
    }
}
    "#,
    );

    let v2 = rustdoc_json_for_lib(
        r#"
#[derive(Clone, Default)]
pub enum Foo {
    #[default]
    A,
    B,
}
    "#,
    );

    // Note: The test will pass with assert_public_api_diff() because it uses
    // [`public_api::diff::PublicApiDiff::between`] which is smart enough to
    // realize there is no diff. But we also want to make sure the above case
    // does not result in any textual diff either.
    assert_no_textual_public_api_diff(v1.json_path, v2.json_path);
}

// `bindgen` renders a C enum as a module of constants plus a use-rename, which
// makes the underlying type reachable both as `_E::Type` and as `E`. Moving
// such generated code into a private module and re-exporting it does not change
// what any of it is called, so the API must be reported identically.
//
// `_E::Type` is a type alias and `_S::Type` is a struct, so that the coverage
// is not specific to one kind of rustdoc item.
#[test]
fn diff_empty_when_moving_items_into_reexported_private_module() {
    let v1 = rustdoc_json_for_lib(
        r#"
pub mod _E {
    pub type Type = i32;
    pub const A: Type = 0;
}
pub use _E::Type as E;
pub type PE = *mut _E::Type;

pub mod _S {
    pub struct Type {
        pub field: i32,
    }
}
pub use _S::Type as S;
pub type PS = *mut _S::Type;
    "#,
    );

    let v2 = rustdoc_json_for_lib(
        r#"
mod generated {
    pub mod _E {
        pub type Type = i32;
        pub const A: Type = 0;
    }
    pub use _E::Type as E;
    pub type PE = *mut _E::Type;

    pub mod _S {
        pub struct Type {
            pub field: i32,
        }
    }
    pub use _S::Type as S;
    pub type PS = *mut _S::Type;
}

pub use generated::_E;
pub use generated::_S;
pub use generated::E;
pub use generated::PE;
pub use generated::PS;
pub use generated::S;
    "#,
    );

    assert_no_textual_public_api_diff(v1.json_path, v2.json_path);
}

// Exporting a module's contents with a glob and listing the same names one by
// one expose the same API and must be reported identically.
#[test]
fn diff_empty_when_switching_glob_reexport_to_named_reexport() {
    let v1 = rustdoc_json_for_lib(
        r#"
mod generated {
    pub mod _E {
        pub type Type = i32;
        pub const A: Type = 0;
    }
    pub use _E::Type as E;
    pub type PE = *mut _E::Type;

    pub mod _S {
        pub struct Type {
            pub field: i32,
        }
    }
    pub use _S::Type as S;
    pub type PS = *mut _S::Type;
}

pub use generated::*;
    "#,
    );

    let v2 = rustdoc_json_for_lib(
        r#"
mod generated {
    pub mod _E {
        pub type Type = i32;
        pub const A: Type = 0;
    }
    pub use _E::Type as E;
    pub type PE = *mut _E::Type;

    pub mod _S {
        pub struct Type {
            pub field: i32,
        }
    }
    pub use _S::Type as S;
    pub type PS = *mut _S::Type;
}

pub use generated::_E;
pub use generated::_S;
pub use generated::E;
pub use generated::PE;
pub use generated::PS;
pub use generated::S;
    "#,
    );

    assert_no_textual_public_api_diff(v1.json_path, v2.json_path);
}

// Here an item and an alias of it are exported side by side rather than nested
// inside a re-exported module, so both names sit directly at the crate root.
#[test]
fn diff_empty_when_reexporting_an_item_alongside_its_alias() {
    let v1 = rustdoc_json_for_lib(
        r#"
mod generated {
    pub struct Original;
    pub use Original as Alias;
    pub type P = *mut Original;
}

pub use generated::*;
    "#,
    );

    let v2 = rustdoc_json_for_lib(
        r#"
mod generated {
    pub struct Original;
    pub use Original as Alias;
    pub type P = *mut Original;
}

pub use generated::Alias;
pub use generated::Original;
pub use generated::P;
    "#,
    );

    assert_no_textual_public_api_diff(v1.json_path, v2.json_path);
}

// Declaring a module before or after a renamed re-export of it does not change
// the API, so the order the two appear in must not affect what is reported.
#[test]
fn diff_empty_when_reordering_a_renamed_module_reexport() {
    let v1 = rustdoc_json_for_lib(
        r#"
pub use original as alias;
pub mod original {
    pub struct T;
}
pub fn f(_: alias::T) {}
    "#,
    );

    let v2 = rustdoc_json_for_lib(
        r#"
pub mod original {
    pub struct T;
}
pub use original as alias;
pub fn f(_: alias::T) {}
    "#,
    );

    assert_no_textual_public_api_diff(v1.json_path, v2.json_path);
}

// `shallow` is a shorter way to reach `T` than the module `T` is declared in.
// A reference to `T` is reported at its declaration rather than through the
// shorter alias.
#[test]
fn reference_prefers_declaration_path_over_shorter_module_reexport() {
    let lib = rustdoc_json_for_lib(
        r#"
pub mod deep {
    pub mod inner {
        pub struct T;
    }
}
pub use deep::inner as shallow;
pub fn f(_: deep::inner::T) {}
    "#,
    );

    let api = public_api::Builder::from_rustdoc_json(lib.json_path)
        .build()
        .unwrap()
        .to_string();

    assert!(api.contains("pub fn lib::f(lib::deep::inner::T)"), "{api}");
}

// Adding a shorter alias for a module only makes new names available, so
// nothing already in the API may be reported as changed.
//
// The items reachable through the alias are listed a second time, and each is
// reported at the path it is declared at rather than through the alias. That is
// why entries naming `lib::deep::inner::T` appear as added even though that
// type already existed.
#[test]
fn diff_only_adds_items_when_adding_a_shorter_module_reexport() {
    let v1 = rustdoc_json_for_lib(
        r#"
pub mod deep {
    pub mod inner {
        pub struct T;
    }
}
pub fn f(_: deep::inner::T) {}
    "#,
    );

    let v2 = rustdoc_json_for_lib(
        r#"
pub mod deep {
    pub mod inner {
        pub struct T;
    }
}
pub use deep::inner as shallow;
pub fn f(_: deep::inner::T) {}
    "#,
    );

    assert_public_api_diff(
        v1.json_path,
        v2.json_path,
        "diff_add_shorter_module_reexport",
    );
}

// The same as `diff_empty_when_switching_glob_reexport_to_named_reexport`, but
// the module is public, so the items are also reachable where they are
// declared. The extra reachable path must not make the two spellings of the
// re-export differ.
#[test]
fn diff_empty_when_switching_glob_to_named_reexport_of_public_module() {
    let v1 = rustdoc_json_for_lib(
        r#"
pub mod m {
    pub struct T;
}
pub use m::*;
pub type P = *mut T;
    "#,
    );

    let v2 = rustdoc_json_for_lib(
        r#"
pub mod m {
    pub struct T;
}
pub use m::T;
pub type P = *mut T;
    "#,
    );

    assert_no_textual_public_api_diff(v1.json_path, v2.json_path);
}

#[test]
fn diff_with_removed_items() {
    // Create independent build dirs so all tests can run in parallel
    let build_dir = tempdir().unwrap();
    let build_dir2 = tempdir().unwrap();

    assert_public_api_diff(
        rustdoc_json_path_for_crate("../test-apis/example_api-v0.2.0", &build_dir2),
        rustdoc_json_path_for_crate("../test-apis/example_api-v0.1.0", &build_dir),
        "diff_with_removed_items",
    );
}

#[test]
fn comprehensive_api() {
    // Create independent build dir so all tests can run in parallel
    let build_dir = tempdir().unwrap();

    assert_public_api(
        simplified_builder_for_crate("../test-apis/comprehensive_api", &build_dir),
        "comprehensive_api",
    );
}

#[test]
fn comprehensive_api_proc_macro() {
    // Create independent build dir so all tests can run in parallel
    let build_dir = tempdir().unwrap();

    assert_public_api(
        simplified_builder_for_crate("../test-apis/comprehensive_api_proc_macro", &build_dir),
        "comprehensive_api_proc_macro",
    );
}

#[test]
fn auto_traits() {
    // Create independent build dir so all tests can run in parallel
    let build_dir = tempdir().unwrap();

    assert_public_api(
        builder_for_crate("../test-apis/auto_traits", &build_dir).omit_blanket_impls(true),
        "auto_traits",
    );
}

/// Test that `debug_sorting` does not result in stack overflow because of
/// recursion. This can quite easily happen unless we test for it continuously.
/// We don't care what the exact output is, just that we don't crash.
#[test]
fn comprehensive_api_debug_sorting_no_stack_overflow() {
    // Create independent build dir so all tests can run in parallel
    let build_dir = tempdir().unwrap();

    let rustdoc_json = rustdoc_json_path_for_crate("../test-apis/comprehensive_api", &build_dir);
    let _api = public_api::Builder::from_rustdoc_json(rustdoc_json)
        .debug_sorting(true)
        .build()
        .unwrap()
        .to_string();
}

#[test]
fn invalid_json() {
    let invalid_json = NamedTempFile::new().unwrap();
    write!(invalid_json.as_file(), "}}}}}}}}}}").unwrap();
    let result = public_api::Builder::from_rustdoc_json(invalid_json.path()).build();
    assert!(matches!(result, Err(Error::SerdeJsonError(_))));
}

#[test]
fn find_function() {
    use rustdoc_types::{Crate, Id, ItemEnum};

    fn is_function(krate: &Crate, id: Id) -> bool {
        matches!(krate.index.get(&id).unwrap().inner, ItemEnum::Function(_))
    }

    let json = rustdoc_json_for_lib(
        r#"
pub mod a_mod {
    pub fn a_function() {
    }
}
    "#,
    );

    let public_api = public_api::Builder::from_rustdoc_json(&json.json_path)
        .build()
        .unwrap();

    let file = fs::File::open(json.json_path).unwrap();
    let krate = serde_json::from_reader::<_, Crate>(file).unwrap();

    let public_item = public_api
        .items()
        .find(|public_item| is_function(&krate, public_item.id()))
        .unwrap();

    let id = public_item.id();
    let item = krate.index.get(&id).unwrap();
    assert_eq!(Some("a_function"), item.name.as_deref());

    let parent_id = public_item.parent_id().unwrap();
    let parent_item = krate.index.get(&parent_id).unwrap();
    assert!(matches!(parent_item.inner, ItemEnum::Module(_)));
    assert_eq!(Some("a_mod"), parent_item.name.as_deref());
}

#[test]
fn renamed_rlib_library_target_name() {
    let root = tempdir().unwrap();

    write_file(
        &root,
        "Cargo.toml",
        r#"[package]
name = "thing"
version = "0.1.0"
edition = "2021"

[lib]
name = "renamed_lib"
crate-type = ["rlib"]
path = "lib.rs"
"#,
    );
    write_file(&root, "lib.rs", "pub fn example() {}\n");

    let build_dir = tempdir().unwrap();
    let json_path = rustdoc_json_path_for_crate(root.path(), &build_dir);

    let api = public_api::Builder::from_rustdoc_json(json_path)
        .build()
        .unwrap()
        .to_string();

    assert!(api.contains("pub fn renamed_lib::example()"), "{api}");
}

struct LibWithJson {
    json_path: PathBuf,

    /// Keep the tempdir alive so the json file doesn't get deleted
    _root: TempDir,
}

fn write_file(root: &TempDir, file: &str, content: &str) {
    fs::write(root.path().join(file), content).unwrap();
}

fn rustdoc_json_for_lib(lib: &str) -> LibWithJson {
    let root = tempdir().unwrap();

    write_file(
        &root,
        "Cargo.toml",
        "\
        [package]\n\
        name = \"lib\"\n\
        version = \"0.1.0\"\n\
        edition = \"2021\"\n\
        [lib]\n\
        path = \"lib.rs\"\n\
        ",
    );

    write_file(&root, "lib.rs", lib);

    LibWithJson {
        json_path: rustdoc_json_path_for_temp_crate(&root),
        _root: root,
    }
}

fn assert_public_api_diff(
    old_json: impl Into<PathBuf>,
    new_json: impl Into<PathBuf>,
    test_name: &str,
) {
    let old = public_api::Builder::from_rustdoc_json(old_json)
        .build()
        .unwrap();
    let new = public_api::Builder::from_rustdoc_json(new_json)
        .build()
        .unwrap();

    let diff = public_api::diff::PublicApiDiff::between(old, new);
    snapshot_testing::assert_eq_or_update(
        format!("{diff:#?}\n"),
        format!("tests/snapshots/{test_name}.txt"),
    );
}

// PublicApiDiff::between() is smarter than a textual diff, but in some cases we
// still care about a textual diff. When we care about the textual diff, we use
// this function.
fn assert_no_textual_public_api_diff(old_json: impl Into<PathBuf>, new_json: impl Into<PathBuf>) {
    let old = public_api::Builder::from_rustdoc_json(old_json)
        .build()
        .unwrap()
        .to_string();
    let new = public_api::Builder::from_rustdoc_json(new_json)
        .build()
        .unwrap()
        .to_string();

    assert_eq!(new, old);
}

/// Asserts that the public API of the crate in the given rustdoc JSON file
/// matches the expected output.
fn assert_public_api(builder: public_api::Builder, test_name: &str) {
    let api = builder.build().unwrap().to_string();

    snapshot_testing::assert_eq_or_update(api, format!("tests/snapshots/{test_name}.txt"));
}
