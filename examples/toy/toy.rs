use robyn::dialect::builtin::{StringAttr, StringAttrAccess};
use robyn::dialect::Dialect;
use robyn::dialect::{OperationKind, OperationKindAccess};
use robyn::ir::{AttrData, Attribute, AttributeData, Operation, Region};
use robyn::ir::{Context, OpaqueAttributeData, Rewriter};
use robyn::utils::bitbox::{BitBox, TooManyBytesError};
use robyn::{declare_operation, operation_defaults};

pub struct ToyDialect;

impl Dialect for ToyDialect {
    fn register(ctx: &mut impl Context) {
        ctx.register_operation::<ReturnOp>();
    }

    fn name() -> &'static str {
        "toy"
    }
}

declare_operation!(FuncOp, FuncOpAccess, FuncOpOpaque);

impl OperationKind for FuncOp {
    operation_defaults!(ToyDialect, FuncOpAccess, FuncOpOpaque);

    fn valid_access<C: Context>(op: C::Operation<'_, '_>) -> bool {
        op.isa::<FuncOp>()
    }

    fn name() -> &'static str {
        "func"
    }
}

impl FuncOp {
    pub fn create<'rewrite, C: Context>(
        rewriter: &C::Rewriter<'rewrite>,
        name: String,
        r#type: C::OpaqueAttr<'rewrite>,
    ) -> Result<C::OpaqueOperation<'rewrite>, TooManyBytesError> {
        let entry_block = rewriter.create_block(&[], &[]);
        let region = rewriter.create_region(&[entry_block]);
        let func = rewriter.create_op::<FuncOp>(
            &[],
            &[],
            &[
                ("function_type", r#type),
                (
                    "sym_name",
                    StringAttr::create::<C>(rewriter, name.as_bytes())?,
                ),
            ],
            &[],
            &[region],
        );
        Ok(func)
    }
}

impl<'rewrite, 'a, C: Context + 'a> FuncOpAccess<'rewrite, 'a, C> {
    fn r#type(&self) -> C::Attribute<'rewrite, 'a> {
        self.0.get_attribute("function_type").unwrap()
    }

    fn name(&self) -> StringAttrAccess<'rewrite, 'a, C> {
        self.0
            .get_attribute("sym_name")
            .unwrap()
            .dyn_cast::<StringAttr>()
            .unwrap()
    }

    fn region(&self) -> C::Region<'rewrite, 'a> {
        self.0.get_region(0).unwrap()
    }

    fn entry_block(&self) -> C::Block<'rewrite, 'a> {
        self.region().get_block(0).unwrap()
    }
}

declare_operation!(ReturnOp, ReturnOpAccess, ReturnOpOpaque);

impl OperationKind for ReturnOp {
    operation_defaults!(ToyDialect, ReturnOpAccess, ReturnOpOpaque);

    fn valid_access<C: Context>(op: C::Operation<'_, '_>) -> bool {
        op.isa::<ReturnOp>()
    }

    fn name() -> &'static str {
        "return"
    }
}

impl ReturnOp {
    pub fn create<'rewrite, C: Context>(
        rewriter: &C::Rewriter<'rewrite>,
        argument: C::OpaqueValue<'rewrite>,
    ) -> C::OpaqueOperation<'rewrite> {
        rewriter.create_op::<ReturnOp>(&[argument], &[], &[], &[], &[])
    }

    pub fn create_void<'rewrite, C: Context>(
        rewriter: &C::Rewriter<'rewrite>,
    ) -> C::OpaqueOperation<'rewrite> {
        rewriter.create_op::<ReturnOp>(&[], &[], &[], &[], &[])
    }
}

impl<'rewrite, 'a, C: Context + 'a> ReturnOpAccess<'rewrite, 'a, C> {
    pub fn argument(&self) -> Option<C::Value<'rewrite, 'a>> {
        self.0.get_operand(0).clone()
    }

    pub fn parent_func(&self) -> FuncOpAccess<'rewrite, 'a, C> {
        self.0.get_parent_op().unwrap().dyn_cast::<FuncOp>().unwrap()
    }
}
