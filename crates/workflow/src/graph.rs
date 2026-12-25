//! 타입이 있는 노드 그래프. 실행하기 전에 검사하고, 같은 일은 저장된 결과를 다시 쓴다.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use studio_core::{
    AppError, Cancel, ErrorCode, JobOutput, JobState, NodeState, PortType, PortValue, Result,
    recipe::Op,
};
use studio_processing::{Limits, decode, encode_png, run_op};
use studio_storage::{Library, Source, job};

use crate::{
    pipeline,
    scheduler::{Amounts, Context, Ended},
};

/// 작업에 그대로 저장하는 그래프. 노드의 형식은 레시피와 같다.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub schema_version: u32,
    /// 밖에서 넣는 값. 이름은 `$`로 시작한다.
    #[serde(default)]
    pub inputs: BTreeMap<String, PortValue>,
    pub nodes: Vec<NodeSpec>,
    /// 하나라도 실패하면 아직 시작하지 않은 노드를 모두 건너뛴다.
    #[serde(default)]
    pub stop_on_first_failure: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeSpec {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub version: u32,
    pub params: Value,
    /// 포트 이름 → `노드.포트` 또는 `$입력`.
    pub inputs: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy)]
pub struct InputPort {
    pub name: &'static str,
    pub kind: PortType,
    pub required: bool,
}

/// 노드 하나를 실행하기 전에 알 수 있는 것.
#[derive(Debug, Clone, Default)]
pub struct Traits {
    /// 기본값을 채운 파라미터.
    pub params: Value,
    pub inputs: Vec<InputPort>,
    pub outputs: Vec<(&'static str, PortType)>,
    /// 같은 입력이어도 결과가 달라진다. 사용자가 고르지 않으면 실행하지 않는다.
    pub nondeterministic: bool,
    pub preset_revision_id: Option<String>,
    /// 외부 도구의 종류와 버전.
    pub tool: Option<(String, String)>,
    pub model_hash: Option<String>,
}

/// 노드가 만든 파일 하나.
// ponytail: 결과를 메모리로 받는다. 영상·3D 노드를 만들 때 파일 경로로도 받게 한다.
pub struct Output {
    pub port: &'static str,
    pub format: &'static str,
    pub bytes: Vec<u8>,
}

/// 실행할 수 있는 노드 종류.
pub trait Nodes: Sync {
    /// 모르는 종류, 버전, 파라미터는 오류로 돌려준다.
    fn describe(&self, node: &NodeSpec) -> Result<Traits>;
    /// 실행하는 데 필요한 자원. 남을 때까지 기다렸다가 시작한다.
    fn need(&self, _node: &NodeSpec, _inputs: &BTreeMap<String, PortValue>) -> Amounts {
        Amounts::memory(0)
    }
    fn run(
        &self,
        node: &NodeSpec,
        inputs: &BTreeMap<String, PortValue>,
        cancel: &Cancel,
    ) -> Result<Vec<Output>>;
}

/// 결과가 매번 달라지는 노드를 어떻게 할지. 한 번의 실행에만 쓰고 저장하지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// 이전 결과를 쓴다. 없으면 다시 묻는다.
    Reuse,
    /// 새로 만든다. 비용이 들 수 있다.
    Generate,
}

/// 사용자가 골라야 실행할 수 있는 노드.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Waiting {
    pub key: String,
    /// 같은 요청으로 가장 최근에 만든 결과.
    pub previous: Option<job::Cached>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    /// `awaiting_review`면 `waiting`에 답한 뒤 `job::requeue`하고 다시 실행한다. 취소와 앱 종료는
    /// 모두 `cancelled`다.
    pub state: JobState,
    pub waiting: Vec<Waiting>,
}

type Values = BTreeMap<String, PortValue>;

impl Graph {
    /// 작업 기록에 남길 노드의 이름, 종류, 버전.
    pub(crate) fn rows(&self) -> impl Iterator<Item = (&str, &str, u32)> {
        self.nodes
            .iter()
            .map(|n| (n.key.as_str(), n.kind.as_str(), n.version))
    }
}

/// 실행할 수 있는 그래프인지 본다.
pub fn check(graph: &Graph, nodes: &dyn Nodes) -> Result<()> {
    plan(graph, nodes).map(drop)
}

/// 실행 중인 그래프 작업을 끝까지 진행한다. 이미 성공한 노드는 저장된 결과를 쓴다. 노드 하나가
/// 끝날 때마다 `tick`을 부른다. 작업 상태는 부른 쪽이 `Outcome::state`로 기록한다.
pub fn run(
    context: Context<'_>,
    job_id: &str,
    graph: &Graph,
    nodes: &dyn Nodes,
    choices: &BTreeMap<String, Choice>,
    tick: &mut dyn FnMut(),
) -> Result<Outcome> {
    let planned = plan(graph, nodes)?;
    let rows = context.lib.read(|c| job::nodes(c, job_id))?;
    let mut board = Board {
        run: Run {
            context,
            job_id,
            nodes,
        },
        graph,
        choices,
        tick,
        left: vec![],
        active: BTreeSet::new(),
        made: BTreeMap::new(),
        dead: BTreeSet::new(),
        waiting: vec![],
        stopped: false,
    };
    for node in &planned {
        let key = node.spec.key.as_str();
        let row = rows.iter().find(|r| r.key == key).ok_or_else(|| {
            AppError::new(ErrorCode::Internal).with_detail(format!("노드 기록이 없습니다: {key}"))
        })?;
        if row.state == NodeState::Succeeded {
            board.made.insert(key, values(row.output.as_ref())?);
        } else {
            board.left.push((node, &row.id));
        }
    }

    let run = board.run;
    let mut queue = VecDeque::new();
    board.advance(&mut queue)?;
    context.scheduler.run(
        queue,
        |task: &Task<'_>| nodes.need(task.node.spec, &task.inputs),
        |task| {
            // 돈이 드는 노드는 저절로 다시 실행하지 않는다.
            let retry = !task.node.traits.nondeterministic;
            let ended = context.attempt(task.row_id, retry, |attempt| {
                run.one(task.node, &task.inputs, attempt)
            })?;
            Ok((task, ended))
        },
        |(task, ended), queue| board.finished(&task, ended, queue),
    )?;

    let state = if board.stopped {
        JobState::Cancelled
    } else if !board.waiting.is_empty() {
        JobState::AwaitingReview
    } else if !board.dead.is_empty() {
        JobState::Failed
    } else {
        JobState::Succeeded
    };
    Ok(Outcome {
        state,
        waiting: board.waiting,
    })
}

