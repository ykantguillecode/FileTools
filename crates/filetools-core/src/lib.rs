//! What every FileTools domain crate shares: options, processes and job context.

pub mod ctx;
pub mod options;
pub mod sys;

pub use ctx::{CANCELLED, Ctx, Event, Level};
