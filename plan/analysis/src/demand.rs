//! Read-only resource and expression selection for hosts that settle some bindings at build.
use crate::viewport_reads::Reads;
use exact_plan::bytecode::{instructions, Instruction};
use exact_plan::{BindingsRow, Code, Opcode, Operand, Plan, ResourcesId, ResourcesRow};
use std::collections::{BTreeMap, BTreeSet};

/// The original plan remains the authority for operand lookup. Projected
/// ordinals are used only by the consumer of the selected rows.
pub struct Resources<'a> {
    plan: &'a Plan,
    selection: Option<Box<Selection>>,
}

struct Selection {
    roots: Vec<Code>,
    bodies: Vec<Code>,
    unused: BTreeSet<usize>,
    rows: Vec<ResourcesRow>,
    indices: Vec<Option<u32>>,
    original: Vec<u32>,
    fields: BTreeMap<usize, Vec<Option<u32>>>,
    media: BTreeSet<u32>,
    alias: Option<(usize, usize)>,
}

impl Selection {
    // A named viewport may also be read directly. Redirect only the compiler's
    // guard loads. If the row has no other users, all loads share one target.
    fn redirect(&self, id: usize, pc: u32) -> bool {
        self.alias.is_some_and(|(from, to)| {
            from == id && (self.indices[from] == self.indices[to] || self.media.contains(&pc))
        })
    }

    fn source(&self, id: usize, pc: u32) -> usize {
        if self.redirect(id, pc) {
            self.alias.unwrap().1
        } else {
            id
        }
    }
}

impl std::ops::Deref for Resources<'_> {
    type Target = [ResourcesRow];

    fn deref(&self) -> &Self::Target {
        self.selection
            .as_ref()
            .map_or(&self.plan.resources, |s| &s.rows)
    }
}

impl<'b> IntoIterator for &'b Resources<'_> {
    type Item = &'b ResourcesRow;
    type IntoIter = std::slice::Iter<'b, ResourcesRow>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

pub(crate) fn dependencies(p: &Plan, roots: &[Code]) -> BTreeSet<usize> {
    let mut reached = BTreeSet::new();
    let mut pending = roots.to_vec();
    while let Some(body) = pending.pop() {
        for op in instructions(p.code(body)).flatten() {
            let id = op.args[0] as usize;
            if op.op == Opcode::LoadDerive && reached.insert(id) {
                pending.push(p.derives[id].body);
            }
        }
    }
    reached
}

pub(crate) fn roots(plan: &Plan, excluded: &[Code]) -> Vec<Code> {
    // A literal can share its code range with a live declaration.
    let mut counts = BTreeMap::new();
    for code in excluded
        .iter()
        .copied()
        .chain(plan.derives.iter().map(|d| d.body))
    {
        *counts.entry((code.offset, code.len)).or_insert(0usize) += 1;
    }
    let mut roots = Vec::new();
    plan.each_code(&mut |code| {
        if let Some(count) = counts.get_mut(&(code.offset, code.len)).filter(|n| **n > 0) {
            *count -= 1;
        } else {
            roots.push(code);
        }
    });
    roots
}

// Component properties are derives whose inputs live at their call sites.
// A nested call can be the last consumer of another component's property.
// Argument rows can be shared by calls that use the same expression.
fn live_roots(plan: &Plan, mut excluded: Vec<Code>) -> (Vec<Code>, BTreeSet<usize>) {
    let mut removed = BTreeSet::new();
    loop {
        let roots = roots(plan, &excluded);
        let mut unused = dependencies(plan, &excluded);
        let reached = dependencies(plan, &roots);
        unused.retain(|id| !reached.contains(id));
        let mut args = BTreeMap::new();
        for u in &plan.component_uses {
            let start = plan.component_def(u.def).props.start as usize;
            for (i, id) in u.args.iter().enumerate() {
                *args.entry(id).or_insert(true) &= unused.contains(&(start + i));
            }
        }
        let before = removed.len();
        for (id, drop) in args {
            if drop && removed.insert(id) {
                excluded.push(plan.arg(id).expr);
            }
        }
        if removed.len() == before {
            return (roots, unused);
        }
    }
}

