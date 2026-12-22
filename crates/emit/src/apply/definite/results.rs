//! Return word proofs indexed by the arguments known at a copied call.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use bennett_ir::{BlockId, FuncId, ValidModule};

use super::{ArgumentIdentities, Constants, normalize_arguments};
use crate::apply::allowance::Allowance;
use crate::apply::bits::{Bit, Word};
use crate::apply::calls::Entered;
use crate::apply::identity::Identity;
use crate::apply::returns::Returns;
use crate::apply::symbolic::Frame;

pub(super) type ReturnWord = Vec<Option<Bit>>;

pub(in crate::apply) enum CallResult {
    Stops,
    Returns(ReturnWord),
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct Context {
    callee: FuncId,
    /// The copy asked about, if only entered calls are planned.
    node: Option<usize>,
    arguments: ArgumentIdentities,
}

struct Query {
    context: Context,
    sources: Vec<Option<Bit>>,
}

impl Query {
    fn new(frame: &Frame<'_>, node: Option<usize>, args: &[Option<Word>]) -> Self {
        let (arguments, sources) = normalize_arguments(frame, args.iter().cloned());
        Self { context: Context { callee: frame.callee, node, arguments }, sources }
    }

    fn translate(&self, word: &ReturnWord) -> ReturnWord {
        word.iter()
            .map(|bit| match bit.map(Bit::identity) {
                Some(literal @ Identity::Literal(_)) => Some(literal.argument_bit()),
                Some(Identity::Source(source, inverted)) => source
                    .argument_index()
                    .and_then(|index| self.sources[index])
                    .map(|argument| argument.with_flip(inverted)),
                None => None,
            })
            .collect()
    }
}

struct Pending {
    context: Context,
    dependencies: Vec<Context>,
}

pub(in crate::apply) struct CallProofs<'a, 'e> {
    pub(in crate::apply) returns: Returns<'a>,
    pub(super) allowance: Rc<Allowance>,
    words: CopyResults<'e>,
}

impl<'a, 'e> CallProofs<'a, 'e> {
    pub(in crate::apply) fn new(
        module: &'a ValidModule,
        allowance: Rc<Allowance>,
        entered: Option<&'e Entered>,
    ) -> Self {
        let returns = Returns::new(module, Rc::clone(&allowance));
        Self {
            returns,
            words: CopyResults { complete: HashMap::new(), allowance: Rc::clone(&allowance), entered },
            allowance,
        }
    }

    pub(super) fn call(
        &mut self,
        module: &'a ValidModule,
        from: (Option<usize>, (BlockId, usize)),
        target: FuncId,
        args: &[Option<Word>],
    ) -> CallResult {
        self.words.call(module, &mut self.returns, from, target, args)
    }

    pub(super) fn stops_with_arguments(
        &self,
        callee: FuncId,
        arguments: &[Vec<Identity>],
        node: Option<usize>,
    ) -> bool {
        let context = Context { callee, node, arguments: arguments.to_vec() };
        matches!(self.words.complete.get(&context), Some(CallResult::Stops))
    }
}

struct CopyResults<'e> {
    complete: HashMap<Context, CallResult>,
    allowance: Rc<Allowance>,
    entered: Option<&'e Entered>,
}

