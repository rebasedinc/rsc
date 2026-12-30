//! The pinned `methods` pass: the rules on a call of a method, by the name of the method and in the order of that pass.
//! A rule stays silent when the types of the function do not show a fact that it needs.

use super::body::{Body, Constructed, spanning};
use super::options::{mentions, plain_binding};
use super::*;
use rsc_analysis::Ty;

mod chains;
mod clones;
mod closures;
mod identity;
mod iterators;
mod library;
mod options;
mod outcomes;
mod owned;
mod resources;
mod sequences;
mod strings;
mod unwraps;
mod values;

pub(super) const ROWS: &[Row] = &[
    Row(
        "chars_last_cmp chars_next_cmp manual_is_variant_and",
        Check::Body(&[Form::Binary], |body, n, out| {
            if binary(n).is_some_and(|[_, o, _]| src(o) == "||") {
                outcomes::either(body, n, out);
            } else {
                strings::compared(body, n, out);
                outcomes::compared(body, n, out);
            }
        }),
    ),
    Row(
        "big_endian_bytes clone_on_copy create_dir exit expect_used from_str_radix_10 host_endian_bytes \
         io_other_error ip_constant little_endian_bytes manual_c_str_literals mem_forget option_zip_none \
         size_of_ref str_to_string string_from_utf8_as_bytes swap_with_temporary unnecessary_fallible_conversions \
         unwrap_used useless_nonzero_new_unchecked",
        Check::Body(&[Form::Call], |body, n, out| body.path_call(n, out)),
    ),
    Row(
        "big_endian_bytes bind_instead_of_map by_ref_peekable_peek bytes_count_to_len bytes_nth \
         case_sensitive_file_extension_comparisons chunks_exact_to_as_chunks clear_with_drain clone_on_copy \
         clone_on_ref_ptr cloned_instead_of_copied collapsible_str_replace const_is_empty \
         double_ended_iterator_last drain_collect err_expect expect_fun_call expect_used extend_with_drain \
         filetype_is_file filter_map_bool_then filter_map_identity filter_map_next filter_next flat_map_identity \
         flat_map_option format_collect get_first get_last_with_len get_unwrap host_endian_bytes implicit_clone \
         inefficient_to_string inspect_for_each into_iter_on_ref is_digit_ascii_radix iter_cloned_collect \
         iter_count iter_filter_is_ok iter_filter_is_some iter_kv_map iter_next_slice iter_nth iter_nth_zero \
         iter_on_empty_collections iter_on_single_items iter_out_of_bounds iter_overeager_cloned iter_skip_next \
         iter_skip_zero iter_with_drain iterator_step_by_zero join_absolute_paths lines_filter_map_ok \
         little_endian_bytes manual_c_str_literals manual_clear manual_contains manual_filter_map manual_find_map \
         manual_inspect manual_is_variant_and manual_next_back manual_ok_or manual_option_zip \
         manual_pattern_char_comparison manual_repeat_n manual_saturating_arithmetic manual_split_once \
         manual_str_repeat manual_try_fold map_all_any_identity map_clone map_collect_result_unit map_err_ignore \
         map_flatten map_identity map_or_identity map_unwrap_or map_with_unused_argument_over_ranges mut_mutex_lock \
         naive_bytecount needless_as_bytes needless_character_iteration needless_option_as_deref \
         needless_option_take needless_splitn no_effect_replace nonsensical_open_options obfuscated_if_else \
         ok_expect option_as_ref_cloned option_as_ref_deref option_filter_map option_map_or_none option_zip_none \
         or_fun_call or_then_unwrap path_buf_push_overwrite path_ends_with_ext ptr_offset_by_literal \
         ptr_offset_with_cast range_zip_with_len read_line_without_trim readonly_write_lock redundant_as_str \
         redundant_iter_cloned repeat_once result_filter_map result_map_or_into_option return_and_then \
         search_is_some seek_from_current seek_to_start_instead_of_rewind single_char_add_str single_char_pattern \
         skip_while_next sliced_string_as_bytes some_filter stable_sort_primitive str_split_at_newline \
         str_to_string string_extend_chars string_lit_as_bytes string_lit_chars_any suspicious_command_arg_space \
         suspicious_map suspicious_open_options suspicious_splitn suspicious_to_owned to_digit_is_some \
         trim_split_whitespace unbuffered_bytes uninit_assumed_init unit_hash unnecessary_as_slice \
         unnecessary_fallible_conversions unnecessary_filter_map unnecessary_find_map unnecessary_first_then_check \
         unnecessary_fold unnecessary_get_then_check unnecessary_join unnecessary_lazy_evaluations \
         unnecessary_literal_unwrap unnecessary_min_or_max unnecessary_option_map_or_else \
         unnecessary_result_map_or_else unnecessary_sort_by unnecessary_to_owned unwrap_or_default unwrap_used \
         useless_asref vec_resize_to_zero verbose_file_reads waker_clone_wake zst_offset",
        Check::Body(&[Form::Method], |body, n, out| {
            if let Some(call) = Call::any(n) {
                body.check(&call, out);
            }
        }),
    ),
];

