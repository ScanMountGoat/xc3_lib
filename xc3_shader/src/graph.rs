use std::collections::{BTreeMap, BTreeSet};

use ordered_float::OrderedFloat;
use smol_str::SmolStr;

#[cfg(feature = "glsl")]
pub mod glsl;
#[cfg(feature = "latte")]
pub mod latte;

#[cfg(feature = "glsl")]
pub mod query;

// Faster than the default hash implementation.
type IndexSet<T> = indexmap::IndexSet<T, ahash::RandomState>;

/// A directed graph of shader assignments and input expressions to simplify analysis.
#[derive(Debug, PartialEq, Clone, Default)]
pub struct Graph {
    /// The assignment statements.
    ///
    /// Processing code assumes each node is assigned exactly once for static single assignment (SSA).
    /// Nodes should appear in the list after the nodes they depend on for code to work as expected.
    pub nodes: Vec<Node>,

    /// Unique [Expr] used for the input values for each [Node].
    pub exprs: Vec<Expr>,

    /// Index into [exprs](#structfield.exprs) for the condition to discard the fragment.
    ///
    /// This will be [None] for shaders without any discard statements.
    pub discard_condition: Option<usize>,
}

/// A single assignment statement of the form `output = operation(inputs);`.
#[derive(Debug, PartialEq, Eq, Hash, Clone)]
pub struct Node {
    pub output: Output,
    /// Index into [exprs](struct.Graph.html#structfield.exprs) for the value assigned in this assignment statement.
    pub input: usize,
}

#[derive(Debug, PartialEq, Eq, Hash, Clone)]
pub enum Expr {
    /// A value assigned in a previous node.
    Node {
        /// Index into [nodes](struct.Graph.html#structfield.nodes).
        node_index: usize,
        channel: Option<char>,
    },
    /// A float constant like `1.0`.
    Float(OrderedFloat<f32>),
    /// An integer constant like `-1`.
    Int(i32),
    /// An unsigned integer constant like `1`.
    Uint(u32),
    /// An boolean constant like `true`.
    Bool(bool),
    /// A parameter access like `name.field[index].x`, `name[index].x`, or `name.field.x`.
    Parameter {
        name: SmolStr,
        field: Option<SmolStr>,
        /// Index into [exprs](struct.Graph.html#structfield.exprs) for the array index if present.
        index: Option<usize>,
        /// Index into [exprs](struct.Graph.html#structfield.exprs) for an additional array index if present
        /// like `matrices[index][index2]`.
        index2: Option<usize>,
        channel: Option<char>,
    },
    /// A global identifier like `in_attr0.x`.
    Global {
        name: SmolStr,
        channel: Option<char>,
    },
    Unary(UnaryOp, usize),
    Binary(BinaryOp, usize, usize),
    Ternary(usize, usize, usize),
    Func {
        name: SmolStr,
        /// Indices into [exprs](struct.Graph.html#structfield.exprs) for function arguments.
        args: Vec<usize>,
        channel: Option<char>,
    },
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub enum UnaryOp {
    /// `-arg0`
    Negate,
    /// `!arg0`
    Not,
    /// `~arg0`
    Complement,
}

#[derive(Debug, PartialEq, Eq, Hash, Clone, Copy)]
pub enum BinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    LeftShift,
    RightShift,
    BitOr,
    BitXor,
    BitAnd,
    Equal,
    NotEqual,
    Less,
    Greater,
    LessEqual,
    GreaterEqual,
    Or,
    And,
}

#[derive(Debug, PartialEq, Clone, Eq, Hash, PartialOrd, Ord)]
pub struct Output {
    /// The name of the output variable like `out` in `out.x = in`
    pub name: SmolStr,
    // TODO: use a char index instead?
    /// The channel to assign to like `x` in `out.x = in`.
    /// Multiple channel assignments need to be split into multiple scalar assignments.
    pub channel: Option<char>,
}

impl Graph {
    /// Return the indices of dependent nodes for `variable` and `channels`
    /// starting from the last assignment.
    pub fn dependencies_recursive(
        &self,
        variable: &str,
        channel: Option<char>,
        recursion_depth: Option<usize>,
    ) -> Vec<usize> {
        // Find the most recent assignment for the output variable.
        if let Some(i) = self
            .nodes
            .iter()
            .rposition(|n| n.output.name == variable && n.output.channel == channel)
        {
            self.node_dependencies_recursive(i, recursion_depth)
        } else {
            Vec::new()
        }
    }

