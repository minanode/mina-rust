use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt::Debug,
    io::Write,
    ops::ControlFlow,
    sync::Arc,
};

use itertools::Itertools;
use serde::{Deserialize, Serialize};
use sha2::{
    digest::{generic_array::GenericArray, typenum::U32},
    Digest, Sha256,
};
use ControlFlow::{Break, Continue};

use super::shared_values::SharedValues;

use super::scan_state::transaction_snark::{LedgerProof, TransactionWithWitness};

/// Sequence number for jobs in the scan state that corresponds to the order in
/// which they were added
#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub struct SequenceNumber(u64);

impl Debug for SequenceNumber {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_fmt(format_args!("{}", self.0))
    }
}

impl SequenceNumber {
    pub(super) fn new(number: u64) -> Self {
        Self(number)
    }

    fn zero() -> Self {
        Self(0)
    }

    pub fn incr(&self) -> Self {
        Self(self.0 + 1)
    }

    fn is_u64_max(&self) -> bool {
        self.0 == u64::MAX
    }

    pub fn as_u64(&self) -> u64 {
        self.0
    }
}

impl std::ops::Sub for &'_ SequenceNumber {
    type Output = SequenceNumber;

    fn sub(self, rhs: &'_ SequenceNumber) -> Self::Output {
        SequenceNumber(self.0 - rhs.0)
    }
}

/// Each node on the tree is viewed as a job that needs to be completed. When a
/// job is completed, it creates a new "Todo" job and marks the old job as "Done"
#[derive(Clone, Debug)]
pub enum JobStatus {
    Todo,
    Done,
}

impl JobStatus {
    pub fn is_done(&self) -> bool {
        matches!(self, Self::Done)
    }

    fn as_str(&self) -> &'static str {
        match self {
            JobStatus::Todo => "Todo",
            JobStatus::Done => "Done",
        }
    }
}

/// The number of new jobs- base and merge that can be added to this tree.
/// Each node has a weight associated to it and the
/// new jobs received are distributed across the tree based on this number.
#[derive(Clone, PartialEq, Eq)]
pub struct Weight {
    pub(super) base: u64,
    pub(super) merge: u64,
}

impl Debug for Weight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{{ base: {} merge: {} }}", self.base, self.merge)
    }
}

impl Weight {
    fn zero() -> Self {
        Self { base: 0, merge: 0 }
    }
}

trait Lens {
    type Value;
    type Target;
    fn get<'a>(&self, target: &'a Self::Target) -> &'a Self::Value;
    fn set(&self, target: &Self::Target, value: Self::Value) -> Self::Target;
}

enum WeightLens {
    Base,
    Merge,
}

impl Lens for WeightLens {
    type Value = u64;
    type Target = Weight;

    fn get<'a>(&self, target: &'a Self::Target) -> &'a Self::Value {
        match self {
            WeightLens::Base => &target.base,
            WeightLens::Merge => &target.merge,
        }
    }

    fn set(&self, target: &Self::Target, value: Self::Value) -> Self::Target {
        match self {
            WeightLens::Base => Self::Target {
                base: value,
                merge: target.merge,
            },
            WeightLens::Merge => Self::Target {
                base: target.base,
                merge: value,
            },
        }
    }
}

#[derive(Debug)]
enum WorkForTree {
    Current,
    Next,
}

/// For base proofs (Proving new transactions)
pub mod base {
    use super::*;

    #[derive(Clone)]
    pub struct Record<BaseJob> {
        pub job: BaseJob,
        pub seq_no: SequenceNumber,
        pub state: JobStatus,
    }

    impl<BaseJob> Debug for Record<BaseJob> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            let Self {
                job: _,
                seq_no,
                state,
            } = self;
            f.write_fmt(format_args!("seq_no: {:?}, state: {:?}", seq_no, state))
        }
    }

    #[derive(Clone)]
    pub enum Job<BaseJob> {
        Empty,
        Full(Record<BaseJob>),
    }

    impl<BaseJob> Debug for Job<BaseJob> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Empty => write!(f, "Empty"),
                Self::Full(arg0) => f.write_fmt(format_args!("Full {{ {:?} }}", arg0)),
            }
        }
    }

    #[derive(Clone, Debug)]
    pub struct Base<BaseJob> {
        pub weight: Weight,
        pub job: Job<BaseJob>,
    }

    impl<BaseJob: Clone> Record<BaseJob> {
        pub fn map<F: Fn(&BaseJob) -> BaseJob>(&self, fun: F) -> Self {
            Self {
                job: fun(&self.job),
                seq_no: self.seq_no.clone(),
                state: self.state.clone(),
            }
        }

        pub fn with_seq_no(&self, no: SequenceNumber) -> Self {
            Self {
                seq_no: no,
                state: self.state.clone(),
                job: self.job.clone(),
            }
        }
    }

    impl<BaseJob: Clone> Job<BaseJob> {
        pub fn map<F: Fn(&BaseJob) -> BaseJob>(&self, fun: F) -> Self {
            match self {
                Job::Empty => Self::Empty,
                Job::Full(r) => Job::Full(r.map(fun)),
            }
        }
    }

    impl<BaseJob: Clone> Base<BaseJob> {
        pub fn map<F: Fn(&BaseJob) -> BaseJob>(&self, fun: F) -> Self {
            Self {
                weight: self.weight.clone(),
                job: self.job.map(fun),
            }
        }

        pub fn with_seq_no(&self, no: SequenceNumber) -> Self {
            Self {
                weight: self.weight.clone(),
                job: match &self.job {
                    Job::Full(record) => Job::Full(record.with_seq_no(no)),
                    x => x.clone(),
                },
            }
        }
    }
}

/// For merge proofs: Merging two base proofs or two merge proofs
pub mod merge {
    use super::*;

    #[derive(Clone)]
    pub struct Record<MergeJob> {
        pub left: MergeJob,
        pub right: MergeJob,
        pub seq_no: SequenceNumber,
        pub state: JobStatus,
    }

    impl<MergeJob> Debug for Record<MergeJob> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            let Self {
                left: _,
                right: _,
                seq_no,
                state,
            } = self;
            f.write_fmt(format_args!("seq_no: {:?}, state: {:?}", seq_no, state))
        }
    }

    impl<MergeJob: Clone> Record<MergeJob> {
        pub fn with_seq_no(&self, no: SequenceNumber) -> Self {
            Self {
                seq_no: no,
                left: self.left.clone(),
                right: self.right.clone(),
                state: self.state.clone(),
            }
        }
    }

    #[derive(Clone)]
    pub enum Job<MergeJob> {
        Empty,
        Part(MergeJob), // left
        Full(Record<MergeJob>),
    }

    impl<MergeJob> Debug for Job<MergeJob> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Empty => write!(f, "Empty"),
                Self::Part(_) => write!(f, "Part(merge)"),
                Self::Full(arg0) => f.write_fmt(format_args!("Full {{ {:?} }}", arg0)),
            }
        }
    }

    #[derive(Clone, Debug)]
    pub struct Merge<MergeJob> {
        pub weight: (Weight, Weight),
        pub job: Job<MergeJob>,
    }

    impl<MergeJob> Record<MergeJob> {
        pub fn map<F: Fn(&MergeJob) -> MergeJob>(&self, fun: F) -> Self {
            Self {
                left: fun(&self.left),
                right: fun(&self.right),
                seq_no: self.seq_no.clone(),
                state: self.state.clone(),
            }
        }
    }

    impl<MergeJob> Job<MergeJob> {
        pub fn map<F: Fn(&MergeJob) -> MergeJob>(&self, fun: F) -> Self {
            match self {
                Job::Empty => Self::Empty,
                Job::Part(j) => Job::Part(fun(j)),
                Job::Full(r) => Job::Full(r.map(fun)),
            }
        }
    }

    impl<MergeJob: Clone> Merge<MergeJob> {
        pub fn map<F: Fn(&MergeJob) -> MergeJob>(&self, fun: F) -> Self {
            Self {
                weight: self.weight.clone(),
                job: self.job.map(fun),
            }
        }

        pub fn with_seq_no(&self, no: SequenceNumber) -> Self {
            Self {
                weight: self.weight.clone(),
                job: match &self.job {
                    Job::Full(record) => Job::Full(record.with_seq_no(no)),
                    x => x.clone(),
                },
            }
        }
    }
}

/// All the jobs on a tree that can be done. Base.Full and Merge.Full
#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub enum AvailableJob<BaseJob, MergeJob> {
    Base(BaseJob),
    Merge { left: MergeJob, right: MergeJob },
}

/// New jobs to be added (including new transactions or new merge jobs)
#[derive(Clone, Debug)]
enum Job<BaseJob, MergeJob> {
    Base(BaseJob),
    Merge(MergeJob),
}

/// Space available and number of jobs required to enqueue data.
/// first = space on the current tree and number of jobs required
/// to be completed
/// second = If the current-tree space is less than <max_base_jobs>
/// then remaining number of slots on a new tree and the corresponding
/// job count.
#[derive(Clone)]
pub struct SpacePartition {
    pub first: (u64, u64),
    pub second: Option<(u64, u64)>,
}

impl Debug for SpacePartition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        struct Detail {
            space_available: u64,
            njobs_to_be_completed: u64,
        }

        impl Debug for Detail {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_fmt(format_args!(
                    "space_available: {}, njobs_to_be_completed={}",
                    self.space_available, self.njobs_to_be_completed
                ))
            }
        }

        f.debug_struct("SpacePartition")
            .field(
                "first(current_tree)",
                &Detail {
                    space_available: self.first.0,
                    njobs_to_be_completed: self.first.1,
                },
            )
            .field(
                "second(next_tree)",
                &self.second.map(|second| Detail {
                    space_available: second.0,
                    njobs_to_be_completed: second.1,
                }),
            )
            .finish()
    }
}

trait WithVTable<T>: Debug {
    fn by_ref(&self) -> &T;
}

impl<T: Debug> WithVTable<T> for T {
    fn by_ref(&self) -> &Self {
        self
    }
}

#[derive(Clone, Debug)]
pub enum Value<B, M> {
    Leaf(B),
    Node(M),
}

/// A single tree with number of leaves = max_base_jobs = 2**transaction_capacity_log_2
#[derive(Clone)]
pub struct Tree<B, M> {
    pub(super) values: SharedValues<Value<B, M>>,
}

impl<B, M> Debug for Tree<base::Base<B>, merge::Merge<M>>
where
    B: Debug,
    M: Debug,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        enum BaseOrMerge<'a, B, M> {
            Base(&'a base::Base<B>),
            Merge(&'a merge::Merge<M>),
        }

        impl<B, M> Debug for BaseOrMerge<'_, B, M>
        where
            B: Debug,
            M: Debug,
        {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                match self {
                    Self::Base(arg0) => write!(f, "{:?}", arg0),
                    Self::Merge(arg0) => write!(f, "{:?}", arg0),
                }
            }
        }

        let mut by_depth = BTreeMap::<usize, Vec<_>>::default();

        for (index, v) in self.values.iter().enumerate() {
            let vec = by_depth.entry(btree::depth_at(index) as usize).or_default();
            let v = match v {
                Value::Leaf(b) => BaseOrMerge::Base(b),
                Value::Node(m) => BaseOrMerge::Merge(m),
            };
            vec.push(v);
        }

        for (depth, values) in by_depth.iter() {
            writeln!(f, "depth={} {:#?}", depth, values)?;
        }

        Ok(())
    }
}

mod btree {
    // <https://stackoverflow.com/a/31147495/5717561>
    pub fn depth_at(index: usize) -> u64 {
        // Get the depth from its index (in the array)
        // TODO: Find if there is a faster way to get that
        let depth = ((index + 1) as f32).log2().floor() as u32;
        depth as u64
    }

    pub fn child_left(index: usize) -> usize {
        (index * 2) + 1
    }

    pub fn child_right(index: usize) -> usize {
        (index * 2) + 2
    }

    pub fn parent(index: usize) -> Option<usize> {
        Some(index.checked_sub(1)? / 2)
    }

    pub fn range_at_depth(depth: u64) -> std::ops::Range<usize> {
        if depth == 0 {
            return 0..1;
        }

        let start = (1 << depth) - 1;
        let end = (1 << (depth + 1)) - 1;

        start..end
    }
}

