//! A structured math editor.
pub mod editor;
pub mod html;
pub mod italic;
pub mod latex;
pub mod model;
pub mod options;
pub mod names;

pub use editor::{Editor, Selection};
pub use options::Options;
pub use model::{Cursor, Node, Row, Step};
