//! Pacenote: an AI that uses websites for you.
//!
//! Instead of the whole page the AI gets short notes about it. The way through a site is
//! remembered, walked again without any AI, and repaired when the site has changed.
//!
//! The only JavaScript is in `js/`: it runs inside the website and reads it.

pub mod js;
pub mod types;

pub mod compare;
pub mod dates;
pub mod model;
pub mod net;
pub mod notes;
pub mod outline;
pub mod rank;
pub mod read;
pub mod say;
pub mod seek;
pub mod words;

pub mod guard;
pub mod login;
pub mod place;
pub mod session;
pub mod trail;

pub mod act;
pub mod engine;
pub mod export;
pub mod trace;

pub mod agent;
pub mod ai;
pub mod args;
pub mod batch;
pub mod cli;
pub mod mcp;
pub mod prompt;
pub mod protocol;
pub mod setup;
pub mod term;

pub use types::*;
