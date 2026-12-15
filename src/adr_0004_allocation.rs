//! Bare Alloc is a call requirement even when a particular implementation
//! makes no request. The allocator primitives have not landed yet.
#[cfg(test)]
mod tests {
    use crate::compiler::compile;

    #[test]
    fn allocation_permission_crosses_helper_boundaries() {
        let source = "fn outer() -> Bool { middle() }
            fn middle() -> Bool needs Alloc { inner() }
            fn inner() -> Bool needs Alloc { true }";
        let Err(err) = compile(source) else {
            panic!("missed an allocation requirement")
        };
        assert_eq!(&source[err.span], "middle()");
        assert!(err.message.contains("requires Alloc"));
        compile(&source.replace("outer() -> Bool", "outer() -> Bool needs Alloc")).unwrap();
    }
}
