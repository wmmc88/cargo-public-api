use rustdoc_types::{Id, Item};

use crate::nameable_item::NameableItem;
use crate::path_component::PathComponent;
use crate::public_item::PublicItemPath;
use crate::render::RenderingContext;
use crate::tokens::Token;

/// How the last component of a path names the item it refers to.
///
/// One item can be reachable by several public paths. When rendering a
/// reference to the item we want the path that names it most faithfully, so
/// the variants are ordered from most to least faithful.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum FinalNameKind {
    /// The path ends at the item's own declaration.
    Declared,

    /// A `use` re-exports the item under the name it was declared with.
    ReExported,

    /// A `use` gives the item a name it was not declared with.
    Renamed,
}

/// This struct represents one public item of a crate, but in intermediate form.
/// Conceptually it wraps a single [`Item`] even though the path to the item
/// consists of many [`Item`]s. Later, one [`Self`] will be converted to exactly
/// one [`crate::PublicItem`].
#[derive(Clone, Debug)]
pub struct IntermediatePublicItem<'c> {
    path: Vec<PathComponent<'c>>,
    parent_id: Option<Id>,
    id: Id,
}

impl<'c> IntermediatePublicItem<'c> {
    pub fn new(path: Vec<PathComponent<'c>>, parent_id: Option<Id>, id: Id) -> Self {
        Self {
            path,
            parent_id,
            id,
        }
    }

    #[must_use]
    pub fn item(&self) -> &'c Item {
        self.path()
            .last()
            .expect("path must not be empty")
            .item
            .item
    }

    #[must_use]
    pub fn path(&self) -> &[PathComponent<'c>] {
        &self.path
    }

    #[must_use]
    pub fn parent_id(&self) -> Option<Id> {
        self.parent_id
    }

    #[must_use]
    pub fn id(&self) -> Id {
        self.id
    }

    /// See [`crate::item_processor::sorting_prefix()`] docs for an explanation why we have this.
    #[must_use]
    pub fn sortable_path(&self, context: &RenderingContext) -> PublicItemPath {
        self.path()
            .iter()
            .map(|p| NameableItem::sortable_name(&p.item, context))
            .collect()
    }

    #[must_use]
    pub fn path_contains_renamed_item(&self) -> bool {
        self.path().iter().any(|m| m.item.overridden_name.is_some())
    }

    /// How the last component of this path names the item.
    ///
    /// Only the last component is inspected, because that component is the
    /// item itself. Earlier components say how the enclosing modules became
    /// reachable, and re-exporting a module does not change what the items
    /// declared inside it are called:
    ///
    /// ```text
    /// mod generated {
    ///     pub mod inner {
    ///         pub type Type = i32;
    ///     }
    ///     pub use inner::Type as Alias;
    /// }
    /// pub use generated::inner;
    /// pub use generated::Alias;
    /// ```
    ///
    /// `inner::Type` and `Alias` name the same item, and both reach the crate
    /// root through a `use`, so [`Self::path_contains_renamed_item`] is true
    /// for both. Only `Alias` names the item itself, so `inner::Type` is
    /// [`FinalNameKind::Declared`] while `Alias` is [`FinalNameKind::Renamed`].
    ///
    /// Note that a `use` records an overridden name even when that name is the
    /// one the item was declared with, which is what separates
    /// [`FinalNameKind::ReExported`] from [`FinalNameKind::Declared`]. A glob
    /// re-export records no overridden name at all, so it is tracked
    /// separately, but it names the item the same way a `use` does.
    #[must_use]
    pub fn final_name_kind(&self) -> FinalNameKind {
        let last = self.path().last().expect("path must not be empty");

        match last.item.overridden_name.as_deref() {
            Some(name) if last.item.item.name.as_deref() != Some(name) => FinalNameKind::Renamed,
            Some(_) => FinalNameKind::ReExported,
            None if last.item.via_glob => FinalNameKind::ReExported,
            None => FinalNameKind::Declared,
        }
    }

    pub fn render_token_stream(&self, context: &RenderingContext) -> Vec<Token> {
        context.token_stream(self)
    }
}