impl CopyResults<'_> {
    /// The copy that a call from `node` enters, or None if no input enters it.
    fn child(&self, (node, at): (Option<usize>, (BlockId, usize)), target: FuncId) -> Option<Option<usize>> {
        match self.entered.zip(node) {
            None => Some(None),
            Some((entered, node)) => entered.child(node, at, target).map(Some),
        }
    }

    fn call<'a>(
        &mut self,
        module: &'a ValidModule,
        returns: &mut Returns<'a>,
        from: (Option<usize>, (BlockId, usize)),
        target: FuncId,
        args: &[Option<Word>],
    ) -> CallResult {
        let Some(node) = self.child(from, target) else { return CallResult::Stops };
        // An entered copy calls no function on its own path, so its own proof decides whether it returns.
        if node.is_none() && !returns.can_return(target) {
            return CallResult::Stops;
        }
        let query = Query::new(&Frame::for_analysis(module, target), node, args);
        self.resolve(module, returns, &query.context);
        self.lookup(&query).unwrap_or_else(|| CallResult::Returns(Vec::new()))
    }

    fn lookup(&self, query: &Query) -> Option<CallResult> {
        self.complete.get(&query.context).map(|result| match result {
            CallResult::Stops => CallResult::Stops,
            CallResult::Returns(word) => CallResult::Returns(query.translate(word)),
        })
    }

    fn resolve<'a>(&mut self, module: &'a ValidModule, returns: &mut Returns<'a>, root: &Context) {
        if self.complete.contains_key(root) {
            return;
        }
        let mut active = BTreeSet::from([root.callee]);
        let mut pending = vec![Pending { context: root.clone(), dependencies: Vec::new() }];
        while let Some(task) = pending.last_mut() {
            if let Some(context) = task.dependencies.pop() {
                if !self.complete.contains_key(&context) {
                    active.insert(context.callee);
                    pending.push(Pending { context, dependencies: Vec::new() });
                }
                continue;
            }

            // The planner stops as soon as it sees that the allowance is spent.
            if self.allowance.spent() {
                return;
            }
            let context = &task.context;
            let frame = Frame::for_analysis(module, context.callee);
            let mut dependencies = Vec::new();
            let mut requested = HashSet::new();
            let plan =
                Constants::solve(&frame, &context.arguments, &super::EntryBytes::default(), |at, target, args| {
                    let Some(node) = self.child((context.node, at), target) else { return CallResult::Stops };
                    if node.is_none() && !returns.can_return(target) {
                        return CallResult::Stops;
                    }
                    // The copy planner still checks recursive call paths. Use an
                    // unknown word for a query to a function already on this path.
                    if active.contains(&target) {
                        return CallResult::Returns(Vec::new());
                    }
                    let query = Query::new(&Frame::for_analysis(module, target), node, args);
                    self.lookup(&query).unwrap_or_else(|| {
                        if requested.insert(query.context.clone()) {
                            dependencies.push(query.context);
                        }
                        CallResult::Returns(Vec::new())
                    })
                });
            self.allowance.charge_words(plan.written);
            if dependencies.is_empty() {
                let task = pending.pop().expect("current query exists");
                active.remove(&task.context.callee);
                let result = if plan.may_return {
                    CallResult::Returns(plan.returned.unwrap_or_default())
                } else {
                    CallResult::Stops
                };
                self.complete.insert(task.context, result);
            } else {
                // The provisional pass discovers independent calls together.
                // Recompute after their results are available so refined
                // arguments and selectors can request more precise proofs.
                task.dependencies = dependencies;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::bits::Circuit;

    #[test]
    fn retained_argument_identity_survives_copied_call_proofs() {
        let module = bennett_ir::load(
            r#"
func @wrapper(i1 %a, i1 %b) -> i2 {
entry:
    %result = call @leaf(%a, %b)
    ret %result
}
func @leaf(i1 %a, i1 %b) -> i2 {
entry:
    %different = icmp ne i1 %a, %b
    %high = select i2 %different, 2, 0
    %low = zext i1 %b to i2
    %result = or i2 %high, %low
    ret %result
}
"#,
        )
        .expect("valid program");
        let wrapper = module.function_named("wrapper").expect("wrapper");
        let mut proofs = CallProofs::new(&module, Rc::new(Allowance::new(None)), None);
        let mut circuit = Circuit::new(2);
        for wire in 0..2 {
            let source = Bit::input(wire);
            let complemented = circuit.retain_copy(source.not());
            let CallResult::Returns(word) =
                proofs.call(&module, (None, (BlockId(0), 0)), wrapper, &[Some(vec![source]), Some(vec![complemented])])
            else {
                panic!("an ordinary copied call returns");
            };
            assert!(word[0].is_some_and(|value| value.same_value(complemented)));
            assert!(word[1].is_some_and(Bit::is_one));
        }
    }

    #[test]
    fn an_analysis_counts_the_bits_it_writes() {
        let module = bennett_ir::load("func @f(i8 %a) -> i8 {\nentry:\n    %b = add i8 %a, 1\n    ret %b\n}\n")
            .expect("valid program");
        let frame = Frame::for_analysis(&module, module.function_named("f").expect("f"));
        let plan = Constants::analyze(&frame, [None].into_iter(), |_, _, _| unreachable!("no call"));
        // The argument once, then the sum twice in each of two passes, the second of which changes nothing.
        assert_eq!(plan.written(), 8 + 2 * (2 * 8));
    }
}