/// 바로 실행할 수 있는 노드.
struct Task<'a> {
    node: &'a Planned<'a>,
    row_id: &'a str,
    inputs: Values,
    cache_key: String,
}

/// 그래프가 어디까지 진행됐는지. 한 스레드만 고친다.
struct Board<'a> {
    run: Run<'a>,
    graph: &'a Graph,
    choices: &'a BTreeMap<String, Choice>,
    tick: &'a mut dyn FnMut(),
    /// 아직 시작하지 않은 노드와 그 기록 ID. 앞 노드가 항상 앞에 있다.
    left: Vec<(&'a Planned<'a>, &'a str)>,
    /// 대기열에 넣었거나 실행 중인 일의 캐시 키.
    active: BTreeSet<String>,
    made: BTreeMap<&'a str, Values>,
    /// 실패했거나 건너뛴 노드.
    dead: BTreeSet<&'a str>,
    waiting: Vec<Waiting>,
    stopped: bool,
}

impl<'a> Board<'a> {
    fn finished(
        &mut self,
        task: &Task<'a>,
        ended: Ended<Values>,
        queue: &mut VecDeque<Task<'a>>,
    ) -> Result<()> {
        let key = task.node.spec.key.as_str();
        self.active.remove(&task.cache_key);
        match ended {
            Ended::Done(outputs) => {
                self.made.insert(key, outputs);
            }
            Ended::Failed => {
                self.dead.insert(key);
            }
            Ended::Stopped => self.stopped = true,
        }
        if self.stopped {
            queue.clear();
            return Ok(());
        }
        (self.tick)();
        if self.halted() {
            self.left
                .extend(queue.drain(..).map(|t| (t.node, t.row_id)));
        }
        self.advance(queue)
    }

    /// 첫 실패에서 모두 멈추기로 했고, 실패한 노드가 있다.
    fn halted(&self) -> bool {
        self.graph.stop_on_first_failure && !self.dead.is_empty()
    }

    /// 시작하지 않은 노드를 차례로 보며 건너뛰거나, 저장된 결과로 끝내거나, 대기열에 넣는다.
    fn advance(&mut self, queue: &mut VecDeque<Task<'a>>) -> Result<()> {
        let lib = self.run.context.lib;
        for (node, row_id) in std::mem::take(&mut self.left) {
            let key = node.spec.key.as_str();
            if self.halted() || upstream(node.spec).any(|k| self.dead.contains(k)) {
                lib.write(|tx| job::skip(tx, row_id))?;
                self.dead.insert(key);
                (self.tick)();
                continue;
            }
            // 앞 노드가 실행 중이거나 사용자의 선택을 기다린다.
            let Some(inputs) = inputs(self.graph, node.spec, &self.made) else {
                self.left.push((node, row_id));
                continue;
            };
            let cache_key = cache_key(node.spec, &node.traits, &inputs);
            // 같은 일이 실행 중이면 끝난 뒤 그 결과를 쓴다.
            if !node.traits.nondeterministic && self.active.contains(&cache_key) {
                self.left.push((node, row_id));
                continue;
            }
            let previous = self.run.previous(&cache_key)?;
            let reuse = match (node.traits.nondeterministic, self.choices.get(key)) {
                (false, _) => previous,
                (true, Some(Choice::Generate)) => None,
                (true, Some(Choice::Reuse)) if previous.is_some() => previous,
                (true, _) => {
                    self.waiting.push(Waiting {
                        key: key.to_owned(),
                        previous,
                    });
                    continue;
                }
            };
            lib.write(|tx| {
                job::set_cache_key(tx, row_id, &cache_key)?;
                reuse
                    .iter()
                    .try_for_each(|from| job::reuse(tx, row_id, from))
            })?;
            if let Some(from) = reuse {
                self.made.insert(key, values(Some(&from.output))?);
                (self.tick)();
                continue;
            }
            self.active.insert(cache_key.clone());
            queue.push_back(Task {
                node,
                row_id,
                inputs,
                cache_key,
            });
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Run<'a> {
    context: Context<'a>,
    job_id: &'a str,
    nodes: &'a dyn Nodes,
}

impl Run<'_> {
    /// 노드를 실행한다. 결과 파일과 성공 기록은 한 트랜잭션으로 남긴다.
    fn one(&self, node: &Planned<'_>, inputs: &Values, attempt: &job::Attempt) -> Result<Values> {
        let made = self.nodes.run(node.spec, inputs, self.context.cancel)?;
        let declared: BTreeMap<_, _> = node.traits.outputs.iter().copied().collect();
        let ports: BTreeSet<_> = made.iter().map(|o| o.port).collect();
        if made.len() != declared.len() || !ports.iter().eq(declared.keys()) {
            return Err(AppError::new(ErrorCode::Internal)
                .with_detail(format!("노드가 약속과 다른 결과를 냈습니다: {ports:?}")));
        }
        // 다시 만들 수 없는 결과는 그사이 취소해도 저장한다. 이미 비용을 냈을 수 있다.
        let keep = Cancel::default();
        let cancel = if node.traits.nondeterministic {
            &keep
        } else {
            self.context.cancel
        };
        let sources: Vec<_> = made.iter().map(|o| Source::Bytes(&o.bytes)).collect();
        let formats: Vec<_> = made.iter().map(|o| o.format).collect();
        self.context
            .lib
            .stage(Some(self.job_id), &sources, cancel)?
            .commit(&formats, |tx, files| {
                let outputs: Values = made
                    .iter()
                    .zip(files)
                    .map(|(o, file)| {
                        let kind = declared[o.port];
                        let hash = file.hash.clone();
                        (o.port.to_owned(), PortValue { kind, hash })
                    })
                    .collect();
                let output = JobOutput::Node {
                    outputs: outputs.clone(),
                };
                job::succeed(tx, attempt, &output)?;
                Ok(outputs)
            })
    }

    /// 같은 일의 이전 결과. 파일이 없거나 손상되었으면 없는 것으로 본다.
    // ponytail: 확인하려고 파일을 끝까지 읽는다. 큰 영상을 다루면 크기만 보고 쓸 때 확인한다.
    fn previous(&self, cache_key: &str) -> Result<Option<job::Cached>> {
        let Some(found) = self.context.lib.read(|c| job::cached(c, cache_key))? else {
            return Ok(None);
        };
        let intact = values(Some(&found.output))?
            .values()
            .all(|v| self.context.lib.read_blob(&v.hash).is_ok());
        Ok(intact.then_some(found))
    }
}

fn values(output: Option<&JobOutput>) -> Result<Values> {
    match output {
        Some(JobOutput::Node { outputs }) => Ok(outputs.clone()),
        _ => Err(AppError::new(ErrorCode::Internal).with_detail("노드 결과를 읽을 수 없습니다")),
    }
}

/// 노드에 넣을 값. 아직 끝나지 않은 앞 노드가 있으면 `None`이다.
fn inputs(graph: &Graph, node: &NodeSpec, made: &BTreeMap<&str, Values>) -> Option<Values> {
    node.inputs
        .iter()
        .map(|(port, from)| {
            let value = match from.split_once('.') {
                Some((key, out)) => made.get(key)?.get(out)?,
                None => graph.inputs.get(from)?,
            };
            Some((port.clone(), value.clone()))
        })
        .collect()
}

/// 같은 일이면 같은 키가 나온다. 노드의 이름은 결과와 상관없어 넣지 않는다.
fn cache_key(node: &NodeSpec, traits: &Traits, inputs: &Values) -> String {
    let mut params = traits.params.clone();
    // 다른 크레이트가 serde_json의 키 순서 유지 기능을 켜도 키가 달라지지 않게 한다.
    params.sort_all_objects();
    let mut hasher = blake3::Hasher::new();
    let mut put = |text: &str| {
        hasher.update(&(text.len() as u64).to_le_bytes());
        hasher.update(text.as_bytes());
    };
    put("node-cache/1");
    put(&node.kind);
    put(&node.version.to_string());
    put(&params.to_string());
    put(&inputs.len().to_string());
    for (port, value) in inputs {
        put(port);
        put(&value.hash);
    }
    let (tool, version) = traits.tool.as_ref().map(|(t, v)| (t, v)).unzip();
    for part in [
        traits.preset_revision_id.as_ref(),
        tool,
        version,
        traits.model_hash.as_ref(),
    ] {
        // 값이 없는 것과 빈 값을 구분한다.
        put(if part.is_some() { "1" } else { "0" });
        put(part.map_or("", String::as_str));
    }
    hasher.finalize().to_hex().to_string()
}

/// 검사를 통과한 노드.
struct Planned<'a> {
    spec: &'a NodeSpec,
    traits: Traits,
}