/// A call of a method.
struct Call<'a> {
    node: Node<'a>,
    name: &'a str,
    /// The name of the method in the source.
    member: Span,
    receiver: Node<'a>,
    args: Vec<Node<'a>>,
}

impl<'a> Call<'a> {
    fn any(n: Node<'a>) -> Option<Self> {
        let node = unwrapped(n);
        Some(Self {
            node,
            name: method_name(node)?,
            member: first(node).and_then(ident)?,
            receiver: node.method_receiver()?,
            args: node.child_nodes().skip(1).collect(),
        })
    }

    /// A call whose receiver and arguments no macro writes.
    fn of(n: Node<'a>) -> Option<Self> {
        Self::any(n).filter(Self::plain)
    }

    fn plain(&self) -> bool {
        let mut operands = std::iter::once(&self.receiver).chain(&self.args);
        !operands.any(|v| called(unwrapped(*v)).is_some())
    }

    /// The call from the name of the method.
    fn tail(&self) -> Span {
        self.member.start..self.node.range().end
    }
}

/// A closure that is no coroutine.
struct Closure<'a> {
    node: Node<'a>,
    parameters: Vec<Node<'a>>,
    /// The stated type of the result. The type `_` states none.
    result: Option<Node<'a>>,
    body: Node<'a>,
}

impl<'a> Closure<'a> {
    fn of(n: Node<'a>) -> Option<Self> {
        let node = unwrapped(n);
        if !closure(node) || word(node, "async") {
            return None;
        }
        Some(Self {
            node,
            parameters: params(node).map(|p| child(p, N::Pattern)).collect::<Option<_>>()?,
            result: child(node, N::Type).filter(|t| src(*t) != "_"),
            body: node.child_nodes().last()?,
        })
    }

    /// The closure before its body, as `move |x| -> u8`.
    fn header(&self) -> &'a str {
        let (start, body) = (self.node.range().start, self.body.range().start);
        let bar = self.node.children().filter_map(|c| match c {
            Element::Token(_, r) if r.end <= body && slice(self.node, r.clone()).ends_with('|') => Some(r.end),
            _ => None,
        });
        let end = child(self.node, N::Type).map(|t| t.range().end).or_else(|| bar.last());
        slice(self.node, start..end.unwrap_or(body))
    }

    /// Whether the body uses no parameter.
    fn constant(&self) -> bool {
        let mut names = self.parameters.iter().flat_map(|p| bound(*p));
        names.all(|(token, n)| !mentions(self.body, symbol(slice(n, token))))
    }

    /// Whether each parameter is a name or `_`, so that no pattern states a type.
    fn plain(&self) -> bool {
        self.parameters
            .iter()
            .all(|p| src(*p) == "_" || word(*p, "@") || named(*p).is_some())
    }

    /// The name of the only parameter. A body that binds the name again gives none.
    fn parameter(&self) -> Option<&'a str> {
        let [pattern] = self.parameters[..] else { return None };
        let own = named(pattern)?;
        let mut names = bound(self.body).into_iter();
        names.all(|(token, n)| symbol(slice(n, token)) != own).then_some(own)
    }
}

/// The name that a pattern of one name binds, as `x` or `mut x`.
fn named(pattern: Node<'_>) -> Option<&str> {
    plain_binding(src(pattern)).map(symbol)
}

/// Whether an expression names a local.
fn names(n: Node<'_>, name: &str) -> bool {
    let n = unwrapped(n);
    identifier(n) && symbol(src(n)) == name
}