impl<B, M> Tree<B, M>
where
    B: Debug + 'static,
    M: Debug + 'static,
{
    /// mapi where i is the level of the tree
    fn map_depth<FunMerge, FunBase>(&self, fun_merge: &FunMerge, fun_base: &FunBase) -> Self
    where
        FunMerge: for<'a> Fn(u64, &'a M) -> M,
        FunBase: for<'a> Fn(&'a B) -> B,
    {
        let values = self
            .values
            .iter()
            .enumerate()
            .map(|(index, value)| match value {
                Value::Leaf(base) => Value::Leaf(fun_base(base)),
                Value::Node(merge) => Value::Node(fun_merge(btree::depth_at(index), merge)),
            })
            .collect();

        Self { values }
    }

    /// Use for binprot conversion only
    pub(super) fn values_by_depth(&self) -> BTreeMap<u64, Value<Vec<&B>, Vec<&M>>> {
        let mut values: BTreeMap<u64, Value<Vec<&B>, Vec<&M>>> = BTreeMap::default();

        for (index, value) in self.values.iter().enumerate() {
            values
                .entry(btree::depth_at(index))
                .and_modify(|for_depth: &mut Value<_, _>| match for_depth {
                    Value::Leaf(vec) => {
                        let Value::Leaf(leaf) = value else {
                            panic!("invalid")
                        };
                        vec.push(leaf);
                    }
                    Value::Node(vec) => {
                        let Value::Node(node) = value else {
                            panic!("invalid")
                        };
                        vec.push(node);
                    }
                })
                .or_insert({
                    match value {
                        Value::Leaf(leaf) => {
                            let mut vec = Vec::with_capacity(255);
                            vec.push(leaf);
                            Value::Leaf(vec)
                        }
                        Value::Node(node) => {
                            let mut vec = Vec::with_capacity(255);
                            vec.push(node);
                            Value::Node(vec)
                        }
                    }
                });
        }

        values
    }

    fn map<FunMerge, FunBase>(&self, fun_merge: FunMerge, fun_base: FunBase) -> Self
    where
        FunMerge: Fn(&M) -> M,
        FunBase: Fn(&B) -> B,
    {
        self.map_depth(&|_, m| fun_merge(m), &fun_base)
    }

    /// foldi where i is the cur_level
    fn fold_depth_until_prime<Accum, Final, FunMerge, FunBase>(
        &self,
        fun_merge: &FunMerge,
        fun_base: &FunBase,
        init: Accum,
    ) -> ControlFlow<Final, Accum>
    where
        FunMerge: Fn(u64, Accum, &M) -> ControlFlow<Final, Accum>,
        FunBase: Fn(Accum, &B) -> ControlFlow<Final, Accum>,
    {
        let mut accum = init;

        for (index, value) in self.values.iter().enumerate() {
            accum = match value {
                Value::Leaf(base) => fun_base(accum, base)?,
                Value::Node(merge) => fun_merge(btree::depth_at(index), accum, merge)?,
            };
        }

        Continue(accum)
    }

    /// foldi where i is the cur_level
    fn fold_depth_until_prime_err<Accum, FunMerge, FunBase>(
        &self,
        fun_merge: &FunMerge,
        fun_base: &FunBase,
        init: Accum,
    ) -> Result<Accum, String>
    where
        FunMerge: Fn(u64, Accum, &M) -> Result<Accum, String>,
        FunBase: Fn(Accum, &B) -> Result<Accum, String>,
    {
        let mut accum = init;

        for (index, value) in self.values.iter().enumerate() {
            accum = match value {
                Value::Leaf(base) => fun_base(accum, base)?,
                Value::Node(merge) => fun_merge(btree::depth_at(index), accum, merge)?,
            };
        }

        Ok(accum)
    }

    fn fold_depth_until<Accum, Final, FunFinish, FunMerge, FunBase>(
        &self,
        fun_merge: FunMerge,
        fun_base: FunBase,
        fun_finish: FunFinish,
        init: Accum,
    ) -> Final
    where
        FunMerge: Fn(u64, Accum, &M) -> ControlFlow<Final, Accum>,
        FunBase: Fn(Accum, &B) -> ControlFlow<Final, Accum>,
        FunFinish: Fn(Accum) -> Final,
    {
        match self.fold_depth_until_prime(&fun_merge, &fun_base, init) {
            Continue(accum) => fun_finish(accum),
            Break(value) => value,
        }
    }

    fn fold_depth<Accum, FunMerge, FunBase>(
        &self,
        fun_merge: FunMerge,
        fun_base: FunBase,
        init: Accum,
    ) -> Accum
    where
        FunMerge: Fn(u64, Accum, &M) -> Accum,
        FunBase: Fn(Accum, &B) -> Accum,
    {
        self.fold_depth_until(
            |i, accum, a| Continue(fun_merge(i, accum, a)),
            |accum, d| Continue(fun_base(accum, d)),
            |x| x,
            init,
        )
    }

    fn fold<Accum, FunMerge, FunBase>(
        &self,
        fun_merge: FunMerge,
        fun_base: FunBase,
        init: Accum,
    ) -> Accum
    where
        FunMerge: Fn(Accum, &M) -> Accum,
        FunBase: Fn(Accum, &B) -> Accum,
    {
        self.fold_depth(|_, accum, a| fun_merge(accum, a), fun_base, init)
    }

    fn fold_until<Accum, Final, FunFinish, FunMerge, FunBase>(
        &self,
        fun_merge: FunMerge,
        fun_base: FunBase,
        fun_finish: FunFinish,
        init: Accum,
    ) -> Final
    where
        FunMerge: Fn(Accum, &M) -> ControlFlow<Final, Accum>,
        FunBase: Fn(Accum, &B) -> ControlFlow<Final, Accum>,
        FunFinish: Fn(Accum) -> Final,
    {
        self.fold_depth_until(
            |_, accum, a| fun_merge(accum, a),
            fun_base,
            fun_finish,
            init,
        )
    }

    fn update_split<Data, FunJobs, FunWeight, FunMerge, FunBase, Weight, R>(
        &self,
        fun_merge: &FunMerge,
        fun_base: &FunBase,
        weight_merge: &FunWeight,
        jobs: &[Data],
        update_level: u64,
        jobs_split: &FunJobs,
    ) -> Result<(Self, Option<R>), String>
    where
        FunMerge: Fn(&[Data], u64, &M) -> Result<(M, Option<R>), String>,
        FunBase: Fn(&[Data], B) -> Result<B, String>,
        FunWeight: Fn(&M) -> (Weight, Weight),
        FunJobs: Fn((Weight, Weight), &[Data]) -> (&[Data], &[Data]),
        Data: Clone,
        M: Clone,
        B: Clone,
    {
        let mut values = self.values.clone();
        let mut scan_result = None;

        // Because our tree is a perfect binary tree, two values pushed
        // at the back of `jobs_fifo` by a node will be popped by its
        // left and right children, respectively
        let mut jobs_fifo = VecDeque::with_capacity(self.values.len());

        jobs_fifo.push_back(jobs);

        for (index, value) in self.values.iter().enumerate() {
            let depth = btree::depth_at(index);

            if depth > update_level {
                continue;
            }

            let jobs_for_this = jobs_fifo.pop_front().unwrap();
            // Both update callbacks are identities for an empty job slice.
            // Keep scheduling its children, but leave this chunk shared.
            if jobs_for_this.is_empty() {
                if matches!(value, Value::Node(_)) {
                    jobs_fifo.push_back(jobs_for_this);
                    jobs_fifo.push_back(jobs_for_this);
                }
                continue;
            }

            let value = match value {
                Value::Leaf(base) => Value::Leaf(fun_base(jobs_for_this, base.clone())?),
                Value::Node(merge) => {
                    let (jobs_left, jobs_right) = jobs_split(weight_merge(merge), jobs_for_this);
                    jobs_fifo.push_back(jobs_left);
                    jobs_fifo.push_back(jobs_right);

                    let (value, result) = fun_merge(jobs_for_this, depth, merge)?;

                    if scan_result.is_none() {
                        scan_result = Some(result);
                    }

                    Value::Node(value)
                }
            };

            values[index] = value;
        }

        assert_eq!(jobs_fifo.capacity(), self.values.len());

        Ok(((Self { values }), scan_result.flatten()))
    }

    fn update_accumulate<Data, FunMerge, FunBase>(
        &self,
        fun_merge: &FunMerge,
        fun_base: &FunBase,
    ) -> (Self, Data)
    where
        FunMerge: Fn((Data, Data), &M) -> (Option<M>, Data),
        FunBase: Fn(&B) -> (Option<B>, Data),
        Data: Clone,
        B: Clone,
        M: Clone,
    {
        let mut datas = vec![None; self.values.len()];
        let mut values = self.values.clone();
        for (index, value) in self.values.iter().enumerate().rev() {
            match value {
                Value::Leaf(base) => {
                    let (new_base, count_list) = fun_base(base);
                    datas[index] = Some(count_list);
                    if let Some(base) = new_base {
                        values[index] = Value::Leaf(base);
                    }
                }
                Value::Node(merge) => {
                    let left = datas[btree::child_left(index)].take().unwrap();
                    let right = datas[btree::child_right(index)].take().unwrap();
                    let (new_merge, count_list) = fun_merge((left, right), merge);
                    datas[index] = Some(count_list);
                    if let Some(merge) = new_merge {
                        values[index] = Value::Node(merge);
                    }
                }
            }
        }
        (Self { values }, datas[0].take().unwrap())
    }

    /// Map known changes without allocating or cloning unchanged chunks.
    fn map_changed<FM, FB>(&self, merge: FM, base: FB) -> Self
    where
        FM: Fn(&M) -> Option<M>,
        FB: Fn(&B) -> Option<B>,
        B: Clone,
        M: Clone,
    {
        let mut values = self.values.clone();
        for (index, value) in self.values.iter().enumerate() {
            let changed = match value {
                Value::Leaf(b) => base(b).map(Value::Leaf),
                Value::Node(m) => merge(m).map(Value::Node),
            };
            if let Some(changed) = changed {
                values[index] = changed;
            }
        }
        Self { values }
    }

    fn iter(&self) -> impl Iterator<Item = (u64, &Value<B, M>)> {
        self.values
            .iter()
            .enumerate()
            .map(|(index, value)| (btree::depth_at(index), value))
    }
}

impl Tree<base::Base<Arc<TransactionWithWitness>>, merge::Merge<Arc<LedgerProof>>> {
    pub fn view(&self) -> impl Iterator<Item = JobValueWithIndex<'_>> {
        self.values
            .iter()
            .enumerate()
            .map(|(index, value)| JobValueWithIndex {
                index,
                job: match value {
                    Value::Leaf(base) => Value::Leaf(&base.job),
                    Value::Node(merge) => Value::Node(&merge.job),
                },
            })
    }
}

pub type JobValue<'a> = super::parallel_scan::Value<
    &'a base::Job<Arc<TransactionWithWitness>>,
    &'a merge::Job<Arc<LedgerProof>>,
>;

pub struct JobValueWithIndex<'a> {
    index: usize,
    pub job: JobValue<'a>,
}

impl JobValueWithIndex<'_> {
    pub fn index(&self) -> usize {
        self.index
    }

    pub fn depth(&self) -> usize {
        btree::depth_at(self.index) as usize
    }

    pub fn parent(&self) -> Option<usize> {
        btree::parent(self.index)
    }

    pub fn child_left(&self) -> usize {
        btree::child_left(self.index)
    }

    pub fn child_right(&self) -> usize {
        btree::child_right(self.index)
    }

    /// Returns sibling index and if the sibling is on the left.
    pub fn bundle_sibling(&self) -> Option<(usize, bool)> {
        let parent = self.parent()?;
        let try_sibling =
            |parent, index| btree::parent(index).filter(|p| *p == parent).map(|_| index);
        try_sibling(parent, self.index - 1)
            .map(|i| (i, true))
            .or_else(|| try_sibling(parent, self.index + 1).map(|i| (i, false)))
    }
}

#[derive(Clone, Debug)]
pub struct ParallelScan<BaseJob, MergeJob> {
    pub trees: Vec<Tree<base::Base<BaseJob>, merge::Merge<MergeJob>>>,
    /// last emitted proof and the corresponding transactions
    pub(super) acc: Option<(MergeJob, Vec<BaseJob>)>,
    /// Sequence number for the jobs added every block
    pub curr_job_seq_no: SequenceNumber,
    /// transaction_capacity_log_2
    pub(super) max_base_jobs: u64,
    pub(super) delay: u64,
}

impl<BaseJob, MergeJob> ParallelScan<BaseJob, MergeJob> {
    /// Reachable tree storage, excluding job payloads and allocator rounding.
    /// Aliases in other scan states are counted again; use `tree_heap_bytes`
    /// with a shared address set for the retained union of several states.
    pub fn owned_tree_bytes(&self) -> usize {
        self.tree_heap_bytes(&mut BTreeSet::new())
    }

    /// Additional requested heap bytes not already reachable from `seen`.
    /// Includes outer vectors and Arc allocation headers. No payload behind a
    /// job Arc is charged to the tree structure.
    pub fn tree_heap_bytes(&self, seen: &mut BTreeSet<usize>) -> usize {
        use std::mem::size_of;
        let trees = self
            .trees
            .capacity()
            .saturating_mul(size_of::<Tree<base::Base<BaseJob>, merge::Merge<MergeJob>>>());
        let values = self.trees.iter().fold(0usize, |sum, tree| {
            sum.saturating_add(tree.values.heap_bytes(seen))
        });
        let acc = self.acc.as_ref().map_or(0, |(_, jobs)| {
            jobs.capacity().saturating_mul(size_of::<BaseJob>())
        });
        trees.saturating_add(values).saturating_add(acc)
    }

    /// Checks that the trees have the shape `empty` and `update` give them:
    /// one to `max_trees` trees, each a complete tree of depth
    /// `ceil_log2(max_base_jobs)`, its merge nodes before its leaves, and its
    /// jobs in order. The scan state hash doesn't cover that shape. It hashes the jobs that
    /// aren't done one after another, whatever tree they are in, so trees cut
    /// differently, or more trees holding only done jobs, make the same hash.
    /// Such trees can fail to rebuild a staged ledger, or make a later
    /// `update` panic.
    ///
    /// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/parallel_scan/parallel_scan.ml#L1401-L1409>
    pub fn check_shape(&self) -> Result<(), String> {
        let shape = (self.max_base_jobs > 0)
            .then(|| ceil_log2(self.max_base_jobs))
            .and_then(|depth| {
                let leaves = 1usize.checked_shl(u32::try_from(depth).ok()?)?;
                let len = leaves.checked_mul(2)? - 1;
                let max_trees = (depth + 1)
                    .checked_mul(self.delay.checked_add(1)?)?
                    .checked_add(1)?;
                Some((depth, leaves, len, max_trees))
            });
        let Some((depth, leaves, len, max_trees)) = shape else {
            return Err(format!(
                "no tree shape for {} base jobs and a delay of {}",
                self.max_base_jobs, self.delay
            ));
        };
        if self.trees.is_empty() || self.trees.len() as u64 > max_trees {
            return Err(format!("{} trees, not 1 to {max_trees}", self.trees.len()));
        }
        for (index, tree) in self.trees.iter().enumerate() {
            let complete = tree.values.len() == len
                && tree
                    .values
                    .iter()
                    .enumerate()
                    .all(|(i, value)| match value {
                        Value::Node(_) => i < leaves - 1,
                        Value::Leaf(_) => i >= leaves - 1,
                    });
            if !complete {
                return Err(format!(
                    "tree {index} is not a complete tree of depth {depth}"
                ));
            }
            if !tree.has_jobs_in_order(leaves) {
                return Err(format!("the jobs of tree {index} are out of order"));
            }
        }
        Ok(())
    }
}

impl<BaseJob, MergeJob> Tree<base::Base<BaseJob>, merge::Merge<MergeJob>> {
    /// How far through its jobs a tree is: the number of base jobs added, plus
    /// the number of jobs completed. A completed base job leaves a proof, and
    /// a completed merge job replaces two proofs with one, so the jobs
    /// completed are twice the completed base jobs, less the proofs still to
    /// be merged.
    ///
    /// OCaml: <https://github.com/MinaProtocol/mina/blob/e0a6daa8c9144adb0d84cfa087d297958c1d1b3d/src/lib/parallel_scan/parallel_scan.ml#L744-L766>
    fn progress(&self) -> i64 {
        self.values
            .iter()
            .map(|value| match value {
                Value::Node(merge) => match &merge.job {
                    merge::Job::Empty => 0,
                    merge::Job::Part(_) => -1,
                    merge::Job::Full(record) if record.state.is_done() => 0,
                    merge::Job::Full(_) => -2,
                },
                Value::Leaf(base) => match &base.job {
                    base::Job::Empty => 0,
                    base::Job::Full(record) if record.state.is_done() => 3,
                    base::Job::Full(_) => 1,
                },
            })
            .sum()
    }

    /// Whether a complete tree with this many leaves is as `update` leaves it
    /// after some number of jobs: base jobs are added from left to right, then
    /// the jobs on each level are completed from left to right, starting from
    /// the base jobs. A completed merge job may be `Empty`, as serialization
    /// drops it.
    ///
    /// OCaml: <https://github.com/MinaProtocol/mina/blob/e0a6daa8c9144adb0d84cfa087d297958c1d1b3d/src/lib/parallel_scan/parallel_scan.ml#L768-L813>
    fn has_jobs_in_order(&self, leaves: usize) -> bool {
        let progress = self.progress();
        let leaves = leaves as i64;
        // The jobs to the left of this position on a level of `width` jobs are
        // completed. It is outside of the level when none of its jobs, or all
        // of them, are.
        let completed = |width: i64| progress - 3 * leaves + 2 * width;

        let in_order = self.values.iter().enumerate().all(|(index, value)| {
            let first = index as i64 + 1;
            // The level's jobs start at `width - 1`, with `width` a power of 2.
            let width = 1i64 << first.ilog2();
            let position = first - width;
            let is_completed = position < completed(width);
            match value {
                Value::Node(merge) => {
                    let proofs = completed(2 * width) - 2 * position;
                    match &merge.job {
                        merge::Job::Empty => is_completed || proofs <= 0,
                        merge::Job::Part(_) => proofs == 1,
                        merge::Job::Full(record) if record.state.is_done() => is_completed,
                        merge::Job::Full(_) => !is_completed && proofs >= 2,
                    }
                }
                Value::Leaf(base) => match &base.job {
                    base::Job::Empty => position >= progress,
                    base::Job::Full(record) if record.state.is_done() => is_completed,
                    base::Job::Full(_) => !is_completed && position < progress,
                },
            }
        });
        // Completing the root's job removes the tree.
        in_order && completed(1) <= 0
    }
}