fn invalid(detail: String) -> AppError {
    AppError::new(ErrorCode::InvalidInput).with_detail(detail)
}

/// 그래프를 검사하고 실행할 순서로 늘어놓는다. 아무 노드도 실행하지 않는다.
fn plan<'a>(graph: &'a Graph, nodes: &dyn Nodes) -> Result<Vec<Planned<'a>>> {
    if graph.schema_version != 1 {
        return Err(invalid(format!(
            "그래프 형식 {}은 읽을 수 없습니다",
            graph.schema_version
        )));
    }
    if graph.nodes.is_empty() {
        return Err(invalid("노드가 없습니다".into()));
    }
    if let Some(name) = graph.inputs.keys().find(|k| !k.starts_with('$')) {
        return Err(invalid(format!(
            "입력 이름은 $로 시작해야 합니다: '{name}'"
        )));
    }
    let mut known: BTreeMap<&str, Planned<'a>> = BTreeMap::new();
    for spec in &graph.nodes {
        if spec.key.is_empty() || spec.key.starts_with('$') || spec.key.contains('.') {
            return Err(invalid(format!(
                "노드 이름으로 쓸 수 없습니다: '{}'",
                spec.key
            )));
        }
        let traits = nodes.describe(spec)?;
        if known.insert(&spec.key, Planned { spec, traits }).is_some() {
            return Err(invalid(format!("노드 이름이 겹칩니다: '{}'", spec.key)));
        }
    }
    for node in known.values() {
        check_inputs(graph, node, &known)?;
    }

    // ponytail: 노드 수의 제곱만큼 걸린다. 수천 개짜리 그래프가 생기면 petgraph로 바꾼다.
    let mut left: Vec<&NodeSpec> = graph.nodes.iter().collect();
    let mut order: Vec<Planned<'a>> = vec![];
    while !left.is_empty() {
        let ready = |n: &&NodeSpec| upstream(n).all(|key| !known.contains_key(key));
        let Some(i) = left.iter().position(ready) else {
            let keys: Vec<_> = left.iter().map(|n| n.key.as_str()).collect();
            return Err(invalid(format!(
                "서로 맞물려 시작할 수 없는 노드가 있습니다: {}",
                keys.join(", ")
            )));
        };
        order.extend(known.remove(left.remove(i).key.as_str()));
    }
    Ok(order)
}

/// 이 노드가 기다려야 하는 노드.
fn upstream(node: &NodeSpec) -> impl Iterator<Item = &str> {
    node.inputs
        .values()
        .filter_map(|from| Some(from.split_once('.')?.0))
}

fn check_inputs(
    graph: &Graph,
    node: &Planned<'_>,
    known: &BTreeMap<&str, Planned<'_>>,
) -> Result<()> {
    let key = &node.spec.key;
    for (port, from) in &node.spec.inputs {
        let Some(want) = node.traits.inputs.iter().find(|p| p.name == port) else {
            return Err(invalid(format!("{key}.{port}: 없는 입력입니다")));
        };
        let found = match from.split_once('.') {
            Some((from, out)) => known
                .get(from)
                .and_then(|n| n.traits.outputs.iter().find(|(name, _)| *name == out))
                .map(|(_, kind)| *kind),
            None => graph.inputs.get(from).map(|v| v.kind),
        };
        let found =
            found.ok_or_else(|| invalid(format!("{key}.{port}: '{from}'을 찾을 수 없습니다")))?;
        if found != want.kind {
            return Err(invalid(format!(
                "{key}.{port}: {} 자리에 {}을 이을 수 없습니다",
                want.kind.as_str(),
                found.as_str()
            )));
        }
    }
    let missing =
        |p: &&InputPort| p.required && !node.spec.inputs.keys().any(|port| port == p.name);
    match node.traits.inputs.iter().find(missing) {
        Some(p) => Err(invalid(format!("{key}.{}: 입력이 필요합니다", p.name))),
        None => Ok(()),
    }
}