impl<'a> Body<'a> {
    fn check(&self, call: &Call<'a>, out: &mut Output) {
        if call.plain() {
            self.chain(call, out);
        }
        unwraps::computed(self, call, out);
        library::method(self, call, out);
        match (call.name, call.args.as_slice()) {
            ("clone", []) => clones::method(self, call, out),
            ("into_iter", []) => sequences::borrowed(self, call, out),
            ("truncate", [_]) => sequences::cleared(self, call, out),
            ("unwrap" | "unwrap_err", []) | ("expect" | "expect_err", [_]) => {
                if let ("expect", [message]) = (call.name, &call.args[..]) {
                    unwraps::message(self, call, *message, out);
                }
                outcomes::used(self, call.node, call.name, call.receiver, out);
            }
            ("insert_str", [_, _]) | ("push_str", [_]) => strings::added(self, call, out),
            ("split_whitespace", []) => {
                if let Some(before) = Call::any(call.receiver).filter(|b| b.args.is_empty()) {
                    strings::chained(self, call, &before, out);
                }
            }
            (
                "cloned" | "copied" | "into_owned" | "to_os_string" | "to_owned" | "to_path_buf" | "to_string"
                | "to_vec",
                [],
            ) => {
                if call.name == "to_string" {
                    clones::string(self, call, out);
                }
                owned::copy(self, call, out);
            }
            ("map_or", [other, f]) => identity::default(self, call, [*other, *f], out),
            ("zip", [other]) if self.standard(call.receiver) == Some("Option") => {
                options::zip_none(self, call.node, [call.receiver, *other], Some(call.tail()), out);
            }
            (_, [argument]) => owned::key(self, call, *argument, out),
            _ => {}
        }
    }