impl<'a> Resources<'a> {
    pub fn select(
        plan: &'a Plan,
        settled: impl Fn(&BindingsRow) -> bool,
        optional: impl Fn(&Plan, &ResourcesRow) -> bool,
        synthesized: &str,
        media: &BTreeSet<u32>,
    ) -> Self {
        let mut result = Self {
            plan,
            selection: None,
        };
        if plan.resources.is_empty() && plan.derives.is_empty() {
            return result;
        }
        let excluded: Vec<_> = plan
            .bindings
            .iter()
            .filter(|b| settled(b))
            .map(|b| b.expr)
            .collect();
        if excluded.is_empty() {
            return result;
        }
        let (roots, unused) = live_roots(plan, excluded);
        let mut bodies = roots.clone();
        bodies.extend(
            plan.derives
                .iter()
                .enumerate()
                .filter(|(id, _)| !unused.contains(id))
                .map(|(_, d)| d.body),
        );
        let mut used = BTreeSet::new();
        let mut guard = None;
        for body in &bodies {
            for op in instructions(plan.code(*body)).flatten() {
                for (operand, arg) in op.op.operands().iter().zip(op.args) {
                    if matches!(operand, Operand::Idx("resources")) {
                        if op.op == Opcode::LoadResource
                            && media.contains(&(body.offset + op.pc as u32))
                        {
                            guard = Some(arg as usize);
                        } else {
                            used.insert(arg as usize);
                        }
                    }
                }
            }
        }
        used.extend(
            plan.resources
                .iter()
                .filter_map(|r| r.placeholder.map(|id| id.0 as usize)),
        );
        used.extend(
            plan.mutation_refreshes
                .iter()
                .map(|r| r.resource.0 as usize),
        );
        let mut fields = BTreeMap::new();
        let mut alias = None;
        if let Some((id, row)) = plan
            .resources
            .iter()
            .enumerate()
            .find(|(i, r)| Some(*i) == guard || plan.str(r.name) == synthesized)
        {
            let synthetic = plan.str(row.name) == synthesized;
            let reads = Reads::for_resource(plan, &roots, |i, pc| {
                i == id && (synthetic || media.contains(&pc))
            });
            let names = |r: &ResourcesRow| {
                plan.type_(r.ty)
                    .fields
                    .iter()
                    .map(|f| plan.str(plan.field(f).name))
                    .collect::<Vec<_>>()
            };
            let all = names(row);
            let selected = all
                .iter()
                .copied()
                .filter(|name| reads.reads(name))
                .collect::<Vec<_>>();
            if !selected.is_empty() && selected.len() < all.len() {
                // The compiler may have needed a wider synthetic record. Prefer
                // the original ungated viewport if it now covers the whole query.
                let mut output = selected;
                for (other, candidate) in plan.resources.iter().enumerate() {
                    if other < id
                        && candidate.placeholder.is_none()
                        && candidate.args.is_empty()
                        && candidate.source == row.source
                        && candidate.gate.is_empty()
                        && candidate.each.is_empty()
                    {
                        let declared = names(candidate);
                        if output.iter().all(|name| declared.contains(name)) {
                            if synthetic {
                                used.remove(&id);
                            }
                            used.insert(other);
                            alias = Some((id, other));
                            output = declared;
                            break;
                        }
                    }
                }
                if synthetic || alias.is_some() {
                    fields.insert(
                        id,
                        all.iter()
                            .map(|name| output.iter().position(|s| s == name).map(|i| i as u32))
                            .collect(),
                    );
                }
            }
        }
        if let Some(id) = guard.filter(|_| alias.is_none()) {
            used.insert(id);
        }
        let mut rows = Vec::new();
        let mut original = Vec::new();
        let mut indices = vec![None; plan.resources.len()];
        for (id, row) in plan.resources.iter().enumerate() {
            if !optional(plan, row) || used.contains(&id) {
                indices[id] = Some(rows.len() as u32);
                original.push(id as u32);
                rows.push(row.clone());
            }
        }
        if let Some((from, to)) = alias {
            if !used.contains(&from) {
                indices[from] = indices[to];
            }
        }
        for r in &mut rows {
            r.placeholder = r
                .placeholder
                .map(|id| ResourcesId(indices[id.0 as usize].unwrap()));
        }
        result.selection = Some(Box::new(Selection {
            roots,
            bodies,
            unused,
            rows,
            indices,
            original,
            fields,
            alias,
            media: media.clone(),
        }));
        result
    }

    pub fn output(&self, id: u32) -> u32 {
        self.selection
            .as_ref()
            .and_then(|s| s.indices.get(id as usize).copied().flatten())
            .unwrap_or(id)
    }

    pub fn original(&self, index: usize) -> ResourcesId {
        ResourcesId(
            self.selection
                .as_ref()
                .map_or(index as u32, |s| s.original[index]),
        )
    }

    pub fn retained_index(&self, id: usize) -> Option<usize> {
        self.retained(id).then(|| self.output(id as u32) as usize)
    }

    fn retained(&self, id: usize) -> bool {
        self.selection
            .as_ref()
            .is_none_or(|s| s.indices[id].is_some_and(|i| s.original[i as usize] as usize == id))
    }