    /// Return the indices of dependent nodes for `node`
    /// starting from the last assignment.
    pub fn node_dependencies_recursive(
        &self,
        node_index: usize,
        recursion_depth: Option<usize>,
    ) -> Vec<usize> {
        let mut dependent_lines = BTreeSet::new();

        // Follow data dependencies backwards to find all relevant lines.
        if let Some(n) = self.nodes.get(node_index)
            && dependent_lines.insert(node_index)
        {
            self.add_dependencies(n.input, &mut dependent_lines);
        }

        let max_depth = recursion_depth.unwrap_or(dependent_lines.len());
        dependent_lines
            .into_iter()
            .rev()
            .take(max_depth + 1)
            .rev()
            .collect()
    }

    fn add_dependencies(&self, expr_index: usize, dependent_lines: &mut BTreeSet<usize>) {
        match &self.exprs[expr_index] {
            Expr::Node { node_index, .. } => {
                if let Some(n) = self.nodes.get(*node_index) {
                    // Avoid processing the subtree rooted at a line more than once.
                    if dependent_lines.insert(*node_index) {
                        self.add_dependencies(n.input, dependent_lines)
                    }
                }
            }
            Expr::Parameter { index, index2, .. } => {
                if let Some(i) = index {
                    self.add_dependencies(*i, dependent_lines);
                }
                if let Some(i) = index2 {
                    self.add_dependencies(*i, dependent_lines);
                }
            }
            Expr::Global { .. } => (),
            Expr::Unary(.., a) => {
                self.add_dependencies(*a, dependent_lines);
            }
            Expr::Binary(_, a, b) => {
                for i in [a, b] {
                    self.add_dependencies(*i, dependent_lines);
                }
            }
            Expr::Ternary(a, b, c) => {
                for i in [a, b, c] {
                    self.add_dependencies(*i, dependent_lines);
                }
            }
            Expr::Func { args, .. } => {
                for arg in args {
                    self.add_dependencies(*arg, dependent_lines);
                }
            }
            _ => (),
        }
    }

    /// Return the indices of dependent nodes for `node`
    /// starting from the last assignment.
    ///
    /// Unlike [Self::dependencies_recursive],
    /// this only considers direct assignment chains like
    /// `a = b; c = a;` and does not recurse into operands or arguments.
    pub fn assignments_recursive(
        &self,
        variable: &str,
        channel: Option<char>,
        recursion_depth: Option<usize>,
    ) -> Vec<usize> {
        // Find the most recent assignment for the output variable.
        if let Some(i) = self
            .nodes
            .iter()
            .rposition(|n| n.output.name == variable && n.output.channel == channel)
        {
            self.node_assignments_recursive(i, recursion_depth)
        } else {
            Vec::new()
        }
    }

    /// Return the indices of dependent nodes for `node`
    /// starting from the last assignment.
    ///
    /// Unlike [Self::node_dependencies_recursive],
    /// this only considers direct assignment chains like
    /// `a = b; c = a;` and does not recurse into operands or arguments.
    pub fn node_assignments_recursive(
        &self,
        node_index: usize,
        recursion_depth: Option<usize>,
    ) -> Vec<usize> {
        let mut dependent_lines = BTreeSet::new();

        // Follow data dependencies backwards to find all relevant lines.
        self.add_assignments(node_index, &mut dependent_lines);

        let max_depth = recursion_depth.unwrap_or(dependent_lines.len());
        dependent_lines
            .into_iter()
            .rev()
            .take(max_depth + 1)
            .rev()
            .collect()
    }

    fn add_assignments(&self, node_index: usize, dependent_lines: &mut BTreeSet<usize>) {
        // Avoid processing the subtree rooted at a line more than once.
        if dependent_lines.insert(node_index)
            && let Some(n) = self.nodes.get(node_index)
            && let Expr::Node { node_index, .. } = &self.exprs[n.input]
        {
            self.add_assignments(*node_index, dependent_lines);
        }
    }

