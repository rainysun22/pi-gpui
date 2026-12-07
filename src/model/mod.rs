//! Protocol model: turns pi's RPC JSON into plain data.
//!
//! No GPUI types appear anywhere below this module, so everything here is
//! unit-tested without a window.

use serde_json::Value;
use std::collections::HashSet;

mod block;
mod compaction;
mod conversation;
mod message;
mod meta;
mod policy;
mod prefs;
mod prompt;
mod skills;
#[cfg(test)]
mod tests;
mod usage;
mod value;
mod workspaces;

pub(crate) use block::*;
pub(crate) use compaction::*;
pub(crate) use conversation::*;
pub(crate) use message::*;
pub(crate) use meta::*;
pub(crate) use policy::*;
pub(crate) use prefs::*;
pub(crate) use prompt::*;
pub(crate) use skills::*;
pub(crate) use usage::*;
pub(crate) use value::*;
pub(crate) use workspaces::*;