    // The checks of a call whose operands no macro writes.
    fn chain(&self, call: &Call<'a>, out: &mut Output) {
        let args = call.args.as_slice();
        let before = Call::of(call.receiver);
        let after = |names: &[&str]| before.as_ref().filter(|b| names.contains(&b.name));
        match (call.name, args) {
            ("all" | "any", [f]) => {
                if let Some(map) = after(&["map"])
                    && let [f] = map.args[..]
                {
                    chains::mapped(self, call, map, f, out);
                }
                if let Some(cloned) = after(&["cloned"]) {
                    chains::copied(self, call, cloned, out);
                }
                if let Some(chars) = after(&["chars"]) {
                    strings::tested(self, call, chars, *f, out);
                    if call.name == "any" {
                        strings::matching(self, call, chars, *f, out);
                    }
                }
                if let Some(iter) = after(&["iter"]).filter(|_| call.name == "any") {
                    sequences::contains(self, call, iter, *f, out);
                }
            }
            ("as_mut" | "as_ref", []) => clones::viewed(self, call, out),
            ("as_ptr", []) => strings::pointer(self, call, out),
            ("cloned", []) => clones::cloned(self, call, before.as_ref(), out),
            ("collect", []) => match before.as_ref().map(|b| (b.name, b)) {
                Some(("cloned" | "copied", copy)) => clones::collected(self, call, copy, out),
                Some(("take", take)) => strings::copies(self, call, take, out),
                Some(("drain", drain)) => sequences::drained(self, call, drain, out),
                Some(("map", map)) if let [f] = map.args[..] => {
                    chains::mapped(self, call, map, f, out);
                    closures::formatted(self, call, f, out);
                }
                _ => {}
            },
            ("as_bytes" | "count" | "is_empty" | "len", []) => {
                if let Some(before) = before.as_ref().filter(|b| b.args.is_empty()) {
                    strings::chained(self, call, before, out);
                }
                match (call.name, before.as_ref().map(|b| (b.name, b))) {
                    ("as_bytes", _) => strings::sliced(self, call, out),
                    ("is_empty", _) => chains::vacant(self, call, out),
                    ("count", Some(("cloned", cloned))) => chains::copied(self, call, cloned, out),
                    ("count", Some(("map", map))) if let [f] = map.args[..] => {
                        chains::mapped(self, call, map, f, out);
                    }
                    ("count", Some(("filter", filter))) if let [f] = filter.args[..] => {
                        iterators::bytes(self, call, filter, f, out);
                    }
                    _ => {}
                }
                if let Some(iter) = after(&["iter", "iter_mut", "into_iter"]).filter(|_| call.name == "count") {
                    sequences::count(self, call, iter, out);
                }
            }
            ("add" | "sub" | "offset" | "wrapping_add" | "wrapping_sub" | "wrapping_offset", [by]) => {
                values::offset(self, call, *by, out);
            }
            ("assume_init", []) => values::assumed(self, call, out),
            ("arg", [value]) => resources::argument(self, call, *value, out),
            ("bytes", []) => resources::unbuffered(self, call, out),
            ("is_file", []) => resources::regular(self, call, out),
            ("open", [_]) => resources::opened(self, call, out),
            ("read_line", [buffer]) => resources::lined(self, call, *buffer, out),
            ("read_to_end" | "read_to_string", [_]) => resources::whole(self, call, out),
            ("write", []) => resources::guarded(self, call, out),
            ("iter" | "iter_mut" | "into_iter", []) => iterators::alone(self, call, out),
            ("ends_with", [end]) => strings::ending(self, call, *end, out),
            ("hash", [state]) => values::hashed(self, call, *state, out),
            ("lock", []) => values::locked(self, call, out),
            ("min" | "max", [other]) => values::limited(self, call, *other, out),
            ("seek", [to]) => values::sought(self, call, *to, out),
            ("try_into", []) => values::converted(self, call.node, None, out),
            ("wake", []) => {
                if let Some(clone) = after(&["clone"]) {
                    values::woken(self, call, clone, out);
                }
            }
            ("extend", [value]) => {
                strings::extended(self, call, *value, out);
                sequences::appended(self, call, *value, out);
            }
            ("as_slice" | "as_mut_slice", []) => sequences::viewed(self, call, out),
            ("chunks_exact" | "chunks_exact_mut", [size]) if self.minor >= 88 => {
                sequences::chunks(self, call, *size, out);
            }
            ("drain", [] | [_]) => sequences::emptied(self, call, out),
            ("get", [index]) => sequences::ends(self, call, *index, out),
            ("next", []) => match before.as_ref().map(|b| (b.name, b)) {
                Some(("iter" | "iter_mut", iter)) => sequences::head(self, call, iter, out),
                Some(("skip", skip)) => sequences::skipped(self, call, skip, out),
                Some(("cloned", cloned)) => chains::copied(self, call, cloned, out),
                Some(("filter" | "rev" | "skip_while", before)) => chains::first_item(self, call, before, out),
                Some(("filter_map", map))
                    if self.minor >= 30
                        && let [f] = map.args[..] =>
                {
                    chains::found(self, call, map, f, out);
                }
                _ => {}
            },
            ("next_back", []) if self.minor >= 27 => {
                if let Some(filter) = after(&["filter"]) {
                    chains::first_item(self, call, filter, out);
                }
            }
            ("last", []) => {
                if let Some(cloned) = after(&["cloned"]) {
                    chains::copied(self, call, cloned, out);
                }
                chains::last(self, call, out);
            }
            ("flatten", []) => {
                match before.as_ref().map(|b| (b.name, b)) {
                    Some(("map", map)) if let [f] = map.args[..] => chains::flattened(self, call, map, f, out),
                    Some(("cloned", cloned)) => chains::copied(self, call, cloned, out),
                    _ => {}
                }
                chains::endless(self, call, out);
            }
            ("find_map", [f]) => chains::sifted(self, call, *f, out),
            ("find", [_]) => {
                if let Some(cloned) = after(&["cloned"]) {
                    chains::copied(self, call, cloned, out);
                }
            }
            ("for_each", [_]) => match before.as_ref().map(|b| (b.name, b)) {
                Some(("inspect", inspect)) => chains::visited(self, call, inspect, out),
                Some(("cloned", cloned)) => chains::copied(self, call, cloned, out),
                _ => {}
            },
            ("peek", []) => {
                if let Some(peekable) = after(&["peekable"]) {
                    chains::peeked(self, call, peekable, out);
                }
            }
            ("zip", [range]) => {
                if let Some(iter) = after(&["iter"]) {
                    chains::zipped(self, call, iter, *range, out);
                }
            }
            ("resize", [_, _]) => sequences::cleared(self, call, out),
            ("skip" | "take", [count]) => {
                sequences::beyond(self, call, *count, out);
                if call.name == "take" {
                    chains::taken(self, call, *count, out);
                }
                if let Some(cloned) = after(&["cloned"]) {
                    chains::copied(self, call, cloned, out);
                }
            }
            ("sort", []) => sequences::stable(self, call, out),
            ("sort_by" | "sort_unstable_by", [f]) => sequences::sorted(self, call, *f, out),
            ("step_by", [step]) => sequences::stepped(self, call, *step, out),
            ("is_digit", [radix]) => strings::digit(self, call, *radix, out),
            ("join", [part]) if let Some(collect) = after(&["collect"]) => {
                chains::united(self, call, collect, *part, out)
            }
            ("join" | "push", [part]) => strings::joined(self, call, *part, out),
            ("nth", [index]) => {
                if let Some(bytes) = after(&["bytes"]) {
                    strings::nth(self, call, bytes, *index, out);
                } else if let Some(cloned) = after(&["cloned"]) {
                    chains::copied(self, call, cloned, out);
                } else {
                    sequences::nth(self, call, after(&["iter", "iter_mut"]), *index, out);
                }
            }
            ("repeat", [count]) => strings::repeated(self, call, *count, out),
            ("replace", [from, to]) | ("replacen", [from, to, _]) => strings::replaced(self, call, [*from, *to], out),
            ("rsplitn" | "rsplitn_mut" | "splitn" | "splitn_mut", [count, _]) => {
                strings::limited(self, call, *count, out);
            }
            ("split", [at]) => {
                if let Some(trim) = after(&["trim"]) {
                    strings::lines(self, call, trim, *at, out);
                }
            }
            ("to_os_string" | "to_owned" | "to_path_buf" | "to_string" | "to_vec", []) => {
                clones::owned(self, call, out);
            }
            ("and_then", [f]) => {
                options::zipped(self, call, *f, out);
                let bound = ["Some", "Ok"].iter().any(|v| options::bind(self, call, *f, v, out));
                if !bound && !options::lazy(self, call, *f, "and", true, out) {
                    outcomes::returned(self, call, *f, out);
                }
            }
            ("or_else", [f]) => {
                if !options::bind(self, call, *f, "Err", out) {
                    options::lazy(self, call, *f, "or", false, out);
                }
            }
            ("ok_or_else", [f]) => _ = options::lazy(self, call, *f, "ok_or", true, out),
            ("get_or_insert_with", [f]) => _ = options::lazy(self, call, *f, "get_or_insert", false, out),
            ("then", [f]) if self.minor >= 62 => _ = options::lazy(self, call, *f, "then_some", true, out),
            ("take" | "as_deref" | "as_deref_mut", []) => options::unchanged(self, call, out),
            ("unwrap_or" | "unwrap_or_default" | "unwrap_or_else", _) => {
                let map = after(&["map"]).and_then(|map| Some((map, *map.args.first()?)));
                let known = map.is_none_or(|(map, _)| self.typed.ty(map.receiver).is_some());
                let reported = map.is_some_and(|(map, f)| outcomes::defaulted(self, call, map, f, out));
                match (after(&["then", "then_some"]), args) {
                    (Some(chained), _) => options::obfuscated(self, call, chained, out),
                    (None, [f]) if call.name == "unwrap_or_else" && known && !reported => {
                        options::lazy(self, call, *f, "unwrap_or", false, out);
                    }
                    _ => {}
                }
                if call.name != "unwrap_or_else"
                    && let Some(checked) = after(&["checked_add", "checked_sub", "checked_mul"])
                {
                    values::saturating(self, call, checked, out);
                }
                options::literal(self, call, out);
            }
            ("filter", [f]) => {
                if let Some(cloned) = after(&["cloned"]) {
                    chains::copied(self, call, cloned, out);
                }
                options::some(self, call, *f, out);
                if self.minor >= 29 {
                    iterators::kept(self, call, *f, out);
                }
            }
            ("flat_map" | "filter_map", [f]) => {
                if call.name == "filter_map" {
                    chains::sifted(self, call, *f, out);
                    chains::conditional(self, call, *f, out);
                }
                if call.name == "flat_map" {
                    chains::optional(self, call, *f, out);
                }
                chains::endless(self, call, out);
                iterators::entries(self, call, *f, out);
                identity::adapter(self, call, *f, out);
            }
            ("fold", [init, f]) => {
                chains::attempted(self, call, [*init, *f], out);
                iterators::fold(self, call, [*init, *f], out);
            }
            ("is_some" | "is_none", []) => match before.as_ref().map(|b| (b.name, b)) {
                Some(("get" | "first", before)) => options::checked(self, call, before, out),
                Some(("filter", filter)) if let [f] = filter.args[..] => {
                    outcomes::filtered(self, call, filter, f, out);
                }
                Some(("find" | "position" | "rposition", search)) if let [f] = search.args[..] => {
                    outcomes::searched(self, call, search, f, out);
                }
                _ => {}
            },
            ("is_some_and", [f]) => {
                if let Some(ok) = after(&["ok"]) {
                    outcomes::converted(self, call, ok, *f, out);
                }
            }
            ("map" | "map_err", [f]) => {
                if call.name == "map" {
                    clones::mapped(self, call, *f, out);
                    closures::counted(self, call, *f, out);
                } else {
                    closures::ignored(self, call, *f, out);
                }
                iterators::entries(self, call, *f, out);
                match after(&["cloned", "filter", "find", "as_ref", "as_mut"]).filter(|_| call.name == "map") {
                    Some(cloned) if cloned.name == "cloned" => chains::copied(self, call, cloned, out),
                    Some(before) if let [test] = before.args[..] => {
                        iterators::filtered(self, call, before, [test, *f], out);
                    }
                    Some(before) if before.args.is_empty() => options::dereferenced(self, call, before, *f, out),
                    _ => {}
                }
                identity::adapter(self, call, *f, out);
                closures::inspected(self, call, *f, out);
            }
            ("map_or" | "map_or_else", [other, f]) => {
                options::mapped(self, call, [*other, *f], out);
                if call.name == "map_or_else" {
                    identity::default(self, call, [*other, *f], out);
                    options::lazy(self, call, *other, "map_or", false, out);
                }
            }
            ("unwrap" | "unwrap_err" | "unwrap_unchecked" | "unwrap_err_unchecked", [])
            | ("expect" | "expect_err", [_]) => {
                if let Some(before) = after(&["ok", "err", "or"]) {
                    options::pair(self, call, before, out);
                }
                if let Some(get) = after(&["get", "get_mut"]).filter(|_| call.name == "unwrap")
                    && let [index] = get.args[..]
                {
                    sequences::indexed(self, call, get, index, out);
                }
                options::literal(self, call, out);
            }
            _ => {}
        }
    }