    /// Return the GLSL for each line from [Self::assignments_recursive].
    #[cfg(feature = "glsl")]
    pub fn glsl_dependencies(
        &self,
        variable: &str,
        channel: Option<char>,
        recursion_depth: Option<usize>,
    ) -> String {
        let mut output = String::new();
        let mut visited = BTreeSet::new();
        for i in self.dependencies_recursive(variable, channel, recursion_depth) {
            // Some nodes may be repeated with different tracked channels.
            if visited.insert(i) {
                self.write_node_glsl(&mut output, &self.nodes[i]);
            }
        }
        output
    }

    /// Simplify all output nodes not referenced by any other nodes.
    ///
    /// This uses substitution to eliminate assignments and other algebraic identities.
    pub fn simplify(&self) -> Self {
        self.simplify_post_order().simplify_pre_order()
    }

    fn simplify_post_order(&self) -> Self {
        // Simplify iteratively to avoid stack overflow from recursion on node input exprs.
        // This assumes exprs appear after their arg dependencies.
        // This starts by simplifying "leaf" expr values and works up the tree.
        // This builds the cache to use later when looking up simplified exprs.
        let mut simplified = BTreeMap::new();
        let mut exprs = self.exprs.iter().cloned().collect();
        for i in 0..self.exprs.len() {
            // Most simplification rules are applied bottom-up.
            self.simplify_expr_post_order(i, &mut simplified, &mut exprs);
        }

        self.simplify_inner(simplified, &mut exprs)
    }

    fn simplify_pre_order(&self) -> Self {
        // Simplify top-down starting from the "root" exprs.
        // TODO: do this without recursion.
        let mut simplified = BTreeMap::new();
        let mut exprs = self.exprs.iter().cloned().collect();
        let mut expr_overrides = BTreeMap::new();
        if let Some(i) = self.discard_condition {
            self.simplify_expr_pre_order(i, &mut simplified, &mut exprs, &mut expr_overrides);
        }
        for node in &self.nodes {
            self.simplify_expr_pre_order(
                node.input,
                &mut simplified,
                &mut exprs,
                &mut expr_overrides,
            );
        }

        self.simplify_inner(simplified, &mut exprs)
    }

