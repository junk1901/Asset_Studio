//! 여러 단계를 묶은 서비스: 가져오기, 변환, 승인, 내보내기, 작업 실행.

pub mod export;
pub mod graph;
pub mod import;
pub mod jobs;
pub mod license;
pub mod pipeline;
pub mod review;
pub mod serve;
#[cfg(test)]
mod testing;

use studio_core::{Cancel, JobOutput, Result};
pub use studio_storage::Library;
use studio_storage::{job, rusqlite::Transaction};

/// 작업 실행기가 항목 하나를 처리할 때 넘기는 정보. 작업 없이 부를 때는 기본값을 쓴다.
#[derive(Debug, Clone, Default)]
pub struct Item {
    pub job_id: Option<String>,
    pub attempt: Option<job::Attempt>,
    pub cancel: Cancel,
}

impl Item {
    /// 결과를 등록하는 트랜잭션 안에서 성공을 함께 기록한다. 그래서 결과가 두 번 등록되지 않는다.
    pub fn succeed(&self, tx: &Transaction<'_>, output: &JobOutput) -> Result<()> {
        self.attempt
            .as_ref()
            .map_or(Ok(()), |a| job::succeed(tx, a, output))
    }
}
