use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use crate::{ErrorCode, Result};

/// 작업과 화면이 함께 갖는 취소 표시.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// 취소되었으면 `CANCELLED` 오류를 돌려준다. 오래 걸리는 계산 사이에 부른다.
    pub fn check(&self) -> Result<()> {
        if self.is_cancelled() {
            Err(ErrorCode::Cancelled.into())
        } else {
            Ok(())
        }
    }
}
