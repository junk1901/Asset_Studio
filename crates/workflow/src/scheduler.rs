//! 자원 상한 안에서 여러 일을 동시에 실행한다.

use std::{
    collections::{BTreeSet, VecDeque},
    sync::{
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

use studio_core::{Cancel, ErrorCode, Result};
use studio_processing::guard;
use studio_storage::{Library, job};

/// 자원의 양. 일이 쓰는 양과 전체 상한에 함께 쓴다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Amounts {
    pub threads: u32,
    /// 바이트.
    pub memory: u64,
    pub gpu: u32,
    pub network: u32,
}

impl Amounts {
    /// 이 PC에서 쓸 상한의 초깃값.
    pub fn limits() -> Self {
        // 화면이 멈추지 않도록 물리 코어 하나를 남긴다. SMT라 논리 코어의 절반을 물리 코어로 본다.
        let cores = std::thread::available_parallelism().map_or(2, usize::from) / 2;
        Self {
            threads: cores.saturating_sub(1).max(1) as u32,
            memory: 8 << 30,
            gpu: 1,
            network: 2,
        }
    }

    fn zip(self, other: Self, f: impl Fn(u64, u64) -> Option<u64>) -> Option<Self> {
        let small = |a: u32, b: u32| f(a.into(), b.into())?.try_into().ok();
        Some(Self {
            threads: small(self.threads, other.threads)?,
            memory: f(self.memory, other.memory)?,
            gpu: small(self.gpu, other.gpu)?,
            network: small(self.network, other.network)?,
        })
    }

    fn at_most(self, limit: Self) -> Self {
        self.zip(limit, |a, b| Some(a.min(b))).unwrap_or(limit)
    }

    /// 남는 양. 하나라도 모자라면 `None`이다.
    fn minus(self, used: Self) -> Option<Self> {
        self.zip(used, u64::checked_sub)
    }

    fn plus(self, back: Self) -> Self {
        self.zip(back, u64::checked_add).unwrap_or(self)
    }

    /// 스레드 하나와 메모리만 쓰는 일.
    pub fn memory(memory: u64) -> Self {
        Self {
            threads: 1,
            memory,
            gpu: 0,
            network: 0,
        }
    }
}

/// 작업 하나를 실행하는 데 필요한 것.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub lib: &'a Library,
    pub scheduler: &'a Scheduler,
    pub cancel: &'a Cancel,
    /// 앱을 닫는 중이면 취소로 기록하지 않는다. 다음에 열 때 이어서 할 수 있게 복구한다.
    pub closing: &'a AtomicBool,
}

/// 노드 실행이 끝난 방식. 실패는 이미 기록했다.
#[derive(Debug)]
pub enum Ended<T> {
    Done(T),
    Failed,
    /// 취소했거나 앱을 닫는 중이다.
    Stopped,
}

/// 파일이 잠겨 있을 때 다시 해 보기 전에 기다리는 시간(밀리초).
const RETRY_AFTER: [u64; 3] = [100, 300, 900];

impl Context<'_> {
    /// 노드를 실행하고 시도를 기록한다. 성공은 `run`이 결과와 같은 트랜잭션에서 기록한다.
    /// `retry`면 다른 프로그램이 파일을 쓰고 있을 때 몇 번 더 해 본다.
    pub fn attempt<T>(
        &self,
        node_id: &str,
        retry: bool,
        run: impl Fn(&job::Attempt) -> Result<T>,
    ) -> Result<Ended<T>> {
        let mut waits = RETRY_AFTER.iter().filter(|_| retry);
        loop {
            if self.cancel.is_cancelled() {
                return Ok(Ended::Stopped);
            }
            let attempt = self.lib.write(|tx| job::begin(tx, node_id))?;
            let e = match guard(ErrorCode::Internal, || run(&attempt)) {
                Ok(made) => return Ok(Ended::Done(made)),
                Err(e) => e,
            };
            if self.closing.load(Ordering::Relaxed) {
                return Ok(Ended::Stopped);
            }
            self.lib.write(|tx| job::fail(tx, &attempt, &e))?;
            if e.code == ErrorCode::Cancelled {
                return Ok(Ended::Stopped);
            }
            match waits.next() {
                Some(ms) if e.code == ErrorCode::FileBusy => {
                    std::thread::sleep(Duration::from_millis(*ms));
                }
                _ => return Ok(Ended::Failed),
            }
        }
    }
}

/// 계산은 동시에 하고 등록은 시작한 순서대로 하게 한다. 그래야 목록의 순서와, 내용이 같은 파일 가운데
/// 무엇이 등록되는지가 실행할 때마다 달라지지 않는다.
#[derive(Debug, Default)]
pub struct Turns {
    /// 앞에서부터 이어서 끝난 수와, 앞보다 먼저 끝난 번호.
    ended: Mutex<(usize, BTreeSet<usize>)>,
    changed: Condvar,
}

/// 차례표. 버리면 다음 차례로 넘어간다.
#[derive(Debug)]
pub struct Turn {
    turns: Arc<Turns>,
    at: usize,
}