    // The checks of a call of a path.
    fn path_call(&self, n: Node<'a>, out: &mut Output) {
        let Some(path) = first(n).filter(|p| p.kind() == N::Path) else {
            return;
        };
        let args: Vec<_> = n.child_nodes().skip(1).collect();
        library::function(self, n, path, &args, out);
        let owner = || self.typed.qualifier(path);
        match (leaf(path).unwrap_or_default(), args.as_slice()) {
            (name @ ("unwrap" | "unwrap_err"), [value]) | (name @ ("expect" | "expect_err"), [value, _])
                if matches!(owner(), Ty::Std("Option" | "Result", _)) =>
            {
                outcomes::used(self, n, name, *value, out);
            }
            ("zip", [a, b]) if matches!(owner(), Ty::Std("Option", _)) => {
                options::zip_none(self, n, [*a, *b], None, out);
            }
            ("clone", [value]) => {
                if let Some([own]) = self.typed.selected(path, "clone::Clone::clone").as_deref() {
                    clones::function(self, n, own, *value, out);
                }
            }
            (name, [value]) if matches!(owner(), Ty::Std("CStr", _)) => {
                strings::constructed(self, n, name, *value, out);
            }
            ("from_utf8", [bytes]) if self.foreign(path, "str::from_utf8") => strings::decoded(self, n, *bytes, out),
            ("swap", [a, b]) => {
                if let Some([own]) = self.typed.selected(path, "mem::swap").as_deref() {
                    values::swapped(self, n, own, [*a, *b], out);
                }
            }
            ("try_from" | "try_into", [_]) => values::converted(self, n, Some(path), out),
            ("new_unchecked", [value]) if matches!(owner(), Ty::Std("NonZero", _)) => {
                values::nonzero(self, n, path, *value, out);
            }
            ("new", [kind, error]) => values::failed(self, n, path, [*kind, *error], out),
            ("exit", [_]) if self.foreign(path, "process::exit") => resources::exits(self, n, out),
            ("new", parts @ ([_, _, _, _] | [_, _, _, _, _, _, _, _]))
                if ["net::Ipv4Addr::new", "net::Ipv6Addr::new"]
                    .iter()
                    .any(|whole| self.foreign(path, whole)) =>
            {
                resources::address(self, n, path, parts, out);
            }
            _ => {}
        }
    }