pub(super) enum ResetKind {
    Base,
    Merge,
    Both,
}

impl<BaseJob, MergeJob> Tree<base::Base<BaseJob>, merge::Merge<MergeJob>>
where
    BaseJob: Clone + Debug + 'static,
    MergeJob: Clone + Debug + 'static,
{
    fn update(
        &self,
        completed_jobs: &[Job<BaseJob, MergeJob>],
        update_level: u64,
        sequence_no: SequenceNumber,
        lens: WeightLens,
    ) -> Result<(Self, Option<MergeJob>), String> {
        let add_merges = |jobs: &[Job<BaseJob, MergeJob>],
                          current_level: u64,
                          merge_job: &merge::Merge<MergeJob>|
         -> Result<(merge::Merge<MergeJob>, Option<MergeJob>), String> {
            use merge::{
                Job::{Empty, Full, Part},
                Record,
            };
            use Job::{Base, Merge};

            let weight = &merge_job.weight;
            let m = &merge_job.job;

            let (w1, w2) = &weight;
            let (left, right) = (*lens.get(w1), *lens.get(w2));

            // println!("current_level={} update_level={}", current_level, update_level);
            if update_level > 0 && current_level == update_level - 1 {
                // Create new jobs from the completed ones
                let (new_weight, new_m) = match (jobs, m) {
                    ([], m) => (weight.clone(), m.clone()),
                    ([Merge(a), Merge(b)], Empty) => {
                        let w1 = lens.set(w1, left - 1);
                        let w2 = lens.set(w2, right - 1);

                        (
                            (w1, w2),
                            Full(Record {
                                left: a.clone(),
                                right: b.clone(),
                                seq_no: sequence_no.clone(),
                                state: JobStatus::Todo,
                            }),
                        )
                    }
                    ([Merge(a)], Empty) => {
                        let w1 = lens.set(w1, left - 1);
                        let w2 = lens.set(w2, right);

                        ((w1, w2), Part(a.clone()))
                    }
                    ([Merge(b)], Part(a)) => {
                        let w1 = lens.set(w1, left);
                        let w2 = lens.set(w2, right - 1);

                        (
                            (w1, w2),
                            Full(Record {
                                left: a.clone(),
                                right: b.clone(),
                                seq_no: sequence_no.clone(),
                                state: JobStatus::Todo,
                            }),
                        )
                    }
                    ([Base(_)], Empty) => {
                        // Depending on whether this is the first or second of the two base jobs

                        let weight = if left == 0 {
                            let w1 = lens.set(w1, left);
                            let w2 = lens.set(w2, right - 1);
                            (w1, w2)
                        } else {
                            let w1 = lens.set(w1, left - 1);
                            let w2 = lens.set(w2, right);
                            (w1, w2)
                        };

                        (weight, Empty)
                    }
                    ([Base(_), Base(_)], Empty) => {
                        let w1 = lens.set(w1, left - 1);
                        let w2 = lens.set(w2, right - 1);

                        ((w1, w2), Empty)
                    }
                    (xs, m) => {
                        return Err(format!(
                            "Got {} jobs when updating level {} and when one of the merge \
                             nodes at level {} is {:?}",
                            xs.len(),
                            update_level,
                            current_level,
                            m
                        ));
                    }
                };

                Ok((
                    merge::Merge {
                        weight: new_weight,
                        job: new_m,
                    },
                    None::<MergeJob>,
                ))
            } else if current_level == update_level {
                // Mark completed jobs as Done

                match (jobs, m) {
                    (
                        [Merge(a)],
                        Full(
                            x @ Record {
                                state: JobStatus::Todo,
                                ..
                            },
                        ),
                    ) => {
                        let mut x = x.clone();
                        x.state = JobStatus::Done;
                        let new_job = Full(x);

                        let (scan_result, weight) = if current_level == 0 {
                            let w1 = lens.set(w1, 0);
                            let w2 = lens.set(w2, 0);

                            (Some(a.clone()), (w1, w2))
                        } else {
                            (None, weight.clone())
                        };

                        Ok((
                            merge::Merge {
                                weight,
                                job: new_job,
                            },
                            scan_result,
                        ))
                    }
                    ([], m) => Ok((
                        merge::Merge {
                            weight: weight.clone(),
                            job: m.clone(),
                        },
                        None,
                    )),
                    // ([], m) => Ok(((weight, m), None)),
                    (xs, m) => Err(format!(
                        "Got {} jobs when updating level {} and when one of the merge \
                         nodes at level {} is {:?}",
                        xs.len(),
                        update_level,
                        current_level,
                        m
                    )),
                }
            } else if update_level > 0 && (current_level < update_level - 1) {
                // Update the job count for all the level above
                match jobs {
                    [] => Ok((
                        merge::Merge {
                            weight: weight.clone(),
                            job: m.clone(),
                        },
                        None,
                    )),
                    _ => {
                        let jobs_length = jobs.len() as u64;
                        let jobs_sent_left = jobs_length.min(left);
                        let jobs_sent_right = (jobs_length - jobs_sent_left).min(right);

                        let w1 = lens.set(w1, left - jobs_sent_left);
                        let w2 = lens.set(w2, right - jobs_sent_right);
                        let weight = (w1, w2);

                        Ok((
                            merge::Merge {
                                weight,
                                job: m.clone(),
                            },
                            None,
                        ))
                    }
                }
            } else {
                Ok((
                    merge::Merge {
                        weight: weight.clone(),
                        job: m.clone(),
                    },
                    None,
                ))
            }
        };

        let add_bases = |jobs: &[Job<BaseJob, MergeJob>], base: base::Base<BaseJob>| {
            use base::Job::{Empty, Full};
            use Job::{Base, Merge};

            let w = base.weight;
            let d = base.job;

            let weight = lens.get(&w);

            // println!("add_bases jobs={:?} w={}", jobs.len(), weight);
            match (jobs, d) {
                ([], d) => Ok(base::Base { weight: w, job: d }),
                ([Base(d)], Empty) => {
                    let w = lens.set(&w, weight - 1);

                    Ok(base::Base {
                        weight: w,
                        job: Full(base::Record {
                            job: d.clone(),
                            seq_no: sequence_no.clone(),
                            state: JobStatus::Todo,
                        }),
                    })
                }
                ([Merge(_)], Full(mut b)) => {
                    b.state = JobStatus::Done;

                    Ok(base::Base {
                        weight: w,
                        job: Full(b),
                    })
                }
                (xs, d) => Err(format!(
                    "Got {} jobs when updating level {} and when one of the base nodes \
                     is {:?}",
                    xs.len(),
                    update_level,
                    d
                )),
            }
        };

        self.update_split(
            &add_merges,
            &add_bases,
            &|merge| merge.weight.clone(),
            completed_jobs,
            update_level,
            &|(w1, w2), a: &[Job<BaseJob, MergeJob>]| {
                let l = *lens.get(&w1) as usize;
                let r = *lens.get(&w2) as usize;

                // println!("split l={} r={} len={}", l, r, a.len());

                (take(a, l), take_at(a, l, r))
            },
        )
    }

    fn reset_weights(&self, reset_kind: ResetKind) -> Self {
        let fun_base = |base: &base::Base<BaseJob>| {
            let set_one = |lens: WeightLens, weight: &Weight| lens.set(weight, 1);
            let set_zero = |lens: WeightLens, weight: &Weight| lens.set(weight, 0);

            use base::{
                Job::{Empty, Full},
                Record,
            };
            use JobStatus::Todo;

            let update_merge_weight = |weight: &Weight| {
                // When updating the merge-weight of base nodes, only the nodes with
                // "Todo" status needs to be included
                match &base.job {
                    Full(Record { state: Todo, .. }) => set_one(WeightLens::Merge, weight),
                    _ => set_zero(WeightLens::Merge, weight),
                }
            };

            let update_base_weight = |weight: &Weight| {
                // When updating the base-weight of base nodes, only the Empty nodes
                // need to be included
                match &base.job {
                    Empty => set_one(WeightLens::Base, weight),
                    Full(_) => set_zero(WeightLens::Base, weight),
                }
            };

            let weight = &base.weight;
            let (new_weight, dummy_right_for_base_nodes) = match reset_kind {
                ResetKind::Merge => (
                    update_merge_weight(weight),
                    set_zero(WeightLens::Merge, weight),
                ),
                ResetKind::Base => (
                    update_base_weight(weight),
                    set_zero(WeightLens::Base, weight),
                ),
                ResetKind::Both => {
                    let w = update_base_weight(weight);
                    (update_merge_weight(&w), Weight::zero())
                }
            };

            let changed = (new_weight != base.weight).then(|| base::Base {
                weight: new_weight.clone(),
                job: base.job.clone(),
            });

            (changed, (new_weight, dummy_right_for_base_nodes))
        };

        let fun_merge = |lst: ((Weight, Weight), (Weight, Weight)),
                         merge: &merge::Merge<MergeJob>| {
            let ((w1, w2), (w3, w4)) = &lst;

            let reset = |lens: WeightLens, w: &Weight, ww: &Weight| {
                // Weights of all other jobs is sum of weights of its children
                (
                    lens.set(w, lens.get(w1) + lens.get(w2)),
                    lens.set(ww, lens.get(w3) + lens.get(w4)),
                )
            };

            use merge::{Job::Full, Record};
            use JobStatus::Todo;

            let ww = match reset_kind {
                ResetKind::Merge => {
                    // When updating the merge-weight of merge nodes, only the nodes
                    // with "Todo" status needs to be included
                    let lens = WeightLens::Merge;
                    match (&merge.weight, &merge.job) {
                        ((w1, w2), Full(Record { state: Todo, .. })) => {
                            (lens.set(w1, 1), lens.set(w2, 0))
                        }
                        ((w1, w2), _) => reset(lens, w1, w2),
                    }
                }
                ResetKind::Base => {
                    // The base-weight of merge nodes is the sum of weights of its
                    // children
                    let w = &merge.weight;
                    reset(WeightLens::Base, &w.0, &w.1)
                }
                ResetKind::Both => {
                    let w = &merge.weight;
                    let w = reset(WeightLens::Base, &w.0, &w.1);
                    reset(WeightLens::Merge, &w.0, &w.1)
                }
            };

            let changed = (ww != merge.weight).then(|| merge::Merge {
                weight: ww.clone(),
                job: merge.job.clone(),
            });

            (changed, ww)
        };

        let (result, _) = self.update_accumulate(&fun_merge, &fun_base);
        result
    }

    fn jobs_on_level(&self, depth: u64, level: u64) -> Vec<AvailableJob<BaseJob, MergeJob>> {
        use JobStatus::Todo;

        // self.iter()
        //     .filter(|(d, _)| *d == depth)
        //     .filter_map(|(_, value)| match value {
        //         Value::Leaf(base::Base {
        //             job:
        //                 base::Job::Full(base::Record {
        //                     job, state: Todo, ..
        //                 }),
        //             ..
        //         }) => Some(AvailableJob::Base(job.clone())),
        //         Value::Node(merge::Merge {
        //             job:
        //                 merge::Job::Full(merge::Record {
        //                     left,
        //                     right,
        //                     state: Todo,
        //                     ..
        //                 }),
        //             ..
        //         }) => Some(AvailableJob::Merge {
        //             left: left.clone(),
        //             right: right.clone(),
        //         }),
        //         _ => None,
        //     })
        //     .collect::<Vec<_>>();

        self.fold_depth(
            |i, mut acc, a| {
                use merge::{Job::Full, Record};

                if let (
                    true,
                    Full(Record {
                        left,
                        right,
                        state: Todo,
                        ..
                    }),
                ) = (i == level, &a.job)
                {
                    acc.push(AvailableJob::Merge {
                        left: left.clone(),
                        right: right.clone(),
                    });
                };
                acc
            },
            |mut acc, d| {
                use base::{Job::Full, Record};

                if let (
                    true,
                    Full(Record {
                        job, state: Todo, ..
                    }),
                ) = (level == depth, &d.job)
                {
                    acc.push(AvailableJob::Base(job.clone()));
                }
                acc
            },
            Vec::with_capacity(256),
        )
    }

    fn to_hashable_jobs(&self) -> Vec<Job<base::Base<BaseJob>, merge::Merge<MergeJob>>> {
        use JobStatus::Done;

        self.fold(
            |mut acc, a| {
                match &a.job {
                    merge::Job::Full(merge::Record { state: Done, .. }) => {}
                    _ => {
                        acc.push(Job::Merge(a.clone()));
                    }
                }
                acc
            },
            |mut acc, d| {
                match &d.job {
                    base::Job::Full(base::Record { state: Done, .. }) => {}
                    _ => {
                        acc.push(Job::Base(d.clone()));
                    }
                }
                acc
            },
            Vec::with_capacity(256),
        )
    }

    fn jobs_records(&self) -> Vec<Job<base::Record<BaseJob>, merge::Record<MergeJob>>> {
        self.fold(
            |mut acc, a: &merge::Merge<MergeJob>| {
                if let merge::Job::Full(x) = &a.job {
                    acc.push(Job::Merge(x.clone()));
                }
                acc
            },
            |mut acc, d: &base::Base<BaseJob>| {
                if let base::Job::Full(j) = &d.job {
                    acc.push(Job::Base(j.clone()));
                }
                acc
            },
            Vec::with_capacity(256),
        )
    }

    fn base_jobs(&self) -> Vec<BaseJob> {
        self.fold_depth(
            |_, acc, _| acc,
            |mut acc, d| {
                if let base::Job::Full(base::Record { job, .. }) = &d.job {
                    acc.push(job.clone());
                };
                acc
            },
            Vec::with_capacity(256),
        )
    }

    /// calculates the number of base and merge jobs that is currently with the Todo status
    fn todo_job_count(&self) -> (u64, u64) {
        use JobStatus::Todo;

        self.fold_depth(
            |_, (b, m), j| match &j.job {
                merge::Job::Full(merge::Record { state: Todo, .. }) => (b, m + 1),
                _ => (b, m),
            },
            |(b, m), d| match &d.job {
                base::Job::Full(base::Record { state: Todo, .. }) => (b + 1, m),
                _ => (b, m),
            },
            (0, 0),
        )
    }

    fn leaves(&self) -> Vec<base::Base<BaseJob>> {
        self.fold_depth(
            |_, acc, _| acc,
            |mut acc, d| {
                if let base::Job::Full(_) = &d.job {
                    acc.push(d.clone());
                };
                acc
            },
            Vec::with_capacity(256),
        )
    }

    fn required_job_count(&self) -> u64 {
        match &self.values[0] {
            Value::Node(value) => {
                let (w1, w2) = &value.weight;
                w1.merge + w2.merge
            }
            Value::Leaf(base) => base.weight.merge,
        }
    }

    fn available_space(&self) -> u64 {
        match &self.values[0] {
            Value::Node(value) => {
                let (w1, w2) = &value.weight;
                w1.base + w2.base
            }
            Value::Leaf(base) => base.weight.base,
        }
    }

    fn create_tree_for_level(
        level: i64,
        depth: u64,
        merge_job: merge::Job<MergeJob>,
        base_job: base::Job<BaseJob>,
    ) -> Self {
        let base_weight = if level == -1 {
            Weight::zero()
        } else {
            Weight { base: 1, merge: 0 }
        };

        let make_base = || base::Base {
            weight: base_weight.clone(),
            job: base_job.clone(),
        };

        let make_merge = |d: u64| {
            let weight = if level == -1 {
                (Weight::zero(), Weight::zero())
            } else {
                let x = 2u64.pow(level as u32) / 2u64.pow(d as u32 + 1);
                (Weight { base: x, merge: 0 }, Weight { base: x, merge: 0 })
            };
            merge::Merge {
                weight,
                job: merge_job.clone(),
            }
        };

        let nnodes = 2u64.pow((depth + 1) as u32) - 1;

        let values: Vec<_> = (0..nnodes)
            .map(|index| {
                let node_depth = btree::depth_at(index as usize);

                if node_depth == depth {
                    Value::Leaf(make_base())
                } else {
                    Value::Node(make_merge(node_depth))
                }
            })
            .collect();

        // println!("first={:?}", values[0]);

        // println!("nnodes={:?} len={:?} nbases={:?}", nnodes, values.len(), values.iter().filter(|v| {
        //   matches!(v, Value::Leaf(_))
        // }).count());

        Self {
            values: values.into(),
        }
    }

    fn create_tree(depth: u64) -> Self {
        let level: i64 = depth.try_into().unwrap();
        Self::create_tree_for_level(level, depth, merge::Job::Empty, base::Job::Empty)
    }
}