    fn simplify_inner(
        &self,
        simplified: BTreeMap<usize, Expr>,
        exprs: &mut IndexSet<Expr>,
    ) -> Graph {
        // Keep only output nodes that aren't referenced by other nodes.
        let referenced_node_indices: BTreeSet<_> = self
            .exprs
            .iter()
            .filter_map(|e| {
                if let Expr::Node { node_index, .. } = e {
                    Some(*node_index)
                } else {
                    None
                }
            })
            .collect();

        // TODO: Simplify repeated assignments like a = 0; a = ...
        let mut nodes: Vec<_> = self
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, node)| {
                // No Expr::Node should remain, so we can remove unused nodes.
                if !referenced_node_indices.contains(&i) {
                    let input = simplified[&node.input].clone();
                    Some(Node {
                        output: node.output.clone(),
                        input: exprs.insert_full(input).0,
                    })
                } else {
                    None
                }
            })
            .collect();

        let mut discard_condition = self.discard_condition.map(|i| {
            let expr = simplified[&i].clone();
            exprs.insert_full(expr).0
        });

        // Reindex to remove unused exprs from simplifying every expr earlier.
        let mut new_exprs = IndexSet::default();
        let mut old_to_new_index = BTreeMap::new();
        for n in &mut nodes {
            n.input = reindex_expr(n.input, &exprs, &mut new_exprs, &mut old_to_new_index)
        }

        discard_condition = discard_condition
            .map(|i| reindex_expr(i, &exprs, &mut new_exprs, &mut old_to_new_index));

        Self {
            nodes,
            exprs: new_exprs.into_iter().collect(),
            discard_condition,
        }
    }

    fn simplify_expr_post_order(
        &self,
        input: usize,
        simplified: &mut BTreeMap<usize, Expr>,
        exprs: &mut IndexSet<Expr>,
    ) -> Expr {
        // Recursively simplify an expression.
        if let Some(expr) = simplified.get(&input) {
            expr.clone()
        } else {
            let result = self.simplify_expr_post_order_inner(input, simplified, exprs);
            simplified.insert(input, result.clone());
            result
        }
    }

    fn simplify_expr_post_order_inner(
        &self,
        input: usize,
        simplified: &mut BTreeMap<usize, Expr>,
        exprs: &mut indexmap::IndexSet<Expr, ahash::RandomState>,
    ) -> Expr {
        // TODO: avoid clone
        match &exprs[input].clone() {
            Expr::Node {
                node_index,
                channel,
            } => {
                // TODO: This doesn't work properly for some reason?
                // Simplify assignments using variable substitution.
                let node = &self.nodes[*node_index];
                let mut expr = self.simplify_expr_post_order(node.input, simplified, exprs);

                // Don't apply the channel if it's already applied to the output.
                // This mostly applies to latte shaders.
                // R3.x = result; R4.y = R3.x; -> R4.y = result;
                if node.output.channel != *channel {
                    expr.set_channel(*channel);
                }
                expr
            }
            Expr::Unary(UnaryOp::Negate, e) => {
                let e = self.simplify_expr_post_order(*e, simplified, exprs);

                if let Expr::Float(f) = e {
                    // -(f) == -f
                    Expr::Float(-f)
                } else {
                    Expr::Unary(UnaryOp::Negate, exprs.insert_full(e).0)
                }
            }
            Expr::Unary(op, e) => {
                let new_e = self.simplify_expr_post_order(*e, simplified, exprs);
                Expr::Unary(*op, exprs.insert_full(new_e).0)
            }
            Expr::Binary(BinaryOp::Sub, a, b) => {
                let a = self.simplify_expr_post_order(*a, simplified, exprs);
                let b = self.simplify_expr_post_order(*b, simplified, exprs);

                // TODO: a - -b == a + b
                if let Expr::Float(OrderedFloat(0.0)) = a {
                    // 0.0 - b == -b
                    Expr::Unary(UnaryOp::Negate, exprs.insert_full(b).0)
                } else {
                    Expr::Binary(
                        BinaryOp::Sub,
                        exprs.insert_full(a).0,
                        exprs.insert_full(b).0,
                    )
                }
            }
            Expr::Binary(BinaryOp::Add, a, b) => {
                let a = self.simplify_expr_post_order(*a, simplified, exprs);
                let b = self.simplify_expr_post_order(*b, simplified, exprs);

                match (a, b) {
                    // 0.0 + b == b
                    (Expr::Float(OrderedFloat(0.0)), b) => b,
                    // a + 0.0 == a
                    (a, Expr::Float(OrderedFloat(0.0))) => a,
                    // -a + b == b - a
                    (Expr::Unary(UnaryOp::Negate, a), b) => {
                        Expr::Binary(BinaryOp::Sub, exprs.insert_full(b).0, a)
                    }
                    (Expr::Float(OrderedFloat(f)), b) if f < 0.0 => Expr::Binary(
                        BinaryOp::Sub,
                        exprs.insert_full(b).0,
                        exprs.insert_full(Expr::Float(f.abs().into())).0,
                    ),
                    // a + -b == a - b
                    (a, Expr::Unary(UnaryOp::Negate, b)) => {
                        Expr::Binary(BinaryOp::Sub, exprs.insert_full(a).0, b)
                    }
                    (a, Expr::Float(OrderedFloat(f))) if f < 0.0 => Expr::Binary(
                        BinaryOp::Sub,
                        exprs.insert_full(a).0,
                        exprs.insert_full(Expr::Float(f.abs().into())).0,
                    ),
                    (a, b) => Expr::Binary(
                        BinaryOp::Add,
                        exprs.insert_full(a).0,
                        exprs.insert_full(b).0,
                    ),
                }
            }
            Expr::Binary(BinaryOp::Mul, a, b) => {
                let a = self.simplify_expr_post_order(*a, simplified, exprs);
                let b = self.simplify_expr_post_order(*b, simplified, exprs);

                match (a, b) {
                    // a * 1.0 == a
                    (a, Expr::Float(OrderedFloat(1.0))) => a,
                    // 1.0 * b == b
                    (Expr::Float(OrderedFloat(1.0)), b) => b,
                    // a * -1.0 == -a
                    (a, Expr::Float(OrderedFloat(-1.0))) => {
                        Expr::Unary(UnaryOp::Negate, exprs.insert_full(a).0)
                    }
                    // -1.0 * b == b
                    (Expr::Float(OrderedFloat(-1.0)), b) => {
                        Expr::Unary(UnaryOp::Negate, exprs.insert_full(b).0)
                    }
                    (a, b) => Expr::Binary(
                        BinaryOp::Mul,
                        exprs.insert_full(a).0,
                        exprs.insert_full(b).0,
                    ),
                }
            }
            Expr::Binary(op, a, b) => {
                let new_a = self.simplify_expr_post_order(*a, simplified, exprs);
                let new_b = self.simplify_expr_post_order(*b, simplified, exprs);
                Expr::Binary(*op, exprs.insert_full(new_a).0, exprs.insert_full(new_b).0)
            }
            Expr::Ternary(a, b, c) => {
                let new_a = self.simplify_expr_post_order(*a, simplified, exprs);
                let new_b = self.simplify_expr_post_order(*b, simplified, exprs);
                let new_c = self.simplify_expr_post_order(*c, simplified, exprs);
                Expr::Ternary(
                    exprs.insert_full(new_a).0,
                    exprs.insert_full(new_b).0,
                    exprs.insert_full(new_c).0,
                )
            }
            Expr::Func {
                name,
                args,
                channel,
            } => {
                let args: Vec<_> = args
                    .iter()
                    .map(|arg| {
                        let new_arg = self.simplify_expr_post_order(*arg, simplified, exprs);
                        exprs.insert_full(new_arg).0
                    })
                    .collect();

                match name.as_str() {
                    "fma" => {
                        // TODO: reuse the logic for multiplication and addition simplification?
                        if exprs[args[2]] == Expr::Float(0.0.into()) {
                            Expr::Binary(BinaryOp::Mul, args[0], args[1])
                        } else if exprs[args[0]] == Expr::Float(1.0.into()) {
                            Expr::Binary(BinaryOp::Add, args[1], args[2])
                        } else if exprs[args[1]] == Expr::Float(1.0.into()) {
                            Expr::Binary(BinaryOp::Add, args[0], args[2])
                        } else {
                            Expr::Func {
                                name: name.clone(),
                                args,
                                channel: *channel,
                            }
                        }
                    }
                    // Simplify redundant type conversions.
                    // TODO: Simplify type conversions involving literals.
                    "intBitsToFloat" => {
                        simplify_unary_func(name, "floatBitsToInt", channel, args, exprs)
                    }
                    "uintBitsToFloat" => {
                        simplify_unary_func(name, "floatBitsToUint", channel, args, exprs)
                    }
                    "floatBitsToInt" => {
                        simplify_unary_func(name, "intBitsToFloat", channel, args, exprs)
                    }
                    "floatBitsToUint" => {
                        simplify_unary_func(name, "uintBitsToFloat", channel, args, exprs)
                    }
                    _ => Expr::Func {
                        name: name.clone(),
                        args,
                        channel: *channel,
                    },
                }
            }
            Expr::Parameter {
                name,
                field,
                index,
                index2,
                channel,
            } => Expr::Parameter {
                name: name.clone(),
                field: field.clone(),
                index: index.map(|i| {
                    let new_index = self.simplify_expr_post_order(i, simplified, exprs);
                    exprs.insert_full(new_index).0
                }),
                index2: index2.map(|i| {
                    let new_index = self.simplify_expr_post_order(i, simplified, exprs);
                    exprs.insert_full(new_index).0
                }),
                channel: *channel,
            },
            i => i.clone(),
        }
    }

    fn simplify_expr_pre_order(
        &self,
        input: usize,
        simplified: &mut BTreeMap<usize, Expr>,
        exprs: &mut IndexSet<Expr>,
        expr_overrides: &mut BTreeMap<usize, Expr>,
    ) -> Expr {
        // Recursively simplify an expression.
        if let Some(expr) = expr_overrides
            .get(&input)
            .or_else(|| simplified.get(&input))
        {
            expr.clone()
        } else {
            let result =
                self.simplify_expr_pre_order_inner(input, simplified, exprs, expr_overrides);
            simplified.insert(input, result.clone());
            result
        }
    }

    fn simplify_expr_pre_order_inner(
        &self,
        input: usize,
        simplified: &mut BTreeMap<usize, Expr>,
        exprs: &mut IndexSet<Expr>,
        expr_overrides: &mut BTreeMap<usize, Expr>,
    ) -> Expr {
        // TODO: avoid clone
        let expr = expr_overrides
            .get(&input)
            .cloned()
            .unwrap_or_else(|| exprs[input].clone());
        match &expr {
            Expr::Node {
                node_index,
                channel,
            } => {
                {
                    // TODO: This doesn't work properly for some reason?
                    // Simplify assignments using variable substitution.
                    let node = &self.nodes[*node_index];
                    let mut expr =
                        self.simplify_expr_pre_order(node.input, simplified, exprs, expr_overrides);

                    // Don't apply the channel if it's already applied to the output.
                    // This mostly applies to latte shaders.
                    // R3.x = result; R4.y = R3.x; -> R4.y = result;
                    if node.output.channel != *channel {
                        expr.set_channel(*channel);
                    }
                    expr
                }
            }
            Expr::Unary(UnaryOp::Negate, e) => {
                let e = self.simplify_expr_pre_order(*e, simplified, exprs, expr_overrides);
                Expr::Unary(UnaryOp::Negate, exprs.insert_full(e).0)
            }
            Expr::Unary(op, e) => {
                let new_e = self.simplify_expr_pre_order(*e, simplified, exprs, expr_overrides);
                Expr::Unary(*op, exprs.insert_full(new_e).0)
            }
            Expr::Binary(op, a, b) => {
                let new_a = self.simplify_expr_pre_order(*a, simplified, exprs, expr_overrides);
                let new_b = self.simplify_expr_pre_order(*b, simplified, exprs, expr_overrides);
                Expr::Binary(*op, exprs.insert_full(new_a).0, exprs.insert_full(new_b).0)
            }
            Expr::Ternary(condition, a, b) => {
                let new_condition =
                    self.simplify_expr_pre_order(*condition, simplified, exprs, expr_overrides);

                match new_condition {
                    Expr::Bool(true) => {
                        self.simplify_expr_pre_order(*a, simplified, exprs, expr_overrides)
                    }
                    Expr::Bool(false) => {
                        self.simplify_expr_pre_order(*b, simplified, exprs, expr_overrides)
                    }
                    _ => {
                        let previous = expr_overrides.get(condition).cloned();

                        // The condition is always true in the first branch.
                        expr_overrides.insert(*condition, Expr::Bool(true));
                        let new_a =
                            self.simplify_expr_pre_order(*a, simplified, exprs, expr_overrides);

                        // The condition is always false in the second branch.
                        expr_overrides.insert(*condition, Expr::Bool(false));
                        let new_b =
                            self.simplify_expr_pre_order(*b, simplified, exprs, expr_overrides);

                        if let Some(expr) = previous {
                            expr_overrides.insert(*condition, expr);
                        } else {
                            expr_overrides.remove(condition);
                        }

                        Expr::Ternary(
                            exprs.insert_full(new_condition).0,
                            exprs.insert_full(new_a).0,
                            exprs.insert_full(new_b).0,
                        )
                    }
                }
            }
            Expr::Func {
                name,
                args,
                channel,
            } => {
                let args: Vec<_> = args
                    .iter()
                    .map(|arg| {
                        let new_arg =
                            self.simplify_expr_pre_order(*arg, simplified, exprs, expr_overrides);
                        exprs.insert_full(new_arg).0
                    })
                    .collect();

                Expr::Func {
                    name: name.clone(),
                    args,
                    channel: *channel,
                }
            }
            Expr::Parameter {
                name,
                field,
                index,
                index2,
                channel,
            } => Expr::Parameter {
                name: name.clone(),
                field: field.clone(),
                index: index.map(|i| {
                    let new_index =
                        self.simplify_expr_pre_order(i, simplified, exprs, expr_overrides);
                    exprs.insert_full(new_index).0
                }),
                index2: index2.map(|i| {
                    let new_index =
                        self.simplify_expr_pre_order(i, simplified, exprs, expr_overrides);
                    exprs.insert_full(new_index).0
                }),
                channel: *channel,
            },
            i => i.clone(),
        }
    }
}

