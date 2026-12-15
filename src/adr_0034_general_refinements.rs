use crate::{
    data::Ty,
    diagnostic::{Error, Result},
    syntax::TypeName,
};

// Resolve { n: usize | n <= into.len() } to the position of 'into'.
// Operation and method signatures can use different parameter names.
pub fn read_bound(result: &mut TypeName, params: &[(String, Ty)]) -> Result<Option<usize>> {
    let Some(bound) = result.args.first_mut().and_then(|value| value.bound.take()) else {
        return Ok(None);
    };
    if result.name == "Result"
        && let [value, error] = result.args.as_slice()
        && value.name == "usize"
        && error.name == "ReadError"
        && bound.binder == bound.variable
        && bound.method == "len"
        && bound.buffer != bound.binder
        && let Some(index) = params
            .iter()
            .position(|(name, ty)| name == &bound.buffer && *ty == Ty::ByteArray)
    {
        return Ok(Some(index));
    }
    Err(Error::new(
        result.span.clone(),
        "expected a read count bounded by a mutable byte parameter, such as `{ n: usize | n <= into.len() }`",
    ))
}
