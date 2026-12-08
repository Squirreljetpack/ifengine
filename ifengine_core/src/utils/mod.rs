//! Utilities suitable for both internal and public use.

mod text;
pub use text::*;

pub mod prose;
pub use prose::*;

pub mod join;

mod mask;
pub use mask::*;

macro_rules! _dbg {
    ($($t:tt)*) => {
        #[cfg(debug_assertions)]
        {
            dbg!($($t)*);
        }
    };
}

pub(crate) use _dbg;