impl<BaseJob, MergeJob> ParallelScan<BaseJob, MergeJob>
where
    BaseJob: Debug + Clone + 'static,
    MergeJob: Debug + Clone + 'static,
{
    /// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/parallel_scan/parallel_scan.ml#L1336-L1344>
    pub fn tree_metrics(&self) -> Vec<(u64, u64, u64)> {
        self.trees
            .iter()
            .rev()
            .map(|tree| {
                let (base, merge) = tree.todo_job_count();
                (tree.available_space(), base, merge)
            })
            .collect()
    }

    fn with_leaner_trees(&self) -> Self {
        use JobStatus::Done;

        let trees = self
            .trees
            .iter()
            .map(|tree| {
                tree.map_changed(
                    |merge_node| match &merge_node.job {
                        merge::Job::Full(merge::Record { state: Done, .. }) => Some(merge::Merge {
                            weight: merge_node.weight.clone(),
                            job: merge::Job::Empty,
                        }),
                        _ => None,
                    },
                    |_| None,
                )
            })
            .collect();

        Self {
            trees,
            acc: self.acc.clone(),
            curr_job_seq_no: self.curr_job_seq_no.clone(),
            max_base_jobs: self.max_base_jobs,
            delay: self.delay,
        }
    }

    pub fn empty(max_base_jobs: u64, delay: u64) -> Self {
        let depth = ceil_log2(max_base_jobs);
        // println!("empty depth={:?}", depth);

        let first_tree = Tree::create_tree(depth);

        let mut trees = Vec::with_capacity(32);
        trees.push(first_tree);

        Self {
            trees,
            acc: None,
            curr_job_seq_no: SequenceNumber(0),
            max_base_jobs,
            delay,
        }
    }

    fn map<F1, F2>(&self, f1: F1, f2: F2) -> Self
    where
        F1: Fn(&MergeJob) -> MergeJob,
        F2: Fn(&BaseJob) -> BaseJob,
    {
        let trees = self
            .trees
            .iter()
            .map(|tree| tree.map_depth(&|_, m| m.map(&f1), &|a| a.map(&f2)))
            .collect();

        let acc = self
            .acc
            .as_ref()
            .map(|(m, bs)| (f1(m), bs.iter().map(&f2).collect()));

        Self {
            trees,
            acc,
            curr_job_seq_no: self.curr_job_seq_no.clone(),
            max_base_jobs: self.max_base_jobs,
            delay: self.delay,
        }
    }

    pub fn hash<FunMerge, FunBase>(
        &self,
        fun_merge: FunMerge,
        fun_base: FunBase,
    ) -> GenericArray<u8, U32>
    where
        FunMerge: Fn(&mut Vec<u8>, &MergeJob),
        FunBase: Fn(&mut Vec<u8>, &BaseJob),
    {
        const BUFFER_CAPACITY: usize = 128 * 1024;

        let Self {
            trees,
            acc,
            curr_job_seq_no,
            max_base_jobs,
            delay,
        } = self.with_leaner_trees();

        let mut sha: Sha256 = Sha256::new();
        let mut buffer = Vec::with_capacity(BUFFER_CAPACITY);
        let buffer = &mut buffer;

        let add_weight =
            |buffer: &mut Vec<u8>, w: &Weight| write!(buffer, "{}{}", w.base, w.merge).unwrap();

        let add_two_weights = |buffer: &mut Vec<u8>, (w1, w2): &(Weight, Weight)| {
            add_weight(buffer, w1);
            add_weight(buffer, w2);
        };

        for job in trees.iter().flat_map(Tree::to_hashable_jobs) {
            buffer.clear();

            match &job {
                Job::Base(base) => match &base.job {
                    base::Job::Empty => {
                        add_weight(buffer, &base.weight);
                        write!(buffer, "Empty").unwrap();
                    }
                    base::Job::Full(base::Record { job, seq_no, state }) => {
                        add_weight(buffer, &base.weight);
                        write!(buffer, "Full{}{}", seq_no.0, state.as_str()).unwrap();

                        fun_base(buffer, job);
                    }
                },
                Job::Merge(merge) => match &merge.job {
                    merge::Job::Empty => {
                        add_two_weights(buffer, &merge.weight);
                        write!(buffer, "Empty").unwrap();
                    }
                    merge::Job::Part(job) => {
                        add_two_weights(buffer, &merge.weight);
                        write!(buffer, "Part").unwrap();

                        fun_merge(buffer, job);
                    }
                    merge::Job::Full(merge::Record {
                        left,
                        right,
                        seq_no,
                        state,
                    }) => {
                        add_two_weights(buffer, &merge.weight);
                        write!(buffer, "Full{}{}", seq_no.0, state.as_str()).unwrap();

                        fun_merge(buffer, left);
                        fun_merge(buffer, right);
                    }
                },
            }

            sha.update(buffer.as_slice());

            // TODO: Remove this assert once we know it's a good capacity
            //       (buffer is not resized for serialization)
            assert_eq!(buffer.capacity(), BUFFER_CAPACITY);
        }

        match &acc {
            Some((a, d_lst)) => {
                buffer.clear();

                fun_merge(buffer, a);
                for j in d_lst {
                    fun_base(buffer, j);
                }

                sha.update(&buffer);
            }
            None => {
                sha.update("None");
            }
        };

        buffer.clear();
        write!(buffer, "{}{}{}", curr_job_seq_no.0, max_base_jobs, delay).unwrap();
        sha.update(&buffer);

        sha.finalize()
    }

    pub fn fold_chronological_until<Accum, Final, FunMerge, FunBase, FunFinish>(
        &self,
        init: Accum,
        fun_merge: FunMerge,
        fun_base: FunBase,
        fun_finish: FunFinish,
    ) -> Final
    where
        FunMerge: Fn(Accum, &merge::Merge<MergeJob>) -> ControlFlow<Final, Accum>,
        FunBase: Fn(Accum, &base::Base<BaseJob>) -> ControlFlow<Final, Accum>,
        FunFinish: Fn(Accum) -> Final,
    {
        let mut accum = init;

        for tree in self.trees.iter().rev() {
            match tree.fold_depth_until_prime(&|_, acc, m| fun_merge(acc, m), &fun_base, accum) {
                Continue(acc) => accum = acc,
                Break(v) => return v,
            }
        }

        fun_finish(accum)
    }

    pub fn fold_chronological_until_err<Accum, FunMerge, FunBase, FunFinish>(
        &self,
        init: Accum,
        fun_merge: FunMerge,
        fun_base: FunBase,
        fun_finish: FunFinish,
    ) -> Result<Accum, String>
    where
        FunMerge: Fn(Accum, &merge::Merge<MergeJob>) -> Result<Accum, String>,
        FunBase: Fn(Accum, &base::Base<BaseJob>) -> Result<Accum, String>,
        FunFinish: Fn(Accum) -> Accum,
    {
        let mut accum = init;

        for tree in self.trees.iter().rev() {
            match tree.fold_depth_until_prime_err(&|_, acc, m| fun_merge(acc, m), &fun_base, accum)
            {
                Ok(acc) => accum = acc,
                Err(e) => return Err(e),
            }
        }

        Ok(fun_finish(accum))
    }

    fn fold_chronological<Accum, FunMerge, FunBase>(
        &self,
        init: Accum,
        fun_merge: FunMerge,
        fun_base: FunBase,
    ) -> Accum
    where
        FunMerge: Fn(Accum, &merge::Merge<MergeJob>) -> Accum,
        FunBase: Fn(Accum, &base::Base<BaseJob>) -> Accum,
    {
        self.fold_chronological_until(
            init,
            |acc, a| Continue(fun_merge(acc, a)),
            |acc, d| Continue(fun_base(acc, d)),
            |v| v,
        )
    }

    fn max_trees(&self) -> u64 {
        ((ceil_log2(self.max_base_jobs) + 1) * (self.delay + 1)) + 1
    }

    fn work_for_tree(&self, data_tree: WorkForTree) -> Vec<AvailableJob<BaseJob, MergeJob>> {
        let delay = self.delay + 1;

        // TODO: Not sure if skip(1) is correct below
        let trees = match data_tree {
            WorkForTree::Current => &self.trees[1..],
            WorkForTree::Next => &self.trees,
        };

        // println!("WORK_FOR_TREE len={} delay={}", trees.len(), delay);

        work(trees, delay, self.max_base_jobs)
    }

    /// work on all the level and all the trees
    fn all_work(&self) -> Vec<Vec<AvailableJob<BaseJob, MergeJob>>> {
        let depth = ceil_log2(self.max_base_jobs);
        // TODO: Not sure if it's correct
        let set1 = self.work_for_tree(WorkForTree::Current);
        // let setaaa = self.work_for_tree(WorkForTree::Next);

        // println!(
        //     "ntrees={} delay={} set1={}",
        //     self.trees.len(),
        //     self.delay,
        //     set1.len()
        // );
        // println!("ntrees={} set1={} setaa={}", self.trees.len(), set1.len(), setaaa.len());

        let mut this = self.clone();
        this.trees.reserve(self.delay as usize + 1);

        // println!("set1={:?}", set1.len());

        let mut other_set = Vec::with_capacity(256);
        other_set.push(set1);

        for _ in 0..self.delay + 1 {
            // println!("trees={}", this.trees.len());
            this.trees.insert(0, Tree::create_tree(depth));
            let work = this.work_for_tree(WorkForTree::Current);

            // println!("work={}", work.len());

            if !work.is_empty() {
                other_set.push(work);
            }
        }

        other_set
    }

    // let all_work :
    //     type merge base. (merge, base) t -> (merge, base) Available_job.t list list
    //     =
    //  fun t ->
    //   let depth = Int.ceil_log2 t.max_base_jobs in
    //   Printf.eprintf "ntrees=%d\n%!" (Non_empty_list.length t.trees);
    //   let set1 = work_for_tree t ~data_tree:`Current in
    //   let _, other_sets =
    //     List.fold ~init:(t, [])
    //       (List.init ~f:Fn.id (t.delay + 1))
    //       ~f:(fun (t, work_list) _ ->
    //         Printf.eprintf "trees=%d\n%!" (Non_empty_list.length t.trees);
    //         let trees' = Non_empty_list.cons (create_tree ~depth) t.trees in
    //         let t' = { t with trees = trees' } in
    //         let work = work_for_tree t' ~data_tree:`Current in
    //         Printf.eprintf "work=%d\n%!" (List.length work);
    //         match work_for_tree t' ~data_tree:`Current with
    //         | [] ->
    //             (t', work_list)
    //         | work ->
    //             (t', work :: work_list) )
    //   in
    //   Printf.eprintf "set1=%d\n%!" (List.length set1);
    //   if List.is_empty set1 then List.rev other_sets
    //   else set1 :: List.rev other_sets

    fn work_for_next_update(&self, data_count: u64) -> Vec<Vec<AvailableJob<BaseJob, MergeJob>>> {
        let delay = self.delay + 1;
        let current_tree_space = self.trees[0].available_space() as usize;

        let mut set1 = work(&self.trees[1..], delay, self.max_base_jobs);
        let count = data_count.min(self.max_base_jobs) as usize;

        if current_tree_space < count {
            let mut set2 = work(&self.trees, delay, self.max_base_jobs);
            set2.truncate((count - current_tree_space) * 2);

            [set1, set2].into_iter().filter(|v| !v.is_empty()).collect()
        } else {
            set1.truncate(2 * count);

            if set1.is_empty() {
                vec![]
            } else {
                vec![set1]
            }
        }
    }

    fn free_space_on_current_tree(&self) -> u64 {
        self.trees[0].available_space()
    }

    fn add_merge_jobs(
        &mut self,
        completed_jobs: &[MergeJob],
    ) -> Result<Option<(MergeJob, Vec<BaseJob>)>, String> {
        fn take<T>(slice: &[T], n: usize) -> &[T] {
            slice.get(..n).unwrap_or(slice)
        }

        fn drop<T>(slice: &[T], n: usize) -> &[T] {
            slice.get(n..).unwrap_or(&[])
        }

        if completed_jobs.is_empty() {
            return Ok(None);
        }

        let delay = self.delay + 1;
        let udelay = delay as usize;
        let depth = ceil_log2(self.max_base_jobs);

        let completed_jobs_len = completed_jobs.len();
        let merge_jobs: Vec<_> = completed_jobs.iter().cloned().map(Job::Merge).collect();
        let jobs_required = self.work_for_tree(WorkForTree::Current);

        if merge_jobs.len() > jobs_required.len() {
            return Err(format!(
                "More work than required: Required- {} got- {}",
                jobs_required.len(),
                merge_jobs.len()
            ));
        }

        let curr_tree = &self.trees[0];
        let to_be_updated_trees = &self.trees[1..];

        // (index, (level, njobs))
        let mut stats = BTreeMap::<u64, (u64, usize)>::new();

        let (mut updated_trees, result_opt) = {
            let mut jobs = merge_jobs.as_slice();

            let mut updated_trees = Vec::with_capacity(to_be_updated_trees.len());
            let mut scan_result = None;

            for (i, tree) in to_be_updated_trees.iter().enumerate() {
                // Every nth (n=delay) tree
                if (i % udelay == udelay - 1) && !jobs.is_empty() {
                    let nrequired = tree.required_job_count() as usize;
                    let completed_jobs = take(jobs, nrequired);
                    let i = i as u64;

                    let level = depth - (i / delay);
                    let old = stats.insert(i, (level, completed_jobs.len()));
                    assert!(old.is_none());

                    let (tree, result) = tree.update(
                        completed_jobs,
                        depth - (i / delay),
                        self.curr_job_seq_no.clone(),
                        WeightLens::Merge,
                    )?;

                    updated_trees.push(tree);
                    scan_result = result;
                    jobs = drop(jobs, nrequired);
                } else {
                    updated_trees.push(tree.clone());
                }
            }

            (updated_trees, scan_result)
        };

        for (index, (level, njobs)) in stats.iter().rev() {
            let index = self.trees.len() - *index as usize - 2;

            if result_opt.is_some() && index == 0 {
                mina_core::debug!(
                    "- tree[{:>02}] level={} {:>3} completed jobs, a proof is emitted, tree is removed",
                    index,
                    level,
                    njobs
                );
            } else {
                mina_core::debug!(
                    "- tree[{:>02}] level={} {:>3} completed jobs (DONE)",
                    index,
                    level,
                    njobs
                );
                mina_core::debug!(
                    "           level={} {:>3} new merge jobs (TODO)",
                    level - 1,
                    njobs / 2,
                );
            }
        }

        let (mut updated_trees, result_opt) = {
            let (updated_trees, result_opt) = match result_opt {
                Some(scan_result) if !updated_trees.is_empty() => {
                    let last = updated_trees.pop().unwrap();
                    let tree_data = last.base_jobs();
                    (updated_trees, Some((scan_result, tree_data)))
                }
                _ => (updated_trees, None),
            };

            // TODO: Not sure if priority is same as OCaml here
            if result_opt.is_some()
                || (updated_trees.len() + 1) < self.max_trees() as usize
                    && (completed_jobs_len == jobs_required.len())
            {
                let updated_trees = updated_trees
                    .into_iter()
                    .map(|tree| tree.reset_weights(ResetKind::Merge))
                    .collect();
                (updated_trees, result_opt)
            } else {
                (updated_trees, result_opt)
            }
        };

        updated_trees.insert(0, curr_tree.clone());

        self.trees = updated_trees;

        Ok(result_opt)
    }

    fn add_data(
        &mut self,
        data: Vec<BaseJob>,
        base_kind: impl Fn(&BaseJob) -> usize,
    ) -> Result<(), String> {
        if data.is_empty() {
            return Ok(());
        }

        let data_len = data.len();
        let depth = ceil_log2(self.max_base_jobs);
        let tree = &self.trees[0];

        let base_jobs: Vec<_> = data.into_iter().map(Job::Base).collect();
        let available_space = tree.available_space() as usize;

        if data_len > available_space {
            return Err(format!(
                "Data count ({data_len}) exceeded available space ({available_space})"
            ));
        }

        // OCaml: <https://github.com/MinaProtocol/mina/blob/3b57829f2a8f6028d7c487ab5532900e626f84e3/src/lib/parallel_scan/parallel_scan.ml#L1256-L1267>
        let outstanding = self.work_for_tree(WorkForTree::Current).len().div_ceil(2);
        let remaining_space = available_space - data_len;
        if outstanding > remaining_space {
            return Err(format!(
                "Insufficient jobs: {outstanding} outstanding for the current tree \
                 exceeds the remaining space ({remaining_space})"
            ));
        }

        // println!(
        //     "base_jobs={:?} available_space={:?} depth={:?}",
        //     base_jobs.len(),
        //     available_space,
        //     depth
        // );

        let (tree, _) = tree
            .update(
                &base_jobs,
                depth,
                self.curr_job_seq_no.clone(),
                WeightLens::Base,
            )
            .map_err(|e| format!("Error while adding base jobs to the tree: {e}"))?;

        let bases = tree.base_jobs();
        let nbase = bases.len();

        let updated_trees = if data_len == available_space {
            let new_tree = Tree::create_tree(depth);
            let tree = tree.reset_weights(ResetKind::Both);
            vec![new_tree, tree]
        } else {
            let tree = tree.reset_weights(ResetKind::Merge);
            vec![tree]
        };

        mina_core::debug!(
            "- tree[{:>02}] level=7 {:>3} new base jobs (TODO), total_nbase_jobs={:?}",
            self.trees.len() - 1,
            data_len,
            nbase,
        );

        let max_base_jobs = self.max_base_jobs as usize;

        let mut folded = bases.iter().fold(
            Vec::<(usize, usize)>::with_capacity(max_base_jobs),
            |mut accum, b| {
                let kind = base_kind(b);
                match accum.last_mut() {
                    Some(last) if last.0 == kind => last.1 += 1,
                    _ => accum.push((kind, 1)),
                }
                accum
            },
        );

        let total_folded: usize = folded.iter().map(|(_, n)| *n).sum();

        if total_folded != max_base_jobs {
            folded.push((10, max_base_jobs - total_folded));
        }

        let to_s = |n: usize, s: &str| {
            if n == 1 {
                s.to_string()
            } else {
                format!("{n} {s}")
            }
        };

        let s = folded
            .iter()
            .map(|(kind, n)| match kind {
                0 => to_s(*n, "CMD"),
                1 => to_s(*n, "FT"),
                2 => to_s(*n, "CB"),
                10 => to_s(*n, "EMPTY"),
                _ => panic!(),
            })
            .join("|");

        mina_core::debug!("           level=7 has the following jobs (in this order):");
        mina_core::debug!("           {s}");

        // println!(
        //     "updated_trees={} self_trees={:?}",
        //     updated_trees.len(),
        //     self.trees.len()
        // );

        // println!("WORK1={:?}", work(updated_trees.as_slice(), self.delay + 1, self.max_base_jobs));
        // println!("WORK2={:?}", work(self.trees.as_slice(), self.delay + 1, self.max_base_jobs));

        // self.trees.append(&mut updated_trees);

        // let tail = &self.trees[1..];
        // self.trees = updated_trees.into_iter().zip(tail.iter().cloned().collect()).collect();

        let mut old = std::mem::replace(&mut self.trees, updated_trees);
        old.remove(0);
        self.trees.append(&mut old);

        // println!("WORK3={:?}", work(self.trees.as_slice(), self.delay + 1, self.max_base_jobs));

        Ok(())
    }

    fn reset_seq_no(&mut self) {
        let last = self.trees.last().unwrap();
        let oldest_seq_no = match last.leaves().first() {
            Some(base::Base {
                job: base::Job::Full(base::Record { seq_no, .. }),
                ..
            }) => seq_no.clone(),
            _ => SequenceNumber::zero(),
        };

        let new_seq = |seq: &SequenceNumber| (seq - &oldest_seq_no).incr();

        let fun_merge = |m: &merge::Merge<MergeJob>| match &m.job {
            merge::Job::Full(merge::Record { seq_no, .. }) => m.with_seq_no(new_seq(seq_no)),
            _ => m.clone(),
        };

        let fun_base = |m: &base::Base<BaseJob>| match &m.job {
            base::Job::Full(base::Record { seq_no, .. }) => m.with_seq_no(new_seq(seq_no)),
            _ => m.clone(),
        };

        let mut max_seq = SequenceNumber::zero();
        let mut updated_trees = Vec::with_capacity(self.trees.len());

        for tree in &self.trees {
            use base::{Base, Job::Full, Record};

            let tree = tree.map(fun_merge, fun_base);
            updated_trees.push(tree.clone());

            let leaves = tree.leaves();

            let last = match leaves.last() {
                Some(last) => last,
                None => continue,
            };

            if let Base {
                job: Full(Record { seq_no, .. }),
                ..
            } = last
            {
                max_seq = max_seq.max(seq_no.clone());
            };
        }

        self.curr_job_seq_no = max_seq;
        self.trees = updated_trees;
    }

    fn incr_sequence_no(&mut self) {
        let next_seq_no = self.curr_job_seq_no.incr();

        if next_seq_no.is_u64_max() {
            self.reset_seq_no();
        } else {
            self.curr_job_seq_no = next_seq_no;
        }
    }

    fn update_helper(
        &mut self,
        data: Vec<BaseJob>,
        completed_jobs: Vec<MergeJob>,
        base_kind: impl Fn(&BaseJob) -> usize,
    ) -> Result<Option<(MergeJob, Vec<BaseJob>)>, String> {
        fn split<T>(slice: &[T], n: usize) -> (&[T], &[T]) {
            (
                slice.get(..n).unwrap_or(slice),
                slice.get(n..).unwrap_or(&[]),
            )
        }

        let data_count = data.len() as u64;

        if data_count > self.max_base_jobs {
            return Err(format!(
                "Data count ({}) exceeded maximum ({})",
                data_count, self.max_base_jobs
            ));
        }

        let required_jobs_count = self
            .work_for_next_update(data_count)
            .into_iter()
            .flatten()
            .count();

        {
            let required = required_jobs_count.div_ceil(2);
            let got = completed_jobs.len().div_ceil(2);

            // println!("required={:?} got={:?}", required, got);

            if lacks_work(data.len(), self.max_base_jobs as usize, required, got) {
                return Err(format!(
                    "Insufficient jobs (Data count {data_count}): Required- {required} got- {got}"
                ));
            }
        }

        let delay = self.delay + 1;

        // Increment the sequence number
        self.incr_sequence_no();

        let latest_tree = &self.trees[0];
        let available_space = latest_tree.available_space();

        // Possible that new base jobs is added to a new tree within an
        // update i.e., part of it is added to the first tree and the rest
        // of it to a new tree. This happens when the throughput is not max.
        // This also requires merge jobs to be done on two different set of trees*)

        let (data1, data2) = split(&data, available_space as usize);

        // println!(
        //     "delay={} available_space={} data1={} data2={}",
        //     delay,
        //     available_space,
        //     data1.len(),
        //     data2.len()
        // );

        let required_jobs_for_current_tree =
            work(&self.trees[1..], delay, self.max_base_jobs).len();
        // OCaml: <https://github.com/MinaProtocol/mina/blob/10417b969acfb579df6107cb51756f9a2d611c25/src/lib/parallel_scan/parallel_scan.ml#L1391-L1399>
        if data_count >= available_space && completed_jobs.len() < required_jobs_for_current_tree {
            return Err(format!(
                "Data ({data_count}) fills the current tree with {} of its \
                 {required_jobs_for_current_tree} jobs",
                completed_jobs.len()
            ));
        }
        let (jobs1, jobs2) = split(&completed_jobs, required_jobs_for_current_tree);

        // println!(
        //     "required_jobs_for_current_tree={} jobs1={} jobs2={}",
        //     required_jobs_for_current_tree,
        //     jobs1.len(),
        //     jobs2.len()
        // );

        // TODO: For logs, consider when works are splitted on 2 trees
        mina_core::debug!("scan_state update:");

        // update first set of jobs and data
        let result_opt = self.add_merge_jobs(jobs1)?;
        self.add_data(data1.to_vec(), &base_kind)?;

        if !jobs2.is_empty() || !data2.is_empty() {
            mina_core::debug!("scan_state update: (2nd set of jobs, new transactions didn't fit in latest/current tree)");
        }

        // update second set of jobs and data.
        // This will be empty if all the data fit in the current tree
        self.add_merge_jobs(jobs2)?;
        self.add_data(data2.to_vec(), base_kind)?;

        // update the latest emitted value
        if result_opt.is_some() {
            self.acc.clone_from(&result_opt);
        };

        if self.trees.len() > self.max_trees() as usize {
            return Err(format!(
                "Tree list length ({}) exceeded maximum ({})",
                self.trees.len(),
                self.max_trees()
            ));
        }

        Ok(result_opt)
    }

    /// Fails where OCaml's `update` does. After an error the scan state may be
    /// partly updated, so callers must drop it.
    ///
    /// OCaml: <https://github.com/MinaProtocol/mina/blob/84b8d96954b218f372b93f65a071abf528e6bb61/src/lib/parallel_scan/parallel_scan.ml#L1345-L1425>
    pub fn update(
        &mut self,
        data: Vec<BaseJob>,
        completed_jobs: Vec<MergeJob>,
        base_kind: impl Fn(&BaseJob) -> usize,
    ) -> Result<Option<(MergeJob, Vec<BaseJob>)>, String> {
        self.update_helper(data, completed_jobs, base_kind)
    }

    pub fn all_jobs(&self) -> Vec<Vec<AvailableJob<BaseJob, MergeJob>>> {
        self.all_work()
    }

    pub fn jobs_for_next_update(&self) -> Vec<Vec<AvailableJob<BaseJob, MergeJob>>> {
        self.work_for_next_update(self.max_base_jobs)
    }

    pub fn jobs_for_slots(&self, slots: u64) -> Vec<Vec<AvailableJob<BaseJob, MergeJob>>> {
        self.work_for_next_update(slots)
    }

    pub fn free_space(&self) -> u64 {
        self.max_base_jobs
    }

    pub fn last_emitted_value(&self) -> Option<&(MergeJob, Vec<BaseJob>)> {
        self.acc.as_ref()
    }

    /// All base jobs still held by the trees, including completed jobs, plus
    /// the last emitted tree's jobs. Used only by the replay memory probe.
    #[cfg(feature = "peak-alloc")]
    pub fn retained_base_jobs(&self) -> Vec<BaseJob> {
        let mut jobs: Vec<_> = self.trees.iter().flat_map(Tree::base_jobs).collect();
        if let Some((_, emitted)) = &self.acc {
            jobs.extend(emitted.iter().cloned());
        }
        jobs
    }

    /// Visits every job value the trees hold, completed jobs included, and
    /// the last emitted tree's: what the scan state keeps alive. For memory
    /// accounting (PC1); values shared between scan states are visited in
    /// each.
    pub fn for_each_retained_job(
        &self,
        mut on_base: impl FnMut(&BaseJob),
        mut on_merge: impl FnMut(&MergeJob),
    ) {
        for tree in &self.trees {
            for value in &tree.values {
                match value {
                    Value::Leaf(base) => {
                        if let base::Job::Full(record) = &base.job {
                            on_base(&record.job);
                        }
                    }
                    Value::Node(merge) => match &merge.job {
                        merge::Job::Empty => {}
                        merge::Job::Part(left) => on_merge(left),
                        merge::Job::Full(record) => {
                            on_merge(&record.left);
                            on_merge(&record.right);
                        }
                    },
                }
            }
        }
        if let Some((merge, bases)) = &self.acc {
            on_merge(merge);
            bases.iter().for_each(on_base);
        }
    }

    fn current_job_sequence_number(&self) -> SequenceNumber {
        self.curr_job_seq_no.clone()
    }

    pub fn base_jobs_on_latest_tree(&self) -> impl Iterator<Item = BaseJob> {
        let depth = ceil_log2(self.max_base_jobs);
        let level = depth;

        self.trees[0]
            .jobs_on_level(depth, level)
            .into_iter()
            .filter_map(|job| match job {
                AvailableJob::Base(base) => Some(base),
                AvailableJob::Merge { .. } => None,
            })
    }

    // 0-based indexing, so 0 indicates next-to-latest tree
    pub fn base_jobs_on_earlier_tree(&self, index: usize) -> impl Iterator<Item = BaseJob> {
        let depth = ceil_log2(self.max_base_jobs);
        let level = depth;

        let earlier_trees = &self.trees[1..];

        let base_job = |job| match job {
            AvailableJob::Base(base) => Some(base),
            AvailableJob::Merge { .. } => None,
        };

        match earlier_trees.get(index) {
            None => {
                // Use `Vec::new().into_iter().filter_map` to returns same concrete type
                // than the `Some(_)` branch
                Vec::new().into_iter().filter_map(base_job)
            }
            Some(tree) => tree
                .jobs_on_level(depth, level)
                .into_iter()
                .filter_map(base_job),
        }
    }

    pub fn partition_if_overflowing(&self) -> SpacePartition {
        let cur_tree_space = self.free_space_on_current_tree();

        // Check actual work count because it would be zero initially

        let work_count = self.work_for_tree(WorkForTree::Current).len() as u64;
        let work_count_new_tree = self.work_for_tree(WorkForTree::Next).len() as u64;

        SpacePartition {
            first: (cur_tree_space, work_count),
            second: {
                if cur_tree_space < self.max_base_jobs {
                    let slots = self.max_base_jobs - cur_tree_space;
                    Some((slots, work_count_new_tree.min(2 * slots)))
                } else {
                    None
                }
            },
        }
    }

    pub fn next_on_new_tree(&self) -> bool {
        let curr_tree_space = self.free_space_on_current_tree();
        curr_tree_space == self.max_base_jobs
    }

    pub fn pending_data(&self) -> Vec<Vec<BaseJob>> {
        self.trees.iter().rev().map(Tree::base_jobs).collect()
    }

    // #[cfg(test)]
    fn job_count(&self) -> (f64, f64) {
        use JobStatus::{Done, Todo};

        self.fold_chronological(
            (0.0, 0.0),
            |(ntodo, ndone), merge| {
                use merge::{
                    Job::{Empty, Full, Part},
                    Record,
                };

                let (todo, done) = match &merge.job {
                    Part(_) => (0.5, 0.0),
                    Full(Record { state: Todo, .. }) => (1.0, 0.0),
                    Full(Record { state: Done, .. }) => (0.0, 1.0),
                    Empty => (0.0, 0.0),
                };
                (ntodo + todo, ndone + done)
            },
            |(ntodo, ndone), base| {
                use base::{
                    Job::{Empty, Full},
                    Record,
                };

                let (todo, done) = match &base.job {
                    Empty => (0.0, 0.0),
                    Full(Record { state: Todo, .. }) => (1.0, 0.0),
                    Full(Record { state: Done, .. }) => (0.0, 1.0),
                };

                (ntodo + todo, ndone + done)
            },
        )
    }
}