impl Turn {
    /// 번호는 0부터 빠짐없이, 시작하는 순서대로 준다.
    pub fn new(turns: Arc<Turns>, at: usize) -> Self {
        Self { turns, at }
    }

    /// 앞 번호가 모두 끝날 때까지 기다린다.
    pub fn wait(&self) {
        let ended = self.turns.lock();
        let _ended = self
            .turns
            .changed
            .wait_while(ended, |(next, _)| *next < self.at)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut ended = self.turns.lock();
        ended.1.insert(self.at);
        let (next, early) = &mut *ended;
        while early.remove(next) {
            *next += 1;
        }
        self.turns.changed.notify_all();
    }
}

impl Turns {
    fn lock(&self) -> MutexGuard<'_, (usize, BTreeSet<usize>)> {
        self.ended.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Scheduler {
    limits: Amounts,
}

impl Scheduler {
    pub fn new(limits: Amounts) -> Self {
        Self { limits }
    }

    /// `queue`를 앞에서부터 실행하고 모두 끝나면 돌아온다. `done`은 부른 스레드에서 하나씩 불리며
    /// 대기열에 일을 더하거나 뺄 수 있다. `work`나 `done`이 오류를 내면 새 일을 시작하지 않는다.
    pub fn run<T: Send, R: Send>(
        &self,
        mut queue: VecDeque<T>,
        need: impl Fn(&T) -> Amounts,
        work: impl Fn(T) -> Result<R> + Sync,
        mut done: impl FnMut(R, &mut VecDeque<T>) -> Result<()>,
    ) -> Result<()> {
        let (sender, results) = mpsc::channel();
        let work = &work;
        std::thread::scope(|scope| {
            let mut free = self.limits;
            let mut running = 0;
            let mut result = Ok(());
            loop {
                // 앞의 큰 일이 자리를 기다리면 뒤의 작은 일도 기다린다. 그래야 큰 일이 밀리지 않는다.
                while let Some(next) = queue.front() {
                    // 상한보다 큰 일은 다른 일이 모두 끝난 뒤 혼자 실행한다.
                    let amounts = need(next).at_most(self.limits);
                    let Some(rest) = free.minus(amounts) else {
                        break;
                    };
                    let Some(task) = queue.pop_front() else {
                        break;
                    };
                    free = rest;
                    running += 1;
                    let sender = sender.clone();
                    // Rayon 풀에서 실행하면 안 된다. 계산을 나눠 하는 동안 같은 스레드가 다음 일을 가져와
                    // 실행하고, 그 일이 자기 차례를 기다리면 영원히 멈춘다.
                    scope.spawn(move || {
                        let made = guard(ErrorCode::Internal, || work(task));
                        let _ = sender.send((amounts, made));
                    });
                }
                if running == 0 {
                    return result;
                }
                let (amounts, made) = results.recv()?;
                free = free.plus(amounts);
                running -= 1;
                if result.is_ok() {
                    result = made.and_then(|r| done(r, &mut queue));
                }
                if result.is_err() {
                    queue.clear();
                }
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use studio_core::{JobKind, NodeState};

    /// 동시에 쓰고 있는 양과 그 최댓값.
    #[derive(Default)]
    struct Meter(Mutex<(Vec<Amounts>, Total, Vec<u64>)>);

    #[derive(Debug, Default, Clone, Copy, PartialEq)]
    struct Total {
        threads: u32,
        memory: u64,
        gpu: u32,
        network: u32,
    }

    impl Meter {
        fn work(&self, a: Amounts) {
            {
                let mut m = self.0.lock().unwrap();
                m.0.push(a);
                m.2.push(a.memory);
                let sum = Total {
                    threads: m.0.iter().map(|a| a.threads).sum(),
                    memory: m.0.iter().map(|a| a.memory).sum(),
                    gpu: m.0.iter().map(|a| a.gpu).sum(),
                    network: m.0.iter().map(|a| a.network).sum(),
                };
                m.1 = Total {
                    threads: m.1.threads.max(sum.threads),
                    memory: m.1.memory.max(sum.memory),
                    gpu: m.1.gpu.max(sum.gpu),
                    network: m.1.network.max(sum.network),
                };
            }
            std::thread::sleep(Duration::from_millis(10));
            let mut m = self.0.lock().unwrap();
            let at = m.0.iter().position(|x| *x == a).unwrap();
            m.0.remove(at);
        }
        fn most(&self) -> Total {
            self.0.lock().unwrap().1
        }
        fn started(&self) -> Vec<u64> {
            self.0.lock().unwrap().2.clone()
        }
    }

    const LIMITS: Amounts = Amounts {
        threads: 4,
        memory: 100,
        gpu: 1,
        network: 2,
    };

    /// 모두 실행하고 실행한 개수를 돌려준다.
    fn run(limits: Amounts, tasks: impl IntoIterator<Item = Amounts>, meter: &Meter) -> usize {
        let mut count = 0;
        Scheduler::new(limits)
            .run(
                tasks.into_iter().collect(),
                |a| *a,
                |a| {
                    meter.work(a);
                    Ok(())
                },
                |(), _| {
                    count += 1;
                    Ok(())
                },
            )
            .unwrap();
        count
    }

    #[test]
    fn tc_m19_03_runs_together_up_to_the_thread_limit() {
        let meter = Meter::default();
        assert_eq!(run(LIMITS, vec![Amounts::memory(1); 40], &meter), 40);
        assert_eq!(meter.most().threads, 4);
    }

    #[test]
    fn tc_m19_03_waits_when_memory_is_not_left() {
        let meter = Meter::default();
        assert_eq!(run(LIMITS, vec![Amounts::memory(40); 12], &meter), 12);
        assert_eq!(meter.most().memory, 80);
    }

    #[test]
    fn tc_m19_03_gpu_and_network_have_their_own_limits() {
        let meter = Meter::default();
        let gpu = Amounts {
            gpu: 1,
            ..Amounts::memory(1)
        };
        let network = Amounts {
            network: 1,
            ..Amounts::memory(1)
        };
        assert_eq!(run(LIMITS, [gpu; 6], &meter), 6);
        assert_eq!(meter.most().gpu, 1);
        assert_eq!(run(LIMITS, [network; 8], &meter), 8);
        assert_eq!(meter.most().network, 2);
    }

    #[test]
    fn work_larger_than_the_whole_budget_runs_alone() {
        let meter = Meter::default();
        let list = [10, 10, 500, 10, 10].map(Amounts::memory);
        assert_eq!(run(LIMITS, list, &meter), 5);
        assert_eq!(meter.most().memory, 500);
    }

    #[test]
    fn small_work_does_not_overtake_large_work() {
        let meter = Meter::default();
        let list = [60, 100, 1, 1, 1].map(Amounts::memory);
        run(LIMITS, list, &meter);
        assert_eq!(meter.started()[..2], [60, 100]);
    }

    #[test]
    fn closing_the_app_leaves_the_attempt_open_for_recovery() {
        let env = crate::testing::Env::new();
        let scheduler = Scheduler::new(LIMITS);
        for (closing, state) in [(false, NodeState::Cancelled), (true, NodeState::Running)] {
            let cancel = Cancel::default();
            let context = Context {
                lib: &env.lib,
                scheduler: &scheduler,
                cancel: &cancel,
                closing: &AtomicBool::new(closing),
            };
            let node = || {
                let id = env
                    .lib
                    .write(|tx| job::create(tx, JobKind::Pipeline, None, "{}", 1))
                    .unwrap();
                (env.lib.read(|c| job::nodes(c, &id)).unwrap().remove(0), id)
            };
            let (row, id) = node();
            let ended = context.attempt(&row.id, true, |_| {
                cancel.cancel();
                cancel.check()
            });
            assert!(matches!(ended.unwrap(), Ended::Stopped));
            let now = env.lib.read(|c| job::nodes(c, &id)).unwrap().remove(0);
            assert_eq!(now.state, state);
            // 취소한 뒤에는 새로 시작하지 않는다.
            let (row, id) = node();
            let ended = context.attempt(&row.id, true, |_| Ok(()));
            assert!(matches!(ended.unwrap(), Ended::Stopped));
            let now = env.lib.read(|c| job::nodes(c, &id)).unwrap().remove(0);
            assert_eq!((now.state, now.attempts), (NodeState::Pending, 0));
        }
    }

    #[test]
    fn finished_work_can_add_and_remove_waiting_work() {
        let scheduler = Scheduler::new(Amounts {
            threads: 1,
            ..LIMITS
        });
        let mut seen = vec![];
        scheduler
            .run(
                VecDeque::from([1, 2]),
                |_| Amounts::memory(1),
                Ok,
                |n, queue| {
                    seen.push(n);
                    match n {
                        1 => queue.extend([3, 4, 5]),
                        3 => queue.clear(),
                        _ => {}
                    }
                    Ok(())
                },
            )
            .unwrap();
        assert_eq!(seen, [1, 2, 3]);
    }

    #[test]
    fn a_broken_worker_stops_the_rest_instead_of_hanging() {
        let scheduler = Scheduler::new(Amounts {
            threads: 1,
            ..LIMITS
        });
        for panics in [false, true] {
            let started = Mutex::new(0);
            let e = scheduler
                .run(
                    (0..100).collect(),
                    |_| Amounts::memory(1),
                    |_| {
                        *started.lock().unwrap() += 1;
                        assert!(!panics, "시험용 panic");
                        Err::<(), _>(ErrorCode::Io.into())
                    },
                    |(), _| Ok(()),
                )
                .unwrap_err();
            let code = if panics {
                ErrorCode::Internal
            } else {
                ErrorCode::Io
            };
            assert_eq!(e.code, code);
            assert_eq!(*started.lock().unwrap(), 1);
        }
    }
}
