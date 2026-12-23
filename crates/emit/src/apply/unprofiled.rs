//! What stands for `profile.rs` without the feature: nothing is kept.

use std::panic::Location;

use bennett_exec::Wire;
use bennett_ir::{Block, FuncId};

use super::bits::Bit;
use super::symbolic::Point;

#[derive(Clone, Copy)]
pub(super) struct Mark;

#[derive(Default)]
pub(super) struct Sources {}

impl Sources {
    pub(super) fn mark(&self) -> Mark {
        Mark
    }
    pub(super) fn split_off(&mut self, _: Mark) -> Self {
        Self {}
    }
    pub(super) fn work(&mut self, _: &'static str) {}
    pub(super) fn round(&mut self, _: u64) {}
    pub(super) fn step(&mut self, _: &Block, _: usize) {}
    pub(super) fn visit(&mut self, _: FuncId, _: Point, _: Bit) {}
    pub(super) fn push(&mut self, _: &'static Location<'static>) {}
    pub(super) fn repeat(&mut self, _: usize) {}
    pub(super) fn truncate(&mut self, _: Mark) {}
    pub(super) fn append(&mut self, _: &mut Self) {}
    pub(super) fn finish(&mut self, _: usize, _: impl Fn(Wire) -> Wire) {}
}
