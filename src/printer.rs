use crate::ir::{Context, Operation, Value, ValueOwner};
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::fmt::{Arguments, Display, Formatter, Result, Write};

pub struct OpAsmPrinter<'rewrite, 'a, C: Context, W> {
    writer: W,
    value_tracker: ValueTracker<'rewrite, 'a, C>,
}

struct ValueTracker<'rewrite, 'a, C: Context> {
    next_op_id: usize,
    next_arg_id: usize,
    id_by_owner: HashMap<C::Value<'rewrite, 'a>, PrintableValueId>,
}

#[derive(Debug, Clone, Copy)]
enum PrintableValueId {
    Placeholder,
    Arg(usize),
    Op(usize),
}

impl<'rewrite, 'a, C: Context> ValueTracker<'rewrite, 'a, C> {
    fn new() -> Self {
        Self {
            next_arg_id: 0,
            next_op_id: 0,
            id_by_owner: HashMap::new(),
        }
    }

    fn get_id(&mut self, value: C::Value<'rewrite, 'a>) -> PrintableValueId {
        match self.id_by_owner.entry(value) {
            Entry::Occupied(x) => *x.get(),
            Entry::Vacant(x) => match x.key().get_owner() {
                ValueOwner::Placeholder => PrintableValueId::Placeholder,
                ValueOwner::BlockArgument(_) => {
                    let id = PrintableValueId::Arg(self.next_arg_id);
                    x.insert(id);
                    self.next_arg_id += 1;
                    id
                }
                ValueOwner::Operation(_) => {
                    let id = PrintableValueId::Op(self.next_op_id);
                    x.insert(id);
                    self.next_op_id += 1;
                    id
                }
            },
        }
    }
}

impl<'rewrite, 'a, C: Context, W: Write> OpAsmPrinter<'rewrite, 'a, C, W> {
    pub fn new(writer: W) -> Self {
        Self {
            writer,
            value_tracker: ValueTracker::new(),
        }
    }

    pub(crate) fn write_operation(&mut self, op: C::Operation<'rewrite, 'a>) -> Result {
        if op.get_num_results() > 0 {
            self.print_comma_sep(op.get_results(), |this, v| this.write_value(v))?;
        }
        write!(self.writer, "\"op.name\"")?;
        self.write_operands(op.get_operands())?;
        write!(self.writer, " ")?;
        self.write_attributes(op.get_attributes())?;

        Ok(())
    }

    pub(crate) fn write_operands(
        &mut self,
        operands: impl Iterator<Item = C::Value<'rewrite, 'a>>,
    ) -> Result {
        write!(self.writer, "(")?;
        self.print_comma_sep(operands, |this, v| this.write_value(v))?;
        write!(self.writer, ")")
    }

    fn print_comma_sep<T, I, F>(&mut self, mut iter: I, mut fn_write: F) -> Result
    where
        I: Iterator<Item = T>,
        F: FnMut(&mut Self, T) -> Result,
    {
        if let Some(first) = iter.next() {
            fn_write(self, first)?;
            while let Some(next) = iter.next() {
                write!(self.writer, ", ")?;
                fn_write(self, next)?;
            }
        }

        Ok(())
    }

    pub(crate) fn write_attributes<'c>(
        &mut self,
        mut attrs: Attributes<impl Iterator<Item = NamedAttribute<'c>>>,
    ) {
        match attrs.iter.next() {
            None => (),
            Some(first) => {
                self.writer.push_str(" {");
                write_attr(&mut self.writer, first);
                while let Some(next) = attrs.iter.next() {
                    let _ = write!(self.writer, ", ");
                    write_attr(&mut self.writer, next);
                }
                self.writer.push('}');
            }
        }

        fn write_attr(buffer: &mut String, attr: NamedAttribute<'_>) {
            if attr.value().is_unit() {
                let _ = write!(
                    buffer,
                    "{}",
                    KeywordOrString(attr.name().as_string_ref().as_bytes())
                );
            } else {
                let _ = write!(
                    buffer,
                    "{} = {}",
                    KeywordOrString(attr.name().as_string_ref().as_bytes()),
                    attr.value()
                );
            }
        }
    }

    pub(crate) fn write_functional_type<'c>(
        &mut self,
        mut ty: FunctionalType<impl Iterator<Item = Type<'c>>, impl Iterator<Item = Type<'c>>>,
    ) {
        self.writer.push('(');
        match ty.0.next() {
            None => (),
            Some(first) => {
                let _ = write!(self.writer, "{}", first);
                while let Some(next) = ty.0.next() {
                    let _ = write!(self.writer, ", {}", next);
                }
            }
        }
        self.writer.push_str(") -> ");
        match ty.1.next() {
            None => self.writer.push_str("()"),
            Some(first) => {
                let mut next = ty.1.next();
                let wrapped = next.is_some();
                if wrapped {
                    self.writer.push('(');
                }
                let _ = write!(self.writer, "{}", first);
                while let Some(t) = next {
                    let _ = write!(self.writer, ", {}", t);
                    next = ty.1.next();
                }
                if wrapped {
                    self.writer.push(')');
                }
            }
        }
    }

    pub(crate) fn write_value(&mut self, value: C::Value<'rewrite, 'a>) -> Result {
        let id = self.value_tracker.get_id(value);
        write!(self.writer, "{id}")?;
    }
}

pub struct Attributes<I> {
    iter: I,
}

pub struct FunctionalType<O, R>(pub O, pub R);

pub struct Operands<I>(pub I);

impl<'c, I> Attributes<I>
where
    I: Iterator<Item = NamedAttribute<'c>>,
{
    pub fn all(iter: I) -> Self {
        Attributes { iter }
    }

    pub fn except(
        iter: I,
        names: &[Identifier<'c>],
    ) -> Attributes<impl Iterator<Item = NamedAttribute<'c>>> {
        let filtered = iter.filter(|a| names.iter().any(|n| a.name() == *n));
        Attributes { iter: filtered }
    }
}

struct KeywordOrString<'a>(&'a [u8]);

impl<'a> Display for KeywordOrString<'a> {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        return if is_bare_identifier(self.0) {
            write!(f, "{}", std::str::from_utf8(self.0).unwrap())
        } else {
            write!(f, "\"")?;
            for &c in self.0 {
                if c == b'\\' {
                    write!(f, "\\\\")?;
                } else if is_print(c) && c != b'"' {
                    write!(f, "{}", c as char)?;
                } else {
                    write!(f, "\\{}{}", hexdigit(c >> 4), hexdigit(c & 0x0F))?;
                }
            }
            write!(f, "\"")
        };

        fn is_bare_identifier(str: &[u8]) -> bool {
            if str.is_empty() || (str[0].is_ascii_alphabetic() && str[0] != b'_') {
                false
            } else {
                str.iter()
                    .skip(1)
                    .all(|&c| c.is_ascii_alphanumeric() || c == b'_' || c == b'$' || c == b'.')
            }
        }

        fn is_print(c: u8) -> bool {
            0x20 <= c && c <= 0x7e
        }

        fn hexdigit(c: u8) -> char {
            const LUT: [char; 16] = [
                '0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'A', 'B', 'C', 'D', 'E', 'F',
            ];
            LUT[c as usize]
        }
    }
}
