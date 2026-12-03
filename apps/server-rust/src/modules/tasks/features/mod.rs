//! Capabilities of the tasks module. Only `core` (the owner's read path) exists here so far; Go's
//! `completion`, `reminders` and `operator` follow once integration events are possible (ADR-0027 section 6).

pub mod core;
