//! Each tool family owns its command adapter and domain extraction.

pub(crate) mod ansible;
pub(crate) mod cargo;
pub(crate) mod cmake;
pub(crate) mod docker;
pub(crate) mod gh;
pub(crate) mod git;
pub(crate) mod go;
pub(crate) mod gradle;
pub(crate) mod js;
pub(crate) mod kubectl;
pub(crate) mod maven;
pub(crate) mod npm;
pub(crate) mod python;
pub(crate) mod terraform;
pub(crate) mod xcode;