fn work_to_do<'a, BaseJob, MergeJob, I>(
    trees: I,
    max_base_jobs: u64,
) -> Vec<AvailableJob<BaseJob, MergeJob>>
where
    I: Iterator<Item = &'a Tree<base::Base<BaseJob>, merge::Merge<MergeJob>>>,
    BaseJob: Debug + Clone + 'static,
    MergeJob: Debug + Clone + 'static,
{
    let depth = ceil_log2(max_base_jobs);

    // let trees: Vec<_> = trees.collect();

    // println!("work_to_do length={}", trees.len());

    trees
        // .iter()
        .enumerate()
        .flat_map(|(i, tree)| {
            let level = depth - i as u64;
            tree.jobs_on_level(depth, level)
        })
        .collect()
}

/// Whether `got` bundles of work are too few of the `required` ones to add this
/// much data to `space` places. OCaml subtracts `required` from the space,
/// which can be less: that is negative there and would wrap here.
///
/// OCaml: <https://github.com/MinaProtocol/mina/blob/a58f371aed8dd8a2471a5b544751885e1a7b0360/src/lib/parallel_scan/parallel_scan.ml#L1459-L1467>
pub(crate) fn lacks_work(data: usize, space: usize, required: usize, got: usize) -> bool {
    got < required
        && space
            .checked_sub(required - got)
            .is_none_or(|room| data > room)
}