fn simplify_unary_func(
    name: &str,
    inner_name: &str,
    channel: &Option<char>,
    args: Vec<usize>,
    exprs: &mut IndexSet<Expr>,
) -> Expr {
    if let Expr::Func {
        name: name2,
        args: args2,
        ..
    } = &exprs[args[0]]
        && name2 == inner_name
    {
        exprs[args2[0]].clone()
    } else {
        Expr::Func {
            name: name.into(),
            args,
            channel: *channel,
        }
    }
}

fn reindex_expr(
    expr: usize,
    exprs: &IndexSet<Expr>,
    new_exprs: &mut IndexSet<Expr>,
    old_to_new_indices: &mut BTreeMap<usize, usize>,
) -> usize {
    match old_to_new_indices.get(&expr) {
        Some(i) => *i,
        None => {
            let result = match &exprs[expr] {
                Expr::Parameter {
                    name,
                    field,
                    index,
                    index2,
                    channel,
                } => Expr::Parameter {
                    name: name.clone(),
                    field: field.clone(),
                    index: index.map(|i| reindex_expr(i, exprs, new_exprs, old_to_new_indices)),
                    index2: index2.map(|i| reindex_expr(i, exprs, new_exprs, old_to_new_indices)),
                    channel: *channel,
                },
                Expr::Unary(op, a) => {
                    Expr::Unary(*op, reindex_expr(*a, exprs, new_exprs, old_to_new_indices))
                }
                Expr::Binary(op, a, b) => Expr::Binary(
                    *op,
                    reindex_expr(*a, exprs, new_exprs, old_to_new_indices),
                    reindex_expr(*b, exprs, new_exprs, old_to_new_indices),
                ),
                Expr::Ternary(a, b, c) => Expr::Ternary(
                    reindex_expr(*a, exprs, new_exprs, old_to_new_indices),
                    reindex_expr(*b, exprs, new_exprs, old_to_new_indices),
                    reindex_expr(*c, exprs, new_exprs, old_to_new_indices),
                ),
                Expr::Func {
                    name,
                    args,
                    channel,
                } => {
                    let args = args
                        .iter()
                        .map(|a| reindex_expr(*a, exprs, new_exprs, old_to_new_indices))
                        .collect();
                    Expr::Func {
                        name: name.clone(),
                        args,
                        channel: *channel,
                    }
                }
                // Preserve node indices and values.
                e => e.clone(),
            };
            let index = new_exprs.insert_full(result).0;
            old_to_new_indices.insert(expr, index);
            index
        }
    }
}

