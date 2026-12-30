//! What one file of a crate shows to the others. A type or a finding depends on the bytes of its own file and on the
//! outline of each other file, so a host keeps the findings of a file while no other outline changes.

use std::{collections::BTreeMap, ops::Range};

use rsc_resolve::{
    Crate,
    expand::{Call, Observation},
};
use rsc_syntax::{NodeKind as N, ParseDiagnostic};

use crate::{
    Source,
    typed::syntax::{child, has},
};

/// The outline of a file: its bytes without these bodies.
#[must_use]
pub fn outline(source: &[u8], bodies: &[Range<usize>]) -> Vec<u8> {
    let starts = std::iter::once(0).chain(bodies.iter().map(|body| body.end));
    let ends = bodies.iter().map(|body| body.start).chain([source.len()]);
    join(starts.zip(ends).filter_map(|(start, end)| source.get(start..end)))
}

pub(crate) fn join<'a>(parts: impl Iterator<Item = &'a [u8]> + Clone) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(parts.clone().map(<[u8]>::len).sum());
    for part in parts {
        bytes.extend_from_slice(part);
    }
    bytes
}

impl Source<'_> {
    /// The inside of each function body that no other file of the crate sees, by the path of its file. Such a body holds
    /// no item, no `include!` and no code whose `cfg` the host cannot decide, no macro adds one of these or a syntax error
    /// to it, and no item around it is one of [`Crate::rewritten`]. A file with a syntax error or without a typed tree has
    /// no such body, and a crate without an expansion has none. `facts` is the crate before the expansion of its macros.
    #[must_use]
    pub fn bodies<'p>(&self, facts: &'p Crate<'_>) -> BTreeMap<&'p str, Vec<Range<usize>>> {
        let Some(view) = self.krate.expansion() else {
            return BTreeMap::new();
        };
        fn undecided<'a>(krate: &'a Crate<'_>, file: usize) -> impl Iterator<Item = usize> + 'a {
            krate
                .conditional(file)
                .iter()
                .filter_map(|(range, active)| active.is_none().then_some(range.start))
        }
        let mut all = BTreeMap::new();
        for (file, (path, tree)) in facts.files().enumerate() {
            // The selected branch of a `cfg_if!` is a second tree of its file. The file holds it as a macro call.
            all.entry(path).or_insert_with(|| {
                let mut bodies = Vec::new();
                // A syntax error can stand behind a body that it leaves open.
                let valid = !tree.diagnostics().iter().any(ParseDiagnostic::rejects_parse);
                for item in tree.root().descendants().filter(|n| valid && n.kind() == N::Item) {
                    show(&mut bodies, item.range().start);
                    if let Some(body) = child(item, N::Block).filter(|_| has(item, "fn")) {
                        bodies.push(body.range().start + 1..body.range().end - 1);
                    }
                }
                undecided(facts, file).for_each(|at| show(&mut bodies, at));
                // The names of such an item can be those of an export.
                for (&(_, start), &(end, _)) in facts.rewritten().range((file, 0)..(file + 1, 0)) {
                    let place = |at| bodies.partition_point(|body: &Range<usize>| body.start < at);
                    bodies.drain(place(start)..place(end));
                }
                bodies
            });
        }
        let paths: BTreeMap<_, _> = all.keys().map(|path| (view.file(path), *path)).collect();
        // The items of an included file have their place in that file, so the call shows its body.
        let included = |call: &&Call| matches!(call.observation, Some(Observation::File(_)));
        for place in view
            .calls()
            .iter()
            .filter(included)
            .filter_map(|call| self.outer(&call.site))
        {
            if let Some(bodies) = paths.get(&Some(place.file)).and_then(|path| all.get_mut(path)) {
                show(bodies, place.range.start);
            }
        }
        for (file, (path, tree)) in self.krate.files().enumerate() {
            // One body that nests too deep takes the types of its whole file.
            if let Some(bodies) = all.get_mut(path).filter(|_| self.files[file].nodes.is_empty()) {
                bodies.clear();
            }
            let Some(tokens) = self.tokens[file] else { continue };
            let items = tree.root().descendants().filter(|n| n.kind() == N::Item);
            let errors = tree.diagnostics().iter().filter(|error| error.rejects_parse());
            let places = items
                .map(|n| n.range().start)
                .chain(errors.map(|error| error.range.start));
            let mut near = 0;
            for at in places.chain(undecided(self.krate, file)) {
                // Code without a place can stand in each body.
                let Some((index, _, place)) = tokens.at(at, near) else {
                    return BTreeMap::new();
                };
                let Some(place) = self.outer(&place) else {
                    return BTreeMap::new();
                };
                near = index;
                if let Some(bodies) = paths.get(&Some(place.file)).and_then(|path| all.get_mut(path)) {
                    show(bodies, place.range.start);
                }
            }
        }
        all
    }
}

/// Drop the body that holds a byte.
fn show(bodies: &mut Vec<Range<usize>>, at: usize) {
    let after = bodies.partition_point(|body| body.start <= at);
    if let Some(last) = after.checked_sub(1).filter(|&last| at < bodies[last].end) {
        bodies.remove(last);
    }
}
