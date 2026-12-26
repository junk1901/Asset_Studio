//! 여러 단계를 묶은 서비스: 가져오기, 변환, 승인, 내보내기, 작업 실행.

pub mod bundle;
pub mod depth;
pub mod export;
pub mod generate;
pub mod graph;
pub mod import;
pub mod jobs;
pub mod license;
pub mod matte;
pub mod model;
pub mod pipeline;
pub mod reference;
pub mod review;
pub mod scheduler;
pub mod serve;
pub mod settings;
pub mod sheet;
pub mod sound;
#[cfg(test)]
mod testing;
pub mod turntable;

use std::sync::Arc;

use scheduler::Turn;
use studio_core::{Cancel, JobOutput, Result};
pub use studio_storage::Library;
use studio_storage::{job, rusqlite::Transaction};

/// 끝난 몫과 전체를 화면에 알리는 길.
pub type Report = Arc<dyn Fn(u32, u32) + Send + Sync>;

/// 작업 실행기가 항목 하나를 처리할 때 넘기는 정보. 작업 없이 부를 때는 기본값을 쓴다.
#[derive(Clone, Default)]
pub struct Item {
    pub job_id: Option<String>,
    pub attempt: Option<job::Attempt>,
    pub cancel: Cancel,
    pub turn: Option<Arc<Turn>>,
    /// 항목이 하나인 작업에만 있다.
    pub report: Option<Report>,
    /// 이 결과 뒤에 할 일이 더 있다. 결과는 남기고, 성공은 마지막 결과에서 적는다.
    pub more: bool,
}

impl Item {
    /// 결과를 등록하기 직전에 부른다. 목록에서 앞에 있는 항목이 끝날 때까지 기다린다.
    pub fn wait_turn(&self) -> Result<()> {
        if let Some(turn) = &self.turn {
            turn.wait();
        }
        self.cancel.check()
    }

    /// 결과를 등록하는 트랜잭션 안에서 성공을 함께 기록한다. 그래서 결과가 두 번 등록되지 않는다.
    pub fn succeed(&self, tx: &Transaction<'_>, output: &JobOutput) -> Result<()> {
        self.attempt
            .as_ref()
            .filter(|_| !self.more)
            .map_or(Ok(()), |a| job::succeed(tx, a, output))
    }
}