impl Expr {
    pub fn channel(&self) -> Option<char> {
        match self {
            Expr::Node { channel, .. } => *channel,
            Expr::Float(_) => None,
            Expr::Int(_) => None,
            Expr::Uint(_) => None,
            Expr::Bool(_) => None,
            Expr::Parameter { channel, .. } => *channel,
            Expr::Global { channel, .. } => *channel,
            Expr::Unary(_, _) => None,
            Expr::Binary(_, _, _) => None,
            Expr::Ternary(_, _, _) => None,
            Expr::Func { channel, .. } => *channel,
        }
    }

    pub fn set_channel(&mut self, c: Option<char>) {
        match self {
            Expr::Node { channel, .. } => *channel = c,
            Expr::Parameter { channel, .. } => *channel = c,
            Expr::Global { channel, .. } => *channel = c,
            Expr::Func { channel, .. } => *channel = c,
            _ => (),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use indoc::indoc;
    use pretty_assertions::assert_eq;

    #[test]
    fn simplify_statements() {
        let glsl = indoc! {"
            void main() {       
                color = texture(s0, vec2(0.0, 0.5));
                color2 = color;
                glossiness = color2.x;
                result = 0.0 - glossiness;
                result = 1.0 + result;
                result = clamp(result, 0.0, 1.0);
                result = sqrt(result);
                result = 0.0 - result;
                result = result + 1.0;
                result = result;
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            "result = 1.0 - sqrt(clamp(1.0 - texture(s0, vec2(0.0, 0.5)).x, 0.0, 1.0));\n",
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_exprs_parentheses() {
        let glsl = indoc! {"
            void main() {       
                g = 3.0 + h;
                d = fma(i, 2.0, 3.0);
                c = e ? f : g;
                b = c + d;
                result = a + b;
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            "result = a + ((e ? f : (3.0 + h)) + fma(i, 2.0, 3.0));\n",
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_latte_inverse_sqrt() {
        let glsl = indoc! {"
            void main() {       
                temp13 = dot(vec4(R127.x, PV12.y, PV12.z, 0.0), vec4(R127.x, PV12.y, PV12.z, 0.0));
                PV13.x = temp13;
                R127.y = inversesqrt(PV13.x);
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            "R127.y = inversesqrt(dot(vec4(R127.x, PV12.y, PV12.z, 0.0), vec4(R127.x, PV12.y, PV12.z, 0.0)));\n",
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_multiple_outputs() {
        let glsl = indoc! {"
            void main() {       
                a = 1.25;
                b = 2.0;
                out_attr0.x = a * b;
                out_attr0.y = a / b;
                out_attr0.z = 3.0;
                out_attr0.w = b + 4.0;
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            indoc! {"
                out_attr0.x = 1.25 * 2.0;
                out_attr0.y = 1.25 / 2.0;
                out_attr0.z = 3.0;
                out_attr0.w = 2.0 + 4.0;
            "},
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_addition_subtraction() {
        let glsl = indoc! {"
            void main() {     
                a = 0.0 + x;
                b = x + 0.0;
                c1 = 0.0 - x;
                c2 = 1.0 + c1;
                d1 = -x;
                d2 = 3.0 + d1;
                d3 = x + -1.0;
                d4 = -5.0 + x;
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            indoc! {"
                a = x;
                b = x;
                c2 = 1.0 - x;
                d2 = 3.0 - x;
                d3 = x - 1.0;
                d4 = x - 5.0;
            "},
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_multiplication_division() {
        let glsl = indoc! {"
            void main() {     
                a = 1.0 * x;
                b = x * 1.0;
                c = -1.0 * x;
                d = x * -1.0;
                e1 = 1.0 * x;
                e2 = 0.0 - e1;
                e3 = e2 / 1.0;  
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            indoc! {"
                a = x;
                b = x;
                c = -x;
                d = -x;
                e3 = -x / 1.0;
            "},
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_fma() {
        let glsl = indoc! {"
            void main() {     
                a = fma(1.0, x, 2.0);
                b = fma(x, 1.0, 3.0);
                c = fma(x, 2.0, 0.0);
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            indoc! {"
                a = x + 2.0;
                b = x + 3.0;
                c = x * 2.0;
            "},
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_discard() {
        let glsl = indoc! {"
            void main() {     
                a = 1.0 * x;
                if ((a * 1.0 + 0.0) < 0.0) {
                    discard;
                }
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            indoc! {"
                if (x < 0.0) {
                    discard;
                }
            "},
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_type_conversions() {
        let glsl = indoc! {"
            void main() {       
                a1 = floatBitsToInt(1.0);
                a2 = intBitsToFloat(a1);

                b1 = intBitsToFloat(-1);
                b2 = floatBitsToInt(b1);

                c1 = floatBitsToUint(2.0);
                c2 = uintBitsToFloat(c1);

                d1 = uintBitsToFloat(3);
                d2 = floatBitsToUint(d1);

            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            indoc! {"
                a2 = 1.0;
                b2 = -1;
                c2 = 2.0;
                d2 = 3;
            "},
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_if_statements() {
        let glsl = indoc! {"
            void main() {     
                if (a < 0.0) {
                    b = 1.0;
                    c = b + d;
                }
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            "c = (a < 0.0) ? (1.0 + d) : c;\n",
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_if_statements_fixed_conditions() {
        let glsl = indoc! {"
            void main() {     
                a = 1.0;
                b = 2.0;
                if (true) {
                    a = 1.5;
                }
                if (false) {
                    a = 3.0;
                }
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            indoc! {"
                b = 2.0;
                a = 1.5;
            "},
            graph.simplify().to_glsl()
        );
    }

    #[test]
    fn simplify_ternary() {
        let glsl = indoc! {"
            void main() {     
                a = true ? 1.0 : 2.0;
                b = false ? 3.0: 4.0;
            }
        "};
        let graph = Graph::parse_glsl(glsl).unwrap();

        assert_eq!(
            indoc! {"
                a = 1.0;
                b = 4.0;
            "},
            graph.simplify().to_glsl()
        );
    }
}