/// 레시피에 쓰는 이미지 처리. 입력과 출력은 모두 `image` 하나다.
pub struct PixelNodes<'a>(pub &'a Library);

impl Nodes for PixelNodes<'_> {
    fn describe(&self, node: &NodeSpec) -> Result<Traits> {
        let op = op(node)?;
        Ok(Traits {
            params: serde_json::to_value(op)?["params"].take(),
            inputs: vec![InputPort {
                name: "image",
                kind: PortType::Image,
                required: true,
            }],
            outputs: vec![("image", PortType::Image)],
            ..Default::default()
        })
    }

    fn need(&self, node: &NodeSpec, inputs: &Values) -> Amounts {
        let hash = inputs.get("image").map_or("", |v| v.hash.as_str());
        pipeline::need(self.0, hash, &op(node).ok())
    }

    fn run(&self, node: &NodeSpec, inputs: &Values, _: &Cancel) -> Result<Vec<Output>> {
        let op = op(node)?;
        let mut palettes = HashMap::new();
        if let Op::PaletteMap(p) = &op {
            let id = &p.palette_revision_id;
            palettes.insert(id.clone(), pipeline::load_palette(self.0, id)?);
        }
        let bytes = self.0.read_blob(&inputs["image"].hash)?;
        let image = decode(&bytes, &Limits::default())?.image;
        Ok(vec![Output {
            port: "image",
            format: "png",
            bytes: encode_png(&run_op(&op, &image, &palettes)?)?,
        }])
    }
}

