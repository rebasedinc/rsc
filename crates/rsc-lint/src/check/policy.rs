//! Match rule identities across two registries for the same parsed source.

use std::collections::BTreeMap;

use rsc_syntax::SyntaxNode;

use super::{CheckError, EXPECTATION_INDEX, Effect, Evaluation, Event, Level, Pattern, Rules, opaque};

impl Event {
    fn matched_rule(&self) -> Option<usize> {
        match self.effect {
            Effect::Match(index) | Effect::Hidden { rule: index, .. } => Some(index),
            _ => None,
        }
    }
}

struct Changes<'a> {
    // Declaration order can change. Remap every retained identity, including disabled targets.
    current: Vec<Option<usize>>,
    // Only the attribute and the predicate determine a match in v1.
    reusable: Vec<bool>,
    fresh: BTreeMap<(&'a [u8], bool), Vec<Pattern>>,
}

impl<'a> Changes<'a> {
    fn between(old: &Rules<'_>, new: &Rules<'a>) -> Self {
        let mut current = vec![None; old.rules.len()];
        for (name, &index) in &old.by_name {
            current[index] = new.by_name.get(name).copied();
        }
        let mut previous = vec![None; new.rules.len()];
        for (&name, &slot) in &old.by_attribute {
            for pattern in &old.patterns[slot].all {
                if let Some(index) = current[pattern.rule] {
                    previous[index] = Some((name, pattern.predicate, pattern.including_cfg_attr));
                }
            }
        }
        let mut reusable = vec![false; new.rules.len()];
        let mut fresh = BTreeMap::<_, Vec<_>>::new();
        for (&name, &slot) in &new.by_attribute {
            for pattern in &new.patterns[slot].all {
                reusable[pattern.rule] =
                    previous[pattern.rule] == Some((name, pattern.predicate, pattern.including_cfg_attr));
                if !reusable[pattern.rule] {
                    fresh.entry((name, false)).or_default().push(*pattern);
                    if pattern.including_cfg_attr {
                        fresh.entry((name, true)).or_default().push(*pattern);
                    }
                }
            }
        }
        Self {
            current,
            reusable,
            fresh,
        }
    }

    fn retained(&self, old: usize) -> Option<usize> {
        self.current[old].filter(|&index| self.reusable[index])
    }

    // Without new predicates the old scopes still determine which matches are hidden.
    fn remap(&self, event: &Event, report_stale: bool) -> Result<Option<Event>, CheckError<'a>> {
        let effect = match event.effect {
            Effect::Directive(old) => {
                let index = self.current[old].ok_or_else(|| CheckError::UnknownExpectation(event.range.clone()))?;
                Some(Effect::Directive(index))
            }
            Effect::Unfulfilled(old) => self.retained(old).filter(|_| report_stale).map(Effect::Unfulfilled),
            Effect::ExternalModule => Some(Effect::ExternalModule),
            Effect::Match(old) => self.retained(old).map(Effect::Match),
            Effect::Hidden { rule, marker } => self.retained(rule).map(|rule| Effect::Hidden { rule, marker }),
        };
        Ok(effect.map(|effect| Event {
            at: event.at,
            range: event.range.clone(),
            effect,
        }))
    }
}

impl<'a, 't> Evaluation<'_, 'a, 't> {
    fn replay_policy(&mut self, changes: &Changes<'a>, events: &[Event]) -> Result<(), CheckError<'a>> {
        let report_stale = self.scopes.registry.rules[EXPECTATION_INDEX].level != Level::Allow;
        let mut batch = Vec::new();
        // A directive and its stale finding can share an attribute range. Only predicate matches reorder.
        for group in events.chunk_by(|left, right| {
            left.range == right.range && left.matched_rule().is_some() && right.matched_rule().is_some()
        }) {
            for event in group {
                if let Some(current) = changes.remap(event, report_stale)? {
                    batch.push(current);
                }
            }
            batch.sort_unstable_by_key(Event::matched_rule);
            for event in batch.drain(..) {
                self.scopes.apply(event)?;
            }
        }
        Ok(())
    }

    pub(crate) fn recheck(
        &mut self,
        root: SyntaxNode<'t>,
        old: &Rules<'_>,
        events: &[Event],
    ) -> Result<(), CheckError<'a>> {
        let new = self.scopes.registry;
        // A syntax match records its rule index. Keep its evaluation order only if the same index
        // still names the same enabled pattern. Levels and messages come from the current registry.
        let same = new.by_name == old.by_name
            && new.by_syntax == old.by_syntax
            && new.by_attribute == old.by_attribute
            && new.patterns == old.patterns
            && (new.rules[EXPECTATION_INDEX].level == Level::Allow)
                == (old.rules[EXPECTATION_INDEX].level == Level::Allow);
        if !same && !new.by_syntax.is_empty() {
            return self.walk(root);
        }
        self.remaining = self
            .remaining
            .checked_sub(events.len())
            .ok_or_else(|| CheckError::Work(root.range()))?;
        if same {
            for event in events {
                self.scopes.apply(event.clone())?;
            }
            return Ok(());
        }
        let changes = Changes::between(old, new);
        let enable_expectations = old.rules[EXPECTATION_INDEX].level == Level::Allow
            && self.scopes.registry.rules[EXPECTATION_INDEX].level != Level::Allow;
        if changes.fresh.is_empty() && !enable_expectations {
            return self.replay_policy(&changes, events);
        }
        // The retained tree visits attributes in the original order. A completed check also proves
        // a nonmatch when the attribute has no hit for an unchanged predicate.
        let mut hits = events
            .iter()
            .filter_map(|event| {
                let index = changes.retained(event.matched_rule()?)?;
                Some((event.range.start, index))
            })
            .peekable();
        let mut retained = Vec::new();
        for owner in root.descendants_pruned(opaque) {
            self.inspect(owner)?;
            for i in 0..self.candidates.len() {
                let attr = self.candidates[i].0;
                let start = attr.range().start;
                retained.clear();
                while let Some((_, rule)) = hits.next_if(|&(at, _)| at == start) {
                    retained.push(rule);
                }
                retained.sort_unstable();
                let fresh = changes
                    .fresh
                    .get(&(attr.name, attr.conditional))
                    .map_or(&[][..], Vec::as_slice);
                self.dispatch(owner, attr, fresh, &retained)?;
            }
        }
        assert!(
            hits.next().is_none(),
            "each retained hit has an attribute in the same tree"
        );
        Ok(())
    }
}
