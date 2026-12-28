//! Eager built-ins consume classified arguments after their nested calls resolve.
//! Only the request host can supply files and environment variables.
use super::{Budget, Caller, Contribution, Error, Expanded, Form, OUT_DIR, Piece, Round, matcher, origins};
use crate::{collect, directory, join};
use rsc_syntax::stream::Spacing;
use rsc_syntax::{Kind, Literal, parse, parse_expression};
use std::rc::Rc;

/// The values of the operands. Each one is a string. `concat!` also takes a character, a Boolean value and a number
/// with an optional minus sign.
fn literals(args: &[Piece], name: &str, budget: &mut Budget) -> Result<Vec<String>, Error> {
    let invalid = || Error::Unsupported(name.into());
    let any = name == "concat";
    let mut result = Vec::new();
    let mut comma = false;
    let mut sign = "";
    let mut left = budget.bytes;
    for p in args.iter().filter(|p| p.invisible.is_none()) {
        budget.charge(1)?;
        if comma {
            if p.text() != "," {
                return Err(invalid());
            }
        } else if any && sign.is_empty() && p.text() == "-" {
            sign = "-";
            continue;
        } else {
            left = left.checked_sub(p.text().len()).ok_or(Error::Limit)?;
            let value = match p.kind {
                Kind::Literal(form) if !any => form.string_value(p.text()),
                Kind::Literal(form @ (Literal::Integer(_) | Literal::Float)) => form.concat_value(p.text()),
                Kind::Literal(form) if sign.is_empty() => form.concat_value(p.text()),
                Kind::Keyword if any && sign.is_empty() && matches!(p.text(), "true" | "false") => {
                    Some(p.text().into())
                }
                _ => None,
            };
            result.push(format!("{}{}", std::mem::take(&mut sign), value.ok_or_else(invalid)?));
        }
        comma = !comma;
    }
    if sign.is_empty() { Ok(result) } else { Err(invalid()) }
}

impl Expanded<'_> {
    pub(super) fn observe(
        &self,
        name: &str,
        form: Form,
        head: &Piece,
        args: &[Piece],
        budget: &mut Budget,
        round: &mut Round,
    ) -> Result<matcher::Match, Error> {
        let values = literals(args, name, budget)?;
        let call = &Caller::new(self.slot(), budget.calls, self.traced);
        let mut output = Vec::new();
        let mut observation = None;
        let mut emit = |kind: Kind, text: &str, spacing: Spacing| -> Result<(), Error> {
            let mut p = head.derived(call, output.len(), &[], None);
            p.kind = kind;
            p.spelling = Rc::from(text);
            p.spacing = spacing;
            let step = p.step.as_mut().ok_or(Error::Definition)?;
            Rc::make_mut(step).contribution = Contribution::Combined;
            budget.emit(&p)?;
            output.push(p);
            Ok(())
        };
        let string = Kind::Literal(Literal::Str);
        let (key, rest) = values.split_first().map_or(("", &[][..]), |(s, r)| (s.as_str(), r));
        match name {
            "concat" => emit(string, &quoted(&values.concat())?, Spacing::Alone)?,
            "env" | "option_env" if !values.is_empty() && (rest.is_empty() || name == "env" && rest.len() == 1) => {
                observation = Some(super::Observation::Environment(key.into()));
                let Some(value) = self.env_read(key) else {
                    round.env.insert(key.to_owned());
                    return Err(Error::Environment(key.into()));
                };
                let value = value.map_err(|failure| Error::Observation(key.into(), failure))?;
                if name == "env" {
                    let value = value.ok_or_else(|| Error::Environment(key.into()))?;
                    emit(string, &quoted(value)?, Spacing::Alone)?;
                } else {
                    for segment in [
                        "core",
                        "option",
                        "Option",
                        if value.is_some() { "Some" } else { "None" },
                    ] {
                        emit(Kind::Punct(b':'), ":", Spacing::Joint)?;
                        emit(Kind::Punct(b':'), ":", Spacing::JointHidden)?;
                        emit(Kind::Ident, segment, Spacing::JointHidden)?;
                    }
                    if let Some(text) = value {
                        emit(Kind::Punct(b'('), "(", Spacing::JointHidden)?;
                        emit(string, &quoted(text)?, Spacing::JointHidden)?;
                        emit(Kind::Punct(b')'), ")", Spacing::Alone)?;
                    }
                }
            }
            "include" | "include_bytes" | "include_str" if values.len() == 1 => {
                let path = if key.starts_with('/') || key.starts_with(OUT_DIR) {
                    key.to_owned()
                } else {
                    // rustc starts at the file of the outermost call.
                    let site = head.span();
                    let base = self.outer(&site).and_then(|site| self.path(site.file));
                    join(directory(base.ok_or(Error::Definition)?), key)
                };
                let Some(read) = self.file_read(&path) else {
                    round
                        .files
                        .entry(path.clone())
                        .and_modify(|b| *b |= name == "include")
                        .or_insert(name == "include");
                    return Err(Error::Missing(path));
                };
                let bytes = read
                    .map_err(|e| Error::Observation(path.clone(), e))?
                    .ok_or_else(|| Error::Missing(path.clone()))?;
                let file = self.file(&path).ok_or(Error::Definition)?;
                observation = Some(super::Observation::File(file));
                if name == "include" {
                    let tree = match form {
                        Form::Item => parse(bytes, self.input.edition),
                        Form::Expression | Form::Statement => parse_expression(bytes, self.input.edition),
                        _ => return Err(Error::Unsupported(name.into())),
                    };
                    if let Some(d) = tree.diagnostics().iter().find(|d| d.rejects_parse()) {
                        return Err(Error::Syntax(d.reason));
                    }
                    // The loader looks for the file of a module beside the file of the call, and rustc beside this file.
                    let (mut modules, cfg) = (Vec::new(), self.input.cfg);
                    collect::declarations(&tree, tree.root(), cfg, [""; 2], false, &mut modules, &mut None);
                    if !modules.is_empty() {
                        return Err(Error::Unsupported("module file".into()));
                    }
                    output = origins::physical(self.slot(), file, tree.root())?;
                    for (slot, p) in output.iter_mut().enumerate() {
                        *p = p.derived(call, slot, &[], None);
                        p.context = 0;
                        let step = p.step.as_mut().ok_or(Error::Definition)?;
                        Rc::make_mut(step).contribution = Contribution::Included;
                        budget.emit(p)?;
                    }
                } else if name == "include_str" {
                    let s = std::str::from_utf8(bytes).map_err(|_| Error::Unsupported(name.into()))?;
                    emit(string, &quoted(s)?, Spacing::Alone)?;
                } else {
                    if bytes.len() > ((64 << 20) - 3) / 4 {
                        return Err(Error::Limit);
                    }
                    let mut text = String::from("b\"");
                    for b in bytes {
                        text.extend(std::ascii::escape_default(*b).map(char::from));
                    }
                    text.push('"');
                    emit(Kind::Literal(Literal::ByteStr), &text, Spacing::Alone)?;
                }
            }
            _ => return Err(Error::Unsupported(name.into())),
        }
        Ok(matcher::Match {
            arm: 0,
            captures: Vec::new(),
            combinations: Vec::new(),
            output,
            observation,
        })
    }
}

// The pin writes each generated string with the default escapes. Bound the allocation before escaping.
pub(super) fn quoted(value: &str) -> Result<String, Error> {
    if value.len() > ((64 << 20) - 2) / 10 {
        return Err(Error::Limit);
    }
    Ok(format!("\"{}\"", value.escape_default()))
}