    /// The method call on the value of an expression.
    fn next(&self, n: Node<'a>) -> Option<Call<'a>> {
        // The member stands around the receiver, and the call around the member.
        let call = self.around(n).nth(1).and_then(Call::any)?;
        (unwrapped(call.receiver).range() == unwrapped(n).range()).then_some(call)
    }

    /// The type whose method a call selects, without references.
    fn own(&self, call: &Call<'a>) -> Option<Ty> {
        let ty = self.typed.ty(call.receiver)?;
        self.typed.method(&ty, call.name).map(|m| m.own)
    }

    /// The local function and the stated parameter type of an argument. A method includes `self` in its parameters.
    pub(super) fn formal(&self, call: Node<'a>, argument: Node<'a>) -> Option<(Node<'a>, Node<'a>)> {
        let mut index = call
            .child_nodes()
            .position(|a| unwrapped(a).range() == argument.range())?;
        let item = if let Some(receiver) = call.method_receiver() {
            let ty = self.typed.ty(receiver)?;
            let items = self.typed.types().associated(ty.peeled(), method_name(call)?);
            let [(_, item)] = items[..] else { return None };
            item
        } else {
            let (file, start) = self.typed.function(first(call)?)?;
            index = index.checked_sub(1)?;
            self.definition(file, start)?
        };
        Some((item, child(params(item).nth(index)?, N::Type)?))
    }

    /// Whether the library alone has the method `name` of a value.
    fn trusted(&self, n: Node<'a>, name: &str) -> bool {
        let found = self.typed.ty(n).and_then(|ty| self.typed.method(&ty, name));
        found.is_some_and(|m| m.library)
    }

    /// Whether a value is an iterator that a collection just lent, as `x.iter()`. It owns no item and calls no function
    /// of another crate.
    fn lent(&self, n: Node<'a>) -> bool {
        let owned = |c: &Call<'a>| self.typed.receives(&self.typed.ty(c.receiver)?, c.name);
        Call::any(n).is_some_and(|c| {
            c.args.is_empty() && self.trusted(c.receiver, c.name) && owned(&c) != Some(rsc_analysis::SelfKind::Value)
        })
    }

    /// The call from the name of the method, with the parentheses after it.
    fn tail(&self, call: &Call<'a>) -> Span {
        call.member.start..self.span(call.node).end
    }

    /// The slice that an expression gives, as the pinned `derefs_to_slice` reads it: the receiver of `x.iter()`, or the
    /// expression itself when it is a slice, a reference or a `Box`.
    fn slice(&self, n: Node<'a>) -> Option<Node<'a>> {
        fn held(ty: &Ty) -> bool {
            match ty {
                Ty::Slice(_) | Ty::Array(_, Some(_)) | Ty::Std("Vec", _) => true,
                Ty::Ref(_, inner) => held(inner),
                Ty::Std("Box", args) => args.first().is_some_and(held),
                _ => false,
            }
        }
        if let Some(call) = Call::any(n) {
            let iterated = call.name == "iter" && self.typed.ty(call.receiver).is_some_and(|ty| held(&ty));
            return iterated.then_some(call.receiver);
        }
        let ty = self.typed.ty(n)?;
        (matches!(ty, Ty::Slice(_) | Ty::Ref(..) | Ty::Std("Box", _)) && held(&ty)).then_some(n)
    }

    /// Whether the method around an expression takes it by `&mut`.
    fn exclusive(&self, n: Node<'a>) -> bool {
        let kind = || self.typed.receives(&self.typed.ty(n)?, self.next(n)?.name);
        kind() == Some(rsc_analysis::SelfKind::Exclusive)
    }
}
