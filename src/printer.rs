use crate::ir::{Attribute, AttributeData, Context, Operation, Value, ValueOwner};
use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::fmt::{Arguments, Display, Formatter, Result, Write};

pub struct OpAsmPrinter<'rewrite, 'a, C: Context, W> {
    writer: W,
    value_tracker: ValueTracker<'rewrite, 'a, C>,
}

struct ValueTracker<'rewrite, 'a, C: Context + 'rewrite> {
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

impl Display for PrintableValueId {
    fn fmt(&self, f: &mut Formatter<'_>) -> Result {
        match self {
            Self::Placeholder => write!(f, "UNKNOWN_SSA_VALUE"),
            Self::Arg(i) => write!(f, "%arg{i}"),
            Self::Op(i) => write!(f, "%{i}"),
        }
    }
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

impl<'rewrite, 'a, C: Context + 'rewrite, W: Write> OpAsmPrinter<'rewrite, 'a, C, W> {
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
        write!(self.writer, "\"{}\"", op.name())?;
        self.write_operands(op.get_operands())?;
        write!(self.writer, " ")?;
        self.write_attributes(op.get_attributes())?;
        write!(self.writer, " : ")?;
        self.write_functional_type(
            op.get_operands().map(|o| o.get_type()),
            op.get_results().map(|r| r.get_type()),
        )?;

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
        attrs: impl Iterator<Item = (String, C::Attribute<'rewrite, 'a>)>,
    ) -> Result {
        write!(self.writer, "{{")?;
        self.print_comma_sep(attrs, |this, a| this.write_attribute_and_key(&a.0, a.1))?;
        write!(self.writer, "}}")
    }

    pub(crate) fn write_attribute_and_key(
        &mut self,
        key: &str,
        attribute: C::Attribute<'rewrite, 'a>,
    ) -> Result {
        write!(self.writer, "{}", KeywordOrString(key.as_bytes()))?;
        if !matches!(attribute.data(), AttributeData::Unit) {
            write!(self.writer, " = ")?;
            self.write_attribute(attribute)
        } else {
            Ok(())
        }
    }

    pub(crate) fn write_attribute(&mut self, attribute: C::Attribute<'rewrite, 'a>) -> Result {
        todo!()
    }

    pub(crate) fn write_attribute_data(
        &mut self,
        data: AttributeData<'_, 'rewrite, 'a, C>,
    ) -> Result {
        todo!()
    }

    pub(crate) fn write_functional_type(
        &mut self,
        operand_types: impl Iterator<Item = C::Attribute<'rewrite, 'a>>,
        mut result_types: impl Iterator<Item = C::Attribute<'rewrite, 'a>>,
    ) -> Result {
        write!(self.writer, "(")?;
        self.print_comma_sep(operand_types, |this, t| this.write_attribute(t))?;
        write!(self.writer, ") -> ")?;
        match result_types.next() {
            None => write!(self.writer, "()")?,
            Some(first) => {
                let mut next = result_types.next();
                let wrapped = next.is_some();
                if wrapped {
                    write!(self.writer, "(")?;
                }
                self.write_attribute(first)?;
                while let Some(t) = next {
                    self.write_attribute(t)?;
                    next = result_types.next();
                }
                if wrapped {
                    write!(self.writer, ")")?;
                }
            }
        };
        Ok(())
    }

    pub(crate) fn write_value(&mut self, value: C::Value<'rewrite, 'a>) -> Result {
        let id = self.value_tracker.get_id(value);
        write!(self.writer, "{id}")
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