fn op(node: &NodeSpec) -> Result<Op> {
    if node.version != 1 {
        return Err(invalid(format!(
            "{}: 버전 {}을 실행할 수 없습니다",
            node.key, node.version
        )));
    }
    let json = serde_json::json!({ "type": node.kind, "params": node.params });
    serde_json::from_value(json).map_err(|e| invalid(format!("{}: {e}", node.key)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{scheduler::Scheduler, testing::Env};
    use NodeState::{Cancelled, Failed, Pending, Skipped, Succeeded};
    use serde_json::json;
    use std::{
        collections::HashSet,
        sync::{Condvar, Mutex, atomic::AtomicBool},
        time::Duration,
    };
    use studio_core::{Recipe, SourceOrigin, StylePreset};
    use studio_storage::revision;

    /// 시험용 노드.
    /// `src`: 그림을 만든다. `mask`: 마스크를 만든다. `edit`: 그림을 고친다(`mask`는 선택).
    /// `ai`: 부를 때마다 다른 그림을 만든다.
    #[derive(Default)]
    struct Mock {
        calls: Mutex<Vec<String>>,
        /// 노드 이름 → 실행하면 일어날 일.
        trouble: BTreeMap<&'static str, Trouble>,
        preset: Option<String>,
        tool: Option<(String, String)>,
        model: Option<String>,
        met: Mutex<u32>,
        arrived: Condvar,
    }

    #[derive(Clone, Copy)]
    enum Trouble {
        Fails,
        Panics,
        /// 실행 중에 사용자가 취소한다.
        Cancelled,
        NoOutput,
        /// 결과를 받은 순간에 사용자가 취소한다.
        LateCancel,
        /// 다른 `Meets` 노드가 함께 실행되기를 기다린다.
        Meets,
    }

    impl Mock {
        fn trouble(list: &[(&'static str, Trouble)]) -> Self {
            Self {
                trouble: list.iter().copied().collect(),
                ..Default::default()
            }
        }
        /// 지난번 확인한 뒤로 실행한 노드.
        fn calls(&self) -> Vec<String> {
            std::mem::take(&mut *self.calls.lock().unwrap())
        }
    }

    impl Nodes for Mock {
        fn describe(&self, node: &NodeSpec) -> Result<Traits> {
            let port = |name, kind, required| InputPort {
                name,
                kind,
                required,
            };
            let image = || port("image", PortType::Image, true);
            let (inputs, output) = match node.kind.as_str() {
                "src" => (vec![], PortType::Image),
                "mask" => (vec![], PortType::Mask),
                "ai" => (vec![image()], PortType::Image),
                "edit" => (
                    vec![image(), port("mask", PortType::Mask, false)],
                    PortType::Image,
                ),
                other => return Err(invalid(format!("모르는 노드: {other}"))),
            };
            Ok(Traits {
                params: node.params.clone(),
                inputs,
                outputs: vec![("out", output)],
                nondeterministic: node.kind == "ai",
                preset_revision_id: self.preset.clone(),
                tool: self.tool.clone(),
                model_hash: self.model.clone(),
            })
        }

        fn run(
            &self,
            node: &NodeSpec,
            inputs: &BTreeMap<String, PortValue>,
            cancel: &Cancel,
        ) -> Result<Vec<Output>> {
            self.calls.lock().unwrap().push(node.key.clone());
            match self.trouble.get(node.key.as_str()) {
                Some(Trouble::Fails) => return Err(invalid("시험용 실패".into())),
                Some(Trouble::Panics) => panic!("시험용 panic"),
                Some(Trouble::NoOutput) => return Ok(vec![]),
                Some(Trouble::Cancelled) => {
                    cancel.cancel();
                    cancel.check()?;
                }
                Some(Trouble::LateCancel) => cancel.cancel(),
                Some(Trouble::Meets) => {
                    let mut met = self.met.lock().unwrap();
                    *met += 1;
                    self.arrived.notify_all();
                    let wait = Duration::from_secs(10);
                    let (_met, late) = self
                        .arrived
                        .wait_timeout_while(met, wait, |met| *met < 2)
                        .unwrap();
                    assert!(!late.timed_out(), "함께 실행되지 않았다");
                }
                None => {}
            }
            let mut text = format!("{} {} {:?}", node.kind, node.params, inputs);
            if node.kind == "ai" {
                text += &studio_core::new_id();
            }
            Ok(vec![Output {
                port: "out",
                format: "png",
                bytes: text.into_bytes(),
            }])
        }
    }

    fn node(key: &str, kind: &str, inputs: &[(&str, &str)]) -> NodeSpec {
        NodeSpec {
            key: key.into(),
            kind: kind.into(),
            version: 1,
            params: json!({}),
            inputs: inputs
                .iter()
                .map(|(port, from)| ((*port).into(), (*from).into()))
                .collect(),
        }
    }

    fn graph(nodes: Vec<NodeSpec>) -> Graph {
        Graph {
            schema_version: 1,
            inputs: BTreeMap::new(),
            nodes,
            stop_on_first_failure: false,
        }
    }

    /// 거부한 이유.
    fn refused(g: &Graph) -> String {
        let e = plan(g, &Mock::default()).err().expect("거부해야 한다");
        assert_eq!(e.code, ErrorCode::InvalidInput);
        e.detail.unwrap()
    }

    #[test]
    fn nodes_run_after_what_they_need_whatever_the_order_in_the_file() {
        let g = graph(vec![
            node("c", "edit", &[("image", "b.out"), ("mask", "m.out")]),
            node("b", "edit", &[("image", "a.out")]),
            node("m", "mask", &[]),
            node("a", "src", &[]),
        ]);
        let order: Vec<_> = plan(&g, &Mock::default())
            .unwrap()
            .iter()
            .map(|p| p.spec.key.as_str())
            .collect();
        assert_eq!(order, ["m", "a", "b", "c"]);
    }

    #[test]
    fn tc_m17_01_cycles_are_refused() {
        let two = graph(vec![
            node("a", "src", &[]),
            node("b", "edit", &[("image", "c.out")]),
            node("c", "edit", &[("image", "b.out")]),
        ]);
        let why = refused(&two);
        assert!(why.contains("맞물려") && why.contains("b, c"), "{why}");
        let own = graph(vec![node("a", "edit", &[("image", "a.out")])]);
        assert!(refused(&own).contains("맞물려"));
    }

    #[test]
    fn tc_m17_01_different_port_types_are_refused() {
        let why = refused(&graph(vec![
            node("m", "mask", &[]),
            node("b", "edit", &[("image", "m.out")]),
        ]));
        assert!(why.contains("b.image") && why.contains("mask"), "{why}");

        let mut g = graph(vec![node("b", "edit", &[("image", "$photo")])]);
        let value = |kind| PortValue {
            kind,
            hash: "0".repeat(64),
        };
        g.inputs.insert("$photo".into(), value(PortType::Video));
        assert!(refused(&g).contains("video"));
        g.inputs.insert("$photo".into(), value(PortType::Image));
        assert!(plan(&g, &Mock::default()).is_ok());
    }

    #[test]
    fn tc_m17_01_missing_required_input_is_refused() {
        let why = refused(&graph(vec![node("b", "edit", &[])]));
        assert!(why.contains("b.image"), "{why}");
    }

    #[test]
    fn tc_m17_01_other_mistakes_are_refused() {
        let src = || node("a", "src", &[]);
        let edit = |inputs: &[(&str, &str)]| node("b", "edit", inputs);
        for (nodes, reason) in [
            (vec![], "노드가 없습니다"),
            (vec![src(), src()], "겹칩니다"),
            (vec![node("", "src", &[])], "이름"),
            (vec![node("a.b", "src", &[])], "이름"),
            (vec![node("$a", "src", &[])], "이름"),
            (vec![node("a", "nope", &[])], "모르는 노드"),
            (vec![src(), edit(&[("image", "x.out")])], "x.out"),
            (vec![src(), edit(&[("image", "a.zzz")])], "a.zzz"),
            (vec![src(), edit(&[("image", "a")])], "'a'"),
            (vec![src(), edit(&[("image", "$no")])], "$no"),
            (
                vec![src(), edit(&[("image", "a.out"), ("extra", "a.out")])],
                "b.extra",
            ),
        ] {
            let why = refused(&graph(nodes));
            assert!(why.contains(reason), "{reason}: {why}");
        }
        let mut newer = graph(vec![src()]);
        newer.schema_version = 2;
        assert!(refused(&newer).contains("형식 2"));
        let mut g = graph(vec![src()]);
        let value = PortValue {
            kind: PortType::Image,
            hash: "0".repeat(64),
        };
        g.inputs.insert("a".into(), value);
        assert!(refused(&g).contains("'a'"));
    }

    fn with(mut n: NodeSpec, params: Value) -> NodeSpec {
        n.params = params;
        n
    }

    fn start(env: &Env, g: &Graph, nodes: &dyn Nodes) -> String {
        check(g, nodes).unwrap();
        let json = serde_json::to_string(g).unwrap();
        env.lib
            .write(|tx| job::create_graph(tx, &env.project, &json, g.rows()))
            .unwrap()
    }

    /// 순서를 확인할 수 있도록 한 번에 하나씩 실행한다.
    fn go(env: &Env, id: &str, nodes: &dyn Nodes, choices: &[(&str, Choice)]) -> Outcome {
        go_with(env, id, nodes, choices, 1)
    }

    fn go_with(
        env: &Env,
        id: &str,
        nodes: &dyn Nodes,
        choices: &[(&str, Choice)],
        threads: u32,
    ) -> Outcome {
        let choices = choices.iter().map(|(k, c)| ((*k).into(), *c)).collect();
        assert!(env.lib.write(|tx| job::claim(tx, id)).unwrap());
        let json = env.lib.read(|c| job::graph(c, id)).unwrap();
        let g = serde_json::from_str(&json).unwrap();
        let limits = Amounts {
            threads,
            ..Amounts::limits()
        };
        let scheduler = Scheduler::new(limits);
        let context = Context {
            lib: &env.lib,
            scheduler: &scheduler,
            cancel: &Cancel::default(),
            closing: &AtomicBool::new(false),
        };
        let mut ticks = 0;
        let done = run(context, id, &g, nodes, &choices, &mut || ticks += 1).unwrap();
        env.lib.write(|tx| job::finish(tx, id, done.state)).unwrap();
        assert!(ticks <= g.nodes.len());
        done
    }

    fn again(env: &Env, id: &str, nodes: &Mock, choices: &[(&str, Choice)]) -> Outcome {
        env.lib.write(|tx| job::requeue(tx, id)).unwrap();
        go(env, id, nodes, choices)
    }

    fn find(env: &Env, id: &str, key: &str) -> job::Node {
        env.lib
            .read(|c| job::nodes(c, id))
            .unwrap()
            .into_iter()
            .find(|n| n.key == key)
            .unwrap()
    }

    fn states(env: &Env, id: &str) -> Vec<(String, NodeState)> {
        let nodes = env.lib.read(|c| job::nodes(c, id)).unwrap();
        nodes.into_iter().map(|n| (n.key, n.state)).collect()
    }

    fn expect(list: &[(&str, NodeState)]) -> Vec<(String, NodeState)> {
        list.iter().map(|(k, s)| ((*k).into(), *s)).collect()
    }

    fn output(n: &job::Node) -> String {
        match &n.output {
            Some(JobOutput::Node { outputs }) => outputs["out"].hash.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn chain() -> Graph {
        graph(vec![
            node("a", "src", &[]),
            node("b", "edit", &[("image", "a.out")]),
        ])
    }

    #[test]
    fn tc_m17_02_same_work_is_skipped_and_marked_as_reused() {
        let env = Env::new();
        let nodes = Mock::default();
        let first = start(&env, &chain(), &nodes);
        assert_eq!(go(&env, &first, &nodes, &[]).state, JobState::Succeeded);
        assert_eq!(nodes.calls(), ["a", "b"]);
        assert_eq!(find(&env, &first, "b").reused_from, None);

        // 노드 이름은 결과와 상관없다.
        let mut g = chain();
        g.nodes[1].key = "다른 이름".into();
        for _ in 0..2 {
            let id = start(&env, &g, &nodes);
            assert_eq!(go(&env, &id, &nodes, &[]).state, JobState::Succeeded);
            assert!(nodes.calls().is_empty());
            let (made, reused) = (find(&env, &first, "b"), find(&env, &id, "다른 이름"));
            assert_eq!(reused.state, Succeeded);
            assert_eq!(reused.reused_from, Some(made.id.clone()));
            assert_eq!(reused.attempts, 0, "실행하지 않았다");
            assert_eq!(output(&reused), output(&made));
        }
    }

    #[test]
    fn tc_m17_02_any_single_change_runs_the_node_again() {
        let env = Env::new();
        let tool = |v: &str| Some(("aseprite".to_owned(), v.to_owned()));
        let base = || Mock {
            preset: Some("p1".into()),
            tool: tool("1.3"),
            model: Some("m1".into()),
            ..Default::default()
        };
        let id = start(&env, &chain(), &base());
        go(&env, &id, &base(), &[]);
        let ran = |g: &Graph, nodes: Mock| {
            let id = start(&env, g, &nodes);
            assert_eq!(go(&env, &id, &nodes, &[]).state, JobState::Succeeded);
            nodes.calls()
        };
        assert!(ran(&chain(), base()).is_empty());

        let mut g = chain();
        g.nodes[1].params = json!({ "size": 2 });
        assert_eq!(ran(&g, base()), ["b"], "파라미터");
        let mut g = chain();
        g.nodes[1].version = 2;
        assert_eq!(ran(&g, base()), ["b"], "노드 버전");
        let mut g = chain();
        g.nodes[0].params = json!({ "seed": 7 });
        assert_eq!(ran(&g, base()), ["a", "b"], "입력");
        let mut g = chain();
        g.nodes[1].kind = "ai".into();
        let nodes = base();
        let id = start(&env, &g, &nodes);
        go(&env, &id, &nodes, &[("b", Choice::Generate)]);
        assert_eq!(nodes.calls(), ["b"], "노드 종류");
        let mut nodes = base();
        nodes.tool = tool("1.4");
        assert_eq!(ran(&chain(), nodes), ["a", "b"], "도구");
        let mut nodes = base();
        nodes.preset = Some("p2".into());
        assert_eq!(ran(&chain(), nodes), ["a", "b"], "프리셋");
        let mut nodes = base();
        nodes.model = Some("m2".into());
        assert_eq!(ran(&chain(), nodes), ["a", "b"], "모델");
        assert!(ran(&chain(), base()).is_empty());
    }

    #[test]
    fn cache_keys_do_not_collide_or_depend_on_field_order() {
        let mut keys = HashSet::new();
        let mut add = |kind: &str, params: Value, inputs: &[(&str, &str)], traits: Traits| {
            let traits = Traits { params, ..traits };
            let inputs = inputs
                .iter()
                .map(|(port, hash)| {
                    let kind = PortType::Image;
                    let hash = (*hash).to_owned();
                    ((*port).to_owned(), PortValue { kind, hash })
                })
                .collect();
            let key = cache_key(&node("n", kind, &[]), &traits, &inputs);
            assert_eq!(key.len(), 64);
            keys.insert(key)
        };
        let none = Traits::default;
        let some = |s: &str| Some(s.to_owned());
        assert!(add(
            "ab",
            json!({"a": 1, "b": {"c": 2, "d": 3}}),
            &[],
            none()
        ));
        let other_order = serde_json::from_str(r#"{"b": {"d": 3, "c": 2}, "a": 1}"#).unwrap();
        assert!(!add("ab", other_order, &[], none()));
        // 이어 붙이면 같은 글자가 되는 것끼리도 달라야 한다.
        assert!(add("n", json!({}), &[("ab", "c")], none()));
        assert!(add("n", json!({}), &[("a", "bc")], none()));
        assert!(add("n", json!({}), &[("a", "b"), ("c", "d")], none()));
        assert!(add("n", json!({}), &[], none()));
        let preset_revision_id = some("x");
        assert!(add(
            "n",
            json!({}),
            &[],
            Traits {
                preset_revision_id,
                ..none()
            }
        ));
        let model_hash = some("x");
        assert!(add(
            "n",
            json!({}),
            &[],
            Traits {
                model_hash,
                ..none()
            }
        ));
        for (kind, version) in [("ab", "c"), ("a", "bc")] {
            let tool = Some((kind.to_owned(), version.to_owned()));
            assert!(add("n", json!({}), &[], Traits { tool, ..none() }));
        }
    }

    #[test]
    fn a_damaged_result_is_made_again() {
        let env = Env::new();
        let nodes = Mock::default();
        let id = start(&env, &chain(), &nodes);
        go(&env, &id, &nodes, &[]);
        nodes.calls();
        let hash = output(&find(&env, &id, "b"));
        env.damage(&hash);
        let id = start(&env, &chain(), &nodes);
        assert_eq!(go(&env, &id, &nodes, &[]).state, JobState::Succeeded);
        assert_eq!(nodes.calls(), ["b"]);
        assert!(env.lib.read_blob(&hash).is_ok());
    }

    fn with_ai() -> Graph {
        graph(vec![
            node("a", "src", &[]),
            node("ai", "ai", &[("image", "a.out")]),
            node("after", "edit", &[("image", "ai.out")]),
            node("other", "edit", &[("image", "a.out")]),
        ])
    }

    #[test]
    fn tc_m17_03_ai_never_runs_without_a_choice() {
        let env = Env::new();
        let nodes = Mock::default();
        let id = start(&env, &with_ai(), &nodes);
        let ai = |previous| Waiting {
            key: "ai".into(),
            previous,
        };
        for choices in [&[] as &[_], &[("ai", Choice::Reuse)]] {
            let asked = Outcome {
                state: JobState::AwaitingReview,
                waiting: vec![ai(None)],
            };
            let got = if choices.is_empty() {
                go(&env, &id, &nodes, choices)
            } else {
                again(&env, &id, &nodes, choices)
            };
            assert_eq!(got, asked);
            assert!(!nodes.calls().contains(&"ai".to_owned()));
        }
        let waiting = expect(&[
            ("a", Succeeded),
            ("ai", Pending),
            ("after", Pending),
            ("other", Succeeded),
        ]);
        assert_eq!(states(&env, &id), waiting, "상관없는 가지는 끝까지 간다");
        assert_eq!(
            env.lib.read(|c| job::get(c, &id)).unwrap().finished_at,
            None,
            "아직 끝나지 않았다"
        );

        let done = again(&env, &id, &nodes, &[("ai", Choice::Generate)]);
        assert_eq!(done.state, JobState::Succeeded);
        assert_eq!(nodes.calls(), ["ai", "after"]);
        assert_eq!(find(&env, &id, "ai").reused_from, None);
    }

    #[test]
    fn tc_m17_03_ai_result_says_whether_it_was_reused() {
        let env = Env::new();
        let nodes = Mock::default();
        let make = [("ai", Choice::Generate)];
        let first = start(&env, &with_ai(), &nodes);
        go(&env, &first, &nodes, &make);
        nodes.calls();
        let made = find(&env, &first, "ai");

        let id = start(&env, &with_ai(), &nodes);
        let asked = go(&env, &id, &nodes, &[]);
        assert!(nodes.calls().is_empty(), "이전 결과가 있어도 묻는다");
        let previous = asked.waiting[0].previous.as_ref().unwrap();
        assert_eq!(previous.node_id, made.id);
        let done = again(&env, &id, &nodes, &[("ai", Choice::Reuse)]);
        assert_eq!(done.state, JobState::Succeeded);
        assert!(nodes.calls().is_empty());
        let reused = find(&env, &id, "ai");
        assert_eq!(reused.reused_from, Some(made.id.clone()));
        assert_eq!(output(&reused), output(&made));

        let id = start(&env, &with_ai(), &nodes);
        go(&env, &id, &nodes, &make);
        assert_eq!(nodes.calls(), ["ai", "after"]);
        let fresh = find(&env, &id, "ai");
        assert_eq!(fresh.reused_from, None);
        assert_ne!(output(&fresh), output(&made));
        // 다음에는 가장 최근에 만든 결과를 보여 준다.
        let id = start(&env, &with_ai(), &nodes);
        let asked = go(&env, &id, &nodes, &[]);
        assert_eq!(
            asked.waiting[0].previous.as_ref().unwrap().node_id,
            fresh.id
        );
    }

    #[test]
    fn tc_m17_03_failed_ai_is_not_called_again_by_a_retry() {
        let env = Env::new();
        let nodes = Mock::trouble(&[("ai", Trouble::Fails)]);
        let id = start(&env, &with_ai(), &nodes);
        let failed = go(&env, &id, &nodes, &[("ai", Choice::Generate)]);
        assert_eq!(failed.state, JobState::Failed);
        nodes.calls();
        assert_eq!(
            again(&env, &id, &nodes, &[]).state,
            JobState::AwaitingReview
        );
        assert!(nodes.calls().is_empty());
    }

    #[test]
    fn a_paid_result_is_kept_even_if_the_user_cancels_as_it_arrives() {
        let env = Env::new();
        let nodes = Mock::trouble(&[("ai", Trouble::LateCancel)]);
        let id = start(&env, &with_ai(), &nodes);
        let done = go(&env, &id, &nodes, &[("ai", Choice::Generate)]);
        assert_eq!(done.state, JobState::Cancelled);
        assert_eq!(find(&env, &id, "ai").state, Succeeded);
        assert_eq!(find(&env, &id, "after").state, Cancelled);
        nodes.calls();
        assert_eq!(again(&env, &id, &nodes, &[]).state, JobState::Succeeded);
        assert!(!nodes.calls().contains(&"ai".to_owned()));
    }

    /// a → b → c → f, a → d → e → f
    fn branches() -> Graph {
        graph(vec![
            node("a", "src", &[]),
            node("b", "edit", &[("image", "a.out")]),
            with(node("c", "edit", &[("image", "b.out")]), json!({ "c": 1 })),
            with(node("d", "edit", &[("image", "a.out")]), json!({ "d": 1 })),
            with(node("e", "edit", &[("image", "d.out")]), json!({ "e": 1 })),
            node("m", "mask", &[]),
            node("f", "edit", &[("image", "c.out"), ("mask", "m.out")]),
        ])
    }

    #[test]
    fn tc_m17_04_failure_skips_only_what_follows_it() {
        let env = Env::new();
        let nodes = Mock::trouble(&[("b", Trouble::Fails)]);
        let id = start(&env, &branches(), &nodes);
        assert_eq!(go(&env, &id, &nodes, &[]).state, JobState::Failed);
        let after = |b, cf| {
            expect(&[
                ("a", Succeeded),
                ("b", b),
                ("c", cf),
                ("d", Succeeded),
                ("e", Succeeded),
                ("m", Succeeded),
                ("f", cf),
            ])
        };
        assert_eq!(states(&env, &id), after(Failed, Skipped));
        let error = find(&env, &id, "b").error.unwrap();
        assert_eq!(error.detail.as_deref(), Some("시험용 실패"));

        // 고친 뒤 다시 실행하면 못 한 것만 한다.
        let fixed = Mock::default();
        assert_eq!(again(&env, &id, &fixed, &[]).state, JobState::Succeeded);
        assert_eq!(fixed.calls(), ["b", "c", "f"]);
        assert_eq!(states(&env, &id), after(Succeeded, Succeeded));
        assert_eq!(find(&env, &id, "b").attempts, 2);
    }

    #[test]
    fn tc_m17_04_can_stop_everything_at_the_first_failure() {
        let env = Env::new();
        let nodes = Mock::trouble(&[("b", Trouble::Fails)]);
        let mut g = branches();
        g.stop_on_first_failure = true;
        let id = start(&env, &g, &nodes);
        assert_eq!(go(&env, &id, &nodes, &[]).state, JobState::Failed);
        assert_eq!(nodes.calls(), ["a", "m", "b"]);
        let states: Vec<_> = states(&env, &id).into_iter().map(|(_, s)| s).collect();
        assert_eq!(
            states,
            [
                Succeeded, Failed, Skipped, Skipped, Skipped, Succeeded, Skipped
            ]
        );
    }

    #[test]
    fn unrelated_branches_run_at_the_same_time() {
        let env = Env::new();
        // 둘이 함께 실행되어야만 서로를 만나 끝난다.
        let nodes = Mock::trouble(&[("b", Trouble::Meets), ("d", Trouble::Meets)]);
        let id = start(&env, &branches(), &nodes);
        let done = go_with(&env, &id, &nodes, &[], 2);
        assert_eq!(done.state, JobState::Succeeded);
    }

    #[test]
    fn the_same_work_in_one_graph_runs_once() {
        let env = Env::new();
        let nodes = Mock::default();
        let mut g = chain();
        g.nodes.push(node("same", "edit", &[("image", "a.out")]));
        let id = start(&env, &g, &nodes);
        assert_eq!(
            go_with(&env, &id, &nodes, &[], 2).state,
            JobState::Succeeded
        );
        assert_eq!(nodes.calls(), ["a", "b"]);
        let made = find(&env, &id, "b").id;
        assert_eq!(find(&env, &id, "same").reused_from, Some(made));
    }

    #[test]
    fn every_way_a_node_can_end_is_recorded() {
        for (trouble, job, b, c) in [
            (None, JobState::Succeeded, Succeeded, Succeeded),
            (Some(Trouble::Fails), JobState::Failed, Failed, Skipped),
            (Some(Trouble::Panics), JobState::Failed, Failed, Skipped),
            (Some(Trouble::NoOutput), JobState::Failed, Failed, Skipped),
            (
                Some(Trouble::Cancelled),
                JobState::Cancelled,
                Cancelled,
                Cancelled,
            ),
        ] {
            let env = Env::new();
            let trouble: Vec<_> = trouble.map(|t| ("b", t)).into_iter().collect();
            let nodes = Mock::trouble(&trouble);
            let mut g = chain();
            g.nodes.push(node("c", "edit", &[("image", "b.out")]));
            let id = start(&env, &g, &nodes);
            assert_eq!(go(&env, &id, &nodes, &[]).state, job);
            assert_eq!(
                states(&env, &id),
                expect(&[("a", Succeeded), ("b", b), ("c", c)])
            );
            assert_eq!(env.lib.read(|c| job::get(c, &id)).unwrap().state, job);
            assert_eq!(env.count("import_journal"), 0, "임시 파일을 남기지 않는다");
        }
    }

    #[test]
    fn work_continues_after_the_app_was_closed_in_the_middle() {
        let env = Env::new();
        let nodes = Mock::default();
        let id = start(&env, &chain(), &nodes);
        env.lib
            .write(|tx| {
                job::claim(tx, &id)?;
                job::begin(tx, &job::nodes(tx, &id)?[0].id)
            })
            .unwrap();
        env.lib.write(|tx| job::recover(tx)).unwrap();
        let claimed = env.lib.write(|tx| job::claim(tx, &id)).unwrap();
        assert!(!claimed, "저절로 이어 하지 않는다");
        assert_eq!(again(&env, &id, &nodes, &[]).state, JobState::Succeeded);
        assert_eq!(find(&env, &id, "a").attempts, 2);
    }

    #[test]
    fn phase_one_recipe_runs_as_a_graph_with_the_same_result() {
        let env = Env::new();
        let palette = env.import(
            "색.hex",
            b"000000\nc81e28\nf0f0e6",
            Env::source(SourceOrigin::SelfMade),
        );
        let spec = StylePreset {
            palette_revision_id: Some(palette.1),
            ..Default::default()
        };
        let (_, original) = env.import(
            "원화.png",
            &Env::picture(3),
            Env::source(SourceOrigin::SelfMade),
        );
        let recipe = Recipe::from_preset("p", &spec);
        let hash = env.lib.read(|c| revision::get(c, &original)).unwrap().hash;
        let input = PortValue {
            kind: PortType::Image,
            hash,
        };
        // 레시피의 노드 JSON을 그대로 쓴다.
        let g: Graph = serde_json::from_value(json!({
            "schema_version": 1,
            "inputs": { "$input": input },
            "nodes": recipe.nodes,
        }))
        .unwrap();
        let nodes = PixelNodes(&env.lib);
        let id = start(&env, &g, &nodes);
        let done = go(&env, &id, &nodes, &[]);
        assert_eq!(done.state, JobState::Succeeded);

        let recipe = Recipe {
            preset_revision_id: None,
            ..recipe
        };
        let want = pipeline::preview(&env.lib, &original, &recipe, &Cancel::default()).unwrap();
        let last = find(&env, &id, &g.nodes.last().unwrap().key);
        let made = values(last.output.as_ref()).unwrap()["image"].hash.clone();
        assert_eq!(
            env.lib.read_blob(&made).unwrap(),
            encode_png(&want.image).unwrap()
        );

        let mut wrong = g.clone();
        wrong.nodes[0].version = 2;
        assert!(plan(&wrong, &nodes).is_err(), "모르는 버전");
        let mut wrong = g.clone();
        wrong.nodes[0].params = json!({ "threshold": 1 });
        assert!(plan(&wrong, &nodes).is_err(), "빠진 파라미터");
        let mut wrong = g;
        wrong.nodes[0].kind = "nope".into();
        assert!(plan(&wrong, &nodes).is_err(), "모르는 종류");
    }
}
