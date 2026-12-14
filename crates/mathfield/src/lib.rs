//! A structured math editor. The document model, LaTeX reader and writer, editing
//! commands and MathML renderer are all here and free of any browser dependency, so the
//! whole editor can be tested natively; a thin WebAssembly layer attaches it to a page.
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