fn work<'a, BaseJob, MergeJob, I>(
    trees: I,
    delay: u64,
    max_base_jobs: u64,
) -> Vec<AvailableJob<BaseJob, MergeJob>>
where
    I: IntoIterator<Item = &'a Tree<base::Base<BaseJob>, merge::Merge<MergeJob>>>,
    BaseJob: Debug + Clone + 'static,
    MergeJob: Debug + Clone + 'static,
{
    let depth = ceil_log2(max_base_jobs) as usize;
    let delay = delay as usize;

    // println!("WORK_DELAY={}", delay);

    let work_trees = trees
        .into_iter()
        .enumerate()
        .filter_map(|(i, t)| {
            if i % delay == delay - 1 {
                Some(t)
            } else {
                None
            }
        })
        .take(depth + 1);

    work_to_do(work_trees, max_base_jobs)
}

fn take<T>(slice: &[T], n: usize) -> &[T] {
    slice.get(..n).unwrap_or(slice)
}

fn take_at<T>(slice: &[T], skip: usize, n: usize) -> &[T] {
    slice.get(skip..).map(|s| take(s, n)).unwrap_or(&[])
}

pub const fn ceil_log2(n: u64) -> u64 {
    // let ceil_log2 i =
    //   if i <= 0
    //   then raise_s (Sexp.message "[Int.ceil_log2] got invalid input" [ "", sexp_of_int i ]);
    //   if i = 1 then 0 else num_bits - clz (i - 1)

    assert!(n > 0);
    if n == 1 {
        0
    } else {
        u64::BITS as u64 - (n - 1).leading_zeros() as u64
    }
}

fn flatten<T>(v: Vec<Vec<T>>) -> Vec<T> {
    v.into_iter().flatten().collect()
}

// #[cfg(test)]
fn assert_job_count<B, M>(
    s1: &ParallelScan<B, M>,
    s2: &ParallelScan<B, M>,
    completed_job_count: f64,
    base_job_count: f64,
    value_emitted: bool,
) where
    B: Debug + Clone + 'static,
    M: Debug + Clone + 'static,
{
    // println!("s1={:#?}", s1);
    // println!("s2={:?}", s2);

    let (todo_before, done_before) = s1.job_count();
    let (todo_after, done_after) = s2.job_count();

    // println!(
    //     "before todo={:?} done={:?}",
    //     s1.job_count().0,
    //     s1.job_count().1
    // );
    // println!(
    //     "after  todo={:?} done={:?}",
    //     s2.job_count().0,
    //     s2.job_count().1
    // );

    // ordered list of jobs that is actually called when distributing work
    let all_jobs = flatten(s2.all_jobs());

    // list of jobs

    let all_jobs_expected_count = s2
        .trees
        .iter()
        .fold(Vec::with_capacity(s2.trees.len()), |mut acc, tree| {
            let mut records = tree.jobs_records();
            acc.append(&mut records);
            acc
        })
        .into_iter()
        .filter(|job| {
            matches!(
                job,
                Job::Base(base::Record {
                    state: JobStatus::Todo,
                    ..
                }) | Job::Merge(merge::Record {
                    state: JobStatus::Todo,
                    ..
                })
            )
        })
        .count();

    // println!(
    //     "all_jobs={} all_jobs_expected={}",
    //     all_jobs.len(),
    //     all_jobs_expected_count
    // );

    assert_eq!(all_jobs.len(), all_jobs_expected_count);

    let expected_todo_after = {
        let new_jobs = if value_emitted {
            (completed_job_count - 1.0) / 2.0
        } else {
            completed_job_count / 2.0
        };
        todo_before + base_job_count - completed_job_count + new_jobs
    };

    let expected_done_after = {
        let jobs_from_delete_tree = if value_emitted {
            ((2 * s1.max_base_jobs) - 1) as f64
        } else {
            0.0
        };
        done_before + completed_job_count - jobs_from_delete_tree
    };

    assert_eq!(todo_after, expected_todo_after);
    assert_eq!(done_after, expected_done_after);
}

fn test_update<B, M>(
    s1: &ParallelScan<B, M>,
    data: Vec<B>,
    completed_jobs: Vec<M>,
) -> (Option<(M, Vec<B>)>, ParallelScan<B, M>)
where
    B: Debug + Clone + 'static,
    M: Debug + Clone + 'static,
{
    let mut s2 = s1.clone();
    let result_opt = s2
        .update(data.clone(), completed_jobs.clone(), |_| 0)
        .unwrap();
    // Every scan state an update makes has the shape the parts a peer or a
    // store bring are checked for.
    assert_eq!(s2.check_shape(), Ok(()));

    assert_job_count(
        s1,
        &s2,
        completed_jobs.len() as f64,
        data.len() as f64,
        result_opt.is_some(),
    );
    (result_opt, s2)
}

fn int_to_string(u: &usize) -> String {
    u.to_string()
}

// fn sint_to_string(i: &i64) -> String {
//     i.to_string()
// }

fn sint_to_string(buffer: &mut Vec<u8>, i: &i64) {
    write!(buffer, "{}", i).unwrap();
}

fn hash(state: &ParallelScan<i64, i64>) -> String {
    hex::encode(state.hash(sint_to_string, sint_to_string))
}

#[cfg(test)]
mod tests {
    use std::{
        array,
        sync::{
            atomic::{AtomicBool, Ordering::Relaxed},
            mpsc::{sync_channel, Receiver, SyncSender},
        },
    };

    use mina_core::thread;
    use rand::Rng;

    use super::*;

    /// Trees the hash doesn't see: trees holding only done base jobs, and
    /// trees of another depth, keep the scan state's hash but fail the shape
    /// check. With more trees than an update leaves, the next update panics.
    #[test]
    fn trees_the_hash_does_not_see_fail_the_shape_check() {
        let mut state = ParallelScan::<i64, i64>::empty(8, 2);
        assert_eq!(state.check_shape(), Ok(()));
        state.update(vec![1; 8], vec![], |_| 0).unwrap();
        assert_eq!(state.trees.len(), 2);
        assert_eq!(state.check_shape(), Ok(()));
        let done = Tree {
            values: vec![Value::Leaf(base::Base {
                weight: Weight { base: 1, merge: 0 },
                job: base::Job::Full(base::Record {
                    job: 7,
                    seq_no: SequenceNumber::new(1),
                    state: JobStatus::Done,
                }),
            })]
            .into(),
        };

        let mut shallow = state.clone();
        shallow.trees.push(done.clone());
        assert_eq!(hash(&shallow), hash(&state));
        assert_eq!(
            shallow.check_shape(),
            Err("tree 2 is not a complete tree of depth 3".into())
        );

        let mut more = state.clone();
        while more.trees.len() as u64 <= more.max_trees() {
            more.trees.push(done.clone());
        }
        assert_eq!(hash(&more), hash(&state));
        assert_eq!(
            more.check_shape(),
            Err(format!("14 trees, not 1 to {}", more.max_trees()))
        );
        assert_eq!(
            more.clone().update(vec![1], vec![], |_| 0),
            Err(format!(
                "Tree list length (14) exceeded maximum ({})",
                more.max_trees()
            ))
        );

        let mut misplaced = state.clone();
        let mut values: Vec<_> = misplaced.trees[0].values.iter().cloned().collect();
        values.swap(0, 14);
        misplaced.trees[0] = Tree {
            values: values.into(),
        };
        assert!(misplaced.check_shape().is_err());

        // Nor does the hash see which jobs of a level are done.
        for _ in 0..2 {
            state.update(vec![1; 8], vec![], |_| 0).unwrap();
        }
        state.update(vec![1; 6], vec![1; 6], |_| 0).unwrap();
        assert_eq!(state.check_shape(), Ok(()));
        let mut swapped = state.clone();
        let oldest = swapped.trees.len() - 1;
        let mut values: Vec<_> = swapped.trees[oldest].values.iter().cloned().collect();
        values.swap(7 + 5, 7 + 6);
        swapped.trees[oldest] = Tree {
            values: values.into(),
        };
        assert_eq!(hash(&swapped), hash(&state));
        assert_eq!(
            swapped.check_shape(),
            Err(format!("the jobs of tree {oldest} are out of order"))
        );
    }

    /// Every tree of four base jobs, against the ones `update` can leave.
    ///
    /// OCaml: <https://github.com/MinaProtocol/mina/blob/e0a6daa8c9144adb0d84cfa087d297958c1d1b3d/src/lib/parallel_scan/parallel_scan.ml#L768-L813>
    #[test]
    fn only_trees_that_jobs_in_order_leave_are_accepted() {
        const LEAVES: usize = 4;
        const NODES: usize = 2 * LEAVES - 1;
        // Merge jobs are Empty, Part, Todo or Done, and base jobs Empty, Todo
        // or Done.
        const EMPTY: usize = 0;
        const PART: usize = 1;
        const TODO: usize = 2;
        const DONE: usize = 3;
        let tree = |jobs: &[usize; NODES]| -> Tree<base::Base<i64>, merge::Merge<i64>> {
            let weight = Weight { base: 0, merge: 0 };
            let record = |job: usize| match job {
                TODO => JobStatus::Todo,
                DONE => JobStatus::Done,
                _ => unreachable!(),
            };
            let seq_no = SequenceNumber::new(1);
            let values: Vec<_> = jobs
                .iter()
                .enumerate()
                .map(|(index, job)| {
                    if index < LEAVES - 1 {
                        Value::Node(merge::Merge {
                            weight: (weight.clone(), weight.clone()),
                            job: match *job {
                                EMPTY => merge::Job::Empty,
                                PART => merge::Job::Part(1),
                                job => merge::Job::Full(merge::Record {
                                    left: 1,
                                    right: 1,
                                    seq_no: seq_no.clone(),
                                    state: record(job),
                                }),
                            },
                        })
                    } else {
                        Value::Leaf(base::Base {
                            weight: weight.clone(),
                            job: match *job {
                                EMPTY => base::Job::Empty,
                                job => base::Job::Full(base::Record {
                                    job: 1,
                                    seq_no: seq_no.clone(),
                                    state: record(job),
                                }),
                            },
                        })
                    }
                })
                .collect();
            Tree {
                values: values.into(),
            }
        };

        // What is left after each job, with done merges as they are and as
        // serialization leaves them.
        let mut expected = BTreeSet::new();
        let mut jobs = [EMPTY; NODES];
        let mut keep = |jobs: &[usize; NODES]| {
            let done: Vec<_> = (0..LEAVES - 1).filter(|i| jobs[*i] == DONE).collect();
            for dropped in 0..1 << done.len() {
                let mut jobs = *jobs;
                for (bit, index) in done.iter().enumerate() {
                    if dropped & (1 << bit) != 0 {
                        jobs[*index] = EMPTY;
                    }
                }
                expected.insert(jobs);
            }
        };
        keep(&jobs);
        for leaf in LEAVES - 1..NODES {
            jobs[leaf] = TODO;
            keep(&jobs);
        }
        for level in (1..=2).rev() {
            for index in btree::range_at_depth(level) {
                jobs[index] = DONE;
                let parent = btree::parent(index).unwrap();
                jobs[parent] = if jobs[parent] == EMPTY { PART } else { TODO };
                keep(&jobs);
            }
        }

        let mut accepted = BTreeSet::new();
        let kinds = |index| if index < LEAVES - 1 { 4 } else { 3 };
        let count: usize = (0..NODES).map(kinds).product();
        for mut n in 0..count {
            let mut jobs = [EMPTY; NODES];
            for (index, job) in jobs.iter_mut().enumerate() {
                *job = match (n % kinds(index), kinds(index)) {
                    (0, 3) => EMPTY,
                    (kind, 3) => kind + 1,
                    (kind, _) => kind,
                };
                n /= kinds(index);
            }
            if tree(&jobs).has_jobs_in_order(LEAVES) {
                accepted.insert(jobs);
            }
        }
        assert_eq!(count, 5184);
        assert_eq!(accepted, expected);
    }