    pub fn uses_derive(&self, id: usize) -> bool {
        self.selection
            .as_ref()
            .is_none_or(|s| !s.unused.contains(&id))
    }

    pub fn prop_index(&self, start: u32, id: u32) -> u32 {
        let excluded = self
            .selection
            .as_ref()
            .map_or(0, |s| s.unused.range(start as usize..id as usize).count());
        id - start - excluded as u32
    }

    fn field(&self, id: usize, field: u32, pc: u32) -> u32 {
        self.selection
            .as_ref()
            .filter(|s| s.redirect(id, pc) || s.alias.is_none())
            .and_then(|s| s.fields.get(&id))
            .and_then(|map| map[field as usize])
            .unwrap_or(field)
    }

    pub fn selected_fields(&self, row: &ResourcesRow) -> Option<&[Option<u32>]> {
        let s = self.selection.as_ref()?;
        if s.alias.is_some() {
            return None;
        }
        s.fields
            .iter()
            .find(|(id, _)| self.plan.resources[**id].name == row.name)
            .map(|(_, f)| f.as_slice())
    }

    /// Original rows for an instruction that still carries plan ordinals.
    pub fn raw(&self) -> &[ResourcesRow] {
        &self.plan.resources
    }

    pub fn has_props(&self, props: exact_plan::DerivesRange) -> bool {
        props.iter().any(|id| self.uses_derive(id.0 as usize))
    }

    pub fn arguments(
        &self,
        u: &exact_plan::ComponentUsesRow,
    ) -> impl Iterator<Item = (usize, Code)> + '_ {
        let start = self.plan.component_def(u.def).props.start as usize;
        u.args
            .iter()
            .enumerate()
            .filter(move |(i, _)| self.uses_derive(start + i))
            .map(|(i, a)| (i, self.plan.arg(a).expr))
    }

    pub fn project_value(
        &self,
        row: &ResourcesRow,
        value: &exact_plan::Value,
    ) -> exact_plan::Value {
        use exact_plan::Value;
        if let (Some(fields), Value::Record(values)) = (self.selected_fields(row), value) {
            Value::Record(
                fields
                    .iter()
                    .zip(values.iter())
                    .filter(|(f, _)| f.is_some())
                    .map(|(_, v)| v.clone())
                    .collect(),
            )
        } else {
            value.clone()
        }
    }

    pub fn reads_for(&self, row: &ResourcesRow) -> Reads {
        let roots;
        let codes = if let Some(s) = &self.selection {
            &s.roots
        } else {
            roots = crate::demand::roots(self.plan, &[]);
            &roots
        };
        Reads::for_resource(self.plan, codes, |i, pc| {
            let index = self
                .selection
                .as_ref()
                .map_or(Some(i as u32), |s| s.indices[s.source(i, pc)]);
            index.is_some_and(|id| self[id as usize].name == row.name)
        })
    }

    pub fn viewport(&self) -> Reads {
        let plan = self.plan;
        let Some(s) = self.selection.as_ref() else {
            return Reads::of(plan);
        };
        Reads::for_resource(plan, &s.roots, |_, _| true)
    }

    pub fn bodies(&self) -> Vec<Code> {
        if let Some(s) = &self.selection {
            return s.bodies.clone();
        }
        let mut bodies = vec![];
        self.plan.each_code(&mut |c| bodies.push(c));
        bodies
    }

    /// Project a resource operand or the field of a direct resource read.
    pub fn operand(&self, code: Code, ops: &[Instruction], at: usize) -> u32 {
        let op = &ops[at];
        let id = op.args[0] as u32;
        if self.selection.is_none() {
            return id;
        }
        if op.op == Opcode::Field && at > 0 && ops[at - 1].op == Opcode::LoadResource {
            return self.field(
                ops[at - 1].args[0] as usize,
                id,
                code.offset + ops[at - 1].pc as u32,
            );
        }
        self.index(code, op)
    }

    pub fn index(&self, code: Code, op: &Instruction) -> u32 {
        let id = op.args[0] as u32;
        if matches!(op.op.operands().first(), Some(Operand::Idx("resources"))) {
            let Some(s) = &self.selection else { return id };
            self.output(s.source(id as usize, code.offset + op.pc as u32) as u32)
        } else {
            id
        }
    }

    pub fn instructions(&self) -> impl Iterator<Item = Instruction> + '_ {
        let whole = Code {
            offset: 0,
            len: self.plan.code_len() as u32,
        };
        let selected = self.selection.as_ref().map(|s| s.bodies.as_slice());
        selected
            .into_iter()
            .flatten()
            .copied()
            .chain(selected.is_none().then_some(whole))
            .flat_map(|c| instructions(self.plan.code(c)).flatten())
    }
}
