//! The scene before there is one.

use crate::Scene;
use ovrig_core::Transaction;
use ovrig_types::{
    Change, Error, FrameState, MoverInfo, PathId, PosePacket, Result, Status, TimeRange,
};

/// What a window shows until the stage it was opened with has loaded: a
/// scene with nothing in it, which takes no edit.
#[derive(Clone, Copy, Debug, Default)]
pub struct Nothing;

fn refused<T>() -> Result<T> {
    Err(Error::new(Status::Unavailable, "no stage is open yet"))
}

impl Scene for Nothing {
    fn path_id(&mut self, _path: &str) -> Result<PathId> {
        refused()
    }
    fn path_text(&self, _id: PathId) -> Result<String> {
        refused()
    }
    fn time_range(&self) -> TimeRange {
        TimeRange::default()
    }
    fn set_time(&mut self, _time: f64) -> Result<()> {
        Ok(())
    }
    fn take_pose(&mut self) -> Option<PosePacket> {
        None
    }
    fn rigs(&self) -> Vec<PathId> {
        Vec::new()
    }
    fn movers(&self, _rig: PathId) -> Vec<MoverInfo> {
        Vec::new()
    }
    fn layers(&self) -> Vec<String> {
        Vec::new()
    }
    fn set_edit_target(&mut self, _layer: u32) -> Result<()> {
        refused()
    }
    fn apply(&mut self, _transaction: &Transaction) -> Result<()> {
        refused()
    }
    fn undo(&mut self) -> Result<()> {
        refused()
    }
    fn redo(&mut self) -> Result<()> {
        refused()
    }
    fn poll_changes(&mut self) -> Vec<Change> {
        Vec::new()
    }
    fn frame_states(&self, range: TimeRange) -> Vec<FrameState> {
        vec![FrameState::Empty; range.frame_count() as usize]
    }
}