    #[test]
    fn more_required_work_than_places_is_too_much_for_no_data_too() {
        // As OCaml's `got < required && data > space - required + got`.
        for (data, space, required, got) in itertools::iproduct!(0..6, 0..6, 0..9, 0..9) {
            let [d, s, r, g] = [data, space, required, got].map(|n: usize| n as i64);
            let expected = g < r && d > s - r + g;
            assert_eq!(lacks_work(data, space, required, got), expected);
        }
        assert!(lacks_work(0, 128, 129, 0));
        assert!(!lacks_work(0, 128, 129, 1));
        assert!(lacks_work(usize::MAX, usize::MAX, 2, 1));
    }

    /// A block must do the jobs of the tree it fills. Otherwise they stay
    /// behind, and no later block can do them.
    #[test]
    fn data_that_fills_a_tree_needs_all_its_jobs() {
        // Eight places in a tree. The fourth tree opens the first one's jobs.
        let mut state = ParallelScan::<i64, i64>::empty(8, 2);
        for _ in 0..3 {
            state.update(vec![1; 8], vec![], |_| 0).unwrap();
        }
        assert_eq!(state.work_for_tree(WorkForTree::Current).len(), 8);
        let update = |state: &ParallelScan<i64, i64>, data: usize, jobs: usize| {
            let mut state = state.clone();
            state
                .update(vec![1; data], vec![1; jobs], |_| 0)
                .map(|_| state)
        };

        // A bundle of two jobs for each two places.
        let mut state = update(&state, 6, 6).unwrap();
        assert_eq!(state.partition_if_overflowing().first, (2, 2));
        assert_eq!(state.check_shape(), Ok(()));

        // Half of a bundle counts as one, but leaves a job undone.
        for data in 2..=3 {
            assert_eq!(
                update(&state, data, 1).map(|_| ()),
                Err(format!(
                    "Data ({data}) fills the current tree with 1 of its 2 jobs"
                ))
            );
        }
        assert_eq!(update(&state, 2, 2).unwrap().check_shape(), Ok(()));
        // The last place can wait for the bundle.
        assert!(update(&state, 1, 0).is_ok());

        // One place can't take two bundles.
        state = ParallelScan::<i64, i64>::empty(8, 2);
        for _ in 0..3 {
            state.update(vec![1; 8], vec![], |_| 0).unwrap();
        }
        let state = update(&state, 6, 4).unwrap();
        assert_eq!(state.partition_if_overflowing().first, (2, 4));
        assert_eq!(
            update(&state, 1, 0).map(|_| ()),
            Err(
                "Insufficient jobs: 2 outstanding for the current tree exceeds \
                 the remaining space (1)"
                    .into()
            )
        );
        assert!(update(&state, 1, 2).is_ok());
    }

    #[test]
    fn status_404_metrics_count_todo_and_keep_oldest_first() {
        // OCaml Parallel_scan: fill an eight-leaf tree, then a half tree.
        // No completed work: every occupied leaf is Todo, no merges exist.
        let mut scan = ParallelScan::<usize, usize>::empty(8, 2);
        assert_eq!(scan.tree_metrics(), vec![(8, 0, 0)]);
        scan.update((0..8).collect(), vec![], |_| 0).unwrap();
        assert_eq!(scan.tree_metrics(), vec![(0, 8, 0), (8, 0, 0)]);
        scan.update((8..12).collect(), vec![], |_| 0).unwrap();
        assert_eq!(scan.tree_metrics(), vec![(0, 8, 0), (4, 4, 0)]);
    }

    fn review_snapshot(state: &ParallelScan<i64, i64>) -> String {
        let mut result = format!("{state:?}");
        // Debug deliberately omits payloads, and hashing ignores Done merges.
        // Include every retained payload when checking historical isolation.
        for tree in &state.trees {
            for value in &tree.values {
                match value {
                    Value::Leaf(base) => {
                        if let base::Job::Full(record) = &base.job {
                            result.push_str(&format!("base:{};", record.job));
                        }
                    }
                    Value::Node(merge) => match &merge.job {
                        merge::Job::Full(record) => {
                            result.push_str(&format!("merge:{},{};", record.left, record.right));
                        }
                        merge::Job::Part(left) => result.push_str(&format!("part:{left};")),
                        merge::Job::Empty => (),
                    },
                }
            }
        }
        result
    }

    #[test]
    fn review_changed_resets_renumber_and_lean_keep_snapshot() {
        let mut state = ParallelScan::<i64, i64>::empty(64, 0);
        state.trees[0] = Tree::create_tree_for_level(
            -1,
            6,
            merge::Job::Full(merge::Record {
                left: 2,
                right: 3,
                seq_no: SequenceNumber(12),
                state: JobStatus::Done,
            }),
            base::Job::Full(base::Record {
                job: 1,
                seq_no: SequenceNumber(10),
                state: JobStatus::Todo,
            }),
        );
        // Deliberately stale weights force each reset mode to write.
        for index in 0..state.trees[0].values.len() {
            match &mut state.trees[0].values[index] {
                Value::Leaf(base) => {
                    base.weight = Weight {
                        base: 99,
                        merge: 99,
                    }
                }
                Value::Node(merge) => {
                    merge.weight = (
                        Weight {
                            base: 99,
                            merge: 99,
                        },
                        Weight {
                            base: 99,
                            merge: 99,
                        },
                    )
                }
            }
        }
        let snapshot = state.clone();
        let before = review_snapshot(&snapshot);
        for kind in [ResetKind::Base, ResetKind::Merge, ResetKind::Both] {
            let reset = state.trees[0].reset_weights(kind);
            assert_ne!(format!("{reset:?}"), format!("{:?}", state.trees[0]));
            assert_eq!(review_snapshot(&snapshot), before);
        }
        let lean = state.with_leaner_trees();
        assert_ne!(review_snapshot(&lean), before);
        assert_eq!(review_snapshot(&snapshot), before);
        let _ = hash(&state);
        assert_eq!(review_snapshot(&snapshot), before);
        state.reset_seq_no();
        assert_ne!(review_snapshot(&state), before);
        assert_eq!(review_snapshot(&snapshot), before);
    }

    // Relational isolation checks: snapshots are compared to their own pre-write
    // values, not used as protocol expected-value fixtures.
    #[test]
    fn review_clone_isolation_across_scan_operations() {
        for capacity in [2, 16, 32, 64] {
            let mut state = ParallelScan::<i64, i64>::empty(capacity, 0);
            let mut history = Vec::new();
            for step in 0..40 {
                let before = review_snapshot(&state);
                history.push((state.clone(), before.clone()));
                let count = if step % 3 == 0 { 1 } else { capacity };
                let jobs = flatten(state.work_for_next_update(count));
                let done = jobs.iter().map(job_done).collect();
                state.update(vec![1; count as usize], done, |_| 0).unwrap();
                for (snapshot, expected) in &history {
                    assert_eq!(&review_snapshot(snapshot), expected);
                }
                let before = review_snapshot(&state);
                for tree in &state.trees {
                    for kind in [ResetKind::Base, ResetKind::Merge, ResetKind::Both] {
                        let snapshot = tree.clone();
                        let expected = format!("{snapshot:?}");
                        let reset = tree.reset_weights(kind);
                        assert_eq!(format!("{snapshot:?}"), expected);
                        drop(reset);
                    }
                    let (unchanged, result) = tree
                        .update(
                            &[],
                            ceil_log2(capacity),
                            SequenceNumber(99),
                            WeightLens::Base,
                        )
                        .unwrap();
                    assert!(result.is_none());
                    assert_eq!(format!("{unchanged:?}"), format!("{tree:?}"));
                }
                let mut renumbered = state.clone();
                renumbered.reset_seq_no();
                let lean = state.with_leaner_trees();
                assert_eq!(hash(&state), hash(&lean));
                assert_eq!(review_snapshot(&state), before);
            }
        }
    }

    #[test]
    fn test_ceil_log2() {
        for a in 1..50u64 {
            let v = (a as f32).log2().ceil() as u64;
            let w = ceil_log2(a);
            // println!("{} {} {}", a, v, w);
            assert_eq!(v, w);
        }
    }

    // Make sure that sha256 produces same result when data is splitted or not
    #[test]
    fn test_sha256() {
        let array: [u8; 2 * 1024] = array::from_fn(|i| (i % 256) as u8);
        let mut slice = &array[..];

        let mut sha256 = sha2::Sha256::new();
        for byte in slice.iter().copied() {
            sha256.update(&[byte][..]);
        }
        let first = sha256.finalize();

        let mut sha256 = sha2::Sha256::new();
        let mut n = 1;
        while !slice.is_empty() {
            sha256.update(slice.get(..n).unwrap_or(slice));
            slice = slice.get(n..).unwrap_or(&[]);

            n += 2;
        }
        let second = sha256.finalize();

        assert_eq!(first, second);
    }

    #[test]
    fn test_range_at_depth() {
        let ranges: Vec<_> = (0..10u64).map(btree::range_at_depth).collect();

        assert_eq!(
            ranges,
            [
                0..1,
                1..3,
                3..7,
                7..15,
                15..31,
                31..63,
                63..127,
                127..255,
                255..511,
                511..1023,
            ]
        );
    }

    /// <https://github.com/MinaProtocol/mina/blob/2ee6e004ba8c6a0541056076aab22ea162f7eb3a/src/lib/parallel_scan/parallel_scan.ml#L1525>
    #[test]
    fn always_max_base_jobs() {
        const MAX_BASE_JOS: u64 = 512;

        // let int_to_string = |i: &usize| i.to_string();

        // let state = ParallelScan::<usize, usize>::empty(8, 3);
        // println!("STATE len={:?} ={:#?}", state.trees.len(), state);
        // println!("hash={:?}", hash(&state));

        let mut state = ParallelScan::<usize, usize>::empty(MAX_BASE_JOS, 3);
        let mut expected_result: Vec<Vec<usize>> = vec![];

        // println!("hash={:?}", hex::encode(state.hash(int_to_string, int_to_string)));
        // println!("hash={:?}", state.hash(int_to_string, int_to_string));

        for i in 0..100 {
            println!("####### LOOP {:?} #########", i);

            let data: Vec<_> = (0..MAX_BASE_JOS as usize).map(|j| i + j).collect();

            expected_result.push(data.clone());

            let work: Vec<_> = state
                .work_for_next_update(data.len() as u64)
                .into_iter()
                .flatten()
                .collect();

            let new_merges: Vec<_> = work
                .iter()
                .map(|job| match job {
                    AvailableJob::Base(i) => *i,
                    AvailableJob::Merge { left, right } => *left + *right,
                })
                .collect();

            println!("work={:?} new_merges={:?}", work.len(), new_merges.len());
            // println!("hash_s1={:?}", hash(&state));

            // let mut s2 = state.clone();
            // let result_opt = s2.update(data.clone(), new_merges.clone()).unwrap();
            // println!("hash_s2={:?}", hash(&s2));

            let (result_opt, s) = test_update(&state, data, new_merges);

            // assert!(result_opt.is_none());

            let (expected_result_, remaining_expected_results) = {
                match result_opt {
                    None => ((0, vec![]), expected_result.clone()),
                    Some(ref r) => {
                        println!("RESULT_OPT.0={} len={}", r.0, r.1.len());
                        // println!("expected_result={:?}", expected_result);
                        // Printf.eprintf "RESULT_OPT.0=%d len=%d\n%!" a (List.length l);
                        if expected_result.is_empty() {
                            ((0, vec![]), vec![])
                        } else {
                            let first = expected_result[0].clone();
                            let sum: usize = first.iter().sum();

                            ((sum, first), expected_result[1..].to_vec())
                        }
                    }
                }
            };

            assert_eq!(
                result_opt.as_ref().unwrap_or(&expected_result_),
                &expected_result_
            );

            expected_result = remaining_expected_results;
            state = s;
        }
    }

    /// <https://github.com/MinaProtocol/mina/blob/2ee6e004ba8c6a0541056076aab22ea162f7eb3a/src/lib/parallel_scan/parallel_scan.ml#L1562>
    #[test]
    fn random_base_jobs() {
        const MAX_BASE_JOS: usize = 512;

        let mut state = ParallelScan::<usize, usize>::empty(MAX_BASE_JOS as u64, 3);
        let mut rng = rand::thread_rng();
        let expected_result = (MAX_BASE_JOS, vec![1usize; MAX_BASE_JOS]);

        for _ in 0..1_000 {
            let mut data = vec![1; rng.gen_range(0..=30)];
            data.truncate(MAX_BASE_JOS);
            let data_len = data.len();

            println!("list_length={}", data_len);

            let work: Vec<_> = state
                .work_for_next_update(data_len as u64)
                .into_iter()
                .flatten()
                .take(data_len * 2)
                .collect();
            let new_merges: Vec<_> = work
                .iter()
                .map(|job| match job {
                    AvailableJob::Base(i) => *i,
                    AvailableJob::Merge { left, right } => left + right,
                })
                .collect();

            let (result_opt, s) = test_update(&state, data, new_merges);

            assert_eq!(
                result_opt.as_ref().unwrap_or(&expected_result),
                &expected_result
            );

            state = s;
        }
    }

    fn gen<FunDone, FunAcc>(fun_job_done: FunDone, fun_acc: FunAcc) -> ParallelScan<i64, i64>
    where
        FunDone: Fn(&AvailableJob<i64, i64>) -> i64,
        FunAcc: Fn(Option<(i64, Vec<i64>)>, (i64, Vec<i64>)) -> Option<(i64, Vec<i64>)>,
    {
        let mut rng = rand::thread_rng();

        let depth = rng.gen_range(2..5);
        let delay = rng.gen_range(0..=3);

        let max_base_jobs = 2u64.pow(depth);

        let mut s = ParallelScan::<i64, i64>::empty(max_base_jobs, delay);

        let ndatas = rng.gen_range(2..=20);
        let datas: Vec<Vec<i64>> = (1..ndatas)
            .map(|_| {
                std::iter::repeat_with(|| rng.gen())
                    .take(max_base_jobs as usize)
                    .collect()
            })
            .collect();

        // let datas = vec![
        //     // vec![-58823712978749242i64 as i64, 25103, 33363641, -1611555993190i64 as i64]
        //     // std::iter::repeat_with(|| rng.gen_range(0..1000))
        //     std::iter::repeat_with(|| rng.gen())
        //     // std::iter::repeat_with(|| 1)
        //         .take(max_base_jobs as usize)
        //         .collect::<Vec<_>>()
        // ];

        for data in datas {
            println!("ndata={}", data.len());

            let jobs = flatten(s.work_for_next_update(data.len() as u64));

            let jobs_done: Vec<i64> = jobs.iter().map(&fun_job_done).collect();

            println!("jobs_donea={}", jobs_done.len());

            let old_tuple = s.acc.clone();

            let res_opt = s.update(data, jobs_done, |_| 0).unwrap();
            assert_eq!(s.check_shape(), Ok(()));

            if let Some(res) = res_opt {
                let tuple = if old_tuple.is_some() {
                    old_tuple
                } else {
                    s.acc.clone()
                };

                s.acc = fun_acc(tuple, res);
            }
            println!("s.acc.is_some={:?}", s.acc.is_some());
        }

        s
    }

    fn fun_merge_up(
        state: Option<(i64, Vec<i64>)>,
        mut x: (i64, Vec<i64>),
    ) -> Option<(i64, Vec<i64>)> {
        let mut acc = state?;
        acc.1.append(&mut x.1);
        Some((acc.0.wrapping_add(x.0), acc.1))
    }

    /// A receiver given trees without their `Done` merge jobs, as OCaml and
    /// the staged ledger stream send them, continues as the sender does: the
    /// same available and next-update jobs, the same emitted proofs and the
    /// same hash, through many tree emissions. The lean copy is made lean
    /// again before every update, so every intermediate state is covered.
    #[test]
    fn leaner_trees_continue_like_full_trees() {
        let mut emitted = 0;
        for max_base_jobs in [2, 16, 64] {
            for delay in [0, 1, 2] {
                let mut full = ParallelScan::<i64, i64>::empty(max_base_jobs, delay);
                let mut lean = full.clone();
                for step in 0..120 {
                    lean = lean.with_leaner_trees();
                    assert_eq!(hash(&full), hash(&lean));
                    assert_eq!(
                        format!("{:?}", full.all_jobs()),
                        format!("{:?}", lean.all_jobs())
                    );
                    assert_eq!(
                        format!("{:?}", full.jobs_for_next_update()),
                        format!("{:?}", lean.jobs_for_next_update())
                    );

                    let count = match step % 4 {
                        0 => 1,
                        1 => max_base_jobs / 2,
                        _ => max_base_jobs,
                    };
                    let jobs = flatten(full.work_for_next_update(count));
                    let done: Vec<i64> = jobs.iter().map(job_done).collect();
                    let data = vec![step as i64; count as usize];
                    let from_full = full.update(data.clone(), done.clone(), |_| 0).unwrap();
                    let from_lean = lean.update(data, done, |_| 0).unwrap();
                    assert_eq!(from_full, from_lean);
                    assert_eq!(full.last_emitted_value(), lean.last_emitted_value());
                    assert_eq!(hash(&full), hash(&lean));
                    emitted += usize::from(from_full.is_some());
                }
            }
        }
        // 1080 updates emit 639 results.
        assert_eq!(emitted, 639);
    }

    fn job_done(job: &AvailableJob<i64, i64>) -> i64 {
        match job {
            AvailableJob::Base(x) => *x,
            // AvailableJob::Merge { left, right } => left + right,
            AvailableJob::Merge { left, right } => {
                // let left = *left as i64;
                // let right = *right as i64;
                left.wrapping_add(*right)
                // left + right
            }
        }
    }

    /// scan (+) over ints
    ///
    /// <https://github.com/MinaProtocol/mina/blob/2ee6e004ba8c6a0541056076aab22ea162f7eb3a/src/lib/parallel_scan/parallel_scan.ml#L1677>
    #[test]
    fn split_on_if_enqueuing_onto_the_next_queue() {
        let mut rng = rand::thread_rng();

        let p = 4;
        let max_base_jobs = 2u64.pow(p);

        for _ in 0..100000 {
            let state = ParallelScan::<i64, i64>::empty(max_base_jobs, 1);
            println!("hash_state={:?}", hash(&state));
            let i = rng.gen_range(0..max_base_jobs);

            let data: Vec<i64> = (0..i as i64).collect();

            let partition = state.partition_if_overflowing();
            let jobs = flatten(state.work_for_next_update(data.len() as u64));

            let jobs_done: Vec<i64> = jobs.iter().map(job_done).collect();

            let tree_count_before = state.trees.len();

            let (_, s) = test_update(&state, data, jobs_done);

            println!("second={:?}", partition.second.is_some());

            match partition.second {
                None => {
                    let tree_count_after = s.trees.len();
                    let expected_tree_count = if partition.first.0 == i {
                        tree_count_before + 1
                    } else {
                        tree_count_before
                    };
                    assert_eq!(tree_count_after, expected_tree_count);
                }
                Some(_) => {
                    let tree_count_after = s.trees.len();
                    let expected_tree_count = if i > partition.first.0 {
                        tree_count_before + 1
                    } else {
                        tree_count_before
                    };
                    assert_eq!(tree_count_after, expected_tree_count);
                }
            }
        }
    }

    /// <https://github.com/MinaProtocol/mina/blob/2ee6e004ba8c6a0541056076aab22ea162f7eb3a/src/lib/parallel_scan/parallel_scan.ml#L1722>
    #[test]
    fn sequence_number_reset() {
        let p = 3;
        let max_base_jobs = 2u64.pow(p);

        let jobs = |state: &ParallelScan<i64, i64>| -> Vec<Vec<Job<base::Record<i64>, merge::Record<i64>>>> {
            state.trees.iter().map(|t| t.jobs_records()).rev().collect()
        };

        let verify_sequence_number = |state: &ParallelScan<i64, i64>| {
            let mut state = state.clone();
            state.reset_seq_no();

            let jobs_list = jobs(&state);

            let depth = ceil_log2(max_base_jobs + 1);

            for (i, jobs) in jobs_list.iter().enumerate() {
                // each tree has jobs up till a level below the older tree
                //  and have the following sequence numbers after reset
                //             4
                //         3       3
                //       2   2   2   2
                //      1 1 1 1 1 1 1 1

                let cur_levels = depth - i as u64;

                let seq_sum = (0..cur_levels).fold(0, |acc, j| {
                    let j = j + i as u64;
                    acc + (2u64.pow(j as u32) * (depth - j))
                });

                let offset = i as u64;

                let sum_of_all_seq_numbers: u64 = jobs
                    .iter()
                    .map(|job| match job {
                        Job::Base(base::Record { seq_no, .. }) => seq_no.0 - offset,
                        Job::Merge(merge::Record { seq_no, .. }) => seq_no.0 - offset,
                    })
                    .sum();

                dbg!(sum_of_all_seq_numbers, seq_sum);
                assert_eq!(sum_of_all_seq_numbers, seq_sum);
            }
        };

        let mut state = ParallelScan::<i64, i64>::empty(max_base_jobs, 0);
        let mut counter = 0;

        for _ in 0..50 {
            let jobs = flatten(state.jobs_for_next_update());
            let jobs_done: Vec<_> = jobs.iter().map(job_done).collect();
            let data: Vec<i64> = (0..max_base_jobs as i64).collect();

            let (res_opt, s) = test_update(&state, data, jobs_done);

            state = s;

            if res_opt.is_some() {
                if counter > p {
                    verify_sequence_number(&state);
                } else {
                    counter += 1;
                }
            };
        }

        assert_eq!(
            hash(&state),
            "931a0dc0a488289000c195ae361138cc713deddc179b5d22bfa6344508d0cfb5"
        );
    }

    fn step_on_free_space<F, FAcc, B, M>(
        state: &mut ParallelScan<B, M>,
        w: &SyncSender<Option<(M, Vec<B>)>>,
        mut ds: Vec<B>,
        f: F,
        f_acc: FAcc,
    ) where
        F: Fn(&AvailableJob<B, M>) -> M,
        FAcc: Fn(Option<(M, Vec<B>)>, (M, Vec<B>)) -> Option<(M, Vec<B>)>,
        B: Debug + Clone + 'static,
        M: Debug + Clone + 'static,
    {
        loop {
            let data = take(&ds, state.max_base_jobs as usize);

            let jobs = flatten(state.work_for_next_update(data.len() as u64));
            let jobs_done: Vec<_> = jobs.iter().map(&f).collect();

            let old_tuple = state.acc.clone();

            let (res_opt, mut s) = test_update(state, data.to_vec(), jobs_done);

            let s = match res_opt {
                Some(x) => {
                    let tuple = if old_tuple.is_some() {
                        f_acc(old_tuple, x)
                    } else {
                        s.acc.clone()
                    };
                    s.acc = tuple;
                    s
                }
                None => s,
            };

            w.send(s.acc.clone()).unwrap();

            *state = s;

            let rem_ds = ds.get(state.max_base_jobs as usize..).unwrap_or(&[]);

            if rem_ds.is_empty() {
                return;
            } else {
                ds = rem_ds.to_vec();
            }
        }
    }

    fn do_steps<F, FAcc, B, M>(
        state: &mut ParallelScan<B, M>,
        recv: &Receiver<B>,
        f: F,
        f_acc: FAcc,
        w: SyncSender<Option<(M, Vec<B>)>>,
    ) where
        F: Fn(&AvailableJob<B, M>) -> M,
        FAcc: Fn(Option<(M, Vec<B>)>, (M, Vec<B>)) -> Option<(M, Vec<B>)>,
        B: Debug + Clone + 'static,
        M: Debug + Clone + 'static,
    {
        let data = recv.recv().unwrap();
        step_on_free_space(state, &w, vec![data], &f, &f_acc);
    }

    fn scan<F, FAcc, B, M>(
        s: &mut ParallelScan<B, M>,
        data: &Receiver<B>,
        f: F,
        f_acc: FAcc,
    ) -> Receiver<Option<(M, Vec<B>)>>
    where
        F: Fn(&AvailableJob<B, M>) -> M,
        FAcc: Fn(Option<(M, Vec<B>)>, (M, Vec<B>)) -> Option<(M, Vec<B>)>,
        B: Debug + Clone + 'static,
        M: Debug + Clone + 'static,
    {
        let (send, rec) = std::sync::mpsc::sync_channel::<Option<(M, Vec<B>)>>(1);
        do_steps(s, data, f, f_acc, send);
        rec
    }

    fn step_repeatedly<F, FAcc, B, M>(
        state: &mut ParallelScan<B, M>,
        data: &Receiver<B>,
        f: F,
        f_acc: FAcc,
    ) -> Receiver<Option<(M, Vec<B>)>>
    where
        F: Fn(&AvailableJob<B, M>) -> M,
        FAcc: Fn(Option<(M, Vec<B>)>, (M, Vec<B>)) -> Option<(M, Vec<B>)>,
        B: Debug + Clone + 'static,
        M: Debug + Clone + 'static,
    {
        let (send, rec) = std::sync::mpsc::sync_channel::<Option<(M, Vec<B>)>>(1);
        do_steps(state, data, f, f_acc, send);
        rec
    }

    /// <https://github.com/MinaProtocol/mina/blob/2ee6e004ba8c6a0541056076aab22ea162f7eb3a/src/lib/parallel_scan/parallel_scan.ml#L1803>
    #[test]
    fn scan_can_be_initialized_from_intermediate_state() {
        for _ in 0..10 {
            let mut state = gen(job_done, fun_merge_up);

            println!("state={:#?}", state);

            let do_one_next = Arc::new(AtomicBool::new(false));

            let do_one_next_clone = Arc::clone(&do_one_next);
            let (send, recv) = sync_channel(1);

            thread::spawn(move || loop {
                let v = if do_one_next_clone.load(Relaxed) {
                    do_one_next_clone.store(false, Relaxed);
                    1i64
                } else {
                    0i64
                };
                if send.send(v).is_err() {
                    return;
                }
            });

            let one_then_zeros = recv;

            let parallelism = state.max_base_jobs * ceil_log2(state.max_base_jobs);
            let old_acc = state.acc.as_ref().cloned().unwrap_or((0, vec![]));

            let fill_some_zero =
                |state: &mut ParallelScan<i64, i64>, v: i64, r: &Receiver<i64>| -> i64 {
                    (0..parallelism * parallelism).fold(v, |acc, _| {
                        let pipe = step_repeatedly(state, r, job_done, fun_merge_up);

                        match pipe.recv() {
                            Ok(Some((v, _))) => v,
                            Ok(None) => acc,
                            Err(_) => acc,
                        }
                    })
                };

            let v = fill_some_zero(&mut state, 0, &one_then_zeros);

            do_one_next.store(true, Relaxed);

            let acc = { state.acc.clone().unwrap() };

            assert_ne!(acc.0, old_acc.0);

            fill_some_zero(&mut state, v, &one_then_zeros);

            let acc_plus_one = { state.acc.unwrap() };
            assert_eq!(acc_plus_one.0, acc.0.wrapping_add(1));
        }
    }

    /// scan (+) over ints, map from string
    ///
    /// <https://github.com/MinaProtocol/mina/blob/2ee6e004ba8c6a0541056076aab22ea162f7eb3a/src/lib/parallel_scan/parallel_scan.ml#L1879>
    #[test]
    fn scan_behaves_like_a_fold_long_term() {
        fn fun_merge_up(
            tuple: Option<(i64, Vec<String>)>,
            mut x: (i64, Vec<String>),
        ) -> Option<(i64, Vec<String>)> {
            let mut acc = tuple?;
            acc.1.append(&mut x.1);

            Some((acc.0.wrapping_add(x.0), acc.1))
        }

        fn job_done(job: &AvailableJob<String, i64>) -> i64 {
            match job {
                AvailableJob::Base(x) => x.parse().unwrap(),
                AvailableJob::Merge { left, right } => left.wrapping_add(*right),
            }
        }

        let (send, recv) = sync_channel(1);

        let depth = 7;
        let count: i64 = 1000;

        thread::spawn(move || {
            let mut count = count;
            let x = count;
            loop {
                let next = if count <= 0 {
                    "0".to_string()
                } else {
                    (x - count).to_string()
                };

                count -= 1;

                if send.send(next).is_err() {
                    return;
                }
            }
        });

        let mut s = ParallelScan::<String, i64>::empty(2u64.pow(depth as u32), 1);

        let after_3n = (0..4 * count).fold(0i64, |acc, _| {
            let result = scan(&mut s, &recv, job_done, fun_merge_up);
            match result.recv() {
                Ok(Some((v, _))) => v,
                Ok(None) => acc,
                Err(_) => acc,
            }
        });

        let expected = (0..count).fold(0i64, |a, b| a.wrapping_add(b));

        assert_eq!(after_3n, expected);
    }

    /// scan performs operation in correct order with \
    /// non-commutative semigroup
    ///
    /// <https://github.com/MinaProtocol/mina/blob/2ee6e004ba8c6a0541056076aab22ea162f7eb3a/src/lib/parallel_scan/parallel_scan.ml#L1917>
    #[test]
    fn scan_concat_over_strings() {
        fn fun_merge_up(
            tuple: Option<(String, Vec<String>)>,
            mut x: (String, Vec<String>),
        ) -> Option<(String, Vec<String>)> {
            let mut acc = tuple?;
            acc.1.append(&mut x.1);

            Some((format!("{}{}", acc.0, x.0), acc.1))
        }

        fn job_done(job: &AvailableJob<String, String>) -> String {
            match job {
                AvailableJob::Base(x) => x.clone(),
                AvailableJob::Merge { left, right } => {
                    format!("{}{}", left, right)
                }
            }
        }

        let (send, recv) = sync_channel(1);

        let depth = 7;
        let count: i64 = 100;

        thread::spawn(move || {
            let mut count = count;
            let x = count;
            loop {
                let next = if count <= 0 {
                    "".to_string()
                } else {
                    let n = (x - count).to_string();
                    format!("{},", n)
                };

                count -= 1;

                if send.send(next).is_err() {
                    return;
                }
            }
        });

        let mut s = ParallelScan::<String, String>::empty(2u64.pow(depth as u32), 1);

        let after_3n = (0..42 * count).fold(String::new(), |acc, _| {
            let result = scan(&mut s, &recv, job_done, fun_merge_up);
            match result.recv() {
                Ok(Some((v, _))) => v,
                Ok(None) => acc,
                Err(_) => acc,
            }
        });

        let expected = (0..count)
            .map(|i| format!("{},", i))
            .fold(String::new(), |a, b| format!("{}{}", a, b));

        assert_eq!(after_3n, expected);
    }
}
